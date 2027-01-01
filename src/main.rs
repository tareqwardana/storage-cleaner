// "Storage Cleaner - dibuat oleh : ", env!("CARGO_PKG_AUTHORS"), " • v", env!("CARGO_PKG_VERSION") "2027"

// Sembunyikan jendela console pada build release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod exeinfo;
mod hardlink;
mod inspect;
mod origin;
mod report;
mod userrules;

use eframe::egui;
use std::os::windows::fs::MetadataExt;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::SystemTime;

const ROOT: &str = "C:\\";

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Size,
    Name,
    Modified,
}

#[derive(Default)]
struct Counter {
    files: AtomicU64,
    errors: AtomicU64,
    cancel: AtomicBool,
    seen: Mutex<HashSet<(u32, u64)>>,
}

struct Item {
    path: PathBuf,
    size: u64,
    is_dir: bool,
    is_link: bool,
    exe: Option<String>,
    modified: Option<SystemTime>,
}

/// Ukuran yang benar-benar ada di PC; file cloud (online-only) dihitung 0.
fn local_len(m: &fs::Metadata) -> u64 {
    if m.file_attributes() & 0x0040_1000 != 0 {
        0
    } else {
        m.len()
    }
}

/// Ukuran total folder. Junction/symlink tidak diikuti.
fn dir_size(path: &Path, c: &Counter) -> u64 {
    if c.cancel.load(Relaxed) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        c.errors.fetch_add(1, Relaxed);
        return 0;
    };
    let entries: Vec<_> = entries.flatten().collect();
    // Hardlink banyak di folder Windows; pengecekan dibatasi di sana agar tetap cepat
    let windows = path.starts_with("C:\\Windows");
    entries
        .par_iter()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_symlink() => 0,
            Ok(t) if t.is_dir() => dir_size(&e.path(), c),
            _ => {
                c.files.fetch_add(1, Relaxed);
                if windows && hardlink::duplicate(&e.path(), &c.seen) {
                    return 0;
                }
                e.metadata().map(|m| local_len(&m)).unwrap_or(0)
            }
        })
        .sum()
}

/// Isi satu folder, diurutkan dari yang terbesar.
fn scan(path: &Path, c: &Counter, apps: &[origin::App]) -> Vec<Item> {
    let Ok(entries) = fs::read_dir(path) else {
        c.errors.fetch_add(1, Relaxed);
        return Vec::new();
    };
    let entries: Vec<_> = entries.flatten().collect();
    let items: Vec<Item> = entries
        .par_iter()
        .map(|e| {
            let t = e.file_type().ok();
            let is_link = t.map_or(false, |t| t.is_symlink());
            let is_dir = t.map_or(false, |t| t.is_dir());
            let size = if is_link {
                0
            } else if is_dir {
                dir_size(&e.path(), c)
            } else {
                e.metadata().map(|m| local_len(&m)).unwrap_or(0)
            };
            let modified = e.metadata().and_then(|m| m.modified()).ok();
            // Info .exe hanya dibaca kalau aturan dan registry tidak cukup
            let ((label, _), info) = origin::describe(&e.path(), apps, None);
            let needed = label == "?" || label == "SISA?" || info.starts_with("[nama]");
            let exe = if needed && !is_link && !c.cancel.load(Relaxed) {
                exeinfo::find(&e.path(), 2)
            } else {
                None
            };
            Item { path: e.path(), size, is_dir, is_link, exe, modified }
        })
        .collect();
    items
}

fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1073741824.0)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1048576.0)
    } else {
        format!("{:.0} KB", b / 1024.0)
    }
}

fn age(time: Option<SystemTime>) -> String {
    match time.and_then(|t| t.elapsed().ok()) {
        Some(d) if d.as_secs() < 86400 => "hari ini".into(),
        Some(d) => format!("{} hari lalu", d.as_secs() / 86400),
        None => "-".into(),
    }
}

struct App {
    stopped: bool,
    rule_error: Option<String>,
    filter: String,
    report: Option<report::Report>,
    drives: Vec<PathBuf>,
    only_leftover: bool,
    summary: Option<(PathBuf, Arc<OnceLock<String>>)>,
    apps: Arc<Vec<origin::App>>,
    sort: Sort,
    descending: bool,
    current: PathBuf,
    cache: HashMap<PathBuf, Vec<Item>>,
    job: Option<mpsc::Receiver<Vec<Item>>>,
    counter: Arc<Counter>,
    about: bool,
}

impl App {
    fn new() -> Self {
        Self {
            stopped: false,
            rule_error: userrules::load(),
            filter: String::new(),
            report: None,
            drives: ('A'..='Z')
                .map(|l| PathBuf::from(format!("{l}:\\")))
                .filter(|p| p.exists())
                .collect(),
            only_leftover: false,
            summary: None,
            apps: Arc::new(origin::installed_apps()),
            sort: Sort::Size,
            descending: true,
            current: PathBuf::from(ROOT),
            cache: HashMap::new(),
            job: None,
            counter: Arc::default(),
            about: false,
        }
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let path = self.current.clone();
        let ctx = ctx.clone();
        self.counter = Arc::default();
        let counter = self.counter.clone();
        self.job = Some(rx);
        let apps = self.apps.clone();
        std::thread::spawn(move || {
            let _ = tx.send(scan(&path, &counter, &apps));
            ctx.request_repaint();
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(items) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.cache.insert(self.current.clone(), items);
            self.job = None;
        }
        if self.job.is_none() && !self.stopped && !self.cache.contains_key(&self.current) {
            self.start_scan(ctx);
        }
        let busy = self.job.is_some();
        let mut go: Option<PathBuf> = None;
        let mut rescan = false;
        let mut cancel = false;
        let mut analyze = false;
        let mut inspect_path: Option<PathBuf> = None;

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            let drive = self.current.ancestors().last().unwrap_or(Path::new(ROOT)).to_path_buf();
            if let (Ok(total), Ok(free)) = (fs2::total_space(&drive), fs2::available_space(&drive)) {
                let used = total.saturating_sub(free);
                ui.add(
                    egui::ProgressBar::new(used as f32 / total.max(1) as f32)
                        .text(format!("{} sisa {} dari {}", drive.display(), human(free), human(total))),
                );
            }
            ui.horizontal(|ui| {
                let parent = self.current.parent();
                if ui.add_enabled(!busy && parent.is_some(), egui::Button::new("⬅ Kembali")).clicked() {
                    go = parent.map(Path::to_path_buf);
                }
                if ui.add_enabled(!busy, egui::Button::new("Pindai ulang")).clicked() {
                    rescan = true;
                }
                ui.label(self.current.display().to_string());
            });
            ui.horizontal(|ui| {
                ui.label("Drive:");
                for d in &self.drives {
                    if ui.add_enabled(!busy, egui::Button::new(d.display().to_string())).clicked() {
                        go = Some(d.clone());
                    }
                }
                ui.checkbox(&mut self.only_leftover, "Hanya kandidat sisa aplikasi");
                if ui.button("Analisis drive").clicked() {
                    analyze = true;
                }
                if ui.button("Tentang").clicked() {
                self.about = true;
                }
                ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("Cari nama di folder ini"));
            });
        });

        egui::TopBottomPanel::bottom("watermark").show(ctx, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.weak(concat!("dibuat oleh ", env!("CARGO_PKG_AUTHORS"), " • v", env!("CARGO_PKG_VERSION")));
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if busy {
                ui.spinner();
                if ui.button("Batal").clicked() {
                    cancel = true;
                }
                ui.label(format!(
                    "Memindai... {} file",
                    self.counter.files.load(Relaxed)
                ));
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            let errors = self.counter.errors.load(Relaxed);
            if errors > 0 {
                ui.label(format!("Pindaian terakhir: {errors} folder tidak bisa dibaca."));
            }
            if let Some(error) = &self.rule_error {
                ui.colored_label(egui::Color32::RED, error);
            }
            let Some(items) = self.cache.get(&self.current) else {
                ui.label("Pemindaian dibatalkan. Klik Pindai ulang untuk memulai lagi.");
                return;
            };
            let mut items: Vec<&Item> = items.iter().collect();
            match self.sort {
                Sort::Size => items.sort_by_key(|i| i.size),
                Sort::Name => items.sort_by_cached_key(|i| i.path.to_string_lossy().to_lowercase()),
                Sort::Modified => items.sort_by_key(|i| i.modified),
            }
            if self.descending {
                items.reverse();
            }
            let total: u64 = items.iter().map(|i| i.size).sum();
            ui.label(format!("{} item, total {}", items.len(), human(total)));
            let needle = self.filter.to_lowercase();
            items.retain(|i| {
                i.path.file_name().map_or(false, |n| n.to_string_lossy().to_lowercase().contains(&needle))
            });
            if self.only_leftover {
                items.retain(|i| origin::describe(&i.path, &self.apps, i.exe.as_deref()).0 .0 == "SISA?");
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Grid::new("list").striped(true).num_columns(9).show(ui, |ui| {
                    for (title, key) in [
                        ("Ukuran", Some(Sort::Size)),
                        ("Porsi", Some(Sort::Size)),
                        ("Nama", Some(Sort::Name)),
                        ("", None),
                        ("Diubah", Some(Sort::Modified)),
                        ("Label", None),
                        ("", None),
                        ("", None),
                        ("Asal", None),
                    ] {
                        let Some(key) = key else {
                            ui.strong(title);
                            continue;
                        };
                        let arrow = match (self.sort == key, self.descending) {
                            (false, _) => "",
                            (true, true) => " ⬇",
                            (true, false) => " ⬆",
                        };
                        if ui.button(format!("{title}{arrow}")).clicked() {
                            if self.sort == key {
                                self.descending = !self.descending;
                            } else {
                                self.sort = key;
                            }
                        }
                    }
                    ui.end_row();
                    for item in items {
                        let name = item.path.file_name().unwrap_or_default().to_string_lossy();
                        let size = egui::Label::new(human(item.size)).sense(egui::Sense::click());
                        if ui.add(size).on_hover_text("Klik untuk salin path").clicked() {
                            ui.output_mut(|o| o.copied_text = item.path.display().to_string());
                        }
                        let share = item.size as f32 / total.max(1) as f32;
                        ui.add(
                            egui::ProgressBar::new(share)
                                .desired_width(90.0)
                                .text(format!("{:.0}%", share * 100.0)),
                        );
                        if item.is_link {
                            ui.label(format!("🔗 {name} (link, dilewati)"));
                        } else if item.is_dir {
                            if ui.link(format!("📁 {name}")).clicked() {
                                go = Some(item.path.clone());
                            }
                        } else {
                            ui.label(format!("📄 {name}"));
                        }
                        if item.is_dir && !item.is_link {
                            if ui.button("Explorer").clicked() {
                                let _ = std::process::Command::new("explorer").arg(&item.path).spawn();
                            }
                        } else {
                            ui.label("");
                        }
                        ui.label(age(item.modified));
                        let ((label, color), info) = origin::describe(&item.path, &self.apps, item.exe.as_deref());
                        ui.colored_label(color, label);
                        if item.is_dir && !item.is_link {
                            if ui.button("Isi").clicked() {
                                inspect_path = Some(item.path.clone());
                            }
                        } else {
                            ui.label("");
                        }
                        if label == "?" || label == "SISA?" {
                            let q = inspect::query(&item.path, item.exe.as_deref());
                            if ui.button("Cari di web").on_hover_text(&q).clicked() {
                                inspect::search(&q);
                            }
                        } else {
                            ui.label("");
                        }
                        ui.label(info);
                        ui.end_row();
                    }
                });
            });
        });

        if let Some(path) = inspect_path {
            let result = Arc::new(OnceLock::new());
            self.summary = Some((path.clone(), result.clone()));
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = result.set(inspect::summarize(&path));
                ctx.request_repaint();
            });
        }
        let mut open = true;
        if let Some((path, result)) = &self.summary {
            egui::Window::new("Isi folder").open(&mut open).show(ctx, |ui| {
                ui.label(path.display().to_string());
                ui.separator();
                match result.get() {
                    Some(text) => {
                        ui.label(text);
                    }
                    None => {
                        ui.spinner();
                    }
                }
            });
        }
        if !open {
            self.summary = None;
        }

        egui::Window::new("Tentang").open(&mut self.about).show(ctx, |ui| {
            ui.heading("Storage Cleaner");
            ui.label(concat!("Versi ", env!("CARGO_PKG_VERSION")));
            ui.label(concat!("© 2027 ", env!("CARGO_PKG_AUTHORS")));
            ui.label("Free License");
        });

        if analyze {
            let drive = self.current.ancestors().last().unwrap_or(Path::new(ROOT)).to_path_buf();
            self.report = Some(report::Report::start(drive, ctx.clone()));
        }
        if self.report.as_ref().map_or(false, |r| !r.show(ctx)) {
            self.report = None;
        }

        if cancel {
            self.counter.cancel.store(true, Relaxed);
            self.job = None;
            self.stopped = true;
            ctx.request_repaint();
        }
        if rescan || go.is_some() {
            self.stopped = false;
        }
        if rescan {
            self.rule_error = userrules::load();
            self.cache.clear();
        }
        if let Some(path) = go {
            self.current = path;
        }
        if rescan {
            ctx.request_repaint();
        }
    }
}

#[link(name = "shell32")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn ShellExecuteW(hwnd: isize, op: *const u16, file: *const u16,
        params: *const u16, dir: *const u16, show: i32) -> isize;
}

/// true kalau salinan baru sebagai Admin berhasil dijalankan.
fn relaunch_as_admin() -> bool {
    use std::os::windows::ffi::OsStrExt;
    if unsafe { IsUserAnAdmin() } != 0 {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let file: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    let null = std::ptr::null();
    unsafe { ShellExecuteW(0, verb.as_ptr(), file.as_ptr(), null, null, 1) > 32 }
}

fn main() -> eframe::Result {
    if !cfg!(debug_assertions) && relaunch_as_admin() {
    return Ok(());
    }
    eframe::run_native(
        concat!("Storage Cleaner v", env!("CARGO_PKG_VERSION")),
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::new(App::new()))),
    )
}

// "Storage Cleaner - dibuat oleh : ", env!("CARGO_PKG_AUTHORS"), " • v", env!("CARGO_PKG_VERSION") "2027"
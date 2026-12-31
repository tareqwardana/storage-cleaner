//! Analisis seluruh drive: 100 file terbesar dan perubahan sejak analisis sebelumnya.
use eframe::egui;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

type Top = BinaryHeap<Reverse<(u64, PathBuf)>>;

fn walk(path: &Path, depth: u8, top: &mut Top, dirs: &mut HashMap<String, u64>, n: &AtomicU64, stop: &AtomicBool) -> u64 {
    if stop.load(Relaxed) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else { return 0 };
    let mut total = 0;
    for e in entries.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() {
            continue;
        }
        if t.is_dir() {
            total += walk(&e.path(), depth + 1, top, dirs, n, stop);
        } else if let Ok(m) = e.metadata() {
            let len = crate::local_len(&m);
            total += len;
            n.fetch_add(1, Relaxed);
            top.push(Reverse((len, e.path())));
            if top.len() > 100 {
                top.pop();
            }
        }
    }
    if depth <= 6 && total > 10_000_000 {
        dirs.insert(path.display().to_string(), total);
    }
    total
}

fn analyze(drive: &Path, n: &AtomicU64, stop: &AtomicBool) -> String {
    let mut top = Top::new();
    let mut dirs = HashMap::new();
    walk(drive, 0, &mut top, &mut dirs, n, stop);
    // Data yang tidak lengkap tidak boleh menimpa data lama
    if stop.load(Relaxed) {
        return String::new();
    }

    let folder = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("storage-cleaner");
    let letter = drive.display().to_string().chars().next().unwrap_or('C');
    let file = folder.join(format!("snapshot-{letter}.tsv"));

    let mut out = String::from("PERUBAHAN SEJAK ANALISIS SEBELUMNYA (di atas 200 MB)\n");
    match fs::read_to_string(&file) {
        Ok(text) => {
            let old: HashMap<&str, u64> = text
                .lines()
                .filter_map(|l| l.split_once('\t'))
                .filter_map(|(size, path)| Some((path, size.parse().ok()?)))
                .collect();
            let mut diff: Vec<(i64, &str)> = dirs
                .iter()
                .map(|(p, s)| (*s as i64 - *old.get(p.as_str()).unwrap_or(&0) as i64, p.as_str()))
                .chain(old.iter().filter(|(p, _)| !dirs.contains_key(**p)).map(|(p, s)| (-(*s as i64), *p)))
                .filter(|(d, _)| d.unsigned_abs() > 200_000_000)
                .collect();
            diff.sort_by_key(|(d, _)| Reverse(d.unsigned_abs()));
            for (d, p) in diff.iter().take(20) {
                let sign = if *d > 0 { "+" } else { "-" };
                out += &format!("{sign}{}  {p}\n", crate::human(d.unsigned_abs()));
            }
            if diff.is_empty() {
                out += "Tidak ada perubahan besar.\n";
            }
        }
        Err(_) => out += "Belum ada data lama. Jalankan lagi lain waktu.\n",
    }

    let save: String = dirs.iter().map(|(p, s)| format!("{s}\t{p}\n")).collect();
    if fs::create_dir_all(&folder).and_then(|_| fs::write(&file, save)).is_err() {
        out += "(Gagal menyimpan data untuk perbandingan.)\n";
    }

    out += "\n100 FILE TERBESAR\n";
    for Reverse((size, path)) in top.into_sorted_vec() {
        out += &format!("{}  {}\n", crate::human(size), path.display());
    }
    out
}

pub struct Report {
    result: Arc<OnceLock<String>>,
    count: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

// Menutup jendela otomatis membatalkan analisis
impl Drop for Report {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

impl Report {
    pub fn start(drive: PathBuf, ctx: egui::Context) -> Self {
        let result = Arc::new(OnceLock::new());
        let count = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (r, n, s) = (result.clone(), count.clone(), stop.clone());
        std::thread::spawn(move || {
            let _ = r.set(analyze(&drive, &n, &s));
            ctx.request_repaint();
        });
        Self { result, count, stop }
    }

    /// Mengembalikan false kalau jendela ditutup.
    pub fn show(&self, ctx: &egui::Context) -> bool {
        let mut open = true;
        egui::Window::new("Analisis drive")
            .open(&mut open)
            .default_size([800.0, 500.0])
            .show(ctx, |ui| match self.result.get() {
                Some(text) => {
                    egui::ScrollArea::both().show(ui, |ui| ui.label(text));
                }
                None => {
                    ui.spinner();
                    ui.label(format!("{} file dibaca...", self.count.load(Relaxed)));
                    ctx.request_repaint_after(std::time::Duration::from_millis(300));
                }
            });
        open
    }
}

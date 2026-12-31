//! Menebak asal folder: aturan bawaan dulu, lalu daftar aplikasi terpasang.
use eframe::egui::Color32;
use std::path::Path;
use winreg::{enums::*, RegKey};

const AMAN: (&str, Color32) = ("AMAN", Color32::from_rgb(80, 200, 120));
const CEK: (&str, Color32) = ("CEK", Color32::from_rgb(230, 190, 60));
const SIMPAN: (&str, Color32) = ("SIMPAN", Color32::from_rgb(235, 90, 90));
const SISA: (&str, Color32) = ("SISA?", Color32::from_rgb(255, 140, 0));
const TAK_TAHU: (&str, Color32) = ("?", Color32::GRAY);

// Yang lebih spesifik harus di atas.
const RULES: &[(&str, (&str, Color32), &str)] = &[
    ("c:\\onedrivetemp", SIMPAN, "Dipakai Windows/OneDrive, jangan dihapus manual"),
    ("c:\\bootmgr", SIMPAN, "Dipakai Windows/OneDrive, jangan dihapus manual"),
    ("c:\\bootnxt", SIMPAN, "Dipakai Windows/OneDrive, jangan dihapus manual"),
    ("c:\\swapfile.sys", SIMPAN, "Dipakai Windows/OneDrive, jangan dihapus manual"),
    ("c:\\recovery", SIMPAN, "Dipakai Windows/OneDrive, jangan dihapus manual"),
    ("c:\\system volume information", SIMPAN, "Dipakai Windows/OneDrive, jangan dihapus manual"),
    ("\\nvidia\\dxcache", AMAN, "Cache shader DirectX NVIDIA, dibuat ulang otomatis"),
    ("\\nvidia\\glcache", AMAN, "Cache shader OpenGL NVIDIA"),
    ("\\appdata\\local\\temp", AMAN, "File sementara aplikasi (lewati yang terpakai)"),
    ("\\appdata\\local\\crashdumps", AMAN, "Rekaman crash aplikasi"),
    ("\\appdata\\local\\squirreltemp", AMAN, "Sisa installer/updater aplikasi"),
    ("\\windows\\temp", AMAN, "File sementara Windows"),
    ("\\appdata\\local\\google", CEK, "Chrome dan produk Google; bersihkan cache dari browser"),
    ("\\appdata\\local\\capcut", CEK, "CapCut: cache, bisa juga berisi proyek"),
    ("\\appdata\\local\\discord", CEK, "Aplikasi Discord"),
    ("\\appdata\\local\\line", SIMPAN, "LINE, bisa berisi riwayat chat"),
    ("\\larian studios", SIMPAN, "Game Larian, bisa berisi save game"),
    ("\\appdata\\local\\packages", SIMPAN, "Data aplikasi Microsoft Store"),
    ("\\appdata\\local\\microsoft", SIMPAN, "Data Windows dan aplikasi Microsoft"),
    ("\\onedrive", CEK, "File OneDrive; hapus = hilang juga dari cloud"),
    ("\\downloads", CEK, "Unduhan kamu"),
    ("c:\\$recycle.bin", CEK, "Recycle Bin"),
    ("c:\\pagefile.sys", SIMPAN, "Virtual memory Windows"),
    ("c:\\windows", SIMPAN, "Sistem operasi Windows"),
];

pub fn matches(p: &str, pattern: &str) -> bool {
    !pattern.is_empty()
        && p.match_indices(pattern).any(|(i, _)| {
            let rest = &p[i + pattern.len()..];
            rest.is_empty() || rest.starts_with('\\')
        })
}

pub struct App {
    name: String,
    locations: Vec<String>,
}

/// Folder dari InstallLocation, DisplayIcon, atau UninstallString.
fn folder_of(value: &str, is_file: bool) -> Option<String> {
    let mut v = value.trim().to_lowercase();
    if is_file {
        let end = v.find(".exe").map(|i| i + 4).or_else(|| v.find(".ico").map(|i| i + 4))?;
        v.truncate(end);
        let v2 = v.trim_start_matches('"');
        v = Path::new(v2).parent()?.to_string_lossy().into_owned();
    }
    let v = v.trim_matches('"').trim_end_matches('\\').to_string();
    // Buang lokasi yang terlalu umum
    let generic = v.len() <= 3
        || !v.contains(":\\")
        || v.starts_with("c:\\windows")
        || v.contains("\\package cache")
        || ["c:\\program files", "c:\\program files (x86)", "c:\\programdata"].contains(&v.as_str());
    (!generic).then_some(v)
}

pub fn installed_apps() -> Vec<App> {
    const KEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    const KEY32: &str = "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    let mut apps = Vec::new();
    for (hive, path) in [
        (HKEY_LOCAL_MACHINE, KEY),
        (HKEY_LOCAL_MACHINE, KEY32),
        (HKEY_CURRENT_USER, KEY),
    ] {
        let Ok(root) = RegKey::predef(hive).open_subkey(path) else { continue };
        for sub in root.enum_keys().flatten() {
            let Ok(k) = root.open_subkey(sub) else { continue };
            let Ok(name) = k.get_value::<String, _>("DisplayName") else { continue };
            let locations = [
                ("InstallLocation", false),
                ("DisplayIcon", true),
                ("UninstallString", true),
            ]
            .iter()
            .filter_map(|(key, is_file)| folder_of(&k.get_value::<String, _>(key).ok()?, *is_file))
            .collect();
            apps.push(App { name, locations });
        }
    }
    apps
}

fn inside(path: &str, parent: &str) -> bool {
    path.strip_prefix(parent)
        .map_or(false, |rest| rest.is_empty() || rest.starts_with('\\'))
}

pub fn describe(path: &Path, apps: &[App], exe: Option<&str>) -> ((&'static str, Color32), String) {
    let p = path.to_string_lossy().to_lowercase();
    // Perlindungan bawaan (SIMPAN) tidak bisa ditimpa rules.toml
    let protected = RULES.iter().any(|(pat, level, _)| level.0 == SIMPAN.0 && matches(&p, pat));
    if !protected {
        if let Some(r) = crate::userrules::find(&p) {
            let level = match r.level.to_lowercase().as_str() {
                "aman" => AMAN,
                "cek" => CEK,
                "simpan" => SIMPAN,
                _ => TAK_TAHU,
            };
            return (level, format!("[rules.toml] {}", r.info));
        }
    }
    for (pattern, level, text) in RULES {
        if matches(&p, pattern) {
            return (*level, format!("[aturan] {text}"));
        }
    }
    if let Some(a) = apps.iter().find(|a| a.locations.iter().any(|l| inside(&p, l))) {
        return (CEK, format!("[registry] Bagian dari {} (uninstall lewat Settings)", a.name));
    }
    let within: Vec<_> = apps.iter().filter(|a| a.locations.iter().any(|l| inside(l, &p))).collect();
    if let Some(a) = within.first() {
        return (CEK, format!("[registry] Berisi {} aplikasi, mis. {}", within.len(), a.name));
    }
    if let Some(info) = exe {
        return (CEK, format!("[exe] Ada program: {info}"));
    }
    let folder = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if folder.len() > 3 {
        if let Some(a) = apps.iter().find(|a| a.name.to_lowercase().contains(&folder)) {
            return (CEK, format!("[nama] Mungkin milik {} (tebakan)", a.name));
        }
    }
    // Folder di tempat aplikasi biasa menyimpan data, tapi tidak cocok dengan apa pun
    let parent = path.parent().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    let container = [
        "\\program files",
        "\\program files (x86)",
        "\\programdata",
        "\\appdata\\local",
        "\\appdata\\roaming",
    ]
    .iter()
    .any(|c| parent.ends_with(c));
    let system = folder.starts_with("windows")
        || folder.starts_with("microsoft")
        || ["common files", "package cache", "packages", "internet explorer", "modifiablewindowsapps",
            "uninstall information", "usoshared", "usoprivate", "softwaredistribution", "ssh", "regid.1991-06.com.microsoft"]
            .contains(&folder.as_str());
    if system {
        return (SIMPAN, "[aturan] Komponen Windows".into());
    }
    if container && path.is_dir() {
        return (SISA, "Tidak cocok dengan aplikasi terpasang; mungkin sisa, cek dulu".into());
    }
    (TAK_TAHU, "Tidak dikenal, jangan hapus dulu".into())
}

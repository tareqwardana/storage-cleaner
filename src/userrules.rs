//! Aturan tambahan dari %LOCALAPPDATA%\storage-cleaner\rules.toml
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;

#[derive(Deserialize, Clone)]
pub struct Rule {
    pub path: String,
    pub level: String,
    pub info: String,
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    rule: Vec<Rule>,
}

static RULES: RwLock<Vec<Rule>> = RwLock::new(Vec::new());

const CONTOH: &str = r"# level: aman, cek, atau simpan. Pakai tanda kutip tunggal untuk path.
# Contoh (hapus tanda # untuk memakai):
# [[rule]]
# path = '\appdata\local\larp-epoch3-frontier'
# level = 'cek'
# info = 'Keterangan versi saya'
";

/// Muat ulang aturan. Mengembalikan pesan kalau file-nya salah format.
pub fn load() -> Option<String> {
    let folder = PathBuf::from(std::env::var("LOCALAPPDATA").ok()?).join("storage-cleaner");
    let path = folder.join("rules.toml");
    if !path.exists() {
        let _ = fs::create_dir_all(&folder).and_then(|_| fs::write(&path, CONTOH));
    }
    let text = fs::read_to_string(&path).ok()?;
    let (rules, error) = match toml::from_str::<File>(&text) {
        Ok(f) => (f.rule, None),
        Err(e) => (Vec::new(), Some(format!("rules.toml salah: {e}"))),
    };
    if let Ok(mut all) = RULES.write() {
        *all = rules;
    }
    error
}

/// Aturan pertama yang cocok dengan path (huruf kecil).
pub fn find(p: &str) -> Option<Rule> {
    let rules = RULES.read().ok()?;
    rules.iter().find(|r| crate::origin::matches(p, &r.path.to_lowercase())).cloned()
}

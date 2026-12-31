//! Ringkasan isi folder (offline) dan pencarian web (hanya saat diklik).
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path};

#[derive(Default)]
struct Stats {
    total: u64,
    count: u64,
    types: HashMap<String, u64>,
    hints: BTreeSet<String>,
}

fn walk(path: &Path, s: &mut Stats) {
    let Ok(entries) = fs::read_dir(path) else { return };
    for e in entries.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() {
            continue;
        }
        if t.is_dir() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if ["save", "cache", "log", "backup", "project", "draft"].iter().any(|k| name.contains(k)) && s.hints.len() < 10 {
                s.hints.insert(name);
            }
            walk(&e.path(), s);
        } else {
            let len = e.metadata().map(|m| crate::local_len(&m)).unwrap_or(0);
            let ext = e.path().extension().map_or("(tanpa)".into(), |x| x.to_string_lossy().to_lowercase());
            s.total += len;
            s.count += 1;
            *s.types.entry(ext).or_default() += len;
        }
    }
}

pub fn summarize(path: &Path) -> String {
    let mut s = Stats::default();
    walk(path, &mut s);
    let mut types: Vec<_> = s.types.into_iter().collect();
    types.sort_by_key(|t| std::cmp::Reverse(t.1));
    let mut out = format!("{} file, {}\n\nJenis file terbesar:\n", s.count, crate::human(s.total));
    for (ext, size) in types.into_iter().take(6) {
        let percent = size * 100 / s.total.max(1);
        out += &format!("  .{ext}: {percent}% ({})\n", crate::human(size));
    }
    if !s.hints.is_empty() {
        let hints: Vec<_> = s.hints.into_iter().collect();
        out += &format!("\nSubfolder yang perlu diperhatikan: {}", hints.join(", "));
    }
    out
}

/// Hanya nama folder dan induknya; drive dan nama user tidak ikut.
pub fn query(path: &Path, exe: Option<&str>) -> String {
    let user = std::env::var("USERNAME").unwrap_or_default().to_lowercase();
    let parts: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            _ => None,
        })
        .filter(|n| n.to_lowercase() != user)
        .collect();
    let tail = parts[parts.len().saturating_sub(2)..].join(" ");
    format!("Windows folder {tail} {}", exe.unwrap_or_default())
}

pub fn search(query: &str) {
    let encoded: String = query
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    let url = format!("https://www.google.com/search?q={encoded}");
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn();
}

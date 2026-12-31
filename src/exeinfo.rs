//! Membaca nama produk dan perusahaan dari info versi file .exe.
use std::ffi::c_void;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

#[link(name = "version")]
extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, handle: u32, len: u32, data: *mut c_void) -> i32;
    fn VerQueryValueW(block: *const c_void, sub: *const u16, out: *mut *mut c_void, len: *mut u32) -> i32;
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn read(file: &Path) -> Option<String> {
    let name = wide(file.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u32; size as usize / 4 + 1];
        if GetFileVersionInfoW(name.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let query = |key: &str| {
            let key = wide(key.as_ref());
            let mut out = std::ptr::null_mut();
            let mut len = 0u32;
            let ok = VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut out, &mut len);
            (ok != 0 && len > 0).then_some((out as *const u16, len as usize))
        };
        let (lang, bytes) = query("\\VarFileInfo\\Translation")?;
        if bytes < 4 {
            return None;
        }
        let prefix = format!("\\StringFileInfo\\{:04x}{:04x}\\", *lang, *lang.add(1));
        let text = |field: &str| {
            let (p, n) = query(&format!("{prefix}{field}"))?;
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let s = s.trim_matches(char::from(0)).trim().to_string();
            (!s.is_empty()).then_some(s)
        };
        let product = text("ProductName")?;
        Some(match text("CompanyName") {
            Some(company) => format!("{product} ({company})"),
            None => product,
        })
    }
}

/// Cari .exe pertama yang punya info, maksimal 2 tingkat ke dalam.
pub fn find(path: &Path, depth: u8) -> Option<String> {
    if path.is_file() {
        let is_exe = path.extension().map_or(false, |e| e.eq_ignore_ascii_case("exe"));
        return if is_exe { read(path) } else { None };
    }
    let entries: Vec<_> = fs::read_dir(path).ok()?.flatten().take(300).collect();
    let files = entries.iter().filter(|e| e.file_type().map_or(false, |t| t.is_file()));
    if let Some(found) = files.filter_map(|e| find(&e.path(), 0)).next() {
        return Some(found);
    }
    if depth == 0 {
        return None;
    }
    entries
        .iter()
        .filter(|e| e.file_type().map_or(false, |t| t.is_dir()))
        .find_map(|e| find(&e.path(), depth - 1))
}

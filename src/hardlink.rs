//! Mengenali hardlink supaya file yang sama tidak dihitung dua kali.
use std::collections::HashSet;
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::Mutex;

#[link(name = "kernel32")]
extern "system" {
    // BY_HANDLE_FILE_INFORMATION terdiri dari 13 nilai u32
    fn GetFileInformationByHandle(file: *mut c_void, info: *mut [u32; 13]) -> i32;
}

/// true kalau file ini sudah pernah dihitung lewat nama lain.
pub fn duplicate(path: &Path, seen: &Mutex<HashSet<(u32, u64)>>) -> bool {
    // access_mode(0): hanya membaca metadata, bukan isi file
    let Ok(file) = OpenOptions::new().access_mode(0).open(path) else { return false };
    let mut info = [0u32; 13];
    if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } == 0 {
        return false;
    }
    let (volume, links) = (info[7], info[10]);
    let index = (u64::from(info[11]) << 32) | u64::from(info[12]);
    links > 1 && seen.lock().map_or(false, |mut s| !s.insert((volume, index)))
}

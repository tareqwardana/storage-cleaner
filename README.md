# Storage Cleaner

Aplikasi desktop sederhana berbasis Rust untuk melihat apa yang memenuhi drive di Windows, dari mana asalnya, dan mana yang sebaiknya tidak dihapus.

> Aplikasi ini **tidak punya fitur hapus**. Label yang tampil hanyalah petunjuk, bukan jaminan. Periksa sendiri sebelum menghapus apa pun.

## Fitur

- Ukuran folder dan file, dengan porsi persentase dan urutan lewat header
- Label `AMAN`, `CEK`, `SIMPAN`, `SISA?`, dan `?`
- Perkiraan asal folder dari aturan bawaan, registry, info `.exe`, dan nama
- Ringkasan isi folder dan pencarian web (hanya saat diklik)
- Analisis drive: 100 file terbesar dan perubahan sejak analisis sebelumnya
- Jumlah item dan total ukuran folder yang sedang dibuka
- Aturan tambahan lewat `rules.toml`


## Cara menjalankan

Butuh Windows, [Rust](https://rustup.rs), dan Visual Studio Build Tools (Desktop development with C++).

```powershell
cargo run --release
```

Hasil build ada di `target\release\storage-cleaner.exe`.

## Aturan tambahan

File `%LOCALAPPDATA%\storage-cleaner\rules.toml` dibuat otomatis.

```toml
[[rule]]
path = '\appdata\local\nama-folder'
level = 'cek'   # aman, cek, atau simpan
info = 'Keterangan'
```

## Keterbatasan

- Folder yang tidak bisa diakses tidak dihitung.
- File hanya-online (misalnya OneDrive) dihitung 0.
- Aplikasi portable bisa terbaca sebagai `SISA?`.

## Pembuat

Dibuat oleh Tareq Wardana, 2027. 100% Fun Vibe-Coding.
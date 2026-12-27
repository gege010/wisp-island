# Wisp

Island kecil di bagian atas layar Windows: musik dengan lirik, matahari terbit dan terbenam, jam dunia, to-do, kuota agent coding, transfer file ke HP, timer fokus, dan kontrol sistem. Satu file `wisp.exe` sekitar 1,5 MB tanpa runtime tambahan, bisa dipasang dengan `wisp-setup.exe` atau langsung dijalankan.

> Versi 0.1.0 masih pratinjau: dibangun dan diuji otomatis, tetapi belum banyak dicoba di perangkat Windows sungguhan. Laporkan masalah di Issues.

![Island dalam keadaan ringkas](docs/island-ringkas.png)

## Fitur

- **Musik**: judul, artis dan sampul dari aplikasi apa pun yang memakai kontrol media Windows (Spotify, browser, dan lainnya). Lirik tersinkron dari LRCLIB dengan NetEase sebagai cadangan, terjemahan baris per baris, geser waktu lirik 0,3 detik per lagu, seek dengan klik pada progress bar.
- **Hari ini**: jalur matahari hari ini dengan jam terbit, terbenam, dan sisa siang untuk 24 kota di seluruh dunia (dihitung di komputer sendiri), jam dunia sampai 3 kota dengan selisih waktunya, cuaca dari Open-Meteo, hitungan gelas air dengan pengingat, pengingat istirahat mata, dan to-do dengan jam pengingat atau berulang tiap hari. To-do bisa ditambah dari jendela pengaturan, perintah `wisp todo`, atau agent lewat MCP.
- **Agent otomatis**: Wisp mencari Claude Code, Codex, Gemini CLI, Cursor, dan Claude Desktop di PC-mu dan menampilkannya di Pengaturan > AI Agent. Satu klik Sambungkan menambahkan server MCP Wisp ke agent itu, setelah menjelaskan apa yang berubah. File konfigurasinya dicadangkan dulu (`.wisp-backup`), dan Lepas membatalkannya. Wisp tidak pernah membaca file login.
- **Agent Pulse**: sisa kuota Claude Code (lewat status line yang dipasang saat menyambungkan), Codex (dibaca otomatis tiap 15 menit dari `codex.exe` yang ditemukan), atau sumber lain, dengan peringatan saat kuota di bawah batas yang kamu pilih.
- **MCP untuk agent**: 8 alat (kirim file, kirim catatan, aktivitas live dengan progress, banner, tambah to-do, lapor kuota, baca kuota).
- **Transfer HP**: pindai QR, lalu kirim file dan catatan dua arah lewat Wi-Fi yang sama. Ada mode offline yang membuat hotspot sendiri. Server hanya menerima tautan dengan kunci acak dan berhenti saat dimatikan.
- **Timer fokus**: 15, 25, 45 atau 50 menit dengan istirahat otomatis.
- **Sistem**: CPU, RAM, ping, baterai, pilih output suara, mute mikrofon, tangkapan layar, kunci, tidur. CPU dan RAM juga bisa tampil di samping jam.
- **HUD**: volume, kecerahan, pengisian baterai dan perangkat audio baru tampil di island.
- **Unduhan dan privasi**: kecepatan unduhan di folder Downloads, titik saat mikrofon atau kamera dipakai.
- **Ketik suara** (opsional, Alt+Shift+Space): rekam, ubah jadi teks di komputer sendiri dengan whisper.cpp, lalu diketik ke jendela yang aktif.
- **Update**: cek rilis GitHub (bisa dimatikan), lalu pasang versi baru dengan satu tombol di Tentang. Tidak ada yang dipasang tanpa kamu menekan tombol itu.
- **Tampilan**: bentuk pill atau notch, layar utama, layar kursor atau layar tertentu, mengecil saat jendela dimaksimalkan, sembunyi saat fullscreen, bahasa Indonesia dan Inggris, tur singkat di awal.

![Panel island](docs/island-terbuka.png)

![Jendela pengaturan](docs/jendela-pengaturan.png)

Screenshot di atas dirender dari kode ini dengan data contoh (lagu, lirik, angka) yang dikarang.

## Unduh

Ambil dari halaman [Releases](https://github.com/gege010/wisp-island/releases/latest):

- **wisp-setup.exe**: pemasang untuk akunmu, tanpa izin admin. Wisp masuk ke Start Menu dan ke Pengaturan > Aplikasi (untuk menghapusnya), dengan pilihan mulai bersama Windows. Jalankan lagi untuk memperbarui, walaupun Wisp sedang berjalan.
- **wisp.exe**: versi portabel, langsung jalan dari folder mana saja.

Keduanya file yang sama, sekitar 1,5 MB. Pengaturan dan file yang diterima disimpan di `%LOCALAPPDATA%\Wisp` dan tidak ikut terhapus saat Wisp dihapus. Tombol Update di Tentang bekerja untuk kedua cara.

## Pemakaian

```
wisp                       jalankan island
wisp --settings            buka pengaturan
wisp send laporan.pdf      taruh file di rak transfer HP
wisp note "teks"           kirim catatan
wisp status -t "Build" -p 40
wisp status --clear
wisp toast "Selesai"
wisp todo "09:30 Telepon klinik" [--daily]
wisp todo --list
wisp --pulse [--json]      cetak kuota agent
wisp --mcp                 server MCP lewat stdio
wisp --install             pasang untuk akun ini (sama dengan wisp-setup.exe)
wisp --uninstall           hapus salinan yang terpasang
```

Pintasan: Alt+Shift+W menampilkan atau menyembunyikan island, Alt+Shift+Space untuk ketik suara bila diaktifkan. Klik kanan island atau ikon tray untuk menu.

Kalau ingin memasang status line Claude Code sendiri, tanpa tombol Sambungkan, tambahkan ini ke `~/.claude/settings.json`:

```json
"statusLine": { "type": "command", "command": "C:/Tools/Wisp/wisp.exe --usage claude" }
```

## Ringan

`wisp.exe` hanya memakai 47 paket Rust. Angka yang diukur otomatis di Windows pada setiap build:

- Memori: kolom Memory di Task Manager sekitar 2 MB saat diam. Memori privat 3 MB saat diam, 3,5 MB saat lagu dengan sampul dan lirik tampil, 6,3 MB saat panel terbuka, kembali ke sekitar 4 MB setelah panel ditutup. Tanpa memaksa Windows membuang memori.
- Animasi: satu frame saat panel membuka atau berganti tab selesai dalam 4 sampai 6 ms, cukup untuk layar 60 sampai 144 Hz. Gerakan bentuk mengikuti refresh layar.
- CPU saat diam: 0%.

Hal yang membuatnya ringan:

- Satu font Inter variabel yang dipangkas ke huruf Latin (40 KB). Glyph dibuat saat dibutuhkan. Huruf lain (CJK, Arab, dan sebagainya) diambil dari font Windows lewat memory map.
- Sampul album di-decode dengan WIC bawaan Windows, HTTPS lewat WinHTTP, server transfer memakai `std::net`. Tidak ada crate gambar, TLS, async runtime, atau parser CLI.
- Saat diam, island tidak menggambar apa pun dan tidur sampai ada kejadian. Buffer gambar panel dilepas saat island menutup.

## Membangun

```
cargo build --release
```

Di Linux atau macOS untuk Windows: pasang `mingw-w64`, lalu `cargo build --release --target x86_64-pc-windows-gnu`. `cargo run --release -- --render-preview out` merender semua screenshot tanpa Windows.

## Privasi dan layanan luar

- Lirik dari [LRCLIB](https://lrclib.net), atau NetEase Cloud Music bila LRCLIB tidak punya. Judul dan artis lagu dikirim ke sana; hasilnya disimpan di cache lokal.
- Cuaca dari [Open-Meteo](https://open-meteo.com) memakai koordinat kota yang kamu pilih, tiap 30 menit, dan bisa dimatikan. Jam terbit dan terbenam matahari dihitung tanpa internet.
- Terjemahan lirik memakai endpoint web publik Google Translate. Hanya teks lirik yang dikirim, dan hanya bila terjemahan diaktifkan.
- Ketik suara mengunduh whisper.cpp dari GitHub dan model dari Hugging Face sekali saja; suara diproses di komputer sendiri.
- Agent Pulse hanya membaca data yang dikirim agent ke Wisp. Wisp tidak pernah membaca token atau akun.
- Cek versi baru (bisa dimatikan) memanggil API rilis GitHub repo ini. Tombol Update hanya mengunduh file `.exe` dari halaman rilis repo ini.

Data disimpan di `%LOCALAPPDATA%\Wisp`.

## Lisensi

MIT, lihat [LICENSE](LICENSE). Font Inter memakai SIL Open Font License, lihat [assets/inter-LICENSE.txt](assets/inter-LICENSE.txt).

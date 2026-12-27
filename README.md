# Wisp

Island kecil di bagian atas layar Windows: musik dengan lirik, matahari terbit dan terbenam, jam dunia, to-do, kuota agent coding, transfer file ke HP, timer fokus, dan kontrol sistem. Satu file `wisp.exe` sekitar 2 MB tanpa runtime tambahan, bisa dipasang dengan `wisp-setup.exe` atau langsung dijalankan.

![Island dalam keadaan ringkas](docs/island-ringkas.png)

## Fitur

- **Musik**: judul, artis dan sampul dari aplikasi apa pun yang memakai kontrol media Windows (Spotify, browser, dan lainnya). Lirik tersinkron dari LRCLIB dengan NetEase sebagai cadangan, terjemahan baris per baris, geser waktu lirik 0,3 detik per lagu, dan bar posisi yang bisa ditarik. Kalau pemutar tidak membagikan gambar sampul, Wisp mencarinya di katalog iTunes (bisa dimatikan).
- **Hari ini**: jalur matahari hari ini dengan jam terbit, terbenam, dan sisa siang untuk 24 kota di seluruh dunia (dihitung di komputer sendiri), jam dunia sampai 3 kota dengan selisih waktunya, cuaca dari Open-Meteo, hitungan gelas air dengan pengingat, pengingat istirahat mata, dan to-do dengan jam pengingat atau berulang tiap hari. To-do bisa ditambah dari jendela pengaturan, perintah `wisp todo`, atau agent lewat MCP.
- **Agent otomatis**: Wisp mencari Claude Code, Codex, Gemini CLI, Cursor, dan Claude Desktop di PC-mu. Di Pengaturan > AI Agent ada dua hal yang terpisah: apa yang *tampil di island* (kuota, status kerja, kabar selesai per agent), dan agent mana yang *boleh memakai Wisp* (mengirim file, catatan, dan banner lewat MCP). Perubahan dijelaskan dulu, file konfigurasi dicadangkan (`.wisp-backup`), dan mematikan sakelarnya membatalkan semuanya. Wisp tidak pernah membaca file login.
- **Agent Pulse**: sisa kuota Claude Code dan Codex muncul sendiri, tanpa pengaturan. Claude Code dibaca lewat perintah `/usage` miliknya (tidak memakai kuota) atau status line, Codex dari catatan sesinya atau `codex.exe`. Terlihat juga sesi mana yang sedang bekerja, dengan banner berlogo agent-nya saat ia selesai dan peringatan saat kuota di bawah batas yang kamu pilih.
- **MCP untuk agent**: 8 alat (kirim file, kirim catatan, aktivitas live dengan progress, banner, tambah to-do, lapor kuota, baca kuota).
- **Transfer HP**: pindai QR, lalu kirim file dan catatan dua arah lewat Wi-Fi yang sama. Tanpa Wi-Fi, tombol Hotspot membuat jaringan sendiri dari PC. Server hanya menerima tautan dengan kunci acak dan berhenti saat dimatikan.
- **Timer fokus**: 15, 25, 45 atau 50 menit dengan istirahat otomatis.
- **Sistem**: CPU, RAM, ping, baterai, pilih output suara, mute mikrofon, tangkapan layar, kunci, tidur. CPU dan RAM juga bisa tampil di samping jam.
- **HUD**: volume, kecerahan, pengisian baterai dan perangkat audio baru tampil di island.
- **Unduhan**: saat browser mengunduh ke folder Downloads, nama, ukuran, dan kecepatannya tampil langsung. Setelah selesai muncul kabar; klik untuk membuka letak filenya.
- **Privasi**: titik saat mikrofon atau kamera dipakai.
- **Ketik suara** (opsional, pintasan bisa dipilih, bawaan Alt+Shift+Space): tekan, bicara, dan berhenti; Wisp mengubahnya jadi teks di komputer sendiri dengan whisper.cpp lalu mengetiknya ke jendela yang sedang kamu pakai. Esc membatalkan. Kalau tidak bisa diketik, teksnya disalin.
- **Tampilan diam**: jendela kecil ke langit kotamu. Matahari atau bulan berada di posisi sebenarnya, warnanya mengikuti jam, dan awan atau hujan mengikuti cuaca. Arahkan mouse untuk tanggal, cuaca, dan apa yang berikutnya.
- **Update**: cek rilis GitHub (bisa dimatikan), lalu pasang versi baru dengan satu tombol di Tentang. Tidak ada yang dipasang tanpa kamu menekan tombol itu.
- **Tampilan**: jendela pengaturan terang atau gelap mengikuti Windows, bentuk pill atau notch, layar utama, layar kursor atau layar tertentu, mengecil saat jendela dimaksimalkan, sembunyi saat fullscreen, bahasa Indonesia dan Inggris, tur singkat di awal.

![Panel island](docs/island-terbuka.png)

![Jendela pengaturan](docs/jendela-pengaturan.png)

Screenshot di atas dirender dari kode ini dengan data contoh (lagu, lirik, angka) yang dikarang.

## Unduh

Ambil dari halaman [Releases](https://github.com/gege010/wisp-island/releases/latest):

- **wisp-setup.exe**: pemasang untuk akunmu, tanpa izin admin. Wisp masuk ke Start Menu dan ke Pengaturan > Aplikasi (untuk menghapusnya), dengan pilihan mulai bersama Windows. Jalankan lagi untuk memperbarui, walaupun Wisp sedang berjalan.
- **wisp.exe**: versi portabel, langsung jalan dari folder mana saja.

Keduanya file yang sama, sekitar 2 MB. Pengaturan dan file yang diterima disimpan di `%LOCALAPPDATA%\Wisp` dan tidak ikut terhapus saat Wisp dihapus. Tombol Update di Tentang bekerja untuk kedua cara.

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

Saat panel terbuka: panah atas dan bawah berganti bagian, Tab memilih tombol, Enter atau Spasi menekannya, Spasi menjeda lagu, panah kiri dan kanan memajukan lagu 5 detik, Esc menutup. Di jendela pengaturan, panah atas dan bawah berganti halaman. Klik sebuah pesan untuk membuka bagian yang dimaksud.

Kalau ingin memasang status line Claude Code sendiri, tanpa sakelar di Pengaturan, tambahkan ini ke `~/.claude/settings.json`:

```json
"statusLine": { "type": "command", "command": "C:/Tools/Wisp/wisp.exe --usage claude" }
```

## Ringan

`wisp.exe` hanya memakai 47 paket Rust. Angka di bawah diukur untuk versi 0.4.0 di laptop Windows 11 dengan layar 165 Hz; skrip pengukurnya juga berjalan pada setiap build:

- Memori: sekitar 4 MB di kolom Memory Task Manager saat lagu dengan sampul dan lirik tampil. Memori privat sekitar 5 MB saat diam, 6,5 MB saat panel terbuka, lalu kembali turun setelah ditutup.
- Animasi: satu frame saat panel membuka atau berganti tab selesai dalam 2 sampai 3,5 ms, cukup untuk layar 165 Hz. Gerakan bentuk mengikuti refresh layar.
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
- Gambar sampul yang tidak dibagikan pemutar dicari lewat [iTunes Search](https://performance-partners.apple.com/search-api) dengan judul dan artis lagu. Bisa dimatikan di Pengaturan > Musik.
- Agent Pulse membaca file status sesi Claude Code (`~/.claude/sessions`) dan catatan sesi Codex (`~/.codex/sessions`) di PC ini, dan menjalankan `claude` atau `codex` untuk menanyakan kuota. Isinya tidak dikirim ke mana pun oleh Wisp, dan file login tidak pernah dibaca. Pembacaan kuota bisa dimatikan di Pengaturan > AI Agent.
- Cek versi baru (bisa dimatikan) memanggil API rilis GitHub repo ini. Tombol Update hanya mengunduh file `.exe` dari halaman rilis repo ini.

Data disimpan di `%LOCALAPPDATA%\Wisp`.

## Lisensi

MIT, lihat [LICENSE](LICENSE). Font Inter memakai SIL Open Font License, lihat [assets/inter-LICENSE.txt](assets/inter-LICENSE.txt). Bentuk logo agent dari [Simple Icons](https://simpleicons.org) (CC0); logo dan namanya milik masing-masing perusahaan.

# lirik

Lirik Spotify yang mengikuti lagu, langsung di terminal. Bisa juga dikirim ke layar OLED di ESP32.

- Lirik tersinkron dari [LRCLIB](https://lrclib.net), tanpa akun dan API key
- Mendukung Spotify Desktop, ncspot, dan Spotify Web lewat MPRIS
- Geser waktu lirik saat kurang pas
- Kabel OLED boleh dicabut dan dipasang lagi tanpa memulai ulang program

## Coba

Butuh Linux, [Rust](https://rustup.rs), dan `playerctl`.

```bash
git clone https://github.com/mfinjeong/lirik.git
cd lirik
cargo run --release -- --demo     # lagu contoh, tanpa Spotify dan internet
cargo run --release               # ikuti Spotify
```

Untuk memasang perintah `lirik`: `cargo install --path .`

## Pilihan

| Perintah | Fungsi |
|---|---|
| `lirik --oled /dev/ttyACM0` | Tampil di terminal dan OLED |
| `lirik --oled /dev/ttyACM0 --headless` | Hanya OLED |
| `lirik --any-player` | Terima semua pemutar, termasuk video di browser |

Tombol: `spasi` jeda, `+` / `-` geser lirik 0,25 detik, `q` keluar.

## OLED tidak menyala?

Alasannya tampil di baris bawah terminal, atau di stderr saat memakai `--headless`.

| Pesan | Yang dicek |
|---|---|
| `izin ditolak` | Masukkan user ke grup port, lalu login ulang: `sudo usermod -aG uucp $USER` di Arch, `dialout` di Debian/Ubuntu |
| `port tidak ada` | Kabel USB dan nama port, misalnya lewat `ls /dev/ttyACM* /dev/ttyUSB*` |
| `port sedang dipakai` | Tutup program lain yang memakai port, misalnya serial monitor |

## Privasi

Judul, artis, album, dan durasi lagu dikirim ke LRCLIB untuk mencari lirik. Dengan `--any-player`, judul video di browser juga ikut dikirim.

## Protokol OLED

Teks serial 115200 baud, satu pesan per baris:

```text
L:<progres 0-100>:<teks ASCII, maksimal 100 karakter>
IDLE
```

Huruf non-Latin dialihaksarakan untuk OLED karena font layarnya hanya ASCII. Kanji dibaca dengan bunyi Mandarin, jadi hasil untuk lagu Jepang bisa keliru. Di terminal, huruf aslinya tetap tampil.

## Susunan kode

| File | Tugas |
|---|---|
| `src/main.rs` | Argumen, tombol, dan loop utama |
| `src/app.rs` | State dan pergantian lagu |
| `src/player.rs` | Membaca pemutar lewat `playerctl` |
| `src/lrclib.rs` | Mencari lirik |
| `src/lrc.rs` | Parser format LRC |
| `src/oled.rs` | Pesan dan koneksi serial |
| `src/ui.rs` | Tampilan terminal |

Tes: `cargo test`

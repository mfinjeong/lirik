//! Mengirim lirik ke layar OLED di ESP32 lewat USB serial.
//!
//! Protokol: `L:<progres 0-100>:<teks ASCII>\n` saat lagu diputar, `IDLE\n` saat berhenti.

use std::io::Write;
use std::time::{Duration, Instant};

use deunicode::deunicode_with_tofu;
use serialport::SerialPort;

const BAUD: u32 = 115_200;
const MAX_CHARS: usize = 100;
/// Firmware kembali ke wajah idle setelah 2,5 detik tanpa pesan.
const KEEPALIVE: Duration = Duration::from_millis(800);
const RETRY: Duration = Duration::from_secs(2);

pub const IDLE: &str = "IDLE\n";

pub struct Oled {
    path: String,
    port: Option<Box<dyn SerialPort>>,
    last_message: String,
    last_sent: Instant,
    retry_at: Instant,
}

impl Oled {
    pub fn new(path: String) -> Self {
        let now = Instant::now();
        Self {
            path,
            port: None,
            last_message: String::new(),
            last_sent: now,
            retry_at: now,
        }
    }

    pub fn connected(&self) -> bool {
        self.port.is_some()
    }

    /// Mengirim hanya saat isi berubah atau keepalive habis. Kabel yang dicabut
    /// tidak menghentikan program, port dicoba lagi secara berkala.
    pub fn send(&mut self, message: &str) {
        let now = Instant::now();
        if self.port.is_none() {
            if now < self.retry_at {
                return;
            }
            self.retry_at = now + RETRY;
            self.port = serialport::new(&self.path, BAUD)
                .timeout(Duration::from_millis(100))
                .open()
                .ok();
            self.last_message.clear();
        }
        let Some(port) = self.port.as_mut() else {
            return;
        };
        if message == self.last_message && now - self.last_sent < KEEPALIVE {
            return;
        }
        if port.write_all(message.as_bytes()).is_err() {
            self.port = None;
            return;
        }
        message.clone_into(&mut self.last_message);
        self.last_sent = now;
    }
}

pub fn message(text: &str, progress: f64) -> String {
    let percent = (progress.clamp(0.0, 1.0) * 100.0) as u8;
    format!("L:{percent}:{}\n", to_ascii(text))
}

/// Font OLED hanya punya ASCII, jadi huruf lain dialihaksarakan.
fn to_ascii(text: &str) -> String {
    // Baris baru diganti spasi lebih dulu, karena deunicode membuangnya dan kata jadi menempel.
    let single_line = text.replace(char::is_control, " ");
    let ascii: String = deunicode_with_tofu(&single_line, "?")
        .chars()
        .filter(|c| !c.is_ascii_control())
        .take(MAX_CHARS)
        .collect();
    ascii.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_firmware_message() {
        assert_eq!(message("halo dunia", 0.426), "L:42:halo dunia\n");
        assert_eq!(message("x", 7.0), "L:100:x\n");
    }

    #[test]
    fn text_is_single_line_ascii_and_bounded() {
        let sent = message(&format!("café\n사랑 {}", "あ".repeat(300)), 0.0);
        assert!(sent.is_ascii());
        assert!(sent.starts_with("L:0:cafe sarang"), "{sent}");
        assert_eq!(sent.matches('\n').count(), 1);
        assert!(sent.len() <= "L:0:\n".len() + MAX_CHARS);
    }
}

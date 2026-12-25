//! Mengirim lirik ke layar OLED di ESP32 lewat USB serial.
//!
//! Protokol: `L:<progres 0-100>:<teks ASCII>\n` saat lagu diputar, `IDLE\n` saat berhenti.

use std::io::Write;
use std::time::{Duration, Instant};

use deunicode::deunicode_with_tofu;
use serialport::{ErrorKind, SerialPort};

const BAUD: u32 = 115_200;
const MAX_CHARS: usize = 100;
/// Firmware kembali ke wajah idle setelah 2,5 detik tanpa pesan.
const KEEPALIVE: Duration = Duration::from_millis(800);
const RETRY: Duration = Duration::from_secs(2);

pub const IDLE: &str = "IDLE\n";

/// Keadaan koneksi OLED, termasuk alasan saat gagal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Connected,
    Denied,
    Missing,
    Busy,
    Failed(String),
}

impl Status {
    /// Penjelasan singkat untuk baris status terminal.
    pub fn label(&self) -> &str {
        match self {
            Self::Connecting => "menghubungkan",
            Self::Connected => "tersambung",
            Self::Denied => "izin ditolak",
            Self::Missing => "port tidak ada",
            Self::Busy => "port sedang dipakai",
            Self::Failed(reason) => reason,
        }
    }

    /// Langkah perbaikan, kalau sebabnya jelas.
    pub fn hint(&self) -> Option<&'static str> {
        match self {
            Self::Denied => Some(
                "tambahkan user ke grup uucp (Arch) atau dialout (Debian/Ubuntu), lalu login ulang",
            ),
            Self::Missing => Some("cek kabel USB dan nama port"),
            Self::Busy => Some("tutup program lain yang memakai port ini"),
            Self::Connecting | Self::Connected | Self::Failed(_) => None,
        }
    }
}

impl From<serialport::Error> for Status {
    fn from(error: serialport::Error) -> Self {
        match error.kind {
            ErrorKind::Io(std::io::ErrorKind::PermissionDenied) => Self::Denied,
            ErrorKind::Io(std::io::ErrorKind::NotFound) => Self::Missing,
            // Di Linux, serialport memakai NoDevice saat port dikunci program lain.
            ErrorKind::NoDevice => Self::Busy,
            _ => Self::Failed(error.description),
        }
    }
}

pub struct Oled {
    path: String,
    port: Option<Box<dyn SerialPort>>,
    status: Status,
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
            status: Status::Connecting,
            last_message: String::new(),
            last_sent: now,
            retry_at: now,
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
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
            let opened = serialport::new(&self.path, BAUD)
                .timeout(Duration::from_millis(100))
                .open();
            match opened {
                Ok(port) => {
                    self.port = Some(port);
                    self.status = Status::Connected;
                }
                Err(error) => self.status = error.into(),
            }
            self.last_message.clear();
        }
        let Some(port) = self.port.as_mut() else {
            return;
        };
        if message == self.last_message && now - self.last_sent < KEEPALIVE {
            return;
        }
        if let Err(error) = port.write_all(message.as_bytes()) {
            self.port = None;
            self.status = Status::Failed(error.to_string());
            self.retry_at = now + RETRY;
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

    #[test]
    fn explains_why_the_port_cannot_open() {
        let status = |kind| Status::from(serialport::Error::new(kind, "alasan lain"));
        let denied = status(ErrorKind::Io(std::io::ErrorKind::PermissionDenied));
        assert_eq!(denied, Status::Denied);
        assert!(denied.hint().is_some_and(|hint| hint.contains("uucp")));
        assert_eq!(status(ErrorKind::NoDevice), Status::Busy);
        assert_eq!(status(ErrorKind::Unknown).label(), "alasan lain");

        let mut oled = Oled::new("/dev/lirik-tidak-ada".into());
        assert_eq!(oled.status(), &Status::Connecting);
        oled.send(IDLE);
        assert_eq!(oled.status(), &Status::Missing);
    }

    #[cfg(unix)]
    #[test]
    fn tracks_connection_until_the_cable_is_pulled() {
        use std::io::Read;

        // Sepasang terminal semu menggantikan ESP32 dan kabelnya.
        let (mut device, cable) = serialport::TTYPort::pair().unwrap();
        let path = cable.name().unwrap();
        drop(cable);

        let mut oled = Oled::new(path.clone());
        oled.send(IDLE);
        assert_eq!(oled.status(), &Status::Connected);

        let mut second = Oled::new(path);
        second.send(IDLE);
        assert_eq!(second.status(), &Status::Busy);

        let mut received = [0; IDLE.len()];
        device.read_exact(&mut received).unwrap();
        assert_eq!(received, IDLE.as_bytes());

        drop(device);
        oled.send("L:1:halo\n");
        assert!(matches!(oled.status(), Status::Failed(_)));
    }
}

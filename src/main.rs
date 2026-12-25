mod app;
mod lrc;
mod lrclib;
mod oled;
mod player;
mod ui;

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

use app::App;
use lrclib::Lyrics;
use oled::Oled;
use player::{Snapshot, Track};

const POLL_PLAYER: Duration = Duration::from_millis(500);
const TICK: Duration = Duration::from_millis(50);
const OFFSET_STEP_MS: i64 = 250;
const DEMO: &str = include_str!("../assets/demo.lrc");

/// Lirik Spotify yang mengikuti lagu, di terminal dan layar OLED.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Port serial ESP32, misalnya /dev/ttyACM0
    #[arg(long, value_name = "PORT")]
    oled: Option<String>,

    /// Hanya kirim ke OLED, tanpa tampilan terminal
    #[arg(long, requires = "oled")]
    headless: bool,

    /// Terima semua pemutar, bukan hanya Spotify. Judulnya ikut dikirim ke LRCLIB
    #[arg(long)]
    any_player: bool,

    /// Jalankan lagu contoh tanpa Spotify dan internet
    #[arg(long, conflicts_with = "any_player")]
    demo: bool,
}

enum Update {
    Player(Result<Option<Snapshot>>),
    Lyrics(Track, Lyrics),
}

fn main() -> Result<()> {
    let args = Args::parse();
    if !args.demo {
        // Gagal lebih awal dengan pesan jelas kalau playerctl belum terpasang.
        player::poll(args.any_player)?;
    }

    let (sender, receiver) = mpsc::channel();
    spawn_player(&args, sender.clone());
    let mut session = Session {
        app: App::new(args.oled.map(Oled::new)),
        sender,
        receiver,
        demo: args.demo,
    };

    if args.headless {
        session.run_headless();
    }
    let result = session.run_terminal(&mut ratatui::init());
    ratatui::restore();
    result
}

struct Session {
    app: App,
    sender: Sender<Update>,
    receiver: Receiver<Update>,
    demo: bool,
}

impl Session {
    /// Tanpa layar terminal, perubahan koneksi OLED ditulis ke stderr.
    fn run_headless(&mut self) -> ! {
        let mut reported = None;
        loop {
            self.tick();
            let status = self.app.oled.as_ref().map(Oled::status);
            if status != reported.as_ref() {
                if let Some(status) = status {
                    match status.hint() {
                        Some(hint) => eprintln!("OLED: {}, {hint}", status.label()),
                        None => eprintln!("OLED: {}", status.label()),
                    }
                }
                reported = status.cloned();
            }
            thread::sleep(TICK);
        }
    }

    fn run_terminal(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        loop {
            self.tick();
            terminal.draw(|frame| ui::draw(frame, &self.app))?;
            if event::poll(TICK)? && self.handle(&event::read()?) {
                return Ok(());
            }
        }
    }

    fn tick(&mut self) {
        while let Ok(update) = self.receiver.try_recv() {
            match update {
                Update::Player(Ok(player)) => {
                    self.app.player = player;
                    self.app.player_error = None;
                }
                Update::Player(Err(error)) => {
                    self.app.player = None;
                    self.app.player_error = Some(error.to_string());
                }
                Update::Lyrics(track, lyrics) => self.app.set_lyrics(&track, lyrics),
            }
        }
        if let Some(track) = self.app.needs_lyrics() {
            let sender = self.sender.clone();
            let demo = self.demo;
            thread::spawn(move || {
                let lyrics = if demo {
                    Lyrics::Synced(lrc::parse(DEMO))
                } else {
                    lrclib::fetch(&track)
                };
                let _ = sender.send(Update::Lyrics(track, lyrics));
            });
        }
        self.app.update_oled();
    }

    /// Mengembalikan `true` saat pengguna ingin keluar.
    fn handle(&mut self, event: &Event) -> bool {
        let Event::Key(key) = event else {
            return false;
        };
        if key.kind != KeyEventKind::Press {
            return false;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => return true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return true,
            KeyCode::Char('+' | '=') => self.app.offset_ms += OFFSET_STEP_MS,
            KeyCode::Char('-') => self.app.offset_ms -= OFFSET_STEP_MS,
            KeyCode::Char(' ') if !self.demo => {
                if let Some(player) = &self.app.player {
                    let instance = player.instance.clone();
                    thread::spawn(move || player::toggle(&instance));
                }
            }
            _ => {}
        }
        false
    }
}

/// Pembacaan pemutar ada di thread sendiri supaya tampilan tidak pernah macet.
fn spawn_player(args: &Args, sender: Sender<Update>) {
    let (demo, any_player) = (args.demo, args.any_player);
    thread::spawn(move || {
        let start = Instant::now();
        loop {
            let update = if demo {
                Ok(Some(demo_snapshot(start.elapsed())))
            } else {
                player::poll(any_player)
            };
            if sender.send(Update::Player(update)).is_err() {
                return;
            }
            thread::sleep(POLL_PLAYER);
        }
    });
}

fn demo_snapshot(elapsed: Duration) -> Snapshot {
    let duration = Duration::from_secs(32);
    let position = Duration::from_secs_f64(elapsed.as_secs_f64() % duration.as_secs_f64());
    let track = Track {
        title: "Kompilasi Tengah Malam".into(),
        artist: "Demo".into(),
        album: String::new(),
        duration,
    };
    Snapshot::new("demo".into(), track, true, position)
}

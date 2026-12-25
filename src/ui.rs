//! Tampilan terminal.

use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{LineGauge, Paragraph, Wrap};

use crate::app::App;
use crate::lrc::{self, LyricLine};
use crate::lrclib::Lyrics;
use crate::oled::Status;

const ACCENT: Color = Color::Green;

pub fn draw(frame: &mut Frame, app: &App) {
    let [title, artist, _, body, gauge, help] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(Line::from(status_line(app)).dim().centered(), help);

    let Some(now) = &app.player else {
        let text = app
            .player_error
            .as_deref()
            .unwrap_or("Putar lagu di Spotify, liriknya muncul di sini.");
        draw_message(frame, body, text);
        return;
    };

    frame.render_widget(
        Line::from(now.track.title.as_str()).bold().centered(),
        title,
    );
    frame.render_widget(
        Line::from(now.track.artist.as_str()).dim().centered(),
        artist,
    );

    let position = now.position();
    match &app.lyrics {
        Lyrics::Synced(lines) => draw_lyrics(frame, body, lines, app.lyric_position(position)),
        Lyrics::Loading => draw_message(frame, body, "Mencari lirik..."),
        Lyrics::Instrumental => draw_message(frame, body, "♪ Instrumental ♪"),
        Lyrics::Missing => draw_message(frame, body, "Lirik tersinkron belum tersedia."),
        Lyrics::Failed(error) => {
            draw_message(frame, body, &format!("Gagal mengambil lirik: {error}"));
        }
    }

    let label = format!("{} / {}", clock(position), clock(now.track.duration));
    frame.render_widget(
        LineGauge::default()
            .ratio(now.progress())
            .label(label)
            .filled_style(Style::new().fg(ACCENT))
            .unfilled_style(Style::new().dark_gray()),
        gauge,
    );
}

fn draw_message(frame: &mut Frame, area: Rect, text: &str) {
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(
        Paragraph::new(text)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        middle,
    );
}

fn draw_lyrics(frame: &mut Frame, area: Rect, lines: &[LyricLine], position: Duration) {
    let index = lrc::current_index(lines, position);
    let current = index.map_or("♪", |i| shown(&lines[i]));
    let width = Line::from(current).width() as u16;
    let rows = width.div_ceil(area.width.max(1));
    // Pemenggalan per kata bisa butuh satu baris ekstra.
    let height = if rows > 1 { rows + 1 } else { 1 };

    let [above, _, middle, _, below] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(height),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);

    let past = &lines[..index.unwrap_or(0)];
    let past = &past[past.len().saturating_sub(above.height.into())..];
    let padding = usize::from(above.height) - past.len();
    let past: Vec<Line> = std::iter::repeat_n(Line::default(), padding)
        .chain(past.iter().map(|line| Line::from(shown(line))))
        .collect();
    frame.render_widget(Paragraph::new(past).dark_gray().centered(), above);

    frame.render_widget(
        Paragraph::new(current)
            .style(Style::new().fg(ACCENT).bold())
            .centered()
            .wrap(Wrap { trim: true }),
        middle,
    );

    let next: Vec<Line> = lines[index.map_or(0, |i| i + 1)..]
        .iter()
        .take(below.height.into())
        .map(|line| Line::from(shown(line)))
        .collect();
    frame.render_widget(Paragraph::new(next).dim().centered(), below);
}

fn shown(line: &LyricLine) -> &str {
    if line.text.is_empty() {
        "♪"
    } else {
        &line.text
    }
}

fn status_line(app: &App) -> String {
    let mut text = format!(
        "spasi jeda · +/- geser lirik ({:+.2}s) · q keluar",
        app.offset_ms as f64 / 1000.0
    );
    if let Some(oled) = &app.oled {
        match oled.status() {
            Status::Connected => text.push_str(" · OLED ●"),
            status => {
                text.push_str(" · OLED ○ ");
                text.push_str(status.label());
            }
        }
    }
    text
}

fn clock(value: Duration) -> String {
    let seconds = value.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oled::Oled;
    use crate::player::{Snapshot, Track};
    use ratatui::{Terminal, backend::TestBackend};

    fn render(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal.backend().to_string()
    }

    fn app_at(seconds: u64) -> App {
        let track = Track {
            title: "Judul".into(),
            artist: "Artis".into(),
            album: String::new(),
            duration: Duration::from_secs(100),
        };
        let mut app = App::new(None);
        app.player = Some(Snapshot::new(
            "tes".into(),
            track,
            false,
            Duration::from_secs(seconds),
        ));
        app.lyrics = Lyrics::Synced(lrc::parse("[00:10]satu\n[00:20]dua\n[00:30]tiga"));
        app
    }

    #[test]
    fn shows_track_lyrics_and_clock() {
        let screen = render(&app_at(25), 60, 14);
        for text in ["Judul", "Artis", "satu", "dua", "tiga", "0:25 / 1:40"] {
            assert!(screen.contains(text), "{text} tidak ada di:\n{screen}");
        }
    }

    #[test]
    fn shows_why_oled_is_offline() {
        let mut app = app_at(25);
        app.oled = Some(Oled::new("/dev/lirik-tidak-ada".into()));
        app.update_oled();
        let screen = render(&app, 80, 14);
        assert!(screen.contains("OLED ○ port tidak ada"), "{screen}");
    }

    #[test]
    fn survives_tiny_terminals_and_every_position() {
        for seconds in [0, 10, 35, 100] {
            for (width, height) in [(1, 1), (5, 3), (12, 7), (200, 60)] {
                render(&app_at(seconds), width, height);
            }
        }
    }
}

//! State aplikasi dan aturan perubahan lagu.

use std::time::{Duration, Instant};

use crate::lrc;
use crate::lrclib::Lyrics;
use crate::oled::{self, Oled};
use crate::player::{Snapshot, Track};

const RETRY_LYRICS: Duration = Duration::from_secs(30);

pub struct App {
    pub player: Option<Snapshot>,
    pub player_error: Option<String>,
    pub lyrics: Lyrics,
    pub offset_ms: i64,
    pub oled: Option<Oled>,
    lyrics_for: Option<Track>,
    retry_at: Option<Instant>,
}

impl App {
    pub fn new(oled: Option<Oled>) -> Self {
        Self {
            player: None,
            player_error: None,
            lyrics: Lyrics::Loading,
            offset_ms: 0,
            oled,
            lyrics_for: None,
            retry_at: None,
        }
    }

    /// Mengembalikan lagu yang liriknya perlu diambil, bila ada.
    pub fn needs_lyrics(&mut self) -> Option<Track> {
        let track = &self.player.as_ref()?.track;
        let changed = self.lyrics_for.as_ref() != Some(track);
        let retry = self.retry_at.is_some_and(|at| Instant::now() >= at);
        if !changed && !retry {
            return None;
        }
        self.lyrics = Lyrics::Loading;
        self.retry_at = None;
        self.lyrics_for = Some(track.clone());
        self.lyrics_for.clone()
    }

    /// Hasil untuk lagu yang sudah lewat dibuang.
    pub fn set_lyrics(&mut self, track: &Track, lyrics: Lyrics) {
        if self.lyrics_for.as_ref() != Some(track) {
            return;
        }
        if matches!(lyrics, Lyrics::Failed(_)) {
            self.retry_at = Some(Instant::now() + RETRY_LYRICS);
        }
        self.lyrics = lyrics;
    }

    pub fn lyric_position(&self, position: Duration) -> Duration {
        let shift = Duration::from_millis(self.offset_ms.unsigned_abs());
        if self.offset_ms < 0 {
            position.saturating_sub(shift)
        } else {
            position + shift
        }
    }

    pub fn update_oled(&mut self) {
        let message = self.oled_message();
        if let Some(oled) = &mut self.oled {
            oled.send(&message);
        }
    }

    fn oled_message(&self) -> String {
        let Some(now) = self.player.as_ref().filter(|p| p.playing) else {
            return oled::IDLE.to_owned();
        };
        let line = match &self.lyrics {
            Lyrics::Synced(lines) => lrc::current_index(lines, self.lyric_position(now.position()))
                .map(|i| lines[i].text.as_str())
                .filter(|text| !text.is_empty()),
            _ => None,
        };
        oled::message(line.unwrap_or(&now.track.title), now.progress())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(app: &mut App, title: &str, playing: bool, seconds: u64) -> Track {
        let track = Track {
            title: title.into(),
            artist: "Artis".into(),
            album: String::new(),
            duration: Duration::from_secs(100),
        };
        app.player = Some(Snapshot::new(
            "tes".into(),
            track.clone(),
            playing,
            Duration::from_secs(seconds),
        ));
        track
    }

    #[test]
    fn requests_lyrics_once_and_ignores_stale_results() {
        let mut app = App::new(None);
        assert!(app.needs_lyrics().is_none());
        let first = play(&mut app, "A", true, 0);
        assert_eq!(app.needs_lyrics(), Some(first.clone()));
        assert!(app.needs_lyrics().is_none());

        let second = play(&mut app, "B", true, 0);
        assert_eq!(app.needs_lyrics(), Some(second.clone()));
        app.set_lyrics(&first, Lyrics::Missing);
        assert_eq!(app.lyrics, Lyrics::Loading);
        app.set_lyrics(&second, Lyrics::Instrumental);
        assert_eq!(app.lyrics, Lyrics::Instrumental);
    }

    #[test]
    fn oled_shows_line_then_title_then_idle() {
        let mut app = App::new(None);
        assert_eq!(app.oled_message(), "IDLE\n");
        app.lyrics = Lyrics::Synced(lrc::parse("[00:10]halo"));
        play(&mut app, "Judul", true, 50);
        assert_eq!(app.oled_message(), "L:50:halo\n");
        play(&mut app, "Judul", true, 5);
        assert_eq!(app.oled_message(), "L:5:Judul\n");
        play(&mut app, "Judul", false, 50);
        assert_eq!(app.oled_message(), "IDLE\n");
    }

    #[test]
    fn offset_shifts_both_ways_without_underflow() {
        let mut app = App::new(None);
        app.offset_ms = 500;
        assert_eq!(app.lyric_position(Duration::from_secs(1)).as_millis(), 1500);
        app.offset_ms = -5000;
        assert_eq!(app.lyric_position(Duration::from_secs(1)), Duration::ZERO);
    }
}

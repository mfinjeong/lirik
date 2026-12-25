//! Membaca pemutar musik lewat `playerctl` (MPRIS di Linux).

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub instance: String,
    pub track: Track,
    pub playing: bool,
    position: Duration,
    taken_at: Instant,
}

impl Snapshot {
    pub fn new(instance: String, track: Track, playing: bool, position: Duration) -> Self {
        Self {
            instance,
            track,
            playing,
            position,
            taken_at: Instant::now(),
        }
    }

    /// Perkiraan posisi saat ini, supaya lirik mulus di antara dua pembacaan.
    pub fn position(&self) -> Duration {
        let elapsed = if self.playing {
            self.taken_at.elapsed()
        } else {
            Duration::ZERO
        };
        let position = self.position + elapsed;
        if self.track.duration.is_zero() {
            position
        } else {
            position.min(self.track.duration)
        }
    }

    pub fn progress(&self) -> f64 {
        if self.track.duration.is_zero() {
            return 0.0;
        }
        (self.position().as_secs_f64() / self.track.duration.as_secs_f64()).clamp(0.0, 1.0)
    }
}

const FORMAT: &str = "{{playerInstance}}\t{{status}}\t{{position}}\t{{mpris:length}}\t{{xesam:url}}\t{{title}}\t{{artist}}\t{{album}}";

pub fn poll(any_player: bool) -> Result<Option<Snapshot>> {
    let output = Command::new("playerctl")
        .args(["--all-players", "metadata", "--format", FORMAT])
        .output()
        .context("playerctl tidak bisa dijalankan, pasang dulu paket `playerctl`")?;
    // playerctl keluar dengan kode gagal saat tidak ada pemutar. Itu kondisi normal.
    Ok(pick(&String::from_utf8_lossy(&output.stdout), any_player))
}

pub fn toggle(instance: &str) {
    let _ = Command::new("playerctl")
        .args(["--player", instance, "play-pause"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Memilih pemutar yang sedang berbunyi, lalu yang dijeda.
fn pick(output: &str, any_player: bool) -> Option<Snapshot> {
    let mut paused = None;
    for (snapshot, is_spotify) in output.lines().filter_map(parse_line) {
        if !is_spotify && !any_player {
            continue;
        }
        if snapshot.playing {
            return Some(snapshot);
        }
        paused.get_or_insert(snapshot);
    }
    paused
}

fn parse_line(line: &str) -> Option<(Snapshot, bool)> {
    let fields: Vec<&str> = line.split('\t').collect();
    let [
        instance,
        status,
        position,
        length,
        url,
        title,
        artist,
        album,
    ] = fields[..]
    else {
        return None;
    };
    let playing = match status {
        "Playing" => true,
        "Paused" => false,
        _ => return None,
    };
    if title.is_empty() {
        return None;
    }
    let micros = |value: &str| Duration::from_micros(value.parse().unwrap_or(0));
    let name = instance.to_lowercase();
    let is_spotify = name.starts_with("spotify")
        || name.starts_with("ncspot")
        || url.starts_with("https://open.spotify.com/")
        || url.starts_with("spotify:");
    let track = Track {
        title: title.to_owned(),
        artist: artist.to_owned(),
        album: album.to_owned(),
        duration: micros(length),
    };
    Some((
        Snapshot::new(instance.to_owned(), track, playing, micros(position)),
        is_spotify,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO: &str = "firefox.1\tPlaying\t0\t9000000\thttps://example.com\tVideo\tOrang\t";
    const PAUSED: &str = "spotify\tPaused\t2000000\t8000000\tspotify:track:1\tLagu\tBand\tAlbum";

    #[test]
    fn ignores_other_players_unless_allowed() {
        let output = format!("{VIDEO}\n{PAUSED}\n");
        assert_eq!(pick(&output, false).unwrap().track.title, "Lagu");
        assert_eq!(pick(&output, true).unwrap().track.title, "Video");
        assert!(pick(VIDEO, false).is_none());
    }

    #[test]
    fn prefers_playing_over_paused() {
        let web = "chromium.2\tPlaying\t0\t5000000\thttps://open.spotify.com/track/2\tWeb\tB\tC";
        let got = pick(&format!("{PAUSED}\n{web}"), false).unwrap();
        assert_eq!(got.track.title, "Web");
        assert!(got.playing);
    }

    #[test]
    fn paused_position_is_frozen_and_progress_is_ratio() {
        let got = pick(PAUSED, false).unwrap();
        assert_eq!(got.position(), Duration::from_secs(2));
        assert_eq!(got.progress(), 0.25);
    }

    #[test]
    fn tolerates_broken_output() {
        assert!(pick("", true).is_none());
        assert!(pick("rusak\tPlaying", true).is_none());
        let no_length = "spotify\tPaused\t\t\t\tLagu\t\t";
        assert_eq!(pick(no_length, false).unwrap().progress(), 0.0);
    }
}

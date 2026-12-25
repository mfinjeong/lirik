//! Mengambil lirik tersinkron dari https://lrclib.net.

use std::time::Duration;

use anyhow::Result;
use serde::Deserialize;

use crate::lrc::{self, LyricLine};
use crate::player::Track;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lyrics {
    Loading,
    Synced(Vec<LyricLine>),
    Instrumental,
    Missing,
    Failed(String),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
}

const BASE: &str = "https://lrclib.net/api";
const USER_AGENT: &str = concat!("lirik/", env!("CARGO_PKG_VERSION"));
/// Beda durasi terbesar yang masih dianggap rekaman yang sama.
const TOLERANCE_SECS: f64 = 3.0;

pub fn fetch(track: &Track) -> Lyrics {
    lookup(track).unwrap_or_else(|error| Lyrics::Failed(error.to_string()))
}

fn lookup(track: &Track) -> Result<Lyrics> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let duration = track.duration.as_secs_f64().round().to_string();

    let exact = agent
        .get(format!("{BASE}/get"))
        .query("track_name", &track.title)
        .query("artist_name", &track.artist)
        .query("album_name", &track.album)
        .query("duration", &duration)
        .call();
    match exact {
        Ok(mut response) => {
            let lyrics = from_record(response.body_mut().read_json()?);
            if lyrics != Lyrics::Missing {
                return Ok(lyrics);
            }
        }
        Err(ureq::Error::StatusCode(400 | 404)) => {}
        Err(error) => return Err(error.into()),
    }

    // Nama album sering beda antar rilis, jadi coba cari tanpa album.
    let records: Vec<Record> = agent
        .get(format!("{BASE}/search"))
        .query("track_name", &track.title)
        .query("artist_name", &track.artist)
        .call()?
        .body_mut()
        .read_json()?;
    Ok(best_match(records, track.duration.as_secs_f64()))
}

fn from_record(record: Record) -> Lyrics {
    let lines = lrc::parse(record.synced_lyrics.as_deref().unwrap_or_default());
    if !lines.is_empty() {
        Lyrics::Synced(lines)
    } else if record.instrumental {
        Lyrics::Instrumental
    } else {
        Lyrics::Missing
    }
}

fn best_match(records: Vec<Record>, duration: f64) -> Lyrics {
    records
        .into_iter()
        .map(|record| ((record.duration - duration).abs(), record))
        .filter(|(gap, record)| *gap <= TOLERANCE_SECS && record.synced_lyrics.is_some())
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(Lyrics::Missing, |(_, record)| from_record(record))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(duration: f64, text: Option<&str>) -> Record {
        Record {
            duration,
            instrumental: false,
            synced_lyrics: text.map(|t| format!("[00:01.00]{t}")),
        }
    }

    #[test]
    fn search_picks_closest_synced_version() {
        let records = vec![
            record(200.0, None),
            record(202.5, Some("jauh")),
            record(200.5, Some("dekat")),
        ];
        let Lyrics::Synced(lines) = best_match(records, 200.0) else {
            panic!("harus menemukan lirik");
        };
        assert_eq!(lines[0].text, "dekat");
    }

    #[test]
    fn search_rejects_other_recordings() {
        let live = vec![record(260.0, Some("live"))];
        assert_eq!(best_match(live, 200.0), Lyrics::Missing);
    }

    #[test]
    fn detects_instrumental() {
        let record = Record {
            instrumental: true,
            ..record(10.0, None)
        };
        assert_eq!(from_record(record), Lyrics::Instrumental);
    }
}

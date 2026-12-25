//! Parser untuk lirik format LRC: `[mm:ss.xx] teks`.

use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub at: Duration,
    pub text: String,
}

/// Mengubah isi LRC menjadi baris yang urut waktu. Tag metadata seperti `[ar:...]` dilewati.
pub fn parse(source: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in source.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        // Satu baris boleh punya beberapa waktu, misalnya untuk reff yang diulang.
        while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some(at) = parse_timestamp(tag) else {
                break;
            };
            stamps.push(at);
            rest = tail.trim_start();
        }
        lines.extend(stamps.into_iter().map(|at| LyricLine {
            at,
            text: rest.to_owned(),
        }));
    }
    lines.sort_by_key(|line| line.at);
    lines
}

fn parse_timestamp(tag: &str) -> Option<Duration> {
    let (minutes, seconds) = tag.split_once(':')?;
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: f64 = seconds.parse().ok()?;
    Duration::try_from_secs_f64(f64::from(minutes) * 60.0 + seconds).ok()
}

/// Indeks baris yang sedang dinyanyikan, atau `None` sebelum baris pertama.
pub fn current_index(lines: &[LyricLine], position: Duration) -> Option<usize> {
    lines
        .partition_point(|line| line.at <= position)
        .checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_repeated_timestamps_and_skips_metadata() {
        let lines = parse("[ar:Vel]\n[00:10.50][00:01.00] reff\n[00:05.25]bait\nbukan lirik");
        let got: Vec<_> = lines
            .iter()
            .map(|l| (l.at.as_millis(), l.text.as_str()))
            .collect();
        assert_eq!(got, [(1000, "reff"), (5250, "bait"), (10500, "reff")]);
    }

    #[test]
    fn keeps_empty_lines_and_bracketed_text() {
        let lines = parse("[00:01.00]\n[00:02.00] [Chorus] la la");
        assert_eq!(lines[0].text, "");
        assert_eq!(lines[1].text, "[Chorus] la la");
    }

    #[test]
    fn rejects_invalid_timestamps() {
        assert!(parse("[00:-5]a\n[00:NaN]b\n[00:inf]c\n[00:01").is_empty());
    }

    #[test]
    fn finds_current_line_at_boundaries() {
        let lines = parse("[00:01.00]a\n[00:02.00]b");
        let at = |ms| current_index(&lines, Duration::from_millis(ms));
        assert_eq!(at(999), None);
        assert_eq!(at(1000), Some(0));
        assert_eq!(at(1999), Some(0));
        assert_eq!(at(60_000), Some(1));
        assert_eq!(current_index(&[], Duration::ZERO), None);
    }
}

//! Pure formatting and small calculations used by the island's four views.

use buddy_platform::{Network, Power};
use std::time::Duration;

const TAU: f32 = std::f32::consts::TAU;

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Bar heights for the extended wave, as fractions of the wave area's height.
const WAVE: [f32; 31] = [
    0.18, 0.42, 0.72, 0.95, 0.55, 0.30, 0.62, 0.88, 0.46, 0.22, 0.38, 0.70, 1.00, 0.66, 0.34, 0.52,
    0.80, 0.58, 0.26, 0.44, 0.74, 0.92, 0.60, 0.36, 0.50, 0.82, 0.64, 0.28, 0.46, 0.56, 0.32,
];
/// How much the bars are flattened while the track is paused.
const PAUSED_SCALE: f32 = 0.32;
/// Seconds for one full cycle of the playing wave animation.
const WAVE_PERIOD_SECS: f32 = 0.9;

/// `HH:MM` in 24-hour time.
pub fn clock_text(hour: u16, minute: u16) -> String {
    format!("{hour:02}:{minute:02}")
}

/// Local date such as `Thursday, 31 December`. Falls back to an ISO date for bad input.
pub fn date_text(year: u16, month: u16, day: u16, weekday: u16) -> String {
    let weekday = WEEKDAYS.get(weekday as usize).copied();
    let month_name = month
        .checked_sub(1)
        .and_then(|index| MONTHS.get(index as usize).copied());
    match (weekday, month_name) {
        (Some(weekday), Some(month)) => format!("{weekday}, {day} {month}"),
        (None, Some(month)) => format!("{day} {month} {year}"),
        _ => format!("{year:04}-{month:02}-{day:02}"),
    }
}

/// Battery chip label.
pub fn power_text(power: &Power) -> String {
    match power.percent {
        Some(percent) if power.charging => format!("{percent}% charging"),
        Some(percent) => format!("{percent}%"),
        None => "AC power".to_owned(),
    }
}

/// Network chip label.
pub fn network_text(network: &Network) -> &'static str {
    if network.online {
        "Online"
    } else {
        "Offline"
    }
}

/// `count` bar heights in `0.0..=1.0`. While playing the bars ripple with `phase` (in turns,
/// `0.0..1.0`); while paused they are flattened and the phase is ignored.
pub fn wave_heights(count: usize, playing: bool, phase: f32) -> Vec<f32> {
    if count == 0 {
        return Vec::new();
    }
    let wave_phase = TAU * phase.rem_euclid(1.0);
    (0..count)
        .map(|index| {
            let base = WAVE[(index * WAVE.len() / count) % WAVE.len()];
            let level = if playing {
                let position = TAU * index as f32 / count as f32;
                let ripple = base * (0.80 + 0.20 * (position * 2.0 + wave_phase).sin())
                    + 0.08 * (position * 3.0 - wave_phase * 2.0 + 1.3).sin();
                ripple.clamp(0.10, 1.0)
            } else {
                base * PAUSED_SCALE
            };
            level.clamp(0.0, 1.0)
        })
        .collect()
}

/// Animation phase in thousandths of a cycle for the given elapsed time.
pub fn wave_phase(elapsed: Duration) -> u16 {
    let turns = (elapsed.as_secs_f32() / WAVE_PERIOD_SECS).fract();
    ((turns * 1000.0).round() as u16) % 1000
}

/// Playback time as `M:SS`, or `H:MM:SS` past an hour.
pub fn time_text(ms: u64) -> String {
    let total = ms / 1000;
    let seconds = total % 60;
    let minutes = (total / 60) % 60;
    let hours = total / 3600;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Seek target in milliseconds for a click at `fraction` along the progress bar.
/// `None` when the track has no known duration.
pub fn seek_target(fraction: f32, duration_ms: u64) -> Option<u64> {
    if duration_ms == 0 {
        return None;
    }
    let target = (fraction.clamp(0.0, 1.0) as f64 * duration_ms as f64).round();
    Some((target as u64).min(duration_ms))
}

/// Playback progress as thousandths (`0..=1000`) for the painted progress bar.
pub fn progress_permille(position_ms: u64, duration_ms: u64) -> u16 {
    if duration_ms == 0 {
        return 0;
    }
    let ratio = (position_ms.min(duration_ms) as f64 / duration_ms as f64).clamp(0.0, 1.0);
    (ratio * 1000.0).round() as u16
}

/// Title and artist with friendly fallbacks for an untitled session.
pub fn track_labels(title: &str, artist: &str) -> (String, String) {
    let title = title.trim();
    let artist = artist.trim();
    (
        if title.is_empty() {
            "Unknown title".to_owned()
        } else {
            title.to_owned()
        },
        if artist.is_empty() {
            "Unknown artist".to_owned()
        } else {
            artist.to_owned()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_pads_hours_and_minutes() {
        assert_eq!(clock_text(0, 0), "00:00");
        assert_eq!(clock_text(9, 5), "09:05");
        assert_eq!(clock_text(23, 59), "23:59");
    }

    #[test]
    fn date_names_the_weekday_and_month() {
        assert_eq!(date_text(2026, 12, 31, 4), "Thursday, 31 December");
        assert_eq!(date_text(2026, 1, 1, 0), "Sunday, 1 January");
        assert_eq!(date_text(2026, 6, 15, 9), "15 June 2026");
        assert_eq!(date_text(2026, 13, 1, 1), "2026-13-01");
    }

    #[test]
    fn power_and_network_labels_are_human_readable() {
        assert_eq!(
            power_text(&Power {
                percent: Some(82),
                charging: false
            }),
            "82%"
        );
        assert_eq!(
            power_text(&Power {
                percent: Some(42),
                charging: true
            }),
            "42% charging"
        );
        assert_eq!(power_text(&Power::default()), "AC power");
        assert_eq!(network_text(&Network { online: true }), "Online");
        assert_eq!(network_text(&Network { online: false }), "Offline");
    }

    #[test]
    fn wave_heights_stay_in_range_and_flatten_when_paused() {
        assert!(wave_heights(0, true, 0.0).is_empty());
        let paused = wave_heights(31, false, 0.0);
        assert_eq!(paused.len(), 31);
        assert!(paused.iter().all(|h| (0.0..=1.0).contains(h)));
        assert!(paused.iter().all(|h| *h <= 0.32));
        for phase in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let playing = wave_heights(31, true, phase);
            assert_eq!(playing.len(), 31);
            assert!(playing.iter().all(|h| (0.0..=1.0).contains(h)));
            for (a, b) in playing.iter().zip(&paused) {
                assert!(b <= a);
            }
            // Paused bars ignore the phase.
            assert_eq!(wave_heights(31, false, phase), paused);
        }
        assert_eq!(wave_heights(5, true, 0.0).len(), 5);
        // The phase changes the playing heights.
        assert_ne!(wave_heights(31, true, 0.0), wave_heights(31, true, 0.25));
    }

    #[test]
    fn wave_phase_wraps_within_a_cycle() {
        assert_eq!(wave_phase(Duration::ZERO), 0);
        assert!(wave_phase(Duration::from_millis(450)) > 400);
        assert!(wave_phase(Duration::from_secs(1)) < 400);
        let period = Duration::from_secs_f32(WAVE_PERIOD_SECS);
        assert!(wave_phase(period * 2) < 10 || wave_phase(period * 2) > 990);
        for ms in [0, 100, 250, 500, 750, 1000, 1234] {
            assert!(wave_phase(Duration::from_millis(ms)) < 1000);
        }
    }

    #[test]
    fn playback_times_use_minutes_and_optional_hours() {
        assert_eq!(time_text(0), "0:00");
        assert_eq!(time_text(59_999), "0:59");
        assert_eq!(time_text(65_000), "1:05");
        assert_eq!(time_text(3_600_000), "1:00:00");
        assert_eq!(time_text(3_665_000), "1:01:05");
        assert_eq!(time_text(59 * 60_000 + 59_000), "59:59");
    }

    #[test]
    fn seek_targets_are_clamped_to_the_track() {
        assert_eq!(seek_target(0.5, 10_000), Some(5_000));
        assert_eq!(seek_target(0.0, 10_000), Some(0));
        assert_eq!(seek_target(1.0, 10_000), Some(10_000));
        assert_eq!(seek_target(-1.0, 10_000), Some(0));
        assert_eq!(seek_target(2.0, 10_000), Some(10_000));
        assert_eq!(seek_target(0.5, 0), None);
    }

    #[test]
    fn progress_is_reported_in_thousandths_and_clamped() {
        assert_eq!(progress_permille(0, 10_000), 0);
        assert_eq!(progress_permille(2_500, 10_000), 250);
        assert_eq!(progress_permille(10_000, 10_000), 1000);
        assert_eq!(progress_permille(25_000, 10_000), 1000);
        assert_eq!(progress_permille(5_000, 0), 0);
    }

    #[test]
    fn empty_track_fields_get_fallbacks() {
        assert_eq!(
            track_labels("  Midnight City ", " M83 "),
            ("Midnight City".to_owned(), "M83".to_owned())
        );
        assert_eq!(
            track_labels("", ""),
            ("Unknown title".to_owned(), "Unknown artist".to_owned())
        );
        assert_eq!(
            track_labels("Song", "   "),
            ("Song".to_owned(), "Unknown artist".to_owned())
        );
    }
}

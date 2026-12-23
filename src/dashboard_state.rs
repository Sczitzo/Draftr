use crate::storage::HistoryEntry;
use crate::ui::{DayStats, HistoryStatsView};

pub fn stats(entries: &[HistoryEntry]) -> HistoryStatsView {
    let (when, unix) = crate::storage::now_stamp();
    stats_at(entries, &when, unix)
}

const DAY: i64 = 24 * 60 * 60;
const WEEK: i64 = 7 * DAY;

// Compare local wall-clock periods, including across a daylight-saving change.
fn local_seconds(when: &str, unix: u64) -> Option<i64> {
    let (date, time) = when.split_once(' ')?;
    let (year, month_day) = date.split_once('-')?;
    let (month, day) = month_day.split_once('-')?;
    let (hour, minute) = time.split_once(':')?;
    let year: i64 = year.parse().ok().filter(|y| (1..=9999).contains(y))?;
    let month: usize = month.parse().ok().filter(|m| (1..=12).contains(m))?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let day: i64 = day.parse().ok().filter(|d| (1..=months[month - 1]).contains(d))?;
    let hour: i64 = hour.parse().ok().filter(|h| (0..24).contains(h))?;
    let minute: i64 = minute.parse().ok().filter(|m| (0..60).contains(m))?;
    let y = year - 1;
    let days = y * 365 + y / 4 - y / 100 + y / 400 + months[..month - 1].iter().sum::<i64>() + day - 1;
    Some(days * DAY + hour * 3600 + minute * 60 + (unix % 60) as i64)
}

#[derive(Default)]
struct WeekStats {
    count: usize,
    words: usize,
    seconds: f64,
    latency_sum: f64,
    latency_count: u32,
}

impl WeekStats {
    fn wpm(&self) -> Option<u64> {
        (self.seconds > 30.0).then(|| (self.words as f64 * 60.0 / self.seconds).round_ties_even() as u64)
    }

    fn latency(&self) -> Option<f64> {
        (self.latency_count > 0).then(|| self.latency_sum / f64::from(self.latency_count))
    }
}

fn stats_at(entries: &[HistoryEntry], when: &str, unix: u64) -> HistoryStatsView {
    let local_now = local_seconds(when, unix);
    let now = local_now.unwrap_or(unix as i64);
    let midnight = now / DAY * DAY;
    let mut earliest = i64::MAX;
    let mut daily = [0; 7];
    // Day 0 of the local calendar was a Monday. Day 0 of the clock was a Thursday.
    let monday = if local_now.is_some() { 0 } else { 3 };
    let mut days: [DayStats; 7] = std::array::from_fn(|i| DayStats {
        weekday: (midnight / DAY - 6 + i as i64 + monday).rem_euclid(7) as u8,
        ..Default::default()
    });
    let mut weekly: [WeekStats; 4] = Default::default();
    for entry in entries {
        if entry.kind == "voice_test" || entry.outcome.eq_ignore_ascii_case("voice test") {
            continue;
        }
        let stamp = if local_now.is_some() {
            let Some(stamp) = local_seconds(&entry.when, entry.unix) else { continue };
            stamp
        } else {
            entry.unix as i64
        };
        let is_future = if unix > 0 && entry.unix > 0 {
            entry.unix > unix
        } else {
            stamp > now
        };
        if is_future { continue; }
        earliest = earliest.min(stamp);
        let day_offset = (midnight - stamp / DAY * DAY).max(0) / DAY;
        if let Some(count) = daily.get_mut(day_offset as usize) {
            if day_offset == 0 || stamp % DAY <= now % DAY { *count += 1; }
        }
        if let Some(day) = 6usize.checked_sub(day_offset as usize).filter(|_| !entry.is_non_dictation()).map(|i| &mut days[i]) {
            day.count += 1;
            day.words += entry.text().split_whitespace().count();
            if entry.seconds.is_finite() && entry.seconds > 0.0 {
                day.seconds += f64::from(entry.seconds);
            }
        }
        let week_offset = (now - stamp).max(0).saturating_sub(1).max(0) / WEEK;
        if let Some(week) = weekly.get_mut(week_offset as usize) {
            week.count += 1;
            if !entry.is_non_dictation() {
                week.words += entry.text().split_whitespace().count();
                if entry.seconds.is_finite() && entry.seconds > 0.0 {
                    week.seconds += f64::from(entry.seconds);
                }
            }
            if entry.processing_secs.is_finite() && entry.processing_secs > 0.0 {
                week.latency_sum += f64::from(entry.processing_secs);
                week.latency_count += 1;
            }
        }
    }

    let trend_today = (0..7)
        .rev()
        .map(|offset| (offset == 0 || earliest <= midnight - offset as i64 * DAY).then_some(daily[offset]))
        .collect::<Vec<_>>();
    let weeks = (0..4)
        .rev()
        .map(|offset| (offset == 0 || earliest <= now - (offset as i64 + 1) * WEEK).then_some(&weekly[offset]))
        .collect::<Vec<_>>();
    let current = &weekly[0];
    HistoryStatsView {
        today: daily[0],
        week_count: current.count,
        words_week: current.words,
        minutes_week: current.seconds / 60.0,
        wpm: current.wpm().unwrap_or(0),
        latency: current.latency().unwrap_or(0.0),
        trend_today,
        trend_words: weeks.iter().map(|week| week.map(|week| week.words)).collect(),
        trend_wpm: weeks.iter().map(|week| week.and_then(WeekStats::wpm)).collect(),
        trend_latency: weeks.iter().map(|week| week.and_then(WeekStats::latency)).collect(),
        days,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaking_speed_requires_more_than_thirty_seconds_this_week() {
        let mut entry = HistoryEntry {
            when: "2026-11-21 11:58".into(), raw: "One two three four five six seven eight nine ten".into(),
            seconds: 30.0, ..Default::default()
        };
        let older = HistoryEntry { when: "2026-11-13 12:00".into(), seconds: 60.0, ..entry.clone() };
        let short = stats_at(&[older.clone(), entry.clone()], "2026-11-21 12:00", 0);
        assert_eq!(short.words_week, 10);
        assert_eq!(short.wpm, 0);
        entry.seconds = 31.0;
        assert_eq!(stats_at(&[older, entry], "2026-11-21 12:00", 0).wpm, 19);
    }

    #[test]
    fn last_seven_days_are_whole_calendar_days_with_only_what_you_said() {
        let said = |when: &str, text: &str, kind: &str| HistoryEntry {
            when: when.into(), raw: text.into(), seconds: 30.0, kind: kind.into(), ..Default::default()
        };
        let entries = [
            said("2026-12-16 23:59", "too old to count", ""),
            said("2026-12-17 00:00", "one two", "dictate"),
            // Later in the day than it is now, but on an earlier day, so it counts in full.
            said("2026-12-22 23:50", "one two three", ""),
            said("2026-12-23 09:00", "one two three four", ""),
            said("2026-12-23 09:05", "one", ""),
            said("2026-12-23 09:06", "a rewritten selection is not speech", "command"),
            said("2026-12-23 09:07", "nor is a test", "voice_test"),
        ];
        let days = stats_at(&entries, "2026-12-23 12:00", 0).days;
        assert_eq!(days.map(|d| d.words), [2, 0, 0, 0, 0, 3, 5]);
        assert_eq!(days.map(|d| d.count), [1, 0, 0, 0, 0, 1, 2]);
        assert_eq!(days.map(|d| d.seconds), [30.0, 0.0, 0.0, 0.0, 0.0, 30.0, 60.0]);
        // The 23rd of December 2026 is a Wednesday, and Monday is 0.
        assert_eq!(days.map(|d| d.weekday), [3, 4, 5, 6, 0, 1, 2]);
        assert_eq!(stats_at(&[], "", 1_796_576_400).days[6].weekday, 6, "with no local date, the clock says Sunday 6 December 2026");
    }

    #[test]
    fn history_reports_zero_activity_only_for_observed_periods() {
        let when = "2026-11-21 12:00";
        let current = HistoryEntry {
            when: when.into(), raw: "Four synthetic sample words".into(), seconds: 10.0,
            processing_secs: 0.5, ..Default::default()
        };
        let earliest = HistoryEntry {
            when: "2000-01-01 12:00".into(), unix: 946_728_000, ..current.clone()
        };
        let recent_only = stats_at(std::slice::from_ref(&current), when, 0);
        assert_eq!(recent_only.trend_today, vec![None, None, None, None, None, None, Some(1)]);
        let established = stats_at(&[earliest, current], when, 0);
        assert_eq!(established.trend_today, vec![Some(0), Some(0), Some(0), Some(0), Some(0), Some(0), Some(1)]);
        assert_eq!(established.trend_words, vec![Some(0), Some(0), Some(0), Some(4)]);
        assert_eq!(established.trend_wpm, vec![None, None, None, None]);
        assert_eq!(established.trend_latency, vec![None, None, None, Some(0.5)]);
    }

    #[test]
    fn history_compares_the_same_time_yesterday_and_adjacent_weeks() {
        let sample = |when: &str, processing_secs| HistoryEntry {
            when: when.into(), raw: "Four synthetic sample words".into(), seconds: 60.0,
            processing_secs, ..Default::default()
        };
        let entries = [
            sample("2024-02-20 12:00", 0.0),
            sample("2024-03-05 11:59", 1.0),
            sample("2024-03-05 12:00", 0.0),
            sample("2024-03-11 12:00", 2.0),
            sample("2024-03-11 12:01", 4.0),
        ];
        let result = stats_at(&entries, "2024-03-12 12:00", 0);
        assert_eq!(result.week_count, 3);
        assert_eq!(result.trend_today, vec![Some(0), Some(0), Some(0), Some(0), Some(0), Some(1), Some(0)]);
        assert_eq!(result.trend_words, vec![None, Some(4), Some(4), Some(12)]);
        assert_eq!(result.trend_wpm, vec![None, Some(4), Some(4), Some(4)]);
        assert_eq!(result.trend_latency, vec![None, None, Some(1.0), Some(3.0)]);
        assert!(local_seconds("2026-02-29 12:00", 0).is_none());
    }

    #[test]
    fn command_mode_history_entries_excluded_from_wpm_and_labeled_command() {
        // Legacy history.jsonl row without `kind` deserializes cleanly as empty `kind`
        // and counts toward WPM.
        let legacy: HistoryEntry = serde_json::from_str(
            r#"{"when":"2026-11-21 11:55","raw":"one two three four five six seven eight nine ten","seconds":40.0,"processing_secs":0.4,"outcome":"paste confirmed"}"#,
        )
        .expect("legacy history row without kind should deserialize");
        assert_eq!(legacy.kind, "");

        let explicit_dictate = HistoryEntry {
            when: "2026-11-21 11:57".into(),
            raw: "eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty".into(),
            seconds: 20.0,
            processing_secs: 0.6,
            outcome: "paste confirmed".into(),
            kind: "dictate".into(),
            ..Default::default()
        };

        // Command Mode entry with large rewritten selection & tiny voice command duration:
        // must be excluded from words_week / minutes_week / wpm!
        let command_entry = HistoryEntry {
            when: "2026-11-21 11:59".into(),
            raw: "make this formal".into(),
            cleaned: "word ".repeat(300).trim().to_owned(),
            seconds: 2.0,
            processing_secs: 1.0,
            outcome: "paste confirmed".into(),
            kind: "command".into(),
            ..Default::default()
        };

        let entries = [legacy, explicit_dictate, command_entry];

        // Total dictation words = 10 + 10 = 20 over 40 + 20 = 60s => 20 WPM.
        // If command entry were included, words_week would be 320 and WPM would jump to ~310!
        let s = stats_at(&entries, "2026-11-21 12:00", 0);
        assert_eq!(s.week_count, 3);
        assert_eq!(s.words_week, 20);
        assert_eq!(s.wpm, 20);
        assert!((s.minutes_week - 1.0).abs() < 1e-6);
    }

    #[test]
    fn ignores_nan_negative_seconds_and_file_import_wpm() {
        let valid = HistoryEntry {
            when: "2026-11-21 11:58".into(),
            raw: "one two three four five six seven eight nine ten".into(),
            seconds: 60.0,
            processing_secs: 2.0,
            ..Default::default()
        };
        let corrupt = HistoryEntry {
            when: "2026-11-21 11:59".into(),
            raw: "ignored timing".into(),
            seconds: f32::NAN,
            processing_secs: -10.0,
            ..Default::default()
        };
        let negative = HistoryEntry {
            when: "2026-11-21 11:57".into(),
            raw: "negative seconds".into(),
            seconds: -120.0,
            processing_secs: f32::INFINITY,
            ..Default::default()
        };
        let file_import = HistoryEntry {
            when: "2026-11-21 11:56".into(),
            raw: "podcast ".repeat(500).trim().to_owned(),
            seconds: 60.0,
            processing_secs: 1.0,
            kind: "file_import".into(),
            app_name: "podcast.mp3".into(),
            outcome: "audio file transcribed".into(),
            ..Default::default()
        };
        let s = stats_at(&[valid, corrupt, negative, file_import], "2026-11-21 12:00", 0);
        assert!(s.minutes_week.is_finite() && (s.minutes_week - 1.0).abs() < 1e-6, "got mins={}", s.minutes_week);
        assert!(s.latency.is_finite() && (s.latency - 1.5).abs() < 1e-6, "got lat={}", s.latency);
        assert_eq!(s.words_week, 14, "file_import words must not be added to spoken words_week");
        assert_eq!(s.wpm, 14, "file_import words must not distort live speaking WPM");
    }

    #[test]
    fn voice_test_excluded_from_words_and_dst_fallback_preserved() {
        let real = HistoryEntry {
            when: "2026-11-01 01:45".into(), // DST fall-back repeated hour: wall clock > 01:15, but earlier unix
            unix: 1_793_515_500,
            raw: "one two three four five six seven eight nine ten".into(),
            seconds: 60.0,
            ..Default::default()
        };
        let voice_test_kind = HistoryEntry {
            when: "2026-11-01 01:10".into(),
            unix: 1_793_517_000,
            raw: "testing mic ".repeat(50).trim().to_owned(),
            seconds: 10.0,
            kind: "voice_test".into(),
            outcome: "voice test".into(),
            ..Default::default()
        };
        let voice_test_legacy = HistoryEntry {
            when: "2026-11-01 01:12".into(),
            unix: 1_793_517_120,
            raw: "legacy sandbox ".repeat(40).trim().to_owned(),
            seconds: 10.0,
            kind: String::new(),
            outcome: "voice test".into(),
            ..Default::default()
        };
        let s = stats_at(
            &[real, voice_test_kind, voice_test_legacy],
            "2026-11-01 01:15",
            1_793_517_300,
        );
        assert_eq!(
            s.words_week, 10,
            "voice_test entries must not inflate words_week and DST fall-back entry must not be dropped"
        );
        assert_eq!(s.wpm, 10);
    }
}

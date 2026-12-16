//! Weekly episode air-date calendar builder and RFC 5545 `.ics` export.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};

use crate::model::{
    Episode, Title, TitleId, TitleKind, TrackedTitle, TrackingState, WatchedEpisode,
};

/// Single episode scheduled on the user's calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEntry {
    pub title_id: TitleId,
    pub show_name: String,
    pub poster_path: Option<String>,
    pub tint: Option<String>,
    pub season: u32,
    pub number: u32,
    pub episode_name: String,
    pub air_date: NaiveDate,
    pub runtime: Option<u32>,
    pub watched: bool,
}

/// One day inside a 7-day calendar week view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarDay {
    pub date: NaiveDate,
    pub entries: Vec<CalendarEntry>,
}

/// Returns the Monday of the week containing `date`.
pub fn week_start_monday(date: NaiveDate) -> NaiveDate {
    let days_from_monday = i64::from(date.weekday().num_days_from_monday());
    date - Duration::days(days_from_monday)
}

/// Builds a 7-day Monday–Sunday calendar week for `Watching` and `Planned` TV shows.
pub fn build_calendar_week(
    titles: &BTreeMap<TitleId, Title>,
    tracked: &BTreeMap<TitleId, TrackedTitle>,
    episodes: &BTreeMap<TitleId, Vec<Episode>>,
    watched: &[WatchedEpisode],
    week_start: NaiveDate,
) -> Vec<CalendarDay> {
    let week_end = week_start + Duration::days(6);
    let mut days: Vec<CalendarDay> = (0_i64..7)
        .map(|offset| CalendarDay {
            date: week_start + Duration::days(offset),
            entries: Vec::new(),
        })
        .collect();

    let entries =
        collect_entries_in_range(titles, tracked, episodes, watched, week_start, week_end);
    for entry in entries {
        let offset = (entry.air_date - week_start).num_days();
        if (0..7).contains(&offset)
            && let Some(day) = days.get_mut(offset as usize)
        {
            day.entries.push(entry);
        }
    }
    days
}

/// Collects upcoming episodes from `from_date` through `from_date + horizon_days` (inclusive).
pub fn collect_upcoming_entries(
    titles: &BTreeMap<TitleId, Title>,
    tracked: &BTreeMap<TitleId, TrackedTitle>,
    episodes: &BTreeMap<TitleId, Vec<Episode>>,
    watched: &[WatchedEpisode],
    from_date: NaiveDate,
    horizon_days: i64,
) -> Vec<CalendarEntry> {
    let end_date = from_date + Duration::days(horizon_days.max(0));
    collect_entries_in_range(titles, tracked, episodes, watched, from_date, end_date)
}

fn collect_entries_in_range(
    titles: &BTreeMap<TitleId, Title>,
    tracked: &BTreeMap<TitleId, TrackedTitle>,
    episodes: &BTreeMap<TitleId, Vec<Episode>>,
    watched: &[WatchedEpisode],
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Vec<CalendarEntry> {
    let watched_set: BTreeSet<(TitleId, u32, u32)> = watched
        .iter()
        .map(|w| (w.title_id, w.season, w.number))
        .collect();

    let mut entries = Vec::new();
    for (title_id, tr) in tracked {
        if !matches!(tr.state, TrackingState::Watching | TrackingState::Planned) {
            continue;
        }
        if title_id.kind != TitleKind::Tv {
            continue;
        }
        let Some(title) = titles.get(title_id) else {
            continue;
        };
        let Some(ep_list) = episodes.get(title_id) else {
            continue;
        };

        let mut seen_ep = BTreeSet::new();
        for ep in ep_list {
            if ep.is_special() || !seen_ep.insert((ep.season, ep.number)) {
                continue;
            }
            let Some(air_date) = ep.air_date else {
                continue;
            };
            if air_date < start_date || air_date > end_date {
                continue;
            }
            entries.push(CalendarEntry {
                title_id: *title_id,
                show_name: title.name.clone(),
                poster_path: title.poster_path.clone(),
                tint: title.tint.clone(),
                season: ep.season,
                number: ep.number,
                episode_name: ep.name.clone(),
                air_date,
                runtime: ep.runtime,
                watched: watched_set.contains(&(*title_id, ep.season, ep.number)),
            });
        }
    }

    entries.sort_by(|a, b| {
        a.air_date
            .cmp(&b.air_date)
            .then_with(|| a.show_name.cmp(&b.show_name))
            .then_with(|| a.season.cmp(&b.season))
            .then_with(|| a.number.cmp(&b.number))
    });
    entries
}

fn escape_ics_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {}
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn fold_ics_line(line: &str) -> String {
    if line.len() <= 75 {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut current_bytes = 0_usize;
    let mut limit = 75_usize;
    for ch in line.chars() {
        let ch_len = ch.len_utf8();
        if current_bytes + ch_len > limit {
            out.push_str("\r\n ");
            current_bytes = 1; // leading space occupies 1 octet
            limit = 75;
        }
        out.push(ch);
        current_bytes += ch_len;
    }
    out
}

fn push_ics_line(buf: &mut String, line: &str) {
    buf.push_str(&fold_ics_line(line));
    buf.push_str("\r\n");
}

/// Generates an RFC 5545 `VCALENDAR` file containing one all-day `VEVENT` per episode.
pub fn generate_ics(entries: &[CalendarEntry], generated_at: DateTime<Utc>) -> String {
    let stamp = generated_at.format("%Y%m%dT%H%M%SZ").to_string();
    let mut out = String::new();
    push_ics_line(&mut out, "BEGIN:VCALENDAR");
    push_ics_line(&mut out, "VERSION:2.0");
    push_ics_line(&mut out, "PRODID:-//Cue//TV Tracker//EN");
    push_ics_line(&mut out, "CALSCALE:GREGORIAN");
    push_ics_line(&mut out, "X-WR-CALNAME:Cue Upcoming Episodes");

    for entry in entries {
        let start = entry.air_date.format("%Y%m%d").to_string();
        let end = (entry.air_date + Duration::days(1))
            .format("%Y%m%d")
            .to_string();
        let uid = format!(
            "cue-tv-{}-s{:02}e{:02}@cue.app",
            entry.title_id.tmdb_id, entry.season, entry.number
        );
        let summary = escape_ics_text(&format!(
            "{} S{:02}E{:02} - {}",
            entry.show_name, entry.season, entry.number, entry.episode_name
        ));
        let desc = match entry.runtime {
            Some(mins) => escape_ics_text(&format!(
                "{} · Season {} Episode {} · {} min",
                entry.show_name, entry.season, entry.number, mins
            )),
            None => escape_ics_text(&format!(
                "{} · Season {} Episode {}",
                entry.show_name, entry.season, entry.number
            )),
        };

        push_ics_line(&mut out, "BEGIN:VEVENT");
        push_ics_line(&mut out, &format!("UID:{uid}"));
        push_ics_line(&mut out, &format!("DTSTAMP:{stamp}"));
        push_ics_line(&mut out, &format!("DTSTART;VALUE=DATE:{start}"));
        push_ics_line(&mut out, &format!("DTEND;VALUE=DATE:{end}"));
        push_ics_line(&mut out, &format!("SUMMARY:{summary}"));
        push_ics_line(&mut out, &format!("DESCRIPTION:{desc}"));
        push_ics_line(&mut out, "END:VEVENT");
    }

    push_ics_line(&mut out, "END:VCALENDAR");
    out
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use crate::model::{TitleDetails, TitleStatus};

    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
    }

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid ts")
    }

    #[test]
    fn calendar_week_places_episodes_on_exact_days_and_excludes_dropped() {
        let mut titles = BTreeMap::new();
        let mut tracked = BTreeMap::new();
        let mut episodes = BTreeMap::new();

        let show1 = TitleId::tv(95396);
        let show2 = TitleId::tv(100);
        let dropped = TitleId::tv(200);

        titles.insert(
            show1,
            Title {
                tmdb_id: 95396,
                kind: TitleKind::Tv,
                name: "Severance".to_string(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: Some(d(2022, 2, 18)),
                tint: None,
                details: TitleDetails::default(),
            },
        );
        titles.insert(
            show2,
            Title {
                tmdb_id: 100,
                kind: TitleKind::Tv,
                name: "Andor".to_string(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: Some(d(2022, 9, 21)),
                tint: None,
                details: TitleDetails::default(),
            },
        );
        titles.insert(
            dropped,
            Title {
                tmdb_id: 200,
                kind: TitleKind::Tv,
                name: "Dropped Show".to_string(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: Some(d(2022, 1, 1)),
                tint: None,
                details: TitleDetails::default(),
            },
        );

        tracked.insert(
            show1,
            TrackedTitle {
                title_id: show1,
                state: TrackingState::Watching,
                added_at: ts(1_700_000_000),
                rating: None,
                note: None,
            },
        );
        tracked.insert(
            show2,
            TrackedTitle {
                title_id: show2,
                state: TrackingState::Planned,
                added_at: ts(1_700_000_000),
                rating: None,
                note: None,
            },
        );
        tracked.insert(
            dropped,
            TrackedTitle {
                title_id: dropped,
                state: TrackingState::Dropped,
                added_at: ts(1_700_000_000),
                rating: None,
                note: None,
            },
        );

        let ep = |title_id: TitleId, season: u32, number: u32, air_date: NaiveDate, name: &str| {
            Episode {
                title_id,
                season,
                number,
                name: name.to_string(),
                air_date: Some(air_date),
                runtime: Some(48),
                overview: None,
                still_path: None,
                episode_type: None,
                tmdb_rating_tenths: None,
                tmdb_vote_count: None,
                crew: Vec::new(),
                guest_stars: Vec::new(),
            }
        };

        episodes.insert(
            show1,
            vec![
                ep(show1, 0, 1, d(2026, 12, 16), "Special Ignored"),
                ep(show1, 2, 1, d(2026, 12, 18), "Hello, Ms. Cobel"),
                ep(show1, 2, 2, d(2026, 12, 25), "Next Week"),
            ],
        );
        episodes.insert(
            show2,
            vec![ep(show2, 2, 1, d(2026, 12, 16), "Wednesday Ep")],
        );
        episodes.insert(
            dropped,
            vec![ep(dropped, 1, 1, d(2026, 12, 16), "Should Not Appear")],
        );

        let monday = week_start_monday(d(2026, 12, 16));
        assert_eq!(monday, d(2026, 12, 14));

        let days = build_calendar_week(&titles, &tracked, &episodes, &[], monday);
        assert_eq!(days.len(), 7);
        assert_eq!(days[2].date, d(2026, 12, 16));
        assert_eq!(days[2].entries.len(), 1);
        assert_eq!(days[2].entries[0].show_name, "Andor");

        assert_eq!(days[4].date, d(2026, 12, 18));
        assert_eq!(days[4].entries.len(), 1);
        assert_eq!(days[4].entries[0].show_name, "Severance");
    }

    #[test]
    fn generate_ics_produces_valid_rfc5545_calendar_with_escaped_fields() {
        let entries = vec![CalendarEntry {
            title_id: TitleId::tv(95396),
            show_name: "Shows; With, Specials".to_string(),
            poster_path: None,
            tint: None,
            season: 2,
            number: 1,
            episode_name: "Line 1\nLine 2".to_string(),
            air_date: d(2026, 12, 18),
            runtime: Some(50),
            watched: false,
        }];

        let ics = generate_ics(&entries, ts(1_765_850_000));
        assert!(ics.contains("BEGIN:VCALENDAR\r\n"));
        assert!(ics.contains("VERSION:2.0\r\n"));
        assert!(ics.contains("BEGIN:VEVENT\r\n"));
        assert!(ics.contains("DTSTART;VALUE=DATE:20261218\r\n"));
        assert!(ics.contains("DTEND;VALUE=DATE:20261219\r\n"));
        assert!(ics.contains("UID:cue-tv-95396-s02e01@cue.app\r\n"));
        assert!(ics.contains("SUMMARY:Shows\\; With\\, Specials S02E01 - Line 1\\nLine 2\r\n"));
        assert!(ics.contains("END:VEVENT\r\n"));
        assert!(ics.contains("END:VCALENDAR\r\n"));
    }
}

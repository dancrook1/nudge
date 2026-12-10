//! A small, predictable time grammar shared by quick add and the MCP server.
//!
//! in 30m · in 2 hours · 3pm · 15:30 · tomorrow · tomorrow 9am · fri 2pm ·
//! tonight · tomorrow morning · 2026-12-24T09:00 · RFC 3339 timestamps.
//!
//! A bare number is never a time, so "Read chapter 3" stays a title.

use jiff::{Span, Timestamp, ZonedDateTime, civil, civil::Weekday};

const DEFAULT_HOUR: i8 = 9;

pub fn parse_when(input: &str, now: &ZonedDateTime) -> Option<ZonedDateTime> {
    let lower = input.trim().to_lowercase();
    if lower.is_empty() {
        return None;
    }
    if let Some(at) = parse_iso(input.trim(), now) {
        return Some(at);
    }
    let mut tokens: Vec<&str> = lower.split_whitespace().collect();
    if matches!(tokens.first(), Some(&("at" | "on" | "by"))) {
        tokens.remove(0);
    }
    parse_relative(&tokens, now).or_else(|| parse_day_time(&tokens, now))
}

pub struct QuickAdd {
    pub title: String,
    pub at: Option<ZonedDateTime>,
    /// Byte offset in the input where the time phrase starts.
    pub phrase_start: Option<usize>,
}

/// Splits "Call Sam tomorrow 3pm" into "Call Sam" and tomorrow 3pm by taking
/// the longest trailing phrase that parses. The title must keep at least one word.
pub fn split_quick_add(input: &str, now: &ZonedDateTime) -> QuickAdd {
    let words: Vec<(usize, &str)> = input
        .split_whitespace()
        .map(|w| (w.as_ptr() as usize - input.as_ptr() as usize, w))
        .collect();
    let join = |ws: &[(usize, &str)]| ws.iter().map(|(_, w)| *w).collect::<Vec<_>>().join(" ");
    let longest = words.len().saturating_sub(1).min(5);
    for take in (1..=longest).rev() {
        let (title, phrase) = words.split_at(words.len() - take);
        if let Some(at) = parse_when(&join(phrase), now) {
            return QuickAdd {
                title: join(title),
                at: Some(at),
                phrase_start: Some(phrase[0].0),
            };
        }
    }
    QuickAdd {
        title: join(&words),
        at: None,
        phrase_start: None,
    }
}

/// "in 25m", "Today 3pm", "Tomorrow 9:30am", "Fri 2pm", "24 Dec 9am".
pub fn describe(at: Timestamp, now: &ZonedDateTime) -> String {
    // Round up, so a reminder 59.5 minutes away never reads as "in 59m".
    let secs = at.duration_since(now.timestamp()).as_secs();
    let mins = (secs + 59).div_euclid(60);
    if secs > 0 && mins < 60 {
        return format!("in {mins}m");
    }
    let at = at.to_zoned_datetime(now.time_zone().clone());
    let days = (at.date() - now.date()).get_days();
    let day = match days {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        -1 => "Yesterday".to_owned(),
        2..=6 => at.strftime("%a").to_string(),
        _ => at.strftime("%-d %b").to_string(),
    };
    format!("{day} {}", clock(at.hour(), at.minute()))
}

fn clock(hour: i8, minute: i8) -> String {
    let suffix = if hour < 12 { "am" } else { "pm" };
    let h = match hour % 12 {
        0 => 12,
        h => h,
    };
    if minute == 0 {
        format!("{h}{suffix}")
    } else {
        format!("{h}:{minute:02}{suffix}")
    }
}

fn parse_iso(input: &str, now: &ZonedDateTime) -> Option<ZonedDateTime> {
    if let Ok(ts) = input.parse::<Timestamp>() {
        return Some(ts.to_zoned_datetime(now.time_zone().clone()));
    }
    if let Ok(dt) = input.parse::<civil::DateTime>() {
        return dt.to_zoned_datetime(now.time_zone().clone()).ok();
    }
    None
}

fn parse_relative(tokens: &[&str], now: &ZonedDateTime) -> Option<ZonedDateTime> {
    let ["in", rest @ ..] = tokens else {
        return None;
    };
    let joined: String = rest
        .iter()
        .map(|t| match *t {
            "a" | "an" => "1",
            t => t,
        })
        .collect();
    let digits = joined.chars().take_while(char::is_ascii_digit).count();
    let amount: i64 = joined[..digits].parse().ok()?;
    let span = match &joined[digits..] {
        "m" | "min" | "mins" | "minute" | "minutes" => Span::new().try_minutes(amount),
        "h" | "hr" | "hrs" | "hour" | "hours" => Span::new().try_hours(amount),
        "d" | "day" | "days" => Span::new().try_days(amount),
        "w" | "wk" | "week" | "weeks" => Span::new().try_weeks(amount),
        _ => return None,
    }
    .ok()?;
    if amount == 0 {
        return None;
    }
    now.checked_add(span).ok()
}

enum Day {
    Today,
    Tonight,
    Tomorrow,
    Next(Weekday),
}

fn parse_day(token: &str) -> Option<Day> {
    use Weekday::*;
    Some(match token {
        "today" => Day::Today,
        "tonight" => Day::Tonight,
        "tomorrow" | "tmr" | "tmrw" => Day::Tomorrow,
        "mon" | "monday" => Day::Next(Monday),
        "tue" | "tues" | "tuesday" => Day::Next(Tuesday),
        "wed" | "wednesday" => Day::Next(Wednesday),
        "thu" | "thur" | "thurs" | "thursday" => Day::Next(Thursday),
        "fri" | "friday" => Day::Next(Friday),
        "sat" | "saturday" => Day::Next(Saturday),
        "sun" | "sunday" => Day::Next(Sunday),
        _ => return None,
    })
}

/// Hour and minute. Needs am/pm, a colon, or a named part of the day.
/// "3.30pm" works, but a bare "1.23" stays a version number.
fn parse_time(token: &str) -> Option<(i8, i8)> {
    match token {
        "noon" => return Some((12, 0)),
        "morning" => return Some((9, 0)),
        "afternoon" => return Some((14, 0)),
        "evening" => return Some((18, 0)),
        "night" => return Some((20, 0)),
        _ => {}
    }
    let (clock, pm) = if let Some(c) = token.strip_suffix("pm") {
        (c, Some(true))
    } else if let Some(c) = token.strip_suffix("am") {
        (c, Some(false))
    } else {
        (token, None)
    };
    let separators: &[char] = if pm.is_some() { &[':', '.'] } else { &[':'] };
    let (h, m) = match clock.split_once(separators) {
        Some((h, m)) if m.len() == 2 => (h.parse::<i8>().ok()?, m.parse::<i8>().ok()?),
        None if pm.is_some() => (clock.parse::<i8>().ok()?, 0),
        _ => return None,
    };
    if !(0..60).contains(&m) {
        return None;
    }
    let hour = match pm {
        Some(pm) if (1..=12).contains(&h) => (h % 12) + if pm { 12 } else { 0 },
        None if (0..24).contains(&h) => h,
        _ => return None,
    };
    Some((hour, m))
}

fn parse_day_time(tokens: &[&str], now: &ZonedDateTime) -> Option<ZonedDateTime> {
    let tokens: Vec<&str> = tokens.iter().copied().filter(|t| *t != "at").collect();
    let (day, time) = match tokens.as_slice() {
        [one] => match parse_day(one) {
            Some(day) => (Some(day), None),
            None => (None, Some(parse_time(one)?)),
        },
        [first, rest @ ..] if parse_day(first).is_some() => {
            (parse_day(first), Some(parse_time(&rest.concat())?))
        }
        [.., last] if parse_day(last).is_some() => {
            let time = parse_time(&tokens[..tokens.len() - 1].concat())?;
            (parse_day(last), Some(time))
        }
        many => (None, Some(parse_time(&many.concat())?)),
    };

    let today = now.date();
    let at = |date: civil::Date, (h, m): (i8, i8)| {
        date.at(h, m, 0, 0)
            .to_zoned_datetime(now.time_zone().clone())
            .ok()
    };
    let result = match (day, time) {
        (None, Some(time)) => {
            let candidate = at(today, time)?;
            if candidate > *now {
                candidate
            } else {
                at(today.tomorrow().ok()?, time)?
            }
        }
        (Some(day), time) => {
            // A day with a time is taken as written, even if already past, so
            // "today 9am" at noon never loses "today" and becomes tomorrow.
            let explicit = time.is_some();
            let time = time.unwrap_or(match day {
                Day::Tonight => (20, 0),
                _ => (DEFAULT_HOUR, 0),
            });
            let date = match day {
                Day::Today | Day::Tonight => today,
                Day::Tomorrow => today.tomorrow().ok()?,
                // "fri 2pm" on Friday morning means today.
                Day::Next(weekday) if today.weekday() == weekday && at(today, time)? > *now => {
                    today
                }
                Day::Next(weekday) => today.nth_weekday(1, weekday).ok()?,
            };
            let result = at(date, time)?;
            if !explicit && result <= *now {
                return None;
            }
            result
        }
        (None, None) => return None,
    };
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thursday 10 Dec 2026, 14:30 London.
    fn now() -> ZonedDateTime {
        "2026-12-10T14:30[Europe/London]".parse().unwrap()
    }

    fn when(input: &str) -> Option<String> {
        parse_when(input, &now()).map(|z| z.strftime("%a %d %H:%M").to_string())
    }

    #[test]
    fn understands_the_documented_phrases() {
        let cases = [
            ("in 30m", Some("Thu 10 15:00")),
            ("in 2 hours", Some("Thu 10 16:30")),
            ("in an hour", Some("Thu 10 15:30")),
            ("3pm", Some("Thu 10 15:00")),
            ("2pm", Some("Fri 11 14:00")),
            ("15:45", Some("Thu 10 15:45")),
            ("tomorrow", Some("Fri 11 09:00")),
            ("tomorrow 9:30am", Some("Fri 11 09:30")),
            ("at 5pm tomorrow", Some("Fri 11 17:00")),
            ("tomorrow morning", Some("Fri 11 09:00")),
            ("tonight", Some("Thu 10 20:00")),
            ("thu", Some("Thu 17 09:00")),
            ("thu 4pm", Some("Thu 10 16:00")),
            ("3.30pm", Some("Thu 10 15:30")),
            ("1.23", None),
            ("in 999999999 hours", None),
            ("mon 2pm", Some("Mon 14 14:00")),
            ("2026-12-24T09:00", Some("Thu 24 09:00")),
            ("today 9am", Some("Thu 10 09:00")),
            ("today", None),
            ("3", None),
            ("in 0m", None),
            ("banana", None),
        ];
        for (input, expected) in cases {
            assert_eq!(when(input).as_deref(), expected, "{input}");
        }
    }

    #[test]
    fn quick_add_takes_the_trailing_time_phrase() {
        let split = |s: &str| {
            let q = split_quick_add(s, &now());
            (q.title, q.at.map(|z| z.strftime("%a %H:%M").to_string()))
        };
        assert_eq!(
            split("Call Sam tomorrow 3pm"),
            ("Call Sam".into(), Some("Fri 15:00".into()))
        );
        assert_eq!(
            split("Ship it in 2h"),
            ("Ship it".into(), Some("Thu 16:30".into()))
        );
        assert_eq!(split("Read chapter 3"), ("Read chapter 3".into(), None));
        assert_eq!(
            split("Bump deps to 1.23"),
            ("Bump deps to 1.23".into(), None)
        );
        assert_eq!(
            split("Call Sam today at 9am"),
            ("Call Sam".into(), Some("Thu 09:00".into())),
            "a past time is not moved to tomorrow"
        );
        assert_eq!(
            split("Review plans for tomorrow in 2h"),
            ("Review plans for tomorrow".into(), Some("Thu 16:30".into()))
        );
        assert_eq!(
            split("tomorrow"),
            ("tomorrow".into(), None),
            "title keeps a word"
        );
        assert_eq!(
            split_quick_add("Call  Sam  at 3pm", &now()).phrase_start,
            Some(11)
        );
    }

    #[test]
    fn describes_times_relative_to_now() {
        let at = |s: &str| s.parse::<ZonedDateTime>().unwrap().timestamp();
        assert_eq!(
            describe(at("2026-12-10T14:55[Europe/London]"), &now()),
            "in 25m"
        );
        assert_eq!(
            describe(at("2026-12-10T14:30:20[Europe/London]"), &now()),
            "in 1m"
        );
        assert_eq!(
            describe(at("2026-12-10T18:00[Europe/London]"), &now()),
            "Today 6pm"
        );
        assert_eq!(
            describe(at("2026-12-11T09:30[Europe/London]"), &now()),
            "Tomorrow 9:30am"
        );
        assert_eq!(
            describe(at("2026-12-14T12:00[Europe/London]"), &now()),
            "Mon 12pm"
        );
        assert_eq!(
            describe(at("2026-12-24T09:00[Europe/London]"), &now()),
            "24 Dec 9am"
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 gillandghaz and Clichat contributors

//! Plan usage (the 5-hour session limit and the weekly limit).
//!
//! `/usage` runs locally inside the CLI: it costs no tokens and doesn't call a
//! model, so it's safe to poll. Between polls, `rate_limit_event`s from the
//! running chat keep the numbers live.

use crate::cli;
use crate::errors::CoreError;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// "Session" (5-hour) or "Week", or the CLI's own label for other windows.
    pub label: String,
    /// 0–100.
    pub percent: f32,
    /// As the CLI words it, e.g. "Dec 15, 11:59pm (Asia/Bangkok)".
    pub resets: String,
    /// When the window resets (Unix seconds), if known.
    pub resets_at: Option<i64>,
}

impl Window {
    /// Seconds until the reset, if known (0 once it has passed).
    pub fn resets_in(&self, now: i64) -> Option<i64> {
        self.resets_at.map(|t| (t - now).max(0))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub windows: Vec<Window>,
}

impl Usage {
    pub fn session(&self) -> Option<&Window> {
        self.windows.iter().find(|w| w.label == "Session")
    }

    pub fn week(&self) -> Option<&Window> {
        self.windows.iter().find(|w| w.label == "Week")
    }

    /// Updates from a live `rate_limit_event` (`unifiedWindows.five_hour.utilization`…).
    pub fn apply_rate_limit(&mut self, info: &serde_json::Value) {
        let Some(windows) = info["unifiedWindows"].as_object() else { return };
        for (key, v) in windows {
            let Some(u) = v["utilization"].as_f64() else { continue };
            let label = match key.as_str() {
                "five_hour" => "Session",
                "seven_day" => "Week",
                _ => continue,
            };
            let percent = (u * 100.0) as f32;
            let at = v["resetsAt"].as_i64().or_else(|| v["resets_at"].as_i64()).filter(|t| *t > 0);
            match self.windows.iter_mut().find(|w| w.label == label) {
                Some(w) => {
                    w.percent = percent;
                    if at.is_some() {
                        w.resets_at = at;
                    }
                }
                None => self.windows.push(Window { label: label.into(), percent, resets: String::new(), resets_at: at }),
            }
        }
    }
}

/// Parses the text `/usage` prints.
pub fn parse(text: &str) -> Usage {
    let mut windows = vec![];
    for line in text.lines().map(str::trim) {
        let Some(rest) = line.strip_prefix("Current ") else { continue };
        let Some((name, tail)) = rest.split_once(':') else { continue };
        let Some(pct) = tail.trim().split('%').next().and_then(|n| n.trim().parse::<f32>().ok()) else { continue };
        let label = match name.trim() {
            "session" => "Session".to_string(),
            n if n.starts_with("week (all") || n == "week" => "Week".to_string(),
            n => {
                let mut c = n.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        };
        let resets = tail.split("resets").nth(1).map(|r| r.trim().to_string()).unwrap_or_default();
        let resets_at = parse_reset(&resets, &jiff::ZonedDateTime::now());
        windows.push(Window { label, percent: pct, resets, resets_at });
    }
    Usage { windows }
}

/// Reads the CLI's reset wording ("Dec 15, 11:59pm (Asia/Bangkok)", "3pm (…)")
/// as a local time. The CLI prints times in the user's own zone, so the zone
/// name is dropped. A time without a date is the next such time.
pub fn parse_reset(text: &str, now: &jiff::ZonedDateTime) -> Option<i64> {
    use jiff::civil::{Date, Time};
    use jiff::fmt::strtime;
    let text = text.split('(').next()?.trim().trim_end_matches(',').trim();
    if text.is_empty() {
        return None;
    }
    let time_of = |t: &str| {
        let mut t = t.trim().to_lowercase().replace(' ', "");
        // The format needs minutes: "9am" → "9:00am".
        if !t.contains(':') && t.len() > 2 {
            t.insert_str(t.len() - 2, ":00");
        }
        strtime::parse("%I:%M%p", &t).ok()?.to_time().ok()
    };
    let tz = now.time_zone().clone();
    let local = |d: Date, t: Time| d.to_datetime(t).to_zoned_datetime(tz.clone()).ok();
    let at = match text.rsplit_once(',') {
        Some((date, time)) => {
            let t = time_of(time)?;
            let year = now.year();
            let d = strtime::parse("%b %d %Y", format!("{} {year}", date.trim())).ok()?.to_date().ok()?;
            let mut at = local(d, t)?;
            // "Jan 2" seen in late December belongs to next year.
            if at.timestamp().as_second() < now.timestamp().as_second() - 2 * 86_400 {
                at = local(d.with().year(year + 1).build().ok()?, t)?;
            }
            at
        }
        None => {
            let t = time_of(text)?;
            let mut at = local(now.date(), t)?;
            if at < *now {
                at = local(now.date().tomorrow().ok()?, t)?;
            }
            at
        }
    };
    Some(at.timestamp().as_second())
}

/// Asks the CLI for current usage. Runs locally; no tokens are used.
pub fn fetch() -> Result<Usage, CoreError> {
    let tmp = std::env::temp_dir();
    let out = cli::run(
        &["-p", "/usage", "--no-session-persistence", "--setting-sources", "", "--strict-mcp-config"],
        Some(&tmp),
        Duration::from_secs(45),
    )?;
    let usage = parse(&out.stdout);
    if usage.windows.is_empty() {
        return Err(CoreError::Unknown(format!("Couldn't read usage: {}{}", out.stdout.trim(), out.stderr.trim())));
    }
    Ok(usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "You are currently using your subscription to power your Claude Code usage\n\n\
        Current session: 24% used · resets Dec 15, 11:59pm (Asia/Bangkok)\n\
        Current week (all models): 61% used · resets Dec 18, 2:59am (Asia/Bangkok)\n\n\
        What's contributing to your usage?\n  79%  Start fresh when you switch tasks";

    #[test]
    fn reads_session_and_week() {
        let u = parse(SAMPLE);
        assert_eq!(u.session().unwrap().percent, 24.0);
        assert_eq!(u.week().unwrap().percent, 61.0);
        assert_eq!(u.session().unwrap().resets, "Dec 15, 11:59pm (Asia/Bangkok)");
        assert_eq!(u.windows.len(), 2, "tips lines must not be read as windows");
    }

    #[test]
    fn reads_reset_times() {
        // A fixed zone, so the test means the same on every machine.
        let tz = jiff::tz::TimeZone::fixed(jiff::tz::offset(7));
        let zoned = |y, mo, d, h, mi| jiff::civil::datetime(y, mo, d, h, mi, 0, 0).to_zoned_datetime(tz.clone()).unwrap();
        let now = zoned(2026, 12, 15, 20, 0);
        let at = |y, mo, d, h, mi| zoned(y, mo, d, h, mi).timestamp().as_second();
        assert_eq!(parse_reset("Dec 15, 11:59pm (Asia/Bangkok)", &now), Some(at(2026, 12, 15, 23, 59)));
        assert_eq!(parse_reset("Jan 2, 9am (Asia/Bangkok)", &now), Some(at(2027, 1, 2, 9, 0)));
        assert_eq!(parse_reset("3pm (Asia/Bangkok)", &now), Some(at(2026, 12, 16, 15, 0)));
        assert_eq!(parse_reset("", &now), None);
    }

    #[test]
    fn live_events_update_percentages() {
        let mut u = parse(SAMPLE);
        u.apply_rate_limit(
            &serde_json::json!({"unifiedWindows":{"five_hour":{"utilization":0.3,"resetsAt":1800000000},"seven_day":{"utilization":0.62}}}),
        );
        assert_eq!(u.session().unwrap().percent, 30.0);
        assert_eq!(u.session().unwrap().resets_at, Some(1_800_000_000));
        assert_eq!(u.week().unwrap().resets, "Dec 18, 2:59am (Asia/Bangkok)");
    }
}

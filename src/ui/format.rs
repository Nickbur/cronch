//! Formatting helpers shared by the UI.
//!
//! Nothing here touches GPUI, so the presentation rules stay unit-testable.

use crate::model::{EnvVar, LastStatus, RunRecord};
use chrono::{DateTime, Local, Utc};

/// Visual weight a status maps to; the theme decides the actual colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

/// `2026-12-08 09:30` in local time.
pub fn fmt_datetime(dt: DateTime<Utc>) -> String {
    dt.with_timezone(&Local)
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

/// `12-08 09:30` in local time.
pub fn fmt_short(dt: DateTime<Utc>) -> String {
    dt.with_timezone(&Local).format("%m-%d %H:%M").to_string()
}

/// `12-08 09:30:42` in local time.
pub fn fmt_stamp(dt: DateTime<Utc>) -> String {
    dt.with_timezone(&Local)
        .format("%m-%d %H:%M:%S")
        .to_string()
}

/// How long a finished run took: "<1s", "42s", "3m 05s" or "2h 07m".
/// Empty for a run still going and for a skipped occurrence (it never ran).
pub fn fmt_duration(r: &RunRecord) -> String {
    let Some(finished) = r.finished_at else {
        return String::new();
    };
    if r.status == Some(LastStatus::Skipped) {
        return String::new();
    }
    match (finished - r.started_at).num_seconds().max(0) {
        0 => "<1s".into(),
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {:02}s", s / 60, s % 60),
        s => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
    }
}

/// The outcome of a run as shown in history: a run without `finished_at` is
/// still running, and runs stored before outcomes existed fall back to the
/// boolean `success`.
pub fn run_status(r: &RunRecord) -> LastStatus {
    match (r.finished_at, r.status) {
        (None, _) => LastStatus::Running,
        (Some(_), Some(s)) => s,
        (Some(_), None) if r.success => LastStatus::Success,
        (Some(_), None) => LastStatus::Failed,
    }
}

pub fn status_tone(status: LastStatus) -> Tone {
    match status {
        LastStatus::Success => Tone::Success,
        LastStatus::Running => Tone::Accent,
        LastStatus::Failed => Tone::Danger,
        LastStatus::TimedOut | LastStatus::Cancelled => Tone::Warning,
        LastStatus::Skipped | LastStatus::Expired => Tone::Warning,
        LastStatus::Never => Tone::Neutral,
    }
}

/// A status as people read it. `TimedOut` would otherwise show up glued
/// together, and a chip is not an identifier.
pub fn status_word(status: LastStatus) -> &'static str {
    match status {
        LastStatus::Never => "Not run yet",
        LastStatus::Running => "Running",
        LastStatus::Success => "Success",
        LastStatus::Failed => "Failed",
        LastStatus::Skipped => "Skipped",
        LastStatus::Expired => "Expired",
        LastStatus::TimedOut => "Timed out",
        LastStatus::Cancelled => "Cancelled",
    }
}

/// `in 2h 05m`, `due now`, or `Not scheduled` when nothing is armed (a
/// one-time rule that already ran or expired). Negative gaps read as `due now`.
pub fn fmt_until(next: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(next) = next else {
        return "Not scheduled".into();
    };
    let secs = (next - now).num_seconds();
    if secs <= 0 {
        return "due now".into();
    }
    if secs < 60 {
        return format!("in {secs}s");
    }
    if secs < 3600 {
        return format!("in {}m", secs / 60);
    }
    if secs < 86_400 {
        return format!("in {}h {:02}m", secs / 3600, secs % 3600 / 60);
    }
    format!("in {}d {}h", secs / 86_400, secs % 86_400 / 3600)
}

/// `n` with the noun that fits it: "1 rule", "3 rules", "0 rules".
pub fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A keyboard shortcut the way the platform spells it: Cmd on macOS, Ctrl on
/// Windows. The key bindings themselves are registered in `app.rs`.
pub fn shortcut(key: &str) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    format!("{modifier}+{key}")
}

/// Where Cronch's icon lives, in the platform's own word: the menu bar on
/// macOS, the tray on Windows.
pub fn tray_area() -> &'static str {
    if cfg!(target_os = "macos") {
        "menu bar"
    } else {
        "tray"
    }
}

/// The example in the empty Command field, in the platform's own terms.
pub fn command_example() -> &'static str {
    if cfg!(windows) {
        "e.g. robocopy C:\\work D:\\backup /MIR"
    } else {
        "e.g. rsync -a ~/work/ /Volumes/Backup/work/"
    }
}

/// The example in the empty path field of a custom shell.
pub fn shell_path_example() -> &'static str {
    if cfg!(windows) {
        "C:\\Tools\\myshell.exe"
    } else {
        "/usr/local/bin/myshell"
    }
}

/// Parse the editor's `KEY=VALUE` block. Blank lines and lines without `=`
/// are ignored, matching the previous UI's behaviour.
pub fn parse_env(text: &str) -> Vec<EnvVar> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let (k, v) = line.split_once('=')?;
            let key = k.trim();
            if key.is_empty() {
                return None;
            }
            Some(EnvVar {
                key: key.to_string(),
                value: v.to_string(),
            })
        })
        .collect()
}

pub fn env_to_text(env: &[EnvVar]) -> String {
    env.iter()
        .map(|e| format!("{}={}", e.key, e.value))
        .collect::<Vec<_>>()
        .join("\n")
}

/// How much of a captured stream is painted. The executor keeps up to 256 KB
/// per stream; laying out all of it on every frame would make a chatty job
/// freeze the window, and 64 KB is far more than a person reads in a log view.
pub const OUTPUT_DISPLAY_CAP: usize = 64 * 1024;

/// A captured stream as shown in the window. The full text is still copied
/// verbatim by the Copy button.
pub fn display_output(text: &str) -> std::borrow::Cow<'_, str> {
    if text.len() <= OUTPUT_DISPLAY_CAP {
        return std::borrow::Cow::Borrowed(text);
    }
    let end = text.floor_char_boundary(OUTPUT_DISPLAY_CAP);
    std::borrow::Cow::Owned(format!(
        "{}\n[display truncated at {} KB; Copy keeps the whole output]",
        &text[..end],
        OUTPUT_DISPLAY_CAP / 1024
    ))
}

/// Seconds as the largest whole unit, for the interval editor.
pub fn secs_to_value_unit(secs: i64) -> (i64, usize) {
    if secs > 0 && secs % 86_400 == 0 {
        (secs / 86_400, 3)
    } else if secs > 0 && secs % 3600 == 0 {
        (secs / 3600, 2)
    } else if secs > 0 && secs % 60 == 0 {
        (secs / 60, 1)
    } else {
        (secs, 0)
    }
}

/// Parse a non-negative whole number typed into a text field. An empty field
/// is reported with `what`, so the message points at the offending field.
pub fn parse_count(text: &str, what: &str) -> Result<i64, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("{what} must not be empty"));
    }
    text.parse::<i64>()
        .map_err(|_| format!("{what} must be a whole number"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::default_timeout_secs;
    use chrono::{Duration, TimeZone};

    fn run(secs: Option<i64>, status: Option<LastStatus>) -> RunRecord {
        let started = Utc::now();
        RunRecord {
            id: 1,
            started_at: started,
            finished_at: secs.map(|s| started + Duration::seconds(s)),
            exit_code: None,
            success: false,
            status,
            stdout: String::new(),
            stderr: String::new(),
            trigger: "schedule".into(),
        }
    }

    #[test]
    fn run_duration_is_short_and_readable() {
        let done = Some(LastStatus::Success);
        assert_eq!(fmt_duration(&run(Some(0), done)), "<1s");
        assert_eq!(fmt_duration(&run(Some(42), done)), "42s");
        assert_eq!(fmt_duration(&run(Some(185), done)), "3m 05s");
        assert_eq!(fmt_duration(&run(Some(7620), done)), "2h 07m");
        assert_eq!(
            fmt_duration(&run(Some(-5), done)),
            "<1s",
            "clock moved back"
        );
        assert_eq!(fmt_duration(&run(None, None)), "", "still going");
        assert_eq!(
            fmt_duration(&run(Some(0), Some(LastStatus::Skipped))),
            "",
            "a skipped occurrence never ran"
        );
    }

    #[test]
    fn status_falls_back_to_success_flag() {
        let mut r = run(Some(1), None);
        r.success = true;
        assert_eq!(run_status(&r), LastStatus::Success);
        r.success = false;
        assert_eq!(run_status(&r), LastStatus::Failed);
        assert_eq!(run_status(&run(None, None)), LastStatus::Running);
        assert_eq!(
            run_status(&run(Some(1), Some(LastStatus::TimedOut))),
            LastStatus::TimedOut
        );
    }

    #[test]
    fn tones_separate_failures_from_running() {
        assert_eq!(status_tone(LastStatus::Success), Tone::Success);
        assert_eq!(status_tone(LastStatus::Running), Tone::Accent);
        assert_eq!(status_tone(LastStatus::Failed), Tone::Danger);
        assert_eq!(status_tone(LastStatus::TimedOut), Tone::Warning);
        assert_eq!(status_tone(LastStatus::Cancelled), Tone::Warning);
        assert_eq!(status_tone(LastStatus::Never), Tone::Neutral);
    }

    #[test]
    fn env_roundtrips_and_skips_junk() {
        let text = "A=1\n\n broken line\nB=x=y\nEMPTY=\n";
        let env = parse_env(text);
        assert_eq!(env.len(), 3);
        assert_eq!(env[0].key, "A");
        assert_eq!(env[0].value, "1");
        assert_eq!(env[1].value, "x=y", "only the first '=' splits");
        assert_eq!(env[2].value, "");
        assert_eq!(env_to_text(&env), "A=1\nB=x=y\nEMPTY=");
        assert!(parse_env("   \n\n").is_empty());
    }

    #[test]
    fn interval_units_pick_the_largest_whole_unit() {
        assert_eq!(secs_to_value_unit(90), (90, 0));
        assert_eq!(secs_to_value_unit(120), (2, 1));
        assert_eq!(secs_to_value_unit(7200), (2, 2));
        assert_eq!(secs_to_value_unit(172_800), (2, 3));
        assert_eq!(secs_to_value_unit(0), (0, 0));
        assert_eq!(secs_to_value_unit(-60), (-60, 0));
    }

    #[test]
    fn count_parsing_points_at_the_field() {
        assert_eq!(parse_count(" 30 ", "Retention").unwrap(), 30);
        assert_eq!(
            parse_count("", "Timeout").unwrap_err(),
            "Timeout must not be empty"
        );
        assert_eq!(
            parse_count("ten", "Timeout").unwrap_err(),
            "Timeout must be a whole number"
        );
    }

    #[test]
    fn until_is_compact_and_never_negative() {
        let now = Utc.with_ymd_and_hms(2026, 12, 8, 12, 0, 0).unwrap();
        assert_eq!(fmt_until(None, now), "Not scheduled");
        assert_eq!(fmt_until(Some(now - Duration::seconds(1)), now), "due now");
        assert_eq!(fmt_until(Some(now + Duration::seconds(30)), now), "in 30s");
        assert_eq!(fmt_until(Some(now + Duration::minutes(5)), now), "in 5m");
        assert_eq!(
            fmt_until(Some(now + Duration::minutes(125)), now),
            "in 2h 05m"
        );
        assert_eq!(fmt_until(Some(now + Duration::days(2)), now), "in 2d 0h");
    }

    #[test]
    fn status_words_are_human_readable() {
        assert_eq!(status_word(LastStatus::Success), "Success");
        assert_eq!(status_word(LastStatus::TimedOut), "Timed out");
        assert_eq!(status_word(LastStatus::Cancelled), "Cancelled");
        assert_eq!(status_word(LastStatus::Running), "Running");
        assert_eq!(status_word(LastStatus::Never), "Not run yet");
    }

    #[test]
    fn counts_pick_the_singular_only_for_one() {
        assert_eq!(counted(1, "rule", "rules"), "1 rule");
        assert_eq!(counted(0, "rule", "rules"), "0 rules");
        assert_eq!(counted(12, "day", "days"), "12 days");
    }

    #[test]
    fn shortcuts_use_the_platform_modifier() {
        let expected = if cfg!(target_os = "macos") {
            "Cmd+N"
        } else {
            "Ctrl+N"
        };
        assert_eq!(shortcut("N"), expected);
    }

    #[test]
    fn the_icon_lives_where_the_platform_says() {
        let expected = if cfg!(target_os = "macos") {
            "menu bar"
        } else {
            "tray"
        };
        assert_eq!(tray_area(), expected);
    }

    #[test]
    fn examples_use_the_platform_paths() {
        for example in [command_example(), shell_path_example()] {
            assert_eq!(
                example.contains(":\\"),
                cfg!(windows),
                "a drive letter belongs in Windows examples only: {example}"
            );
        }
    }

    #[test]
    fn dates_are_local_and_compact() {
        let at = Utc.with_ymd_and_hms(2026, 12, 8, 9, 30, 42).unwrap();
        let local = at.with_timezone(&Local);
        assert_eq!(fmt_datetime(at), local.format("%Y-%m-%d %H:%M").to_string());
        assert_eq!(fmt_short(at), local.format("%m-%d %H:%M").to_string());
        assert_eq!(fmt_stamp(at), local.format("%m-%d %H:%M:%S").to_string());
        assert_eq!(fmt_short(at).len(), "12-08 09:30".len());
    }

    #[test]
    fn huge_output_is_clipped_for_display_only() {
        assert_eq!(display_output("hello"), "hello");
        assert_eq!(display_output(""), "");

        let long = format!("{}é{}", "a".repeat(OUTPUT_DISPLAY_CAP - 1), "b".repeat(10));
        let shown = display_output(&long);
        assert!(shown.contains("display truncated"));
        assert!(shown.ends_with("Copy keeps the whole output]"));
        assert!(
            shown.contains("\n[display truncated at 64 KB;"),
            "the marker starts its own line"
        );
        assert!(
            !shown.contains('é'),
            "the clip must land on a character boundary, not split one"
        );
        assert!(
            shown.len() < OUTPUT_DISPLAY_CAP + 200,
            "only the marker is added past the cap"
        );
    }

    #[test]
    fn default_timeout_is_still_five_minutes() {
        assert_eq!(default_timeout_secs(), 300);
    }
}

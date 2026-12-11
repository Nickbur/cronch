//! The rule editor's draft state and the conversion to and from [`Rule`].
//!
//! The draft holds exactly what the user sees in the form. Converting it is a
//! pure function, so every validation rule is unit-tested without a window.

use crate::model::{
    EnvVar, MAX_TIMEOUT_SECS, NotifyPolicy, OverlapPolicy, Rule, Schedule, ShellKind,
    parse_arg_template,
};
use crate::shell::ShellCatalog;
use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use uuid::Uuid;

use super::format::{env_to_text, parse_count, parse_env, secs_to_value_unit};

/// Date/time format of the editor's "Once" field (local time).
pub const ONCE_FORMAT: &str = "%Y-%m-%d %H:%M";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleMode {
    Interval,
    Cron,
    Once,
}

impl ScheduleMode {
    pub fn label(self) -> &'static str {
        match self {
            ScheduleMode::Interval => "Interval",
            ScheduleMode::Cron => "Cron",
            ScheduleMode::Once => "Once",
        }
    }

    pub const ALL: [ScheduleMode; 3] = [
        ScheduleMode::Interval,
        ScheduleMode::Cron,
        ScheduleMode::Once,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntervalUnit {
    Seconds,
    Minutes,
    Hours,
    Days,
}

impl IntervalUnit {
    pub fn label(self) -> &'static str {
        match self {
            IntervalUnit::Seconds => "seconds",
            IntervalUnit::Minutes => "minutes",
            IntervalUnit::Hours => "hours",
            IntervalUnit::Days => "days",
        }
    }

    pub fn multiplier(self) -> i64 {
        match self {
            IntervalUnit::Seconds => 1,
            IntervalUnit::Minutes => 60,
            IntervalUnit::Hours => 3600,
            IntervalUnit::Days => 86_400,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => IntervalUnit::Minutes,
            2 => IntervalUnit::Hours,
            3 => IntervalUnit::Days,
            _ => IntervalUnit::Seconds,
        }
    }

    pub const ALL: [IntervalUnit; 4] = [
        IntervalUnit::Seconds,
        IntervalUnit::Minutes,
        IntervalUnit::Hours,
        IntervalUnit::Days,
    ];
}

/// One entry of the shell picker: what the user reads and what gets saved.
#[derive(Clone, Debug, PartialEq)]
pub struct ShellOption {
    pub label: String,
    pub choice: ShellChoice,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShellChoice {
    /// A shell auto-detected on this machine, referenced by catalog key.
    Detected(String),
    Custom {
        path: String,
        arg_template: String,
    },
    /// Run the command directly, without a shell.
    Direct,
}

impl ShellChoice {
    pub fn is_custom(&self) -> bool {
        matches!(self, ShellChoice::Custom { .. })
    }
}

/// The editor's shell choices: detected shells, then (when editing a rule
/// whose shell is not on this machine) that shell so saving keeps it, then
/// Custom and Direct.
pub fn shell_options(catalog: &ShellCatalog, missing: Option<&str>) -> Vec<ShellOption> {
    let mut options: Vec<ShellOption> = catalog
        .shells
        .iter()
        .map(|s| ShellOption {
            label: s.label.clone(),
            choice: ShellChoice::Detected(s.key.clone()),
        })
        .collect();
    if let Some(key) = missing {
        options.push(ShellOption {
            label: format!("{key} (not found on this machine)"),
            choice: ShellChoice::Detected(key.to_string()),
        });
    }
    options.push(ShellOption {
        label: "Custom...".into(),
        choice: ShellChoice::Custom {
            path: String::new(),
            arg_template: "-c {cmd}".into(),
        },
    });
    options.push(ShellOption {
        label: "Direct (no shell)".into(),
        choice: ShellChoice::Direct,
    });
    options
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScheduleDraft {
    pub mode: ScheduleMode,
    pub interval_value: String,
    pub interval_unit: IntervalUnit,
    pub cron: String,
    pub once: String,
}

impl Default for ScheduleDraft {
    fn default() -> Self {
        Self {
            mode: ScheduleMode::Interval,
            interval_value: "5".into(),
            interval_unit: IntervalUnit::Minutes,
            cron: "0 9 * * *".into(),
            once: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct EditorDraft {
    /// `None` while creating a rule.
    pub id: Option<Uuid>,
    pub name: String,
    pub enabled: bool,
    pub command: String,
    pub shell: ShellChoice,
    pub schedule: ScheduleDraft,
    pub catch_up: bool,
    pub overlap: OverlapPolicy,
    pub notify: NotifyPolicy,
    /// Seconds as typed; validated when saving.
    pub timeout: String,
    pub working_dir: String,
    pub env: String,
}

impl EditorDraft {
    /// A blank draft with the same defaults the old editor used.
    pub fn new(catalog: &ShellCatalog) -> Self {
        let shell = catalog
            .shells
            .first()
            .map(|s| ShellChoice::Detected(s.key.clone()))
            .unwrap_or(ShellChoice::Direct);
        Self {
            id: None,
            name: String::new(),
            enabled: true,
            command: String::new(),
            shell,
            schedule: ScheduleDraft::default(),
            catch_up: true,
            overlap: OverlapPolicy::Skip,
            notify: NotifyPolicy::OnFailure,
            timeout: crate::model::default_timeout_secs().to_string(),
            working_dir: String::new(),
            env: String::new(),
        }
    }

    /// Fill the form from a saved rule, keeping a shell that is missing on
    /// this machine selectable so an unrelated edit cannot switch it.
    pub fn from_rule(rule: &Rule, catalog: &ShellCatalog) -> Self {
        let shell = match &rule.shell {
            ShellKind::Detected { key } => ShellChoice::Detected(key.clone()),
            ShellKind::Custom { path, arg_template } => ShellChoice::Custom {
                path: path.clone(),
                arg_template: arg_template.clone(),
            },
            ShellKind::Direct => ShellChoice::Direct,
        };
        let schedule = match &rule.schedule {
            Schedule::Interval { seconds } => {
                let (value, unit) = secs_to_value_unit(*seconds);
                ScheduleDraft {
                    mode: ScheduleMode::Interval,
                    interval_value: value.to_string(),
                    interval_unit: IntervalUnit::from_index(unit),
                    cron: "0 9 * * *".into(),
                    once: String::new(),
                }
            }
            Schedule::Cron { expr } => ScheduleDraft {
                mode: ScheduleMode::Cron,
                cron: expr.clone(),
                ..ScheduleDraft::default()
            },
            Schedule::Once { at } => ScheduleDraft {
                mode: ScheduleMode::Once,
                once: at.with_timezone(&Local).format(ONCE_FORMAT).to_string(),
                ..ScheduleDraft::default()
            },
        };
        let _ = catalog;
        Self {
            id: Some(rule.id),
            name: rule.name.clone(),
            enabled: rule.enabled,
            command: rule.command.clone(),
            shell,
            schedule,
            catch_up: rule.catch_up,
            overlap: rule.overlap,
            notify: rule.notify,
            timeout: rule.timeout_secs.to_string(),
            working_dir: rule.working_dir.clone().unwrap_or_default(),
            env: env_to_text(&rule.env),
        }
    }

    /// The shell to save. Custom fields live in [`ShellChoice::Custom`], which
    /// the form updates as the user types.
    pub fn build_shell(&self) -> Result<ShellKind, String> {
        match &self.shell {
            ShellChoice::Detected(key) => Ok(ShellKind::Detected { key: key.clone() }),
            ShellChoice::Direct => Ok(ShellKind::Direct),
            ShellChoice::Custom { path, arg_template } => {
                if path.trim().is_empty() {
                    return Err("Custom shell path must not be empty".into());
                }
                let words = parse_arg_template(arg_template)?;
                if !words
                    .iter()
                    .any(|w| w.contains(crate::model::CMD_PLACEHOLDER))
                {
                    return Err("Custom argument template must contain {cmd}".into());
                }
                Ok(ShellKind::Custom {
                    path: path.trim().to_string(),
                    arg_template: arg_template.clone(),
                })
            }
        }
    }

    pub fn build_schedule(&self) -> Result<Schedule, String> {
        match self.schedule.mode {
            ScheduleMode::Interval => {
                let value = parse_count(&self.schedule.interval_value, "Interval")?;
                if value < 1 {
                    return Err("Interval must be at least 1 second".into());
                }
                let seconds = value
                    .checked_mul(self.schedule.interval_unit.multiplier())
                    .ok_or_else(|| "Interval is too large".to_string())?;
                let schedule = Schedule::Interval { seconds };
                schedule.validate()?;
                Ok(schedule)
            }
            ScheduleMode::Cron => {
                let schedule = Schedule::Cron {
                    expr: self.schedule.cron.trim().to_string(),
                };
                schedule.validate()?;
                Ok(schedule)
            }
            ScheduleMode::Once => {
                let naive = NaiveDateTime::parse_from_str(self.schedule.once.trim(), ONCE_FORMAT)
                    .map_err(|_| {
                    "Once time must be in the form YYYY-MM-DD HH:MM".to_string()
                })?;
                let local = Local
                    .from_local_datetime(&naive)
                    .single()
                    .ok_or_else(|| "Ambiguous or invalid local time".to_string())?;
                Ok(Schedule::Once {
                    at: local.with_timezone(&Utc),
                })
            }
        }
    }

    pub fn timeout_secs(&self) -> Result<i64, String> {
        let secs = parse_count(&self.timeout, "Timeout")?;
        if secs < 0 {
            return Err("Timeout must be 0 (no limit) or a positive number of seconds".into());
        }
        if secs > MAX_TIMEOUT_SECS {
            return Err("Timeout must be at most 7 days (604800 seconds)".into());
        }
        Ok(secs)
    }

    pub fn env_vars(&self) -> Vec<EnvVar> {
        parse_env(&self.env)
    }

    /// Turn the draft into a rule, preserving the stored identity and runtime
    /// state of `existing` when editing.
    ///
    /// A one-time schedule must be in the future unless it is the unchanged
    /// time of an existing rule (renaming one that already ran keeps its
    /// stored instant exactly).
    pub fn to_rule(&self, existing: Option<&Rule>, now: DateTime<Utc>) -> Result<Rule, String> {
        let schedule = self.build_schedule()?;
        let schedule = match (&schedule, existing.map(|r| &r.schedule)) {
            (Schedule::Once { at }, Some(old @ Schedule::Once { at: old_at }))
                if at.with_timezone(&Local).format(ONCE_FORMAT).to_string()
                    == old_at.with_timezone(&Local).format(ONCE_FORMAT).to_string() =>
            {
                old.clone()
            }
            (Schedule::Once { at }, _) if *at <= now => {
                return Err("Once time must be in the future".into());
            }
            _ => schedule,
        };

        let mut rule = existing.cloned().unwrap_or_else(|| {
            Rule::new(
                String::new(),
                String::new(),
                ShellKind::Direct,
                Schedule::Interval { seconds: 1 },
            )
        });
        rule.name = self.name.trim().to_string();
        rule.enabled = self.enabled;
        rule.command = self.command.trim().to_string();
        rule.shell = self.build_shell()?;
        rule.schedule = schedule;
        rule.catch_up = self.catch_up;
        rule.overlap = self.overlap;
        rule.notify = self.notify;
        let wd = self.working_dir.trim();
        rule.working_dir = if wd.is_empty() {
            None
        } else {
            Some(wd.to_string())
        };
        rule.env = self.env_vars();
        rule.timeout_secs = self.timeout_secs()?;
        rule.validate()?;
        Ok(rule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LastStatus;
    use chrono::Duration;

    fn catalog() -> ShellCatalog {
        ShellCatalog { shells: Vec::new() }
    }

    fn draft() -> EditorDraft {
        let mut d = EditorDraft::new(&catalog());
        d.name = "Nightly backup".into();
        d.command = "robocopy C:\\work D:\\backup /MIR".into();
        d
    }

    fn saved(d: &EditorDraft) -> Rule {
        d.to_rule(None, Utc::now()).expect("draft should be valid")
    }

    #[test]
    fn new_draft_is_valid_and_direct_without_shells() {
        let d = draft();
        assert_eq!(d.shell, ShellChoice::Direct);
        assert_eq!(d.schedule.mode, ScheduleMode::Interval);
        assert_eq!(d.schedule.interval_value, "5");
        assert_eq!(d.schedule.interval_unit, IntervalUnit::Minutes);
        assert_eq!(d.timeout, "300");
        let rule = saved(&d);
        assert_eq!(rule.name, "Nightly backup");
        assert_eq!(rule.schedule, Schedule::Interval { seconds: 300 });
        assert_eq!(rule.timeout_secs, 300);
        assert_eq!(rule.notify, NotifyPolicy::OnFailure);
        assert!(rule.enabled);
    }

    #[test]
    fn interval_units_multiply() {
        let mut d = draft();
        d.schedule.interval_value = "2".into();
        d.schedule.interval_unit = IntervalUnit::Hours;
        assert_eq!(saved(&d).schedule, Schedule::Interval { seconds: 7200 });
    }

    #[test]
    fn interval_rejects_zero_and_junk() {
        let mut d = draft();
        d.schedule.interval_value = "0".into();
        assert_eq!(
            d.to_rule(None, Utc::now()).unwrap_err(),
            "Interval must be at least 1 second"
        );
        d.schedule.interval_value = "soon".into();
        assert_eq!(
            d.to_rule(None, Utc::now()).unwrap_err(),
            "Interval must be a whole number"
        );
    }

    #[test]
    fn cron_draft_is_validated() {
        let mut d = draft();
        d.schedule.mode = ScheduleMode::Cron;
        d.schedule.cron = "0 9 * * 1-5".into();
        assert_eq!(
            saved(&d).schedule,
            Schedule::Cron {
                expr: "0 9 * * 1-5".into()
            }
        );
        d.schedule.cron = "nonsense".into();
        assert!(
            d.to_rule(None, Utc::now())
                .unwrap_err()
                .starts_with("Invalid cron expression")
        );
    }

    #[test]
    fn once_requires_a_future_local_time() {
        let mut d = draft();
        d.schedule.mode = ScheduleMode::Once;
        d.schedule.once = "2030-01-01 09:00".into();
        assert!(matches!(saved(&d).schedule, Schedule::Once { .. }));

        d.schedule.once = "2020-01-01 09:00".into();
        assert_eq!(
            d.to_rule(None, Utc::now()).unwrap_err(),
            "Once time must be in the future"
        );

        d.schedule.once = "tomorrow".into();
        assert_eq!(
            d.to_rule(None, Utc::now()).unwrap_err(),
            "Once time must be in the form YYYY-MM-DD HH:MM"
        );
    }

    #[test]
    fn editing_a_ran_once_rule_keeps_its_instant() {
        let mut d = draft();
        d.schedule.mode = ScheduleMode::Once;
        d.schedule.once = "2020-01-01 09:00".into();
        let at = Local
            .from_local_datetime(
                &NaiveDateTime::parse_from_str("2020-01-01 09:00", ONCE_FORMAT).unwrap(),
            )
            .single()
            .unwrap()
            .with_timezone(&Utc);
        let mut old = Rule::new(
            "old".into(),
            "cmd".into(),
            ShellKind::Direct,
            Schedule::Once { at },
        );
        old.last_status = LastStatus::Success;
        old.last_run = Some(at + Duration::minutes(1));
        let updated = d
            .to_rule(Some(&old), Utc::now())
            .expect("an unchanged past instant is allowed");
        assert_eq!(updated.schedule, old.schedule);
        assert_eq!(updated.id, old.id);
        assert_eq!(updated.last_status, LastStatus::Success);
    }

    #[test]
    fn timeout_is_bounded() {
        let mut d = draft();
        d.timeout = "0".into();
        assert_eq!(saved(&d).timeout_secs, 0, "0 means no limit");
        d.timeout = "604800".into();
        assert_eq!(saved(&d).timeout_secs, MAX_TIMEOUT_SECS);
        d.timeout = "604801".into();
        assert!(
            d.to_rule(None, Utc::now())
                .unwrap_err()
                .contains("at most 7 days")
        );
        d.timeout = "-1".into();
        assert!(
            d.to_rule(None, Utc::now())
                .unwrap_err()
                .contains("0 (no limit)")
        );
    }

    #[test]
    fn custom_shell_requires_path_and_placeholder() {
        let mut d = draft();
        d.shell = ShellChoice::Custom {
            path: "  ".into(),
            arg_template: "-c {cmd}".into(),
        };
        assert_eq!(
            d.to_rule(None, Utc::now()).unwrap_err(),
            "Custom shell path must not be empty"
        );
        d.shell = ShellChoice::Custom {
            path: "C:\\shell.exe".into(),
            arg_template: "-c".into(),
        };
        assert!(d.to_rule(None, Utc::now()).unwrap_err().contains("{cmd}"));
        d.shell = ShellChoice::Custom {
            path: " C:\\shell.exe ".into(),
            arg_template: "-c {cmd}".into(),
        };
        assert_eq!(
            saved(&d).shell,
            ShellKind::Custom {
                path: "C:\\shell.exe".into(),
                arg_template: "-c {cmd}".into()
            }
        );
    }

    #[test]
    fn env_and_working_dir_are_trimmed_into_the_rule() {
        let mut d = draft();
        d.env = "PATH=C:\\bin\nFOO=bar\n".into();
        d.working_dir = "  C:\\work  ".into();
        let rule = saved(&d);
        assert_eq!(rule.env.len(), 2);
        assert_eq!(rule.env[0].key, "PATH");
        assert_eq!(rule.working_dir.as_deref(), Some("C:\\work"));
        d.working_dir = "   ".into();
        assert_eq!(saved(&d).working_dir, None);
    }

    #[test]
    fn name_and_command_are_required() {
        let mut d = draft();
        d.name = "  ".into();
        assert_eq!(
            d.to_rule(None, Utc::now()).unwrap_err(),
            "Name must not be empty"
        );
        d.name = "ok".into();
        d.command = "".into();
        assert_eq!(
            d.to_rule(None, Utc::now()).unwrap_err(),
            "Command must not be empty"
        );
    }

    #[test]
    fn from_rule_roundtrips_every_field() {
        let mut rule = Rule::new(
            "Nightly".into(),
            "echo hi".into(),
            ShellKind::Detected {
                key: "powershell".into(),
            },
            Schedule::Cron {
                expr: "0 2 * * *".into(),
            },
        );
        rule.catch_up = false;
        rule.overlap = OverlapPolicy::Queue;
        rule.notify = NotifyPolicy::EveryRun;
        rule.timeout_secs = 90;
        rule.working_dir = Some("C:\\work".into());
        rule.env = vec![EnvVar {
            key: "A".into(),
            value: "1".into(),
        }];
        let d = EditorDraft::from_rule(&rule, &catalog());
        let again = d.to_rule(Some(&rule), Utc::now()).unwrap();
        assert_eq!(again.name, rule.name);
        assert_eq!(again.command, rule.command);
        assert_eq!(again.shell, rule.shell);
        assert_eq!(again.schedule, rule.schedule);
        assert_eq!(again.catch_up, rule.catch_up);
        assert_eq!(again.overlap, rule.overlap);
        assert_eq!(again.notify, rule.notify);
        assert_eq!(again.timeout_secs, rule.timeout_secs);
        assert_eq!(again.working_dir, rule.working_dir);
        assert_eq!(again.env, rule.env);
    }

    #[test]
    fn shell_options_end_with_custom_and_direct() {
        let catalog = ShellCatalog {
            shells: vec![crate::shell::ShellInfo {
                key: "cmd".into(),
                label: "Command Prompt".into(),
                path: "cmd.exe".into(),
                arg_template: "/C {cmd}".into(),
            }],
        };
        let options = shell_options(&catalog, Some("zsh"));
        assert_eq!(options.len(), 4);
        assert_eq!(options[0].choice, ShellChoice::Detected("cmd".into()));
        assert_eq!(
            options[1].choice,
            ShellChoice::Detected("zsh".into()),
            "a missing shell stays selectable"
        );
        assert_eq!(options[2].label, "Custom...");
        assert_eq!(options[3].choice, ShellChoice::Direct);
    }
}

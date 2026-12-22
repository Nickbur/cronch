//! Pure UI state: which view is open, how rules are filtered, and the
//! appearance preference. Nothing here touches GPUI, so it is unit-tested.

use crate::model::{Rule, RunRecord, ShellKind};
use crate::scheduler::Fired;
use crate::shell::ShellCatalog;
use crate::storage::RecentRun;
use crate::ui::format::status_word;
use crate::update::Available;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

/// The three top-level workbench views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Rules,
    History,
    Settings,
}

/// Tabs of the rule inspector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorTab {
    #[default]
    Setup,
    Advanced,
    Runs,
}

impl InspectorTab {
    pub const ALL: [InspectorTab; 3] = [
        InspectorTab::Setup,
        InspectorTab::Advanced,
        InspectorTab::Runs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            InspectorTab::Setup => "Setup",
            InspectorTab::Advanced => "Advanced",
            InspectorTab::Runs => "Runs",
        }
    }
}

/// How the app picks light or dark mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppearanceMode {
    #[default]
    System,
    Light,
    Dark,
}

impl AppearanceMode {
    pub const ALL: [AppearanceMode; 3] = [
        AppearanceMode::System,
        AppearanceMode::Light,
        AppearanceMode::Dark,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AppearanceMode::System => "System",
            AppearanceMode::Light => "Light",
            AppearanceMode::Dark => "Dark",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AppearanceMode::System => "system",
            AppearanceMode::Light => "light",
            AppearanceMode::Dark => "dark",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => AppearanceMode::Light,
            "dark" => AppearanceMode::Dark,
            _ => AppearanceMode::System,
        }
    }

    /// Resolve to a concrete light/dark choice.
    pub fn is_dark(self, system_dark: bool) -> bool {
        self.forced_dark().unwrap_or(system_dark)
    }

    /// The choice that overrides the system's, if any.
    pub fn forced_dark(self) -> Option<bool> {
        match self {
            AppearanceMode::System => None,
            AppearanceMode::Light => Some(false),
            AppearanceMode::Dark => Some(true),
        }
    }
}

/// Filter the rule list by a free-text query. Matching is case-insensitive and
/// covers the fields shown in the list, so "cron", a command fragment, or a
/// status word all find the rule.
pub fn filter_rules<'a>(rules: &'a [Rule], query: &str) -> Vec<&'a Rule> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return rules.iter().collect();
    }
    rules
        .iter()
        .filter(|rule| matches_query(rule, &query))
        .collect()
}

fn matches_query(rule: &Rule, query: &str) -> bool {
    rule.name.to_lowercase().contains(query)
        || rule.command.to_lowercase().contains(query)
        || rule.schedule.describe().to_lowercase().contains(query)
        || rule.shell.summary().to_lowercase().contains(query)
        || rule_status_word(rule).to_lowercase().contains(query)
}

/// Whether a rule references a detected shell that is not installed here.
pub fn shell_missing(rule: &Rule, catalog: &ShellCatalog) -> bool {
    matches!(&rule.shell, ShellKind::Detected { key } if catalog.get(key).is_none())
}

/// The short status word shown next to a rule: `Paused` for a rule switched
/// off, otherwise how its last run went.
pub fn rule_status_word(rule: &Rule) -> &'static str {
    if rule.enabled {
        status_word(rule.last_status)
    } else {
        "Paused"
    }
}

/// Content fingerprint of the rule list. The list is only rebuilt when this
/// changes, so scroll position and hover state survive the one-second refresh.
pub fn rules_sig(rules: &[Rule]) -> u64 {
    let mut h = DefaultHasher::new();
    rules.len().hash(&mut h);
    for r in rules {
        r.id.hash(&mut h);
        r.name.hash(&mut h);
        r.enabled.hash(&mut h);
        r.command.hash(&mut h);
        r.shell.summary().hash(&mut h);
        r.schedule.describe().hash(&mut h);
        r.catch_up.hash(&mut h);
        r.overlap.as_str().hash(&mut h);
        r.working_dir.hash(&mut h);
        r.timeout_secs.hash(&mut h);
        r.env.len().hash(&mut h);
        for e in &r.env {
            e.key.hash(&mut h);
            e.value.hash(&mut h);
        }
        r.last_run.map(|t| t.timestamp_millis()).hash(&mut h);
        r.next_run.map(|t| t.timestamp_millis()).hash(&mut h);
        r.last_exit_code.hash(&mut h);
        r.last_status.as_str().hash(&mut h);
    }
    h.finish()
}

/// Content fingerprint of a run list (bodies excluded: they are loaded per run).
pub fn runs_sig(runs: &[RunRecord]) -> u64 {
    let mut h = DefaultHasher::new();
    runs.len().hash(&mut h);
    for r in runs {
        r.id.hash(&mut h);
        r.started_at.timestamp_millis().hash(&mut h);
        r.finished_at.map(|t| t.timestamp_millis()).hash(&mut h);
        r.exit_code.hash(&mut h);
        r.success.hash(&mut h);
        r.status.map(|s| s.as_str()).hash(&mut h);
        r.trigger.hash(&mut h);
    }
    h.finish()
}

/// Content fingerprint of the global history list.
pub fn history_sig(history: &[RecentRun]) -> u64 {
    let mut h = DefaultHasher::new();
    history.len().hash(&mut h);
    for r in history {
        r.rule_id.hash(&mut h);
        r.rule_name.hash(&mut h);
        r.run.id.hash(&mut h);
        r.run.started_at.timestamp_millis().hash(&mut h);
        r.run.finished_at.map(|t| t.timestamp_millis()).hash(&mut h);
        r.run.exit_code.hash(&mut h);
        r.run.success.hash(&mut h);
        r.run.status.map(|s| s.as_str()).hash(&mut h);
    }
    h.finish()
}

/// The result line at the top of Settings: what the last action did, or why it
/// failed. A failure is drawn in the danger colour so it does not read as done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    pub text: String,
    pub error: bool,
}

impl StatusLine {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: false,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: true,
        }
    }
}

/// Where the Updates section of Settings stands.
#[derive(Clone, Debug)]
pub enum UpdateStatus {
    /// Nothing checked from Settings this session.
    Idle,
    Checking,
    UpToDate,
    Available(Box<Available>),
    /// Downloading and verifying this version.
    Downloading(String),
    Failed(String),
}

/// The line under the version in Settings. `found` is what the daily check
/// found last, shown until Check now asks again.
pub fn update_line(status: &UpdateStatus, found: Option<&str>) -> String {
    match status {
        UpdateStatus::Idle => match found {
            Some(version) => format!("Cronch {version} is out. Check now to install it."),
            None => "Check now asks GitHub for the latest version.".into(),
        },
        UpdateStatus::Checking => "Checking for updates...".into(),
        UpdateStatus::UpToDate => "This is the latest version.".into(),
        UpdateStatus::Available(available) => format!("Cronch {} is out.", available.version),
        UpdateStatus::Downloading(version) => format!("Downloading Cronch {version}..."),
        UpdateStatus::Failed(reason) => reason.clone(),
    }
}

/// A transient message shown in the corner of the window.
#[derive(Clone, Debug)]
pub struct Notice {
    pub text: String,
    pub until: Instant,
}

impl Notice {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            until: Instant::now() + Duration::from_secs(4),
        }
    }

    pub fn expired(&self, now: Instant) -> bool {
        now >= self.until
    }
}

/// The notice after Run now, from the engine's answer; `None` when no answer
/// came (the engine was busy or stopping).
pub fn run_now_notice(fired: Option<Fired>) -> &'static str {
    match fired {
        Some(Fired::Started) => "Run started",
        Some(Fired::Queued) => "Queued: it starts when the current run ends",
        Some(Fired::Busy) => "Still running, so this run was skipped",
        Some(Fired::QueueFull) => "A run is already waiting, so this one was skipped",
        Some(Fired::Off) => "This rule is paused: switch Enabled on to run it",
        Some(Fired::Gone) => "This rule was deleted",
        Some(Fired::Error) | None => {
            "Couldn't start the run. cronch.log in the data folder has the details."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LastStatus, Schedule};

    #[test]
    fn run_now_says_what_became_of_the_run() {
        assert_eq!(run_now_notice(Some(Fired::Started)), "Run started");
        assert!(run_now_notice(Some(Fired::Queued)).starts_with("Queued"));
        assert!(run_now_notice(Some(Fired::Busy)).contains("skipped"));
        assert!(run_now_notice(Some(Fired::QueueFull)).contains("already waiting"));
        assert!(run_now_notice(Some(Fired::Off)).contains("switch Enabled on"));
        assert_eq!(run_now_notice(Some(Fired::Gone)), "This rule was deleted");
        assert_eq!(
            run_now_notice(None),
            run_now_notice(Some(Fired::Error)),
            "no answer reads like a run that couldn't start"
        );
    }

    #[test]
    fn status_lines_keep_failures_apart() {
        assert!(!StatusLine::info("Exported 2 rules.").error);
        let failed = StatusLine::error("Couldn't export: access denied.");
        assert!(failed.error);
        assert_eq!(failed.text, "Couldn't export: access denied.");
    }
    use crate::shell::ShellInfo;
    use chrono::Utc;

    fn rule(name: &str, command: &str, shell: ShellKind, schedule: Schedule) -> Rule {
        Rule::new(name.into(), command.into(), shell, schedule)
    }

    fn sample_rules() -> Vec<Rule> {
        let mut nightly = rule(
            "Nightly backup",
            "robocopy C:\\work D:\\backup /MIR",
            ShellKind::Detected {
                key: "powershell".into(),
            },
            Schedule::Cron {
                expr: "0 2 * * *".into(),
            },
        );
        nightly.last_status = LastStatus::Success;

        let mut sync = rule(
            "Sync notes",
            "git pull",
            ShellKind::Detected {
                key: "git-bash".into(),
            },
            Schedule::Interval { seconds: 900 },
        );
        sync.last_status = LastStatus::Failed;

        let once = rule(
            "Rotate logs",
            "logrotate.exe",
            ShellKind::Direct,
            Schedule::Once { at: Utc::now() },
        );
        vec![nightly, sync, once]
    }

    fn catalog() -> ShellCatalog {
        ShellCatalog {
            shells: vec![ShellInfo {
                key: "powershell".into(),
                label: "PowerShell".into(),
                path: "pwsh.exe".into(),
                arg_template: "-Command {cmd}".into(),
            }],
        }
    }

    #[test]
    fn empty_query_keeps_every_rule() {
        let rules = sample_rules();
        assert_eq!(filter_rules(&rules, "").len(), 3);
        assert_eq!(filter_rules(&rules, "   ").len(), 3);
    }

    #[test]
    fn search_matches_the_fields_shown_in_the_list() {
        let rules = sample_rules();
        assert_eq!(filter_rules(&rules, "backup")[0].name, "Nightly backup");
        assert_eq!(filter_rules(&rules, "git pull")[0].name, "Sync notes");
        assert_eq!(filter_rules(&rules, "cron")[0].name, "Nightly backup");
        assert_eq!(
            filter_rules(&rules, "every 15 minutes")[0].name,
            "Sync notes"
        );
        assert_eq!(filter_rules(&rules, "failed")[0].name, "Sync notes");
        assert_eq!(filter_rules(&rules, "direct")[0].name, "Rotate logs");

        let mut paused = sample_rules();
        paused[0].enabled = false;
        assert_eq!(
            filter_rules(&paused, "paused")[0].name,
            "Nightly backup",
            "the word shown for a disabled rule is searchable"
        );
    }

    #[test]
    fn search_is_case_insensitive_and_trims() {
        let rules = sample_rules();
        assert_eq!(filter_rules(&rules, "  NIGHTLY  ").len(), 1);
        assert_eq!(filter_rules(&rules, "ROBOCOPY").len(), 1);
        assert!(filter_rules(&rules, "does not exist").is_empty());
    }

    #[test]
    fn missing_shells_are_reported_but_direct_rules_are_not() {
        let rules = sample_rules();
        let catalog = catalog();
        assert!(!shell_missing(&rules[0], &catalog), "powershell exists");
        assert!(shell_missing(&rules[1], &catalog), "git-bash is absent");
        assert!(!shell_missing(&rules[2], &catalog), "direct has no shell");
    }

    #[test]
    fn the_update_line_says_where_the_check_stands() {
        assert_eq!(
            update_line(&UpdateStatus::Idle, None),
            "Check now asks GitHub for the latest version."
        );
        assert_eq!(
            update_line(&UpdateStatus::Idle, Some("1.2.0")),
            "Cronch 1.2.0 is out. Check now to install it."
        );
        assert_eq!(
            update_line(&UpdateStatus::Downloading("1.2.0".into()), None),
            "Downloading Cronch 1.2.0..."
        );
        assert_eq!(
            update_line(
                &UpdateStatus::Failed("Couldn't check: offline".into()),
                Some("1.2.0")
            ),
            "Couldn't check: offline"
        );
        assert_eq!(
            update_line(&UpdateStatus::UpToDate, Some("1.2.0")),
            "This is the latest version.",
            "a fresh check wins over what the daily check found"
        );
    }

    #[test]
    fn disabled_rules_read_as_paused() {
        let mut rules = sample_rules();
        rules[0].enabled = false;
        assert_eq!(rule_status_word(&rules[0]), "Paused");
        assert_eq!(rule_status_word(&rules[1]), "Failed");
        assert_eq!(rule_status_word(&rules[2]), "Not run yet");
    }

    #[test]
    fn appearance_roundtrips_and_resolves() {
        for mode in AppearanceMode::ALL {
            assert_eq!(AppearanceMode::from_str_lossy(mode.as_str()), mode);
        }
        assert_eq!(
            AppearanceMode::from_str_lossy("something else"),
            AppearanceMode::System
        );
        assert!(AppearanceMode::Dark.is_dark(false));
        assert!(!AppearanceMode::Light.is_dark(true));
        assert!(AppearanceMode::System.is_dark(true));
        assert!(!AppearanceMode::System.is_dark(false));
    }

    #[test]
    fn only_an_explicit_theme_overrides_the_system_window_chrome() {
        assert_eq!(AppearanceMode::System.forced_dark(), None);
        assert_eq!(AppearanceMode::Light.forced_dark(), Some(false));
        assert_eq!(AppearanceMode::Dark.forced_dark(), Some(true));
    }

    #[test]
    fn notices_expire() {
        let notice = Notice::new("saved");
        assert!(!notice.expired(Instant::now()));
        assert!(notice.expired(Instant::now() + Duration::from_secs(5)));
    }

    fn sample_run(id: i64) -> RunRecord {
        RunRecord {
            id,
            started_at: Utc::now(),
            finished_at: None,
            exit_code: None,
            success: false,
            status: None,
            stdout: String::new(),
            stderr: String::new(),
            trigger: "schedule".into(),
        }
    }

    #[test]
    fn rule_signature_tracks_everything_the_list_shows() {
        let rules = sample_rules();
        let sig = rules_sig(&rules);

        let mut renamed = rules.clone();
        renamed[0].name = "Renamed".into();
        assert_ne!(rules_sig(&renamed), sig);

        let mut disabled = rules.clone();
        disabled[1].enabled = false;
        assert_ne!(rules_sig(&disabled), sig);

        let mut edited = rules.clone();
        edited[2].timeout_secs = 42;
        assert_ne!(rules_sig(&edited), sig);

        assert_eq!(rules_sig(&rules.clone()), sig, "same content, same hash");
    }

    #[test]
    fn run_signature_changes_when_a_run_finishes() {
        let runs = vec![sample_run(1)];
        let sig = runs_sig(&runs);
        let mut done = runs.clone();
        done[0].finished_at = Some(Utc::now());
        done[0].status = Some(LastStatus::Success);
        assert_ne!(runs_sig(&done), sig);
        assert_eq!(runs_sig(&runs.clone()), sig, "same content");
    }

    #[test]
    fn history_signature_includes_the_rule_name() {
        let run = sample_run(7);
        let history = vec![RecentRun {
            rule_id: uuid::Uuid::new_v4(),
            rule_name: "alpha".into(),
            run: run.clone(),
        }];
        let sig = history_sig(&history);
        let mut renamed = history.clone();
        renamed[0].rule_name = "beta".into();
        assert_ne!(history_sig(&renamed), sig);
        assert_eq!(history_sig(&history), sig);
    }
}

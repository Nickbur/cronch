//! The GPUI workbench: rules, history and settings in one window.
//!
//! The entity is declared here so every view module can reach its state; each
//! view lives in its own file and adds an `impl Workbench` block.

pub mod app;
pub mod editor;
pub mod format;
pub mod history;
pub mod platform;
pub mod rules;
pub mod settings;
pub mod state;
pub mod theme;
pub mod widgets;
#[cfg(test)]
mod window_tests;

use crate::model::{Rule, RunRecord};
use crate::notify::Notifier;
use crate::scheduler::EngineHandle;
use crate::shell::ShellCatalog;
use crate::storage::{RecentRun, Store};
use crate::update::Install;
use crate::window_frame::Frame;
use chrono::{DateTime, Utc};
use editor::EditorDraft;
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{Entity, FocusHandle};
use state::{AppearanceMode, InspectorTab, Notice, StatusLine, UpdateStatus, View};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

/// The whole window's state. Views read it; listeners mutate it.
pub struct Workbench {
    pub(crate) store: Store,
    pub(crate) engine: EngineHandle,
    pub(crate) catalog: Arc<ShellCatalog>,
    pub(crate) data_dir: PathBuf,

    /// The open top-level view and the inspector tab within Rules.
    pub(crate) view: View,
    pub(crate) tab: InspectorTab,

    /// A snapshot of every rule, refreshed once a second when it changes.
    pub(crate) rules: Vec<Rule>,
    pub(crate) selected: Option<Uuid>,
    /// The selected rule's recent runs (without output bodies) and the run
    /// whose body is loaded into [`Self::selected_run_full`].
    pub(crate) runs: Vec<RunRecord>,
    pub(crate) selected_run: Option<i64>,
    pub(crate) selected_run_full: Option<RunRecord>,

    /// The global history list and its selected run.
    pub(crate) history: Vec<RecentRun>,
    pub(crate) history_selected: Option<i64>,
    pub(crate) history_full: Option<RunRecord>,

    /// `Some` while the inspector is a form; `None` shows the selected rule.
    pub(crate) draft: Option<EditorDraft>,
    pub(crate) edit_error: Option<String>,
    /// The inspector is asking to confirm deleting the selected rule.
    pub(crate) confirm_delete: bool,

    pub(crate) search: Entity<InputState>,
    pub(crate) name: Entity<InputState>,
    pub(crate) command: Entity<TextareaState>,
    pub(crate) cron: Entity<InputState>,
    pub(crate) interval: Entity<InputState>,
    pub(crate) once: Entity<InputState>,
    pub(crate) shell_path: Entity<InputState>,
    pub(crate) shell_args: Entity<InputState>,
    pub(crate) working_dir: Entity<InputState>,
    pub(crate) timeout: Entity<InputState>,
    pub(crate) env: Entity<TextareaState>,
    pub(crate) retention: Entity<InputState>,
    pub(crate) focus_handle: FocusHandle,

    /// Transient status-bar message, pause state and appearance preference.
    pub(crate) notice: Option<Notice>,
    pub(crate) paused: bool,
    pub(crate) appearance: AppearanceMode,
    /// The palette currently applied, to react to system theme changes.
    pub(crate) dark: bool,
    pub(crate) autostart: bool,
    pub(crate) first_run: bool,
    pub(crate) settings_status: Option<StatusLine>,
    pub(crate) notifier: Notifier,
    /// The Settings switch for every rule's notifications.
    pub(crate) notifications: bool,
    /// When the previous session crashed, until the notice is dismissed.
    pub(crate) crash: Option<DateTime<Utc>>,
    /// The Settings switch for the daily update check, how this copy was
    /// installed, what the daily check found and where Check now stands.
    pub(crate) update_auto: bool,
    pub(crate) install: Install,
    pub(crate) update_found: Option<String>,
    pub(crate) update_status: UpdateStatus,

    /// Where the window stands, and whether it isn't written down yet.
    pub(crate) frame: Option<Frame>,
    pub(crate) moved: bool,

    /// Content fingerprints, so a list is only redrawn when it really changed.
    pub(crate) rules_sig: u64,
    pub(crate) runs_sig: u64,
    pub(crate) history_sig: u64,
}

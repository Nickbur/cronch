//! SQLite persistence (single source of truth): rules, run history, settings.

use crate::model::{
    EnvVar, LastStatus, NotifyPolicy, OverlapPolicy, Rule, RunRecord, Schedule, ShellKind,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

/// One row of the global History view: a run and the rule it belongs to.
#[derive(Clone, Debug)]
pub struct RecentRun {
    pub rule_id: Uuid,
    pub rule_name: String,
    pub run: RunRecord,
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS rules (
    id             TEXT PRIMARY KEY,
    name           TEXT NOT NULL,
    enabled        INTEGER NOT NULL,
    command        TEXT NOT NULL,
    shell          TEXT NOT NULL,
    schedule       TEXT NOT NULL,
    catch_up       INTEGER NOT NULL,
    overlap        TEXT NOT NULL,
    working_dir    TEXT,
    env            TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    last_run       TEXT,
    next_run       TEXT,
    last_exit_code INTEGER,
    last_status    TEXT NOT NULL,
    timeout_secs   INTEGER NOT NULL DEFAULT 0,
    notify         TEXT NOT NULL DEFAULT 'OnFailure'
);

CREATE TABLE IF NOT EXISTS runs (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    rule_id     TEXT NOT NULL,
    started_at  TEXT NOT NULL,
    finished_at TEXT,
    exit_code   INTEGER,
    success     INTEGER NOT NULL DEFAULT 0,
    stdout      TEXT NOT NULL DEFAULT '',
    stderr      TEXT NOT NULL DEFAULT '',
    trigger     TEXT NOT NULL,
    status      TEXT,
    FOREIGN KEY (rule_id) REFERENCES rules(id) ON DELETE CASCADE
);

-- A rule's runs, newest first (its Runs tab). It replaces an index without
-- the id, which left runs with the same start time to a sort.
DROP INDEX IF EXISTS idx_runs_rule;
CREATE INDEX IF NOT EXISTS idx_runs_rule_started ON runs(rule_id, started_at DESC, id DESC);
-- A rule's runs in the order they were recorded: the last finished run is
-- read every second (the tray's failure dot) and after every run.
CREATE INDEX IF NOT EXISTS idx_runs_rule_order ON runs(rule_id, id);
-- The global History and retention read runs by start time across rules.
CREATE INDEX IF NOT EXISTS idx_runs_started ON runs(started_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

fn dt_to_str(dt: &DateTime<Utc>) -> String {
    dt.to_rfc3339()
}

fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2")?
        .query_row(params![table, column], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Apply the schema and migrate older databases (add columns added in later
/// versions, with safe defaults).
fn ensure_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)?;
    // Databases created before the per-rule timeout existed lack this column.
    // Their rules always ran without a limit, so they keep 0 (= no limit).
    if !has_column(conn, "rules", "timeout_secs")? {
        conn.execute_batch("ALTER TABLE rules ADD COLUMN timeout_secs INTEGER NOT NULL DEFAULT 0")?;
    }
    // Per-run outcome (Success/Failed/TimedOut/Cancelled). Older rows keep
    // NULL and are shown from their `success` flag.
    if !has_column(conn, "runs", "status")? {
        conn.execute_batch("ALTER TABLE runs ADD COLUMN status TEXT")?;
    }
    // Rules from before notifications existed report their failures, like a
    // new rule does.
    if !has_column(conn, "rules", "notify")? {
        conn.execute_batch(
            "ALTER TABLE rules ADD COLUMN notify TEXT NOT NULL DEFAULT 'OnFailure'",
        )?;
    }
    Ok(())
}

/// A run's outcome as notifications and the tray read it: the recorded
/// status, or the `success` flag for rows from before statuses were stored.
/// Skipped and cancelled runs are neither a success nor a failure.
const OUTCOME_SQL: &str = "COALESCE(status, CASE success WHEN 1 THEN 'Success' ELSE 'Failed' END)";

/// The outcome of rule `?1`'s last finished run before run `?2` that ran to
/// an end (Success, Failed or TimedOut).
fn failed_before_sql() -> String {
    format!(
        "SELECT {OUTCOME_SQL} AS outcome FROM runs
         WHERE rule_id = ?1 AND id < ?2 AND finished_at IS NOT NULL
           AND {OUTCOME_SQL} IN ('Success', 'Failed', 'TimedOut')
         ORDER BY id DESC LIMIT 1"
    )
}

/// The outcome of rule `?1`'s last finished run, skipped occurrences aside.
fn last_outcome_sql() -> String {
    format!(
        "SELECT {OUTCOME_SQL} AS outcome FROM runs
         WHERE rule_id = ?1 AND finished_at IS NOT NULL
           AND {OUTCOME_SQL} IN ('Success', 'Failed', 'TimedOut', 'Cancelled')
         ORDER BY id DESC LIMIT 1"
    )
}

/// Switched-on rules whose last finished run that ran to an end failed.
fn failing_count_sql() -> String {
    format!(
        "SELECT COUNT(*) FROM rules r WHERE r.enabled = 1 AND (
            SELECT {OUTCOME_SQL} FROM runs
            WHERE rule_id = r.id AND finished_at IS NOT NULL
              AND {OUTCOME_SQL} IN ('Success', 'Failed', 'TimedOut')
            ORDER BY id DESC LIMIT 1
         ) IN ('Failed', 'TimedOut')"
    )
}

/// The newest `?2` runs of rule `?1`, without their output.
const RULE_RUNS_SQL: &str =
    "SELECT id, started_at, finished_at, exit_code, success, trigger, status
     FROM runs WHERE rule_id = ?1 ORDER BY started_at DESC, id DESC LIMIT ?2";

/// The newest `?1` runs of every rule, with the rule's name.
const RECENT_RUNS_SQL: &str = "SELECT r.rule_id, COALESCE(rules.name, 'Deleted rule'),
            r.id, r.started_at, r.finished_at, r.exit_code, r.success, r.trigger, r.status
     FROM runs r LEFT JOIN rules ON rules.id = r.rule_id
     ORDER BY r.started_at DESC, r.id DESC LIMIT ?1";

/// Finished runs that started before `?1`.
const PRUNE_SQL: &str = "DELETE FROM runs WHERE started_at < ?1 AND finished_at IS NOT NULL";

fn parse_dt(s: &str) -> Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(s)?.with_timezone(&Utc))
}

fn parse_opt_dt(s: Option<String>) -> Result<Option<DateTime<Utc>>> {
    match s {
        Some(v) => Ok(Some(parse_dt(&v)?)),
        None => Ok(None),
    }
}

/// Raw column values pulled from a `rules` row before typed decoding.
struct RawRule {
    id: String,
    name: String,
    enabled: i64,
    command: String,
    shell: String,
    schedule: String,
    catch_up: i64,
    overlap: String,
    working_dir: Option<String>,
    env: String,
    created_at: String,
    last_run: Option<String>,
    next_run: Option<String>,
    last_exit_code: Option<i64>,
    last_status: String,
    timeout_secs: i64,
    notify: String,
}

impl RawRule {
    fn into_rule(self) -> Result<Rule> {
        let shell: ShellKind = serde_json::from_str(&self.shell).context("decode shell json")?;
        let schedule: Schedule =
            serde_json::from_str(&self.schedule).context("decode schedule json")?;
        let env: Vec<EnvVar> = serde_json::from_str(&self.env).context("decode env json")?;
        Ok(Rule {
            id: Uuid::parse_str(&self.id).context("parse rule uuid")?,
            name: self.name,
            enabled: self.enabled != 0,
            command: self.command,
            shell,
            schedule,
            catch_up: self.catch_up != 0,
            overlap: OverlapPolicy::from_str_lossy(&self.overlap),
            working_dir: self.working_dir.filter(|s| !s.is_empty()),
            env,
            created_at: parse_dt(&self.created_at)?,
            last_run: parse_opt_dt(self.last_run)?,
            next_run: parse_opt_dt(self.next_run)?,
            last_exit_code: self.last_exit_code.map(|v| v as i32),
            last_status: LastStatus::from_str_lossy(&self.last_status),
            timeout_secs: self.timeout_secs,
            notify: NotifyPolicy::from_str_lossy(&self.notify),
        })
    }
}

const RULE_COLUMNS: &str = "id,name,enabled,command,shell,schedule,catch_up,overlap,working_dir,env,created_at,last_run,next_run,last_exit_code,last_status,timeout_secs,notify";

fn map_raw_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawRule> {
    Ok(RawRule {
        id: row.get(0)?,
        name: row.get(1)?,
        enabled: row.get(2)?,
        command: row.get(3)?,
        shell: row.get(4)?,
        schedule: row.get(5)?,
        catch_up: row.get(6)?,
        overlap: row.get(7)?,
        working_dir: row.get(8)?,
        env: row.get(9)?,
        created_at: row.get(10)?,
        last_run: row.get(11)?,
        next_run: row.get(12)?,
        last_exit_code: row.get(13)?,
        last_status: row.get(14)?,
        timeout_secs: row.get(15)?,
        notify: row.get(16)?,
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        let conn = Connection::open(path)
            .with_context(|| format!("open sqlite db at {}", path.display()))?;
        ensure_schema(&conn).context("apply schema")?;
        Ok(Store {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Store> {
        let conn = Connection::open_in_memory()?;
        ensure_schema(&conn)?;
        Ok(Store {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn list_rules(&self) -> Result<Vec<Rule>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!("SELECT {RULE_COLUMNS} FROM rules ORDER BY created_at ASC");
        let mut stmt = conn.prepare(&sql)?;
        let raws: Vec<RawRule> = stmt
            .query_map([], map_raw_rule)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        raws.into_iter().map(RawRule::into_rule).collect()
    }

    pub fn get_rule(&self, id: Uuid) -> Result<Option<Rule>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!("SELECT {RULE_COLUMNS} FROM rules WHERE id = ?1");
        let raw = conn
            .query_row(&sql, params![id.to_string()], map_raw_rule)
            .optional()?;
        match raw {
            Some(r) => Ok(Some(r.into_rule()?)),
            None => Ok(None),
        }
    }

    /// Add a rule, or change what an existing rule is. An existing rule keeps
    /// its runtime state (last and next run, status, exit code): the engine
    /// alone writes it, and a form saved while a run was finishing must not
    /// put an older state back.
    pub fn upsert_rule(&self, rule: &Rule) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO rules (id,name,enabled,command,shell,schedule,catch_up,overlap,working_dir,env,created_at,last_run,next_run,last_exit_code,last_status,timeout_secs,notify)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
             ON CONFLICT(id) DO UPDATE SET
               name=excluded.name, enabled=excluded.enabled, command=excluded.command,
               shell=excluded.shell, schedule=excluded.schedule, catch_up=excluded.catch_up,
               overlap=excluded.overlap, working_dir=excluded.working_dir, env=excluded.env,
               timeout_secs=excluded.timeout_secs, notify=excluded.notify",
            params![
                rule.id.to_string(),
                rule.name,
                rule.enabled as i64,
                rule.command,
                serde_json::to_string(&rule.shell)?,
                serde_json::to_string(&rule.schedule)?,
                rule.catch_up as i64,
                rule.overlap.as_str(),
                rule.working_dir,
                serde_json::to_string(&rule.env)?,
                dt_to_str(&rule.created_at),
                rule.last_run.as_ref().map(dt_to_str),
                rule.next_run.as_ref().map(dt_to_str),
                rule.last_exit_code,
                rule.last_status.as_str(),
                rule.timeout_secs,
                rule.notify.as_str(),
            ],
        )?;
        Ok(())
    }

    /// Whether the rule's last finished run before `run_id` failed (Failed or
    /// TimedOut); `None` when it has no such run, e.g. a new rule or history
    /// pruned away. Skipped and cancelled runs are passed over.
    pub fn failed_before(&self, rule_id: Uuid, run_id: i64) -> Result<Option<bool>> {
        let conn = self.conn.lock().unwrap();
        let outcome: Option<String> = conn
            .query_row(
                &failed_before_sql(),
                params![rule_id.to_string(), run_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(outcome.map(|o| o != LastStatus::Success.as_str()))
    }

    /// How the rule's last finished run went (cancelled ones included, not
    /// skipped occurrences); `None` when it has none, e.g. history pruned away.
    pub fn last_outcome(&self, rule_id: Uuid) -> Result<Option<LastStatus>> {
        let conn = self.conn.lock().unwrap();
        let outcome: Option<String> = conn
            .query_row(&last_outcome_sql(), params![rule_id.to_string()], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(outcome.as_deref().map(LastStatus::from_str_lossy))
    }

    /// How many switched-on rules are failing: their last finished run, not
    /// counting skipped and cancelled ones, failed or timed out. A run in
    /// progress doesn't clear it, so the tray dot stays put while a failing
    /// rule runs again.
    pub fn failing_rule_count(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let n: i64 = conn.query_row(&failing_count_sql(), [], |r| r.get(0))?;
        Ok(n as usize)
    }

    pub fn delete_rule(&self, id: Uuid) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM rules WHERE id = ?1", params![id.to_string()])?;
        Ok(())
    }

    pub fn set_enabled(&self, id: Uuid, enabled: bool) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE rules SET enabled = ?2 WHERE id = ?1",
            params![id.to_string(), enabled as i64],
        )?;
        Ok(())
    }

    pub fn set_next_run(&self, id: Uuid, next: Option<DateTime<Utc>>) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE rules SET next_run = ?2 WHERE id = ?1",
            params![id.to_string(), next.as_ref().map(dt_to_str)],
        )?;
        Ok(())
    }

    pub fn mark_running(&self, id: Uuid, started: DateTime<Utc>) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE rules SET last_run = ?2, last_status = 'Running' WHERE id = ?1",
            params![id.to_string(), dt_to_str(&started)],
        )?;
        Ok(())
    }

    pub fn set_result(&self, id: Uuid, exit_code: Option<i32>, status: LastStatus) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE rules SET last_exit_code = ?2, last_status = ?3 WHERE id = ?1",
            params![id.to_string(), exit_code, status.as_str()],
        )?;
        Ok(())
    }

    pub fn set_status(&self, id: Uuid, status: LastStatus) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE rules SET last_status = ?2 WHERE id = ?1",
            params![id.to_string(), status.as_str()],
        )?;
        Ok(())
    }

    /// Insert a run row in the "started" state; returns its rowid.
    pub fn begin_run(&self, rule_id: Uuid, started: DateTime<Utc>, trigger: &str) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO runs (rule_id, started_at, trigger) VALUES (?1, ?2, ?3)",
            params![rule_id.to_string(), dt_to_str(&started), trigger],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Record an occurrence that did not run: a closed row with status
    /// `Skipped`, starting and finishing at `due`, with the reason in stderr.
    pub fn record_skipped(
        &self,
        rule_id: Uuid,
        due: DateTime<Utc>,
        trigger: &str,
        reason: &str,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let due = dt_to_str(&due);
        conn.execute(
            "INSERT INTO runs (rule_id, started_at, finished_at, success, trigger, status, stderr)
             VALUES (?1, ?2, ?2, 0, ?3, ?4, ?5)",
            params![
                rule_id.to_string(),
                due,
                trigger,
                LastStatus::Skipped.as_str(),
                reason
            ],
        )?;
        Ok(())
    }

    /// Close a run row with its outcome; `success` is derived from `status`.
    pub fn finish_run(
        &self,
        run_id: i64,
        finished: DateTime<Utc>,
        exit_code: Option<i32>,
        status: LastStatus,
        stdout: &str,
        stderr: &str,
    ) -> Result<()> {
        let success = status == LastStatus::Success;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE runs SET finished_at=?2, exit_code=?3, success=?4, status=?5, stdout=?6, stderr=?7 WHERE id=?1",
            params![
                run_id,
                dt_to_str(&finished),
                exit_code,
                success as i64,
                status.as_str(),
                stdout,
                stderr
            ],
        )?;
        Ok(())
    }

    /// List recent runs without stdout/stderr bodies (bounded memory); bodies
    /// are fetched per run via [`Store::get_run`] when shown.
    pub fn list_runs(&self, rule_id: Uuid, limit: i64) -> Result<Vec<RunRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(RULE_RUNS_SQL)?;
        let rows = stmt.query_map(params![rule_id.to_string(), limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, started, finished, exit, success, trigger, status) = r?;
            out.push(RunRecord {
                id,
                started_at: parse_dt(&started)?,
                finished_at: parse_opt_dt(finished)?,
                exit_code: exit.map(|v| v as i32),
                success: success != 0,
                status: status.as_deref().map(LastStatus::from_str_lossy),
                stdout: String::new(),
                stderr: String::new(),
                trigger,
            });
        }
        Ok(out)
    }

    /// Fetch one run record with its captured output bodies.
    pub fn get_run(&self, run_id: i64) -> Result<Option<RunRecord>> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT id, started_at, finished_at, exit_code, success, stdout, stderr, trigger, status
                 FROM runs WHERE id = ?1",
                params![run_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<i64>>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, Option<String>>(8)?,
                    ))
                },
            )
            .optional()?;
        match row {
            Some((id, started, finished, exit, success, stdout, stderr, trigger, status)) => {
                Ok(Some(RunRecord {
                    id,
                    started_at: parse_dt(&started)?,
                    finished_at: parse_opt_dt(finished)?,
                    exit_code: exit.map(|v| v as i32),
                    success: success != 0,
                    status: status.as_deref().map(LastStatus::from_str_lossy),
                    stdout,
                    stderr,
                    trigger,
                }))
            }
            None => Ok(None),
        }
    }

    /// Recent runs across every rule, joined with the rule's name, for the
    /// global History view. Bodies are omitted like [`Store::list_runs`].
    pub fn list_recent_runs(&self, limit: i64) -> Result<Vec<RecentRun>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(RECENT_RUNS_SQL)?;
        let rows = stmt.query_map(params![limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<i64>>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, Option<String>>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (rule_id, rule_name, id, started, finished, exit, success, trigger, status) = r?;
            out.push(RecentRun {
                rule_id: Uuid::parse_str(&rule_id).context("parse run's rule uuid")?,
                rule_name,
                run: RunRecord {
                    id,
                    started_at: parse_dt(&started)?,
                    finished_at: parse_opt_dt(finished)?,
                    exit_code: exit.map(|v| v as i32),
                    success: success != 0,
                    status: status.as_deref().map(LastStatus::from_str_lossy),
                    stdout: String::new(),
                    stderr: String::new(),
                    trigger,
                },
            });
        }
        Ok(out)
    }

    /// Close out runs left in the "started" state by a previous crash/quit and
    /// reset rules stuck as `Running` (nothing can be running at startup).
    pub fn reconcile_orphaned_runs(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let note = "\ncronch: interrupted by shutdown or restart";
        let n = conn.execute(
            "UPDATE runs SET finished_at = ?1, success = 0, status = 'Cancelled', stderr = stderr || ?2
             WHERE finished_at IS NULL",
            params![dt_to_str(&Utc::now()), note],
        )?;
        conn.execute(
            "UPDATE rules SET last_status = 'Cancelled' WHERE last_status = 'Running'",
            [],
        )?;
        Ok(n)
    }

    /// Delete history older than `days` days. If `days <= 0`, keep everything.
    /// A retention so long that its cutoff falls before the representable
    /// range deletes nothing: subtracting it directly would panic, and with
    /// `panic = "abort"` the saved setting would crash every start.
    pub fn prune_history(&self, days: i64) -> Result<usize> {
        if days <= 0 {
            return Ok(0);
        }
        let Some(cutoff) =
            chrono::Duration::try_days(days).and_then(|age| Utc::now().checked_sub_signed(age))
        else {
            return Ok(0);
        };
        let conn = self.conn.lock().unwrap();
        let n = conn.execute(PRUNE_SQL, params![dt_to_str(&cutoff)])?;
        Ok(n)
    }

    pub fn setting_get(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let v = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(v)
    }

    pub fn setting_set(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "my rule".into(),
            "echo hi".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        let got = store.get_rule(rule.id).unwrap().unwrap();
        assert_eq!(got.name, "my rule");
        assert_eq!(got.command, "echo hi");
        assert!(matches!(got.schedule, Schedule::Interval { seconds: 5 }));
        assert_eq!(
            got.timeout_secs,
            crate::model::default_timeout_secs(),
            "timeout must round-trip"
        );
        assert_eq!(got.notify, NotifyPolicy::OnFailure);
        let mut quiet = got.clone();
        quiet.notify = NotifyPolicy::Off;
        store.upsert_rule(&quiet).unwrap();
        assert_eq!(
            store.get_rule(rule.id).unwrap().unwrap().notify,
            NotifyPolicy::Off,
            "notify must round-trip through an update"
        );
        assert_eq!(store.list_rules().unwrap().len(), 1);
        store.delete_rule(rule.id).unwrap();
        assert_eq!(store.list_rules().unwrap().len(), 0);
    }

    #[test]
    fn migrates_old_rules_table_adding_timeout_column() {
        let conn = Connection::open_in_memory().unwrap();
        // Simulate a database created before the timeout column existed.
        conn.execute_batch(
            "CREATE TABLE rules (
                id             TEXT PRIMARY KEY,
                name           TEXT NOT NULL,
                enabled        INTEGER NOT NULL,
                command        TEXT NOT NULL,
                shell          TEXT NOT NULL,
                schedule       TEXT NOT NULL,
                catch_up       INTEGER NOT NULL,
                overlap        TEXT NOT NULL,
                working_dir    TEXT,
                env            TEXT NOT NULL,
                created_at     TEXT NOT NULL,
                last_run       TEXT,
                next_run       TEXT,
                last_exit_code INTEGER,
                last_status    TEXT NOT NULL
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO rules (id,name,enabled,command,shell,schedule,catch_up,overlap,env,created_at,last_status)
             VALUES ('x','r',1,'echo','{}','{}',1,'Skip','[]','2026-01-01T00:00:00Z','Never')",
            [],
        )
        .unwrap();

        ensure_schema(&conn).unwrap();

        let timeout: i64 = conn
            .query_row("SELECT timeout_secs FROM rules WHERE id = 'x'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            timeout, 0,
            "rules from before timeouts existed must keep running without a limit"
        );
        let notify: String = conn
            .query_row("SELECT notify FROM rules WHERE id = 'x'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(notify, "OnFailure", "old rules report their failures");
    }

    #[test]
    fn migrates_old_runs_table_adding_status_column() {
        let conn = Connection::open_in_memory().unwrap();
        // Simulate a database created before per-run outcomes were recorded.
        conn.execute_batch(
            "CREATE TABLE runs (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                rule_id     TEXT NOT NULL,
                started_at  TEXT NOT NULL,
                finished_at TEXT,
                exit_code   INTEGER,
                success     INTEGER NOT NULL DEFAULT 0,
                stdout      TEXT NOT NULL DEFAULT '',
                stderr      TEXT NOT NULL DEFAULT '',
                trigger     TEXT NOT NULL
            );
            CREATE INDEX idx_runs_rule ON runs(rule_id, started_at DESC);
            INSERT INTO runs (rule_id, started_at, finished_at, success, trigger)
            VALUES ('x', '2026-01-01T00:00:00+00:00', '2026-01-01T00:00:01+00:00', 1, 'manual');",
        )
        .unwrap();

        ensure_schema(&conn).unwrap();

        let status: Option<String> = conn
            .query_row("SELECT status FROM runs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, None, "old rows keep a NULL status");
        let indexes: Vec<String> = conn
            .prepare("SELECT name FROM pragma_index_list('runs') ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            indexes,
            [
                "idx_runs_rule_order",
                "idx_runs_rule_started",
                "idx_runs_started"
            ],
            "the index without the id is replaced"
        );
    }

    #[test]
    fn run_history_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        let started = Utc::now();
        let run_id = store.begin_run(rule.id, started, "manual").unwrap();
        store
            .finish_run(run_id, Utc::now(), Some(0), LastStatus::Success, "out", "")
            .unwrap();
        let runs = store.list_runs(rule.id, 10).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].id, run_id);
        assert!(runs[0].success);
        assert_eq!(runs[0].status, Some(LastStatus::Success));
        assert_eq!(runs[0].stdout, "", "list_runs must not carry output bodies");
        let full = store.get_run(run_id).unwrap().unwrap();
        assert_eq!(full.stdout, "out", "full record must carry captured output");
    }

    #[test]
    fn recent_runs_join_rule_names_across_rules() {
        let store = Store::open_in_memory().unwrap();
        let alpha = Rule::new(
            "alpha".into(),
            "echo a".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        let beta = Rule::new(
            "beta".into(),
            "echo b".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&alpha).unwrap();
        store.upsert_rule(&beta).unwrap();
        let run_alpha = store.begin_run(alpha.id, Utc::now(), "manual").unwrap();
        let run_beta = store.begin_run(beta.id, Utc::now(), "schedule").unwrap();

        let recent = store.list_recent_runs(10).unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].run.id, run_beta, "newest run comes first");
        assert_eq!(recent[0].rule_name, "beta");
        assert_eq!(recent[0].run.trigger, "schedule");
        assert_eq!(recent[1].run.id, run_alpha);
        assert_eq!(recent[1].rule_name, "alpha");

        store.delete_rule(alpha.id).unwrap();
        let recent = store.list_recent_runs(10).unwrap();
        assert_eq!(
            recent.len(),
            1,
            "deleting a rule must cascade its run history"
        );
        assert_eq!(recent[0].rule_name, "beta");
    }

    #[test]
    fn run_outcome_is_recorded_per_run() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        let run_id = store.begin_run(rule.id, Utc::now(), "schedule").unwrap();
        store
            .finish_run(run_id, Utc::now(), None, LastStatus::TimedOut, "", "killed")
            .unwrap();
        let run = store.get_run(run_id).unwrap().unwrap();
        assert_eq!(run.status, Some(LastStatus::TimedOut));
        assert!(!run.success, "a timed-out run is not a success");
    }

    fn finished(store: &Store, rule_id: Uuid, status: LastStatus) -> i64 {
        let run_id = store.begin_run(rule_id, Utc::now(), "schedule").unwrap();
        store
            .finish_run(run_id, Utc::now(), None, status, "", "")
            .unwrap();
        run_id
    }

    #[test]
    fn failed_before_reads_the_last_finished_outcome() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        let first = store.begin_run(rule.id, Utc::now(), "schedule").unwrap();
        assert_eq!(store.failed_before(rule.id, first).unwrap(), None);

        finished(&store, rule.id, LastStatus::TimedOut);
        let next = finished(&store, rule.id, LastStatus::Success);
        assert_eq!(
            store.failed_before(rule.id, next).unwrap(),
            Some(true),
            "a timeout counts as a failure"
        );

        store
            .record_skipped(rule.id, Utc::now(), "schedule", "skipped")
            .unwrap();
        finished(&store, rule.id, LastStatus::Cancelled);
        let open = store.begin_run(rule.id, Utc::now(), "schedule").unwrap();
        assert_eq!(
            store.failed_before(rule.id, open).unwrap(),
            Some(false),
            "skipped and cancelled runs are passed over"
        );
    }

    #[test]
    fn failed_before_reads_old_rows_by_their_success_flag() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        let old = finished(&store, rule.id, LastStatus::Failed);
        store
            .conn
            .lock()
            .unwrap()
            .execute("UPDATE runs SET status = NULL WHERE id = ?1", params![old])
            .unwrap();
        let next = store.begin_run(rule.id, Utc::now(), "schedule").unwrap();
        assert_eq!(store.failed_before(rule.id, next).unwrap(), Some(true));
    }

    #[test]
    fn failing_rules_are_switched_on_rules_whose_last_run_failed() {
        let store = Store::open_in_memory().unwrap();
        let rule = |name: &str| {
            let r = Rule::new(
                name.into(),
                "echo".into(),
                ShellKind::Direct,
                Schedule::Interval { seconds: 5 },
            );
            store.upsert_rule(&r).unwrap();
            r
        };
        let failing = rule("failing");
        let recovered = rule("recovered");
        let mut off = rule("off");
        let never = rule("never ran");
        assert_eq!(store.failing_rule_count().unwrap(), 0);

        finished(&store, failing.id, LastStatus::Failed);
        // A failing rule running again still counts until the run finishes.
        store.begin_run(failing.id, Utc::now(), "schedule").unwrap();
        finished(&store, recovered.id, LastStatus::TimedOut);
        finished(&store, recovered.id, LastStatus::Success);
        finished(&store, off.id, LastStatus::Failed);
        off.enabled = false;
        store.upsert_rule(&off).unwrap();
        store
            .record_skipped(never.id, Utc::now(), "schedule", "skipped")
            .unwrap();

        assert_eq!(store.failing_rule_count().unwrap(), 1);
    }

    #[test]
    fn skipped_occurrence_is_a_closed_row() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        let due = Utc::now() - chrono::Duration::minutes(10);
        store
            .record_skipped(rule.id, due, "schedule", "cronch: skipped (why)")
            .unwrap();
        let runs = store.list_runs(rule.id, 10).unwrap();
        assert_eq!(runs.len(), 1);
        let run = store.get_run(runs[0].id).unwrap().unwrap();
        assert_eq!(run.status, Some(LastStatus::Skipped));
        assert_eq!(run.started_at, due);
        assert_eq!(run.finished_at, Some(due), "closed, so retention prunes it");
        assert!(!run.success);
        assert_eq!(run.exit_code, None);
        assert_eq!(run.trigger, "schedule");
        assert_eq!(run.stderr, "cronch: skipped (why)");
    }

    #[test]
    fn reconcile_closes_orphaned_runs_and_status() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        store.mark_running(rule.id, Utc::now()).unwrap();
        let run_id = store.begin_run(rule.id, Utc::now(), "schedule").unwrap();

        let closed = store.reconcile_orphaned_runs().unwrap();
        assert_eq!(closed, 1);

        let run = store.get_run(run_id).unwrap().unwrap();
        assert!(run.finished_at.is_some(), "orphan run must be closed");
        assert!(!run.success);
        assert_eq!(run.status, Some(LastStatus::Cancelled));
        assert!(run.stderr.contains("interrupted"));

        let got = store.get_rule(rule.id).unwrap().unwrap();
        assert_eq!(
            got.last_status,
            LastStatus::Cancelled,
            "stale Running status must reset to Cancelled"
        );
    }

    #[test]
    fn prune_keeps_running_runs() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();

        // A finished run and a still-open run, both started long ago.
        let done = store.begin_run(rule.id, Utc::now(), "manual").unwrap();
        store
            .finish_run(done, Utc::now(), Some(0), LastStatus::Success, "", "")
            .unwrap();
        let running = store.begin_run(rule.id, Utc::now(), "manual").unwrap();
        {
            let conn = store.conn.lock().unwrap();
            let old = (Utc::now() - chrono::Duration::days(10)).to_rfc3339();
            conn.execute("UPDATE runs SET started_at = ?1", params![old])
                .unwrap();
        }

        assert_eq!(
            store.prune_history(i64::MAX).unwrap(),
            0,
            "a retention past the calendar keeps everything instead of panicking"
        );
        assert_eq!(store.prune_history(200_000_000).unwrap(), 0);

        let n = store.prune_history(5).unwrap();
        assert_eq!(n, 1, "only the finished run may be pruned");
        assert!(
            store.get_run(done).unwrap().is_none(),
            "finished run must be pruned"
        );
        assert!(
            store.get_run(running).unwrap().is_some(),
            "an in-flight run must never be pruned"
        );
    }

    /// What SQLite plans for `sql`, one step per line, with every parameter
    /// bound to NULL.
    fn plan(store: &Store, sql: &str) -> String {
        let conn = store.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let nulls = vec![rusqlite::types::Null; stmt.parameter_count()];
        stmt.query_map(rusqlite::params_from_iter(nulls), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn reading_runs_goes_through_an_index_and_never_sorts_the_history() {
        let store = Store::open_in_memory().unwrap();
        for (sql, index) in [
            (failed_before_sql(), "idx_runs_rule_order"),
            (last_outcome_sql(), "idx_runs_rule_order"),
            (failing_count_sql(), "idx_runs_rule_order"),
            (RULE_RUNS_SQL.to_string(), "idx_runs_rule_started"),
            (RECENT_RUNS_SQL.to_string(), "idx_runs_started"),
            (PRUNE_SQL.to_string(), "idx_runs_started"),
        ] {
            let plan = plan(&store, &sql);
            assert!(plan.contains(index), "{sql}\n{plan}");
            assert!(!plan.contains("TEMP B-TREE"), "{sql}\n{plan}");
        }
    }

    #[test]
    fn saving_a_rule_keeps_the_state_the_engine_wrote() {
        let store = Store::open_in_memory().unwrap();
        let mut rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        let started = Utc::now();
        store.mark_running(rule.id, started).unwrap();
        store.set_next_run(rule.id, Some(started)).unwrap();
        store
            .set_result(rule.id, Some(0), LastStatus::Success)
            .unwrap();

        // A form opened before the run: its copy of the state is older.
        rule.name = "renamed".into();
        store.upsert_rule(&rule).unwrap();

        let got = store.get_rule(rule.id).unwrap().unwrap();
        assert_eq!(got.name, "renamed");
        assert_eq!(got.last_status, LastStatus::Success);
        assert_eq!(got.last_exit_code, Some(0));
        assert_eq!(got.last_run, Some(started));
        assert_eq!(got.next_run, Some(started));
    }

    #[test]
    fn last_outcome_passes_over_skipped_occurrences() {
        let store = Store::open_in_memory().unwrap();
        let rule = Rule::new(
            "r".into(),
            "echo".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 5 },
        );
        store.upsert_rule(&rule).unwrap();
        assert_eq!(store.last_outcome(rule.id).unwrap(), None);

        finished(&store, rule.id, LastStatus::Failed);
        finished(&store, rule.id, LastStatus::Cancelled);
        store
            .record_skipped(rule.id, Utc::now(), "schedule", "skipped")
            .unwrap();
        store.begin_run(rule.id, Utc::now(), "manual").unwrap();
        assert_eq!(
            store.last_outcome(rule.id).unwrap(),
            Some(LastStatus::Cancelled)
        );
    }

    #[test]
    fn settings_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.setting_get("x").unwrap(), None);
        store.setting_set("x", "1").unwrap();
        store.setting_set("x", "2").unwrap();
        assert_eq!(store.setting_get("x").unwrap(), Some("2".into()));
    }
}

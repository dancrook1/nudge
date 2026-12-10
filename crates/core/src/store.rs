use crate::{Author, NewTask, Reminder, Task, TaskId, Title, View};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::{fmt, path::Path, path::PathBuf, time::Duration};

#[derive(Debug)]
pub enum Error {
    Db(rusqlite::Error),
    Io(std::io::Error),
    Corrupt(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Db(e) => write!(f, "database error: {e}"),
            Error::Io(e) => write!(f, "io error: {e}"),
            Error::Corrupt(why) => write!(f, "corrupt row: {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Fields left as `None` are untouched. `reminder: Some(None)` clears it.
#[derive(Default)]
pub struct Edit {
    pub title: Option<Title>,
    pub notes: Option<String>,
    pub reminder: Option<Option<Timestamp>>,
}

pub struct Store {
    conn: Connection,
}

const COLUMNS: &str = "id, title, notes, remind_at, fired, done_at, created_at, author";

impl Store {
    /// `NUDGE_DB` wins, so tests and experiments never touch the real list.
    pub fn default_path() -> PathBuf {
        if let Some(path) = std::env::var_os("NUDGE_DB") {
            return PathBuf::from(path);
        }
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Nudge")
            .join("nudge.db")
    }

    pub fn open_default() -> Result<Self> {
        Self::open(&Self::default_path())
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        // The app and any number of MCP processes share this file.
        conn.busy_timeout(Duration::from_secs(3))?;
        // Switching a new file to WAL can return SQLITE_BUSY without waiting
        // when two processes create it at once, so retry briefly.
        let mut attempts = 0;
        while let Err(e) = conn.pragma_update(None, "journal_mode", "WAL") {
            attempts += 1;
            if attempts == 50 || e.sqlite_error_code() != Some(rusqlite::ErrorCode::DatabaseBusy) {
                return Err(e.into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        migrate(&conn)?;
        Ok(Self { conn })
    }

    pub fn add(&self, new: NewTask) -> Result<Task> {
        let author = match &new.author {
            Author::You => None,
            Author::Agent(name) => Some(name.as_str()),
        };
        self.conn.query_row(
            &format!(
                "INSERT INTO tasks (title, notes, remind_at, created_at, author)
                 VALUES (?1, ?2, ?3, ?4, ?5) RETURNING {COLUMNS}"
            ),
            params![
                new.title.as_str(),
                new.notes,
                new.remind_at.map(|t| t.as_second()),
                Timestamp::now().as_second(),
                author
            ],
            read_row,
        )?
    }

    pub fn get(&self, id: TaskId) -> Result<Option<Task>> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM tasks WHERE id = ?1"),
                [id.0],
                read_row,
            )
            .optional()?
            .transpose()
    }

    /// Open tasks come soonest reminder first, then the newest unscheduled.
    /// Done tasks come most recently finished first.
    pub fn list(&self, view: View) -> Result<Vec<Task>> {
        let sql = match view {
            View::Open => format!(
                "SELECT {COLUMNS} FROM tasks WHERE done_at IS NULL
                 ORDER BY remind_at IS NULL, remind_at, created_at DESC, id DESC"
            ),
            View::Done => format!(
                "SELECT {COLUMNS} FROM tasks WHERE done_at IS NOT NULL
                 ORDER BY done_at DESC, id DESC LIMIT 200"
            ),
        };
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], read_row)?;
        rows.map(|row| row?).collect()
    }

    pub fn edit(&self, id: TaskId, edit: Edit) -> Result<Option<Task>> {
        let tx = self.conn.unchecked_transaction()?;
        if let Some(title) = &edit.title {
            tx.execute(
                "UPDATE tasks SET title = ?2 WHERE id = ?1",
                params![id.0, title.as_str()],
            )?;
        }
        if let Some(notes) = &edit.notes {
            tx.execute(
                "UPDATE tasks SET notes = ?2 WHERE id = ?1",
                params![id.0, notes],
            )?;
        }
        if let Some(at) = edit.reminder {
            // A new time re-arms the reminder.
            tx.execute(
                "UPDATE tasks SET remind_at = ?2, fired = 0 WHERE id = ?1",
                params![id.0, at.map(|t| t.as_second())],
            )?;
        }
        tx.commit()?;
        self.get(id)
    }

    pub fn set_done(&self, id: TaskId, done: bool) -> Result<Option<Task>> {
        let done_at = done.then(|| Timestamp::now().as_second());
        self.conn.execute(
            "UPDATE tasks SET done_at = ?2 WHERE id = ?1",
            params![id.0, done_at],
        )?;
        self.get(id)
    }

    pub fn delete(&self, id: TaskId) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM tasks WHERE id = ?1", [id.0])?
            > 0)
    }

    /// Marks every open task whose reminder is due as fired, and returns them.
    /// One statement, so two callers can never fire the same reminder twice.
    pub fn take_due(&self, now: Timestamp) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(&format!(
            "UPDATE tasks SET fired = 1
             WHERE fired = 0 AND done_at IS NULL AND remind_at <= ?1
             RETURNING {COLUMNS}"
        ))?;
        let rows = stmt.query_map([now.as_second()], read_row)?;
        rows.map(|row| row?).collect()
    }

    /// Changes whenever another connection commits. Cheap enough to poll.
    pub fn version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS tasks (
                 -- AUTOINCREMENT: a banner or an agent may hold an old id after a delete.
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 title TEXT NOT NULL CHECK (length(trim(title)) > 0),
                 notes TEXT NOT NULL DEFAULT '',
                 remind_at INTEGER,
                 fired INTEGER NOT NULL DEFAULT 0
                     CHECK (fired IN (0, 1) AND (fired = 0 OR remind_at IS NOT NULL)),
                 done_at INTEGER,
                 created_at INTEGER NOT NULL,
                 author TEXT
             );
             CREATE INDEX IF NOT EXISTS tasks_due ON tasks (remind_at) WHERE fired = 0 AND done_at IS NULL;
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    Ok(())
}

/// Outer error is SQLite's, inner is ours, so `query_map` can carry both.
fn read_row(row: &Row) -> rusqlite::Result<Result<Task>> {
    let id: i64 = row.get(0)?;
    let title: String = row.get(1)?;
    let notes: String = row.get(2)?;
    let remind_at: Option<i64> = row.get(3)?;
    let fired: bool = row.get(4)?;
    let done_at: Option<i64> = row.get(5)?;
    let created_at: i64 = row.get(6)?;
    let author: Option<String> = row.get(7)?;

    Ok((|| {
        let ts = |secs: i64| {
            Timestamp::from_second(secs).map_err(|e| Error::Corrupt(format!("task {id}: {e}")))
        };
        let reminder = match (remind_at, fired) {
            (None, _) => Reminder::None,
            (Some(at), false) => Reminder::Pending(ts(at)?),
            (Some(at), true) => Reminder::Fired(ts(at)?),
        };
        Ok(Task {
            id: TaskId(id),
            title: Title::parse(&title).map_err(|e| Error::Corrupt(format!("task {id}: {e}")))?,
            notes,
            reminder,
            done_at: done_at.map(ts).transpose()?,
            created_at: ts(created_at)?,
            author: author.map_or(Author::You, Author::Agent),
        })
    })())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        (dir, store)
    }

    fn new(title: &str, remind_at: Option<Timestamp>) -> NewTask {
        NewTask {
            title: Title::parse(title).unwrap(),
            notes: String::new(),
            remind_at,
            author: Author::You,
        }
    }

    #[test]
    fn deleted_ids_are_never_reused() {
        let (_dir, s) = store();
        let old = s.add(new("old", None)).unwrap().id;
        s.delete(old).unwrap();
        assert_ne!(s.add(new("replacement", None)).unwrap().id, old);
    }

    #[test]
    fn due_reminders_fire_exactly_once_across_connections() {
        let (dir, a) = store();
        let b = Store::open(&dir.path().join("t.db")).unwrap();
        let past = Timestamp::now() - jiff::SignedDuration::from_mins(1);
        let future = Timestamp::now() + jiff::SignedDuration::from_hours(1);
        a.add(new("due", Some(past))).unwrap();
        a.add(new("later", Some(future))).unwrap();

        let fired = a.take_due(Timestamp::now()).unwrap();
        assert_eq!(fired.len(), 1);
        assert_eq!(
            fired[0].reminder,
            Reminder::Fired(Timestamp::from_second(past.as_second()).unwrap())
        );
        assert!(
            b.take_due(Timestamp::now()).unwrap().is_empty(),
            "second caller sees nothing"
        );
    }

    #[test]
    fn rescheduling_rearms_and_done_tasks_never_fire() {
        let (_dir, s) = store();
        let past = Timestamp::now() - jiff::SignedDuration::from_mins(1);
        let t = s.add(new("snooze me", Some(past))).unwrap();
        let done = s.add(new("finished", Some(past))).unwrap();
        s.set_done(done.id, true).unwrap();

        assert_eq!(s.take_due(Timestamp::now()).unwrap().len(), 1);
        s.edit(
            t.id,
            Edit {
                reminder: Some(Some(past)),
                ..Edit::default()
            },
        )
        .unwrap();
        assert_eq!(
            s.take_due(Timestamp::now()).unwrap()[0].id,
            t.id,
            "snoozed task fires again"
        );
    }

    #[test]
    fn writes_from_another_connection_bump_the_version() {
        let (dir, a) = store();
        let b = Store::open(&dir.path().join("t.db")).unwrap();
        let before = a.version().unwrap();
        b.add(new("from an agent", None)).unwrap();
        assert_ne!(a.version().unwrap(), before);
        assert_eq!(a.list(View::Open).unwrap().len(), 1);
    }

    #[test]
    fn processes_can_create_the_database_at_the_same_time() {
        let dir = tempfile::tempdir().unwrap();
        for round in 0..200 {
            let path = dir.path().join(format!("{round}.db"));
            let opens: Vec<_> = (0..4)
                .map(|_| {
                    let path = path.clone();
                    std::thread::spawn(move || Store::open(&path).map(drop))
                })
                .collect();
            for open in opens {
                open.join().unwrap().unwrap();
            }
        }
    }
}

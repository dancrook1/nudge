use crate::{
    Author, Binding, Hotkey, NewTask, Note, NoteId, Reminder, Shot, ShotId, Step, StepId, Task,
    TaskId, Title, View,
};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::{collections::HashMap, fmt, path::Path, path::PathBuf, time::Duration};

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

/// Fields left as `None` are untouched.
#[derive(Default)]
pub struct NoteEdit {
    pub title: Option<String>,
    pub body: Option<String>,
}

pub struct Store {
    conn: Connection,
    shots_dir: PathBuf,
}

const COLUMNS: &str = "id, title, notes, remind_at, fired, done_at, created_at, author";
const STEP_COLUMNS: &str = "id, task_id, title, done";
const NOTE_COLUMNS: &str = "id, title, body, created_at";
const SHOT_COLUMNS: &str = "id, note_id, file, created_at";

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
        // Deleting a task deletes its steps.
        conn.pragma_update(None, "foreign_keys", true)?;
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
        // Next to the database, so NUDGE_DB keeps tests off the real folder.
        let shots_dir = path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("shots");
        Ok(Self { conn, shots_dir })
    }

    pub fn add(&self, new: NewTask) -> Result<Task> {
        let author = match &new.author {
            Author::You => None,
            Author::Agent(name) => Some(name.as_str()),
        };
        let tx = self.conn.unchecked_transaction()?;
        let id: i64 = tx.query_row(
            "INSERT INTO tasks (title, notes, remind_at, created_at, author)
             VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
            params![
                new.title.as_str(),
                new.notes,
                new.remind_at.map(|t| t.as_second()),
                Timestamp::now().as_second(),
                author
            ],
            |r| r.get(0),
        )?;
        for step in &new.steps {
            tx.execute(
                "INSERT INTO steps (task_id, title) VALUES (?1, ?2)",
                params![id, step.as_str()],
            )?;
        }
        tx.commit()?;
        self.get(TaskId(id))?
            .ok_or_else(|| Error::Corrupt(format!("task {id} vanished after insert")))
    }

    pub fn get(&self, id: TaskId) -> Result<Option<Task>> {
        let task = self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM tasks WHERE id = ?1"),
                [id.0],
                read_row,
            )
            .optional()?
            .transpose()?;
        Ok(self.with_steps(task.into_iter().collect())?.pop())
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
        self.with_steps(rows.map(|row| row?).collect::<Result<_>>()?)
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

    /// Puts a deleted task back as it was, ids included, so an agent holding
    /// its id still finds it.
    pub fn restore(&self, task: &Task) -> Result<()> {
        let (remind_at, fired) = match task.reminder {
            Reminder::None => (None, false),
            Reminder::Pending(at) => (Some(at), false),
            Reminder::Fired(at) => (Some(at), true),
        };
        let author = match &task.author {
            Author::You => None,
            Author::Agent(name) => Some(name.as_str()),
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO tasks (id, title, notes, remind_at, fired, done_at, created_at, author)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                task.id.0,
                task.title.as_str(),
                task.notes,
                remind_at.map(|t| t.as_second()),
                fired,
                task.done_at.map(|t| t.as_second()),
                task.created_at.as_second(),
                author
            ],
        )?;
        for step in &task.steps {
            tx.execute(
                "INSERT INTO steps (id, task_id, title, done) VALUES (?1, ?2, ?3, ?4)",
                params![step.id.0, task.id.0, step.title.as_str(), step.done],
            )?;
        }
        tx.commit()?;
        Ok(())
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
        self.with_steps(rows.map(|row| row?).collect::<Result<_>>()?)
    }

    /// `None` when the task is gone.
    pub fn add_step(&self, task: TaskId, title: Title) -> Result<Option<Step>> {
        self.conn
            .query_row(
                &format!(
                    "INSERT INTO steps (task_id, title) SELECT id, ?2 FROM tasks WHERE id = ?1
                     RETURNING {STEP_COLUMNS}"
                ),
                params![task.0, title.as_str()],
                read_step,
            )
            .optional()?
            .transpose()
    }

    pub fn rename_step(&self, id: StepId, title: Title) -> Result<Option<Step>> {
        self.update_step(id, "title = ?2", title.as_str())
    }

    pub fn set_step_done(&self, id: StepId, done: bool) -> Result<Option<Step>> {
        self.update_step(id, "done = ?2", done)
    }

    pub fn delete_step(&self, id: StepId) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM steps WHERE id = ?1", [id.0])?
            > 0)
    }

    fn update_step(
        &self,
        id: StepId,
        set: &str,
        value: impl rusqlite::ToSql,
    ) -> Result<Option<Step>> {
        self.conn
            .query_row(
                &format!("UPDATE steps SET {set} WHERE id = ?1 RETURNING {STEP_COLUMNS}"),
                params![id.0, value],
                read_step,
            )
            .optional()?
            .transpose()
    }

    /// Fills in each task's steps with one query.
    fn with_steps(&self, mut tasks: Vec<Task>) -> Result<Vec<Task>> {
        if tasks.is_empty() {
            return Ok(tasks);
        }
        let ids: Vec<String> = tasks.iter().map(|t| t.id.0.to_string()).collect();
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {STEP_COLUMNS} FROM steps WHERE task_id IN ({}) ORDER BY id",
            ids.join(",")
        ))?;
        let mut by_task: HashMap<TaskId, Vec<Step>> = HashMap::new();
        for step in stmt.query_map([], read_step)? {
            let step = step??;
            by_task.entry(step.task).or_default().push(step);
        }
        for task in &mut tasks {
            task.steps = by_task.remove(&task.id).unwrap_or_default();
        }
        Ok(tasks)
    }

    pub fn add_note(&self, title: &str, body: &str) -> Result<Note> {
        let id: i64 = self.conn.query_row(
            "INSERT INTO notes (title, body, created_at) VALUES (?1, ?2, ?3) RETURNING id",
            params![title, body, Timestamp::now().as_second()],
            |r| r.get(0),
        )?;
        self.note_or_corrupt(NoteId(id))
    }

    /// A new note holding one screenshot. `file` is a name inside [`Self::shots_dir`].
    pub fn add_note_with_shot(&self, title: &str, file: &str) -> Result<Note> {
        let now = Timestamp::now().as_second();
        let tx = self.conn.unchecked_transaction()?;
        let id: i64 = tx.query_row(
            "INSERT INTO notes (title, body, created_at) VALUES (?1, '', ?2) RETURNING id",
            params![title, now],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO shots (note_id, file, created_at) VALUES (?1, ?2, ?3)",
            params![id, file, now],
        )?;
        tx.commit()?;
        self.note_or_corrupt(NoteId(id))
    }

    pub fn get_note(&self, id: NoteId) -> Result<Option<Note>> {
        let note = self
            .conn
            .query_row(
                &format!("SELECT {NOTE_COLUMNS} FROM notes WHERE id = ?1"),
                [id.0],
                read_note,
            )
            .optional()?
            .transpose()?;
        Ok(self.with_shots(note.into_iter().collect())?.pop())
    }

    /// Newest first.
    pub fn list_notes(&self) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {NOTE_COLUMNS} FROM notes ORDER BY created_at DESC, id DESC"
        ))?;
        let rows = stmt.query_map([], read_note)?;
        self.with_shots(rows.map(|row| row?).collect::<Result<_>>()?)
    }

    pub fn edit_note(&self, id: NoteId, edit: NoteEdit) -> Result<Option<Note>> {
        let tx = self.conn.unchecked_transaction()?;
        if let Some(title) = &edit.title {
            tx.execute(
                "UPDATE notes SET title = ?2 WHERE id = ?1",
                params![id.0, title],
            )?;
        }
        if let Some(body) = &edit.body {
            tx.execute(
                "UPDATE notes SET body = ?2 WHERE id = ?1",
                params![id.0, body],
            )?;
        }
        tx.commit()?;
        self.get_note(id)
    }

    /// Takes the note's shot rows with it. The image files stay until the next
    /// [`Self::sweep_shots`], so an undo can still find them.
    pub fn delete_note(&self, id: NoteId) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM notes WHERE id = ?1", [id.0])?
            > 0)
    }

    /// Puts a deleted note back as it was, ids included.
    pub fn restore_note(&self, note: &Note) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO notes (id, title, body, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![
                note.id.0,
                note.title,
                note.body,
                note.created_at.as_second()
            ],
        )?;
        for shot in &note.shots {
            tx.execute(
                "INSERT INTO shots (id, note_id, file, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![shot.id.0, note.id.0, shot.file, shot.created_at.as_second()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Where screenshot files live: a `shots` folder beside the database.
    pub fn shots_dir(&self) -> &Path {
        &self.shots_dir
    }

    /// Deletes files in [`Self::shots_dir`] that no shot names, and returns how
    /// many went. Run it at launch only: an undo later in the session still
    /// needs the files of deleted notes.
    pub fn sweep_shots(&self) -> Result<usize> {
        let entries = match std::fs::read_dir(&self.shots_dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e.into()),
        };
        let mut stmt = self.conn.prepare("SELECT file FROM shots")?;
        let kept = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<std::collections::HashSet<_>>>()?;
        let mut removed = 0;
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name();
            if !name.to_str().is_some_and(|name| kept.contains(name)) {
                std::fs::remove_file(entry.path())?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    pub fn binding(&self, hotkey: Hotkey) -> Result<Binding> {
        let keys: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT keys FROM hotkeys WHERE name = ?1",
                [hotkey.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match keys {
            None => Binding::Default,
            Some(None) => Binding::Cleared,
            Some(Some(keys)) => Binding::Keys(keys),
        })
    }

    /// `None` turns the shortcut off.
    pub fn set_binding(&self, hotkey: Hotkey, keys: Option<&str>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO hotkeys (name, keys) VALUES (?1, ?2)
             ON CONFLICT (name) DO UPDATE SET keys = excluded.keys",
            params![hotkey.as_str(), keys],
        )?;
        Ok(())
    }

    fn note_or_corrupt(&self, id: NoteId) -> Result<Note> {
        self.get_note(id)?
            .ok_or_else(|| Error::Corrupt(format!("note {id} vanished after insert")))
    }

    /// Fills in each note's shots with one query.
    fn with_shots(&self, mut notes: Vec<Note>) -> Result<Vec<Note>> {
        if notes.is_empty() {
            return Ok(notes);
        }
        let ids: Vec<String> = notes.iter().map(|n| n.id.0.to_string()).collect();
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SHOT_COLUMNS} FROM shots WHERE note_id IN ({}) ORDER BY id",
            ids.join(",")
        ))?;
        let mut by_note: HashMap<NoteId, Vec<Shot>> = HashMap::new();
        for shot in stmt.query_map([], read_shot)? {
            let shot = shot??;
            by_note.entry(shot.note).or_default().push(shot);
        }
        for note in &mut notes {
            note.shots = by_note.remove(&note.id).unwrap_or_default();
        }
        Ok(notes)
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
    if version < 2 {
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS steps (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 task_id INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
                 title TEXT NOT NULL CHECK (length(trim(title)) > 0),
                 done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1))
             );
             CREATE INDEX IF NOT EXISTS steps_task ON steps (task_id);
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
    }
    if version < 3 {
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS notes (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 title TEXT NOT NULL DEFAULT '',
                 body TEXT NOT NULL DEFAULT '',
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS shots (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 note_id INTEGER NOT NULL REFERENCES notes (id) ON DELETE CASCADE,
                 file TEXT NOT NULL,
                 created_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS shots_note ON shots (note_id);
             -- No row: the built-in keys. A NULL keys: turned off.
             CREATE TABLE IF NOT EXISTS hotkeys (
                 name TEXT PRIMARY KEY,
                 keys TEXT
             );
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    Ok(())
}

fn ts(what: &str, id: i64, secs: i64) -> Result<Timestamp> {
    Timestamp::from_second(secs).map_err(|e| Error::Corrupt(format!("{what} {id}: {e}")))
}

fn read_note(row: &Row) -> rusqlite::Result<Result<Note>> {
    let id: i64 = row.get(0)?;
    let title: String = row.get(1)?;
    let body: String = row.get(2)?;
    let created_at: i64 = row.get(3)?;
    Ok(ts("note", id, created_at).map(|created_at| Note {
        id: NoteId(id),
        title,
        body,
        created_at,
        shots: Vec::new(),
    }))
}

fn read_shot(row: &Row) -> rusqlite::Result<Result<Shot>> {
    let id: i64 = row.get(0)?;
    let note: i64 = row.get(1)?;
    let file: String = row.get(2)?;
    let created_at: i64 = row.get(3)?;
    Ok(ts("shot", id, created_at).map(|created_at| Shot {
        id: ShotId(id),
        note: NoteId(note),
        file,
        created_at,
    }))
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
            steps: Vec::new(),
        })
    })())
}

fn read_step(row: &Row) -> rusqlite::Result<Result<Step>> {
    let id: i64 = row.get(0)?;
    let task: i64 = row.get(1)?;
    let title: String = row.get(2)?;
    let done: bool = row.get(3)?;
    Ok(Title::parse(&title)
        .map(|title| Step {
            id: StepId(id),
            task: TaskId(task),
            title,
            done,
        })
        .map_err(|e| Error::Corrupt(format!("step {id}: {e}"))))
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
            steps: Vec::new(),
        }
    }

    #[test]
    fn steps_load_in_order_and_go_with_their_task() {
        let (_dir, s) = store();
        let mut with_steps = new("ship", None);
        with_steps.steps = vec![
            Title::parse("build").unwrap(),
            Title::parse("test").unwrap(),
        ];
        let task = s.add(with_steps).unwrap();
        let added = s
            .add_step(task.id, Title::parse("release").unwrap())
            .unwrap()
            .unwrap();
        s.set_step_done(task.steps[0].id, true).unwrap();

        let loaded = &s.list(View::Open).unwrap()[0];
        let steps: Vec<_> = loaded
            .steps
            .iter()
            .map(|st| (st.title.as_str(), st.done))
            .collect();
        assert_eq!(
            steps,
            [("build", true), ("test", false), ("release", false)]
        );

        s.delete(task.id).unwrap();
        assert!(
            !s.delete_step(added.id).unwrap(),
            "steps went with the task"
        );
        assert!(
            s.add_step(task.id, Title::parse("late").unwrap())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_restored_task_comes_back_exactly_as_it_was() {
        let (_dir, s) = store();
        let mut with_steps = new("ship", Some(Timestamp::from_second(1_800_000_000).unwrap()));
        with_steps.notes = "then tell sean".into();
        with_steps.author = Author::Agent("Claude Code".into());
        with_steps.steps = vec![Title::parse("build").unwrap()];
        let task = s.add(with_steps).unwrap();
        s.set_step_done(task.steps[0].id, true).unwrap();
        let before = s.get(task.id).unwrap().unwrap();

        s.delete(task.id).unwrap();
        s.restore(&before).unwrap();

        assert_eq!(s.get(task.id).unwrap().unwrap(), before);
    }

    #[test]
    fn a_version_1_database_keeps_its_tasks_and_gains_steps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v1.db");
        let v1 = Connection::open(&path).unwrap();
        v1.execute_batch(
            "CREATE TABLE tasks (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL,
                 notes TEXT NOT NULL DEFAULT '', remind_at INTEGER,
                 fired INTEGER NOT NULL DEFAULT 0, done_at INTEGER,
                 created_at INTEGER NOT NULL, author TEXT
             );
             INSERT INTO tasks (title, created_at) VALUES ('kept', 0);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(v1);

        let s = Store::open(&path).unwrap();
        let task = &s.list(View::Open).unwrap()[0];
        assert_eq!(task.title.as_str(), "kept");
        assert!(
            s.add_step(task.id, Title::parse("new step").unwrap())
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn a_version_2_database_keeps_its_tasks_and_gains_notes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v2.db");
        let v2 = Connection::open(&path).unwrap();
        v2.execute_batch(
            "CREATE TABLE tasks (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL,
                 notes TEXT NOT NULL DEFAULT '', remind_at INTEGER,
                 fired INTEGER NOT NULL DEFAULT 0, done_at INTEGER,
                 created_at INTEGER NOT NULL, author TEXT
             );
             CREATE TABLE steps (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 task_id INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
                 title TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0
             );
             INSERT INTO tasks (title, created_at) VALUES ('kept', 0);
             INSERT INTO steps (task_id, title) VALUES (1, 'kept step');
             PRAGMA user_version = 2;",
        )
        .unwrap();
        drop(v2);

        let s = Store::open(&path).unwrap();
        let task = &s.list(View::Open).unwrap()[0];
        assert_eq!(task.title.as_str(), "kept");
        assert_eq!(task.steps[0].title.as_str(), "kept step");
        s.add_note("new", "").unwrap();
        assert_eq!(s.list_notes().unwrap().len(), 1);
    }

    #[test]
    fn a_restored_note_comes_back_with_its_shots() {
        let (_dir, s) = store();
        let note = s.add_note_with_shot("Screenshot 14:32", "a.png").unwrap();
        s.edit_note(
            note.id,
            NoteEdit {
                body: Some("sort code".into()),
                ..NoteEdit::default()
            },
        )
        .unwrap();
        let before = s.get_note(note.id).unwrap().unwrap();
        assert_eq!(before.shots.len(), 1);

        assert!(s.delete_note(note.id).unwrap());
        assert!(s.get_note(note.id).unwrap().is_none());
        let orphans: i64 = s
            .conn
            .query_row("SELECT count(*) FROM shots", [], |r| r.get(0))
            .unwrap();
        assert_eq!(orphans, 0, "shot rows went with the note");

        s.restore_note(&before).unwrap();
        assert_eq!(s.get_note(note.id).unwrap().unwrap(), before);
    }

    #[test]
    fn notes_list_newest_first() {
        let (_dir, s) = store();
        s.add_note("first", "").unwrap();
        s.add_note_with_shot("second", "b.png").unwrap();
        s.add_note("", "untitled body").unwrap();
        let titles: Vec<_> = s
            .list_notes()
            .unwrap()
            .into_iter()
            .map(|n| n.title)
            .collect();
        assert_eq!(titles, ["", "second", "first"]);
    }

    #[test]
    fn sweeping_shots_deletes_only_unreferenced_files() {
        let (_dir, s) = store();
        std::fs::create_dir_all(s.shots_dir()).unwrap();
        for file in ["kept.png", "orphan.png"] {
            std::fs::write(s.shots_dir().join(file), b"png").unwrap();
        }
        s.add_note_with_shot("kept", "kept.png").unwrap();

        assert_eq!(s.sweep_shots().unwrap(), 1);
        assert!(s.shots_dir().join("kept.png").exists());
        assert!(!s.shots_dir().join("orphan.png").exists());
    }

    #[test]
    fn bindings_round_trip() {
        let (_dir, s) = store();
        assert_eq!(s.binding(Hotkey::CaptureArea).unwrap(), Binding::Default);
        s.set_binding(Hotkey::CaptureArea, Some("cmd-alt-4"))
            .unwrap();
        s.set_binding(Hotkey::RemindSelection, None).unwrap();
        assert_eq!(
            s.binding(Hotkey::CaptureArea).unwrap(),
            Binding::Keys("cmd-alt-4".into())
        );
        assert_eq!(
            s.binding(Hotkey::RemindSelection).unwrap(),
            Binding::Cleared
        );
        assert_eq!(s.binding(Hotkey::CaptureScreen).unwrap(), Binding::Default);
        s.set_binding(Hotkey::RemindSelection, Some("ctrl-shift-r"))
            .unwrap();
        assert_eq!(
            s.binding(Hotkey::RemindSelection).unwrap(),
            Binding::Keys("ctrl-shift-r".into())
        );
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

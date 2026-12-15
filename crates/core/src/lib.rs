//! Tasks, reminders, notes and their SQLite store. Shared by the app and the
//! MCP server, which talk to each other only through the database file.

mod store;
mod when;

pub use store::{Edit, Error, NoteEdit, Store};
pub use when::{QuickAdd, describe, parse_when, split_quick_add};

use jiff::Timestamp;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub i64);

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A trimmed, non-empty task title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title(String);

#[derive(Debug, PartialEq, Eq)]
pub struct EmptyTitle;

impl fmt::Display for EmptyTitle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("title cannot be empty")
    }
}

impl std::error::Error for EmptyTitle {}

impl Title {
    pub fn parse(raw: &str) -> Result<Self, EmptyTitle> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            Err(EmptyTitle)
        } else {
            Ok(Self(trimmed.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reminder {
    None,
    /// Will notify at this time.
    Pending(Timestamp),
    /// Already notified. Kept so the task still reads as overdue.
    Fired(Timestamp),
}

impl Reminder {
    pub fn at(self) -> Option<Timestamp> {
        match self {
            Reminder::None => None,
            Reminder::Pending(at) | Reminder::Fired(at) => Some(at),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StepId(pub i64);

impl fmt::Display for StepId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// One checklist item inside a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub id: StepId,
    pub task: TaskId,
    pub title: Title,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Author {
    You,
    Agent(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: TaskId,
    pub title: Title,
    pub notes: String,
    pub reminder: Reminder,
    pub done_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub author: Author,
    /// In the order they were added.
    pub steps: Vec<Step>,
}

impl Task {
    pub fn is_done(&self) -> bool {
        self.done_at.is_some()
    }
}

pub struct NewTask {
    pub title: Title,
    pub notes: String,
    pub remind_at: Option<Timestamp>,
    pub author: Author,
    pub steps: Vec<Title>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Open,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NoteId(pub i64);

impl fmt::Display for NoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShotId(pub i64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: NoteId,
    /// May be empty. The list shows "Untitled".
    pub title: String,
    pub body: String,
    pub created_at: Timestamp,
    /// Oldest first.
    pub shots: Vec<Shot>,
}

/// A screenshot held by a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub id: ShotId,
    pub note: NoteId,
    /// File name inside [`Store::shots_dir`].
    pub file: String,
    pub created_at: Timestamp,
}

/// The shortcuts that work in any app.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Hotkey {
    CaptureArea,
    CaptureScreen,
    RemindSelection,
}

impl Hotkey {
    pub const ALL: [Hotkey; 3] = [
        Hotkey::CaptureArea,
        Hotkey::CaptureScreen,
        Hotkey::RemindSelection,
    ];

    /// The row name in the database. Never change one.
    pub fn as_str(self) -> &'static str {
        match self {
            Hotkey::CaptureArea => "capture_area",
            Hotkey::CaptureScreen => "capture_screen",
            Hotkey::RemindSelection => "remind_selection",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    /// Never set, so the built-in keys apply.
    Default,
    /// Turned off by the user.
    Cleared,
    /// A GPUI keystroke such as `ctrl-shift-4`.
    Keys(String),
}

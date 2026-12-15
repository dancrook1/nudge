use crate::input::{InputEvent, TextInput};
use crate::theme::Theme;
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, Focusable, KeyBinding,
    KeyDownEvent, MouseButton, ScrollHandle, SharedString, Window, actions, div, prelude::*, px,
};
use jiff::{Timestamp, ZonedDateTime};
use nudge_core::{
    Author, Edit, NewTask, Step, StepId, Store, Task, TaskId, Title, View, describe, parse_when,
    split_quick_add,
};
use std::time::{Duration, Instant};

/// List footers show this many keys until "?" asks for the rest.
const HINTS_SHOWN: usize = 4;

/// How long the undo notice stays in the footer after a delete.
const UNDO_FOR: Duration = Duration::from_secs(10);

actions!(
    nudge,
    [
        SelectNext,
        SelectPrev,
        ToggleDone,
        Snooze,
        EditTask,
        DeleteTask,
        OpenTask,
        AddStep,
        FocusAdd,
        FocusList,
        Dismiss,
        Undo,
        ToggleHints,
        CloseWindow
    ]
);

pub fn bindings() -> Vec<KeyBinding> {
    let list = Some("TaskList");
    vec![
        KeyBinding::new("j", SelectNext, list),
        KeyBinding::new("down", SelectNext, list),
        KeyBinding::new("k", SelectPrev, list),
        KeyBinding::new("up", SelectPrev, list),
        KeyBinding::new("x", ToggleDone, list),
        KeyBinding::new("space", ToggleDone, list),
        KeyBinding::new("s", Snooze, list),
        KeyBinding::new("enter", EditTask, list),
        KeyBinding::new("cmd-backspace", DeleteTask, list),
        KeyBinding::new("cmd-z", Undo, list),
        KeyBinding::new("?", ToggleHints, list),
        KeyBinding::new("cmd-enter", OpenTask, list),
        KeyBinding::new("a", AddStep, list),
        KeyBinding::new("n", FocusAdd, list),
        KeyBinding::new("/", FocusAdd, list),
        KeyBinding::new("escape", Dismiss, list),
        KeyBinding::new("down", FocusList, Some("TextInput && !multiline")),
        KeyBinding::new("cmd-n", FocusAdd, None),
    ]
}

/// Key, label, phrase handed to the time parser.
const SNOOZE: [(&str, &str, &str); 4] = [
    ("1", "15m", "in 15m"),
    ("2", "1h", "in 1h"),
    ("3", "3h", "in 3h"),
    ("4", "Tomorrow", "tomorrow"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Now,
    Today,
    Later,
    Anytime,
    Done,
}

impl Section {
    fn of(task: &Task, now: &ZonedDateTime) -> Self {
        if task.is_done() {
            return Section::Done;
        }
        match task.reminder.at() {
            None => Section::Anytime,
            Some(at) if at <= now.timestamp() => Section::Now,
            Some(at) if at.to_zoned_datetime(now.time_zone().clone()).date() == now.date() => {
                Section::Today
            }
            Some(_) => Section::Later,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Section::Now => "Now",
            Section::Today => "Today",
            Section::Later => "Later",
            Section::Anytime => "Anytime",
            Section::Done => "Done today",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    When,
    Step(StepId),
    NewStep,
}

/// The task opened with Cmd+Enter, and the step the cursor is on inside it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Open {
    task: TaskId,
    step: Option<StepId>,
}

/// What the selected row is doing. At most one row is ever snoozing or editing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowMode {
    Idle,
    Snoozing(TaskId),
    Editing(TaskId, Field),
}

/// One child of the scrolling list. Render and scroll-to-selection both walk
/// this, so their indexes always agree.
enum Item<'a> {
    Header(Section),
    Row(Section, &'a Task),
    Detail(&'a Task),
    SnoozeStrip(TaskId),
}

pub struct NudgeView {
    store: Store,
    version: i64,
    /// Open tasks plus those finished today, in store order.
    tasks: Vec<Task>,
    now: ZonedDateTime,
    selected: Option<TaskId>,
    open: Option<Open>,
    row_mode: RowMode,
    quick_add: Entity<TextInput>,
    quick_preview: Option<ZonedDateTime>,
    editor: Entity<TextInput>,
    editor_preview: Option<ZonedDateTime>,
    list_focus: FocusHandle,
    scroll: ScrollHandle,
    error: Option<SharedString>,
    /// The last deleted task, while it can still be brought back.
    deleted: Option<(Task, Instant)>,
    all_hints: bool,
}

impl NudgeView {
    pub fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let quick_add = cx.new(|cx| TextInput::new("Add a task", cx));
        let editor = cx.new(|cx| TextInput::new("", cx));
        cx.subscribe_in(&quick_add, window, Self::on_quick_add_event)
            .detach();
        cx.subscribe_in(&editor, window, Self::on_editor_event)
            .detach();
        let editor_focus = editor.focus_handle(cx);
        cx.on_blur(&editor_focus, window, |this, _, cx| {
            if matches!(this.row_mode, RowMode::Editing(..)) {
                this.row_mode = RowMode::Idle;
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();

        // Agents write from other processes. Poll the cheap version counter.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |view, cx| view.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let mut view = Self {
            version: store.version().unwrap_or_default(),
            store,
            tasks: Vec::new(),
            now: ZonedDateTime::now(),
            selected: None,
            open: None,
            row_mode: RowMode::Idle,
            quick_add,
            quick_preview: None,
            editor,
            editor_preview: None,
            list_focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            error: None,
            deleted: None,
            all_hints: false,
        };
        view.reload();
        window.focus(&view.quick_add.focus_handle(cx), cx);
        view
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = ZonedDateTime::now();
        let new_minute = now.minute() != self.now.minute();
        // After midnight, yesterday's finished tasks leave "Done today".
        let new_day = now.date() != self.now.date();
        self.now = now;
        if self
            .deleted
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= UNDO_FOR)
        {
            self.deleted = None;
            cx.notify();
        }
        match self.store.version() {
            Ok(version) if version != self.version || new_day => {
                self.version = version;
                self.reload();
                cx.notify();
            }
            _ if new_minute => cx.notify(),
            _ => {}
        }
    }

    fn reload(&mut self) {
        let start_of_day = self.now.start_of_day().map(|d| d.timestamp()).ok();
        let loaded = self.store.list(View::Open).and_then(|mut tasks| {
            let done = self.store.list(View::Done)?;
            tasks.extend(done.into_iter().filter(|t| t.done_at >= start_of_day));
            Ok(tasks)
        });
        match loaded {
            Ok(tasks) => self.tasks = tasks,
            Err(e) => self.error = Some(e.to_string().into()),
        }
        let still_there = self
            .selected
            .is_some_and(|id| self.tasks.iter().any(|t| t.id == id));
        if !still_there {
            self.selected = self.ordered_ids().first().copied();
        }
        // An agent may have deleted the open task or changed its steps.
        if let Some(open) = self.open {
            match self.tasks.iter().find(|t| t.id == open.task) {
                None => self.open = None,
                Some(task) if !task.steps.iter().any(|st| Some(st.id) == open.step) => {
                    let step = task.steps.first().map(|st| st.id);
                    self.open = Some(Open { step, ..open });
                }
                Some(_) => {}
            }
        }
    }

    fn rows(&self) -> Vec<(Section, &Task)> {
        let mut rows: Vec<_> = self
            .tasks
            .iter()
            .map(|t| (Section::of(t, &self.now), t))
            .collect();
        rows.sort_by_key(|(section, _)| *section);
        rows
    }

    fn ordered_ids(&self) -> Vec<TaskId> {
        self.rows().iter().map(|(_, t)| t.id).collect()
    }

    fn items(&self) -> Vec<Item<'_>> {
        let mut items = Vec::new();
        let mut current = None;
        for (section, task) in self.rows() {
            if current != Some(section) {
                items.push(Item::Header(section));
                current = Some(section);
            }
            items.push(Item::Row(section, task));
            if self.open.is_some_and(|open| open.task == task.id) {
                items.push(Item::Detail(task));
            }
            if self.row_mode == RowMode::Snoozing(task.id) {
                items.push(Item::SnoozeStrip(task.id));
            }
        }
        items
    }

    fn selected_task(&self) -> Option<&Task> {
        self.selected
            .and_then(|id| self.tasks.iter().find(|t| t.id == id))
    }

    fn open_step(&self) -> Option<&Step> {
        let open = self.open?;
        let task = self.tasks.iter().find(|t| t.id == open.task)?;
        task.steps.iter().find(|st| Some(st.id) == open.step)
    }

    /// The row to land on after `id` leaves the list.
    fn neighbour(&self, id: TaskId) -> Option<TaskId> {
        let ids = self.ordered_ids();
        let ix = ids.iter().position(|x| *x == id)?;
        ids.get(ix + 1)
            .or_else(|| ix.checked_sub(1).and_then(|i| ids.get(i)))
            .copied()
    }

    fn select(&mut self, id: Option<TaskId>, cx: &mut Context<Self>) {
        self.selected = id;
        if self.open.is_some_and(|open| Some(open.task) != id) {
            self.open = None;
        }
        self.reveal();
        cx.notify();
    }

    /// Scrolls the selected row into view, or what hangs under it: the open
    /// task's steps or the snooze strip.
    fn reveal(&self) {
        let ix = self.items().iter().rposition(|item| match item {
            Item::Row(_, t) => Some(t.id) == self.selected,
            Item::Detail(t) => Some(t.id) == self.selected,
            Item::SnoozeStrip(id) => Some(*id) == self.selected,
            Item::Header(_) => false,
        });
        if let Some(ix) = ix {
            self.scroll.scroll_to_item(ix);
        }
    }

    /// Runs a store write, then reloads so our own change shows immediately.
    fn write(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&Store) -> Result<(), nudge_core::Error>,
    ) {
        self.error = f(&self.store).err().map(|e| e.to_string().into());
        self.reload();
        cx.notify();
    }

    fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.row_mode = RowMode::Idle;
        if self.selected.is_none() {
            self.selected = self.ordered_ids().first().copied();
        }
        window.focus(&self.list_focus, cx);
        cx.notify();
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let ids = self.ordered_ids();
        if ids.is_empty() {
            return;
        }
        let next = moved(&ids, self.selected, delta);
        self.row_mode = RowMode::Idle;
        self.select(Some(ids[next]), cx);
    }

    /// While a task is open, j and k walk its steps instead of the list.
    fn move_step(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let Some(open) = self.open else {
            return false;
        };
        let ids: Vec<StepId> = self
            .tasks
            .iter()
            .find(|t| t.id == open.task)
            .map(|t| t.steps.iter().map(|st| st.id).collect())
            .unwrap_or_default();
        if !ids.is_empty() {
            let step = Some(ids[moved(&ids, open.step, delta)]);
            self.open = Some(Open { step, ..open });
        }
        self.row_mode = RowMode::Idle;
        self.reveal();
        cx.notify();
        true
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if !self.move_step(1, cx) {
            self.move_selection(1, cx);
        }
    }

    fn select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        if !self.move_step(-1, cx) {
            self.move_selection(-1, cx);
        }
    }

    fn toggle_done(&mut self, _: &ToggleDone, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(step) = self.open_step() {
            let (id, done) = (step.id, step.done);
            self.write(cx, |s| s.set_step_done(id, !done).map(drop));
        } else if let Some(id) = self.selected {
            self.toggle(id, cx);
        }
    }

    fn toggle_step(&mut self, step: StepId, cx: &mut Context<Self>) {
        let done = self
            .tasks
            .iter()
            .flat_map(|t| &t.steps)
            .find(|st| st.id == step)
            .is_some_and(|st| st.done);
        self.write(cx, |s| s.set_step_done(step, !done).map(drop));
    }

    fn open_task(&mut self, _: &OpenTask, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected else {
            return;
        };
        if self.open.is_some_and(|open| open.task == id) {
            self.open = None;
            self.focus_list(window, cx);
        } else {
            self.expand(id, window, cx);
        }
    }

    /// Opens a task under its row, on its first unticked step. With no steps
    /// yet, starts typing the first.
    fn expand(&mut self, id: TaskId, window: &mut Window, cx: &mut Context<Self>) {
        let first = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| t.steps.iter().find(|st| !st.done).or(t.steps.first()))
            .map(|st| st.id);
        self.open = Some(Open {
            task: id,
            step: first,
        });
        self.select(Some(id), cx);
        if first.is_some() {
            self.focus_list(window, cx);
        } else {
            self.start_editing(id, Field::NewStep, String::new(), window, cx);
        }
    }

    fn add_step(&mut self, _: &AddStep, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.open {
            self.start_editing(open.task, Field::NewStep, String::new(), window, cx);
        }
    }

    fn toggle(&mut self, id: TaskId, cx: &mut Context<Self>) {
        let Some(done) = self.tasks.iter().find(|t| t.id == id).map(Task::is_done) else {
            return;
        };
        // Finishing a task moves it to the bottom, so keep the cursor where the eye is.
        let land_on = if done { Some(id) } else { self.neighbour(id) };
        self.row_mode = RowMode::Idle;
        self.write(cx, |s| s.set_done(id, !done).map(drop));
        self.select(land_on.or(self.selected), cx);
    }

    fn snooze(&mut self, _: &Snooze, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(task) = self.selected_task().filter(|t| !t.is_done()) {
            let id = task.id;
            self.row_mode = if self.row_mode == RowMode::Snoozing(id) {
                RowMode::Idle
            } else {
                RowMode::Snoozing(id)
            };
            self.select(Some(id), cx);
        }
    }

    fn reschedule(&mut self, id: TaskId, phrase: &str, cx: &mut Context<Self>) -> bool {
        let Some(at) = parse_when(phrase, &ZonedDateTime::now()) else {
            self.error = Some(format!("Couldn't read \"{phrase}\" as a time").into());
            cx.notify();
            return false;
        };
        self.row_mode = RowMode::Idle;
        let edit = Edit {
            reminder: Some(Some(at.timestamp())),
            ..Edit::default()
        };
        self.write(cx, |s| s.edit(id, edit).map(drop));
        self.select(Some(id), cx);
        true
    }

    fn edit_task(&mut self, _: &EditTask, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.open {
            match self.open_step() {
                Some(step) => {
                    let (id, title) = (step.id, step.title.as_str().to_owned());
                    self.start_editing(open.task, Field::Step(id), title, window, cx);
                }
                None => self.start_editing(open.task, Field::NewStep, String::new(), window, cx),
            }
        } else if let Some(task) = self.selected_task() {
            let (id, title) = (task.id, task.title.as_str().to_owned());
            self.start_editing(id, Field::Title, title, window, cx);
        }
    }

    fn start_editing(
        &mut self,
        id: TaskId,
        field: Field,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.row_mode = RowMode::Editing(id, field);
        self.editor_preview = None;
        self.editor.update(cx, |editor, cx| {
            editor.set_placeholder(match field {
                Field::Title => "Task title, optionally ending in a time",
                Field::When => "When? in 2h, fri 2pm, tomorrow",
                Field::Step(_) => "Step",
                Field::NewStep => "Add a step",
            });
            editor.set_text(text, window, cx);
        });
        window.focus(&self.editor.focus_handle(cx), cx);
        cx.notify();
    }

    fn delete_task(&mut self, _: &DeleteTask, _: &mut Window, cx: &mut Context<Self>) {
        if let (Some(open), Some(step)) = (self.open, self.open_step()) {
            let id = step.id;
            let ids: Vec<StepId> = self
                .tasks
                .iter()
                .find(|t| t.id == open.task)
                .map(|t| t.steps.iter().map(|st| st.id).collect())
                .unwrap_or_default();
            let ix = ids.iter().position(|x| *x == id).unwrap_or(0);
            let land_on = ids
                .get(ix + 1)
                .or(ix.checked_sub(1).and_then(|i| ids.get(i)));
            self.open = Some(Open {
                step: land_on.copied(),
                ..open
            });
            self.row_mode = RowMode::Idle;
            self.write(cx, |s| s.delete_step(id).map(drop));
        } else if let Some(task) = self.selected_task().cloned() {
            let id = task.id;
            let land_on = self.neighbour(id);
            self.row_mode = RowMode::Idle;
            self.deleted = Some((task, Instant::now()));
            self.write(cx, |s| s.delete(id).map(drop));
            self.select(land_on, cx);
        }
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        let Some((task, _)) = self.deleted.take() else {
            return;
        };
        let id = task.id;
        self.write(cx, |s| s.restore(&task));
        self.select(Some(id), cx);
    }

    fn focus_add(&mut self, _: &FocusAdd, window: &mut Window, cx: &mut Context<Self>) {
        self.row_mode = RowMode::Idle;
        window.focus(&self.quick_add.focus_handle(cx), cx);
        cx.notify();
    }

    fn on_focus_list(&mut self, _: &FocusList, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_list(window, cx);
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        // Esc peels back one layer at a time.
        if self.row_mode == RowMode::Idle && self.error.is_none() {
            self.open = None;
        }
        self.row_mode = RowMode::Idle;
        self.error = None;
        cx.notify();
    }

    /// Digits and "t" only mean something while the snooze strip is open and
    /// the list has focus, so typing into quick add never snoozes.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let RowMode::Snoozing(id) = self.row_mode else {
            return;
        };
        if !self.list_focus.is_focused(window) || event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if let Some((_, _, phrase)) = SNOOZE.iter().find(|(k, _, _)| *k == key) {
            self.reschedule(id, phrase, cx);
            cx.stop_propagation();
        } else if key == "t" {
            self.start_editing(id, Field::When, String::new(), window, cx);
            cx.stop_propagation();
        }
    }

    fn on_quick_add_event(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = input.read(cx).text().to_owned();
        match event {
            InputEvent::Changed => {
                let parsed = split_quick_add(&text, &ZonedDateTime::now());
                self.quick_preview = parsed.at;
                let color = Theme::for_appearance(window.appearance()).info;
                let highlight = parsed.phrase_start.map(|start| (start..text.len(), color));
                input.update(cx, |input, cx| input.set_highlight(highlight, cx));
                cx.notify();
            }
            InputEvent::Submit | InputEvent::SubmitOpen => {
                let parsed = split_quick_add(&text, &ZonedDateTime::now());
                let Ok(title) = Title::parse(&parsed.title) else {
                    self.focus_list(window, cx);
                    return;
                };
                let new = NewTask {
                    title,
                    notes: String::new(),
                    remind_at: parsed.at.map(|at| at.timestamp()),
                    author: Author::You,
                    steps: Vec::new(),
                };
                match self.store.add(new) {
                    Ok(task) => {
                        self.reload();
                        self.select(Some(task.id), cx);
                        input.update(cx, |input, cx| input.set_text("", window, cx));
                        if matches!(event, InputEvent::SubmitOpen) {
                            self.expand(task.id, window, cx);
                        }
                    }
                    Err(e) => self.error = Some(e.to_string().into()),
                }
                cx.notify();
            }
            InputEvent::Cancel => {
                if text.is_empty() {
                    self.focus_list(window, cx);
                } else {
                    input.update(cx, |input, cx| input.set_text("", window, cx));
                }
            }
        }
    }

    fn on_editor_event(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RowMode::Editing(id, field) = self.row_mode else {
            return;
        };
        let text = input.read(cx).text().to_owned();
        let now = ZonedDateTime::now();
        match (event, field) {
            (InputEvent::Changed, Field::Title) => {
                let parsed = split_quick_add(&text, &now);
                self.editor_preview = parsed.at;
                let color = Theme::for_appearance(window.appearance()).info;
                let highlight = parsed.phrase_start.map(|start| (start..text.len(), color));
                input.update(cx, |input, cx| input.set_highlight(highlight, cx));
                cx.notify();
            }
            (InputEvent::Changed, Field::When) => {
                self.editor_preview = parse_when(&text, &now);
                cx.notify();
            }
            (InputEvent::Changed, Field::Step(_) | Field::NewStep) => {}
            (InputEvent::Submit | InputEvent::SubmitOpen, Field::Step(step)) => {
                if let Ok(title) = Title::parse(&text) {
                    self.write(cx, |s| s.rename_step(step, title).map(drop));
                }
                self.focus_list(window, cx);
            }
            // Enter adds the step and stays ready for the next. Enter on an empty line stops.
            (InputEvent::Submit | InputEvent::SubmitOpen, Field::NewStep) => {
                let Ok(title) = Title::parse(&text) else {
                    self.focus_list(window, cx);
                    return;
                };
                let mut added = None;
                self.write(cx, |s| {
                    added = s.add_step(id, title)?;
                    Ok(())
                });
                if let (Some(step), Some(open)) = (added, self.open) {
                    self.open = Some(Open {
                        step: Some(step.id),
                        ..open
                    });
                    self.reveal();
                }
                input.update(cx, |input, cx| input.set_text("", window, cx));
            }
            (InputEvent::Submit | InputEvent::SubmitOpen, Field::Title) => {
                // Saving untouched text must not reparse a title like "Call Sam tomorrow".
                if self
                    .tasks
                    .iter()
                    .any(|t| t.id == id && t.title.as_str() == text)
                {
                    self.focus_list(window, cx);
                    return;
                }
                let parsed = split_quick_add(&text, &now);
                let Ok(title) = Title::parse(&parsed.title) else {
                    return;
                };
                let edit = Edit {
                    title: Some(title),
                    reminder: parsed.at.map(|at| Some(at.timestamp())),
                    ..Edit::default()
                };
                self.write(cx, |s| s.edit(id, edit).map(drop));
                self.focus_list(window, cx);
            }
            (InputEvent::Submit | InputEvent::SubmitOpen, Field::When) => {
                if self.reschedule(id, &text, cx) {
                    self.focus_list(window, cx);
                }
            }
            (InputEvent::Cancel, _) => self.focus_list(window, cx),
        }
    }

    fn render_row(
        &self,
        section: Section,
        task: &Task,
        theme: Theme,
        list_focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = task.id;
        let selected =
            self.selected == Some(id) && (list_focused || self.row_mode != RowMode::Idle);
        let editing =
            matches!(self.row_mode, RowMode::Editing(e, Field::Title | Field::When) if e == id);
        let done = task.is_done();
        let open = self.open.is_some_and(|open| open.task == id);
        let progress = (!task.steps.is_empty()).then(|| {
            let ticked = task.steps.iter().filter(|st| st.done).count();
            format!("{ticked}/{}", task.steps.len())
        });

        let when: Option<(SharedString, bool)> = if editing {
            self.editor_preview
                .as_ref()
                .map(|at| (describe(at.timestamp(), &self.now).into(), false))
        } else {
            task.reminder.at().and_then(|at| match section {
                Section::Done => None,
                Section::Now => Some((ago(at, &self.now).into(), true)),
                // The header already says "Today".
                Section::Today => {
                    let label = describe(at, &self.now);
                    let clock = label.strip_prefix("Today ").unwrap_or(&label);
                    Some((clock.to_owned().into(), false))
                }
                _ => Some((describe(at, &self.now).into(), false)),
            })
        };

        let checkbox = div()
            .id(ElementId::NamedInteger("check".into(), id.0 as u64))
            .flex_none()
            .size(px(16.))
            .rounded(px(4.))
            .border_1()
            .border_color(if done { theme.border } else { theme.control })
            .when(done, |el| el.bg(theme.border))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.))
            .text_color(theme.muted_foreground)
            .when(done, |el| el.child("✓"))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle(id, cx);
            }));

        let title: AnyElement = if editing {
            div().flex_1().child(self.editor.clone()).into_any_element()
        } else {
            div()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .when(done, |el| {
                    el.line_through().text_color(theme.muted_foreground)
                })
                .child(task.title.as_str().to_owned())
                .into_any_element()
        };

        div()
            .id(ElementId::NamedInteger("task".into(), id.0 as u64))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(36.))
            .mx(px(12.))
            .px(px(10.))
            .when(open, |el| el.rounded_t(px(8.)).bg(open_surface(theme)))
            .when(!open, |el| {
                el.rounded(px(6.))
                    .when(selected, |el| el.bg(theme.accent))
                    .when(!selected, |el| {
                        el.hover(|el| el.bg(theme.accent.opacity(0.5)))
                    })
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    this.selected = Some(id);
                    this.edit_task(&EditTask, window, cx);
                } else if !matches!(this.row_mode, RowMode::Editing(e, _) if e == id) {
                    this.focus_list(window, cx);
                    this.select(Some(id), cx);
                }
            }))
            .child(checkbox)
            .child(title)
            .when_some(agent_name(task), |el, name| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(name),
                )
            })
            .when_some(progress, |el, progress| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(progress),
                )
            })
            .when_some(when, |el, (label, late)| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .when(late, |el| {
                            el.text_color(theme.destructive)
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                        })
                        .when(!late, |el| {
                            el.text_color(if editing {
                                theme.info
                            } else {
                                theme.muted_foreground
                            })
                        })
                        .child(label),
                )
            })
            .into_any_element()
    }

    fn render_detail(
        &self,
        task: &Task,
        theme: Theme,
        list_focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cursor = self.open.and_then(|open| open.step);
        let editing = match self.row_mode {
            RowMode::Editing(_, field) => Some(field),
            _ => None,
        };
        let check = |done: bool| {
            div()
                .flex_none()
                .size(px(14.))
                .rounded(px(3.))
                .border_1()
                .border_color(if done { theme.border } else { theme.control })
                .when(done, |el| el.bg(theme.border).child("✓"))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(9.))
                .text_color(theme.muted_foreground)
        };
        let line = || {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(28.))
                .px(px(8.))
                .rounded(px(6.))
        };

        let steps = task.steps.iter().map(|step| {
            let id = step.id;
            let title: AnyElement = if editing == Some(Field::Step(id)) {
                div().flex_1().child(self.editor.clone()).into_any_element()
            } else {
                div()
                    .flex_1()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(step.done, |el| {
                        el.line_through().text_color(theme.muted_foreground)
                    })
                    .child(step.title.as_str().to_owned())
                    .into_any_element()
            };
            line()
                .id(ElementId::NamedInteger("step".into(), id.0 as u64))
                .when(list_focused && cursor == Some(id), |el| el.bg(theme.border))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if let Some(open) = this.open {
                        this.open = Some(Open {
                            step: Some(id),
                            ..open
                        });
                    }
                    this.focus_list(window, cx);
                }))
                .child(
                    check(step.done)
                        .id(ElementId::NamedInteger("step-check".into(), id.0 as u64))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.toggle_step(id, cx);
                        })),
                )
                .child(title)
        });

        let task_id = task.id;
        let add = if editing == Some(Field::NewStep) {
            line()
                .id("add-step")
                .child(
                    div()
                        .w(px(14.))
                        .text_color(theme.muted_foreground)
                        .child("+"),
                )
                .child(div().flex_1().child(self.editor.clone()))
        } else {
            line()
                .id("add-step")
                .text_color(theme.muted_foreground)
                .cursor_pointer()
                .hover(|el| el.bg(theme.border))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.start_editing(task_id, Field::NewStep, String::new(), window, cx);
                }))
                .child(div().w(px(14.)).child("+"))
                .child("Add a step")
        };

        div()
            .flex_none()
            .mx(px(12.))
            .mb(px(4.))
            .pl(px(30.))
            .pr(px(10.))
            .pb(px(8.))
            .rounded_b(px(8.))
            .bg(open_surface(theme))
            .flex()
            .flex_col()
            .when(!task.notes.is_empty(), |el| {
                el.child(
                    div()
                        .px(px(8.))
                        .pb(px(6.))
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(task.notes.clone()),
                )
            })
            .children(steps)
            .child(add)
            .into_any_element()
    }

    fn render_snooze_strip(&self, id: TaskId, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let chip = |key: &str, label: &str| {
            div()
                .flex()
                .gap(px(4.))
                .px(px(9.))
                .py(px(4.))
                .rounded(px(6.))
                .bg(theme.background)
                .border_1()
                .border_color(theme.border)
                .text_size(px(12.))
                .cursor_pointer()
                .hover(|el| el.bg(theme.accent))
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(key.to_owned()),
                )
                .child(label.to_owned())
        };
        div()
            .flex_none()
            .flex()
            .gap(px(6.))
            .pl(px(50.))
            .pr(px(22.))
            .pt(px(4.))
            .pb(px(8.))
            .children(SNOOZE.iter().map(|&(key, label, phrase)| {
                chip(key, label)
                    .id(SharedString::from(format!("snooze-{key}")))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.reschedule(id, phrase, cx);
                    }))
            }))
            .child(
                chip("t", "type a time…")
                    .id("snooze-type")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.start_editing(id, Field::When, String::new(), window, cx);
                    })),
            )
            .into_any_element()
    }

    /// The hints with "? more" or "? less" added when the list is long.
    fn footer_hints(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl Iterator<Item = (&'static str, &'static str)> {
        let hints = self.hints(window, cx);
        let toggle = match (hints.len() > HINTS_SHOWN, self.all_hints) {
            (false, _) => None,
            (true, false) => Some(("?", "more")),
            (true, true) => Some(("?", "less")),
        };
        let shown = if self.all_hints {
            hints.len()
        } else {
            HINTS_SHOWN
        };
        hints.iter().copied().take(shown).chain(toggle)
    }

    fn toggle_hints(&mut self, _: &ToggleHints, _: &mut Window, cx: &mut Context<Self>) {
        self.all_hints = !self.all_hints;
        // A taller footer can cover the selected row.
        self.reveal();
        cx.notify();
    }

    fn hints(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> &'static [(&'static str, &'static str)] {
        if self.quick_add.focus_handle(cx).is_focused(window) {
            &[
                ("⏎", "add"),
                ("⌘⏎", "add with steps"),
                ("↓", "list"),
                ("esc", "clear"),
            ]
        } else {
            match self.row_mode {
                RowMode::Snoozing(_) => {
                    &[("1–4", "snooze"), ("t", "type a time"), ("esc", "cancel")]
                }
                RowMode::Editing(_, Field::NewStep) => &[("⏎", "add step"), ("esc", "done")],
                RowMode::Editing(..) => &[("⏎", "save"), ("esc", "cancel")],
                // Most used first: the footer cuts these at HINTS_SHOWN.
                RowMode::Idle if self.open.is_some() => &[
                    ("j k", "step"),
                    ("x", "tick"),
                    ("a", "add step"),
                    ("esc", "close"),
                    ("⏎", "edit"),
                    ("⌘⌫", "delete"),
                ],
                RowMode::Idle => &[
                    ("j k", "move"),
                    ("x", "done"),
                    ("⏎", "edit"),
                    ("⌘⏎", "open"),
                    ("s", "snooze"),
                    ("⌘⌫", "delete"),
                ],
            }
        }
    }
}

/// The index `delta` places from `current`, kept inside the list. The first
/// index when nothing is current.
fn moved<T: PartialEq + Copy>(ids: &[T], current: Option<T>, delta: isize) -> usize {
    match current.and_then(|c| ids.iter().position(|x| *x == c)) {
        None => 0,
        Some(ix) => (ix as isize + delta).clamp(0, ids.len() as isize - 1) as usize,
    }
}

/// The open task's row and steps sit on this, a step lighter than the list.
fn open_surface(theme: Theme) -> gpui::Hsla {
    theme.accent.opacity(0.6)
}

fn agent_name(task: &Task) -> Option<String> {
    match &task.author {
        Author::You => None,
        Author::Agent(name) => Some(name.clone()),
    }
}

fn ago(at: Timestamp, now: &ZonedDateTime) -> String {
    let mins = now.timestamp().duration_since(at).as_mins().max(0);
    match mins {
        0 => "now".to_owned(),
        1..60 => format!("{mins}m ago"),
        60..1440 => format!("{}h ago", mins / 60),
        _ => describe(at, now),
    }
}

fn kbd(key: &str, theme: Theme) -> Div {
    div()
        .px(px(5.))
        .rounded(px(4.))
        .bg(theme.muted)
        .border_1()
        .border_color(theme.border)
        .text_color(theme.foreground)
        .font_family("Menlo")
        .text_size(px(10.))
        .child(key.to_owned())
}

impl Focusable for NudgeView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.list_focus.clone()
    }
}

impl Render for NudgeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let list_focused = self.list_focus.is_focused(window);
        let adding = self.quick_add.focus_handle(cx).is_focused(window);
        let quick_empty = self.quick_add.read(cx).text().is_empty();

        let mut list = div()
            .id("list")
            .flex_1()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .mt(px(6.))
            .pb(px(12.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.list_focus.is_focused(window)
                        && !matches!(this.row_mode, RowMode::Editing(..))
                    {
                        this.focus_list(window, cx);
                    }
                }),
            );
        let items = self.items();
        if items.is_empty() {
            list = list.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .text_color(theme.muted_foreground)
                    .child("Nothing to do.")
                    .child(
                        div()
                            .text_size(px(12.))
                            .child("Type above, or ask an agent to add something."),
                    ),
            );
        }
        for item in items {
            list = list.child(match item {
                Item::Header(section) => div()
                    .flex_none()
                    .px(px(22.))
                    .pt(px(16.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.muted_foreground)
                    .child(section.label())
                    .into_any_element(),
                Item::Row(section, task) => self.render_row(section, task, theme, list_focused, cx),
                Item::Detail(task) => self.render_detail(task, theme, list_focused, cx),
                Item::SnoozeStrip(id) => self.render_snooze_strip(id, theme, cx),
            });
        }

        let footer = div()
            .flex()
            .flex_wrap()
            .gap(px(14.))
            .px(px(22.))
            .py(px(12.))
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .map(|el| match (&self.error, &self.deleted) {
                (Some(error), _) => {
                    el.child(div().text_color(theme.destructive).child(error.clone()))
                }
                (None, Some((task, _))) => el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .min_w_0()
                        .child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(format!("Deleted \"{}\"", task.title.as_str())),
                        )
                        .child(div().flex_none().ml(px(11.)).child(kbd("⌘Z", theme)))
                        .child(div().flex_none().child("undo")),
                ),
                (None, None) => el.children(self.footer_hints(window, cx).map(|(key, label)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .child(kbd(key, theme))
                        .child(label)
                })),
            });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(".SystemUIFont")
            .text_size(px(14.))
            .key_context(if list_focused { "TaskList" } else { "Nudge" })
            .track_focus(&self.list_focus)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_prev))
            .on_action(cx.listener(Self::toggle_done))
            .on_action(cx.listener(Self::snooze))
            .on_action(cx.listener(Self::edit_task))
            .on_action(cx.listener(Self::delete_task))
            .on_action(cx.listener(Self::open_task))
            .on_action(cx.listener(Self::add_step))
            .on_action(cx.listener(Self::focus_add))
            .on_action(cx.listener(Self::on_focus_list))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::toggle_hints))
            .on_key_down(cx.listener(Self::on_key_down))
            // The app keeps running after this, so reminders still fire.
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .child(
                // Transparent title bar: drag the window from here.
                div()
                    .id("titlebar")
                    .h(px(38.))
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move()),
            )
            .child(
                // Lined up with the rows: "+" sits in the checkbox column and
                // typed text starts where task titles do.
                div()
                    .mx(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(9.))
                    .py(px(9.))
                    .rounded(px(8.))
                    .bg(theme.card)
                    .border_1()
                    .border_color(if adding { theme.ring } else { theme.border })
                    .shadow_xs()
                    .child(
                        div()
                            .flex_none()
                            .w(px(16.))
                            .flex()
                            .justify_center()
                            .text_color(theme.ring)
                            .child("+"),
                    )
                    .child(div().flex_1().child(self.quick_add.clone()))
                    .when_some(
                        self.quick_preview.as_ref().filter(|_| !quick_empty),
                        |el, at| {
                            el.child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .bg(theme.info_surface)
                                    .text_color(theme.info)
                                    .child(describe(at.timestamp(), &self.now)),
                            )
                        },
                    ),
            )
            .child(list)
            .child(footer)
    }
}

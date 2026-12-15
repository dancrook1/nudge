//! The Notes tab: a list of notes newest first, and one note open at a time
//! with its title, text and screenshots.

use crate::AppStore;
use crate::input::{InputEvent, TextInput};
use crate::remind;
use crate::root;
use crate::system::{self, Capture};
use crate::theme::Theme;
use crate::ui::{self, Notice};
use crate::view::{
    Dismiss, FocusAdd, FocusList, SelectNext, SelectPrev, ToggleHints, UNDO_FOR, Undo, moved,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable, KeyBinding,
    MouseButton, ObjectFit, ScrollHandle, SharedString, Window, actions, div, img, prelude::*, px,
    relative,
};
use jiff::{Timestamp, ZonedDateTime};
use nudge_core::{Note, NoteEdit, NoteId, ShotId, Store};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

actions!(notes, [OpenNote, DeleteNote, CloseNote, RemindNote]);

pub fn bindings() -> Vec<KeyBinding> {
    let list = Some("NoteList");
    // The open note itself has focus, not its title or text.
    let idle = Some("NoteOpen && idle");
    vec![
        KeyBinding::new("j", SelectNext, list),
        KeyBinding::new("down", SelectNext, list),
        KeyBinding::new("k", SelectPrev, list),
        KeyBinding::new("up", SelectPrev, list),
        KeyBinding::new("enter", OpenNote, list),
        KeyBinding::new("cmd-backspace", DeleteNote, list),
        KeyBinding::new("cmd-z", Undo, list),
        KeyBinding::new("?", ToggleHints, list),
        KeyBinding::new("n", FocusAdd, list),
        KeyBinding::new("/", FocusAdd, list),
        KeyBinding::new("escape", Dismiss, list),
        KeyBinding::new("cmd-backspace", DeleteNote, idle),
        KeyBinding::new("escape", CloseNote, idle),
        KeyBinding::new("cmd-r", RemindNote, Some("NoteOpen")),
    ]
}

/// Captures the screen or an area into a new note, then opens it with its
/// title selected. Esc during an area capture makes no note.
pub fn capture(kind: Capture, cx: &mut App) {
    let store = cx.global::<AppStore>().0.clone();
    let dir = store.shots_dir().to_owned();
    cx.spawn(async move |cx| {
        let shot = cx
            .background_spawn(async move { system::capture(kind, &dir) })
            .await;
        let Some(file) = shot.as_deref().and_then(Path::file_name) else {
            return;
        };
        let title = format!("Screenshot {}", ZonedDateTime::now().strftime("%H:%M"));
        match store.add_note_with_shot(&title, &file.to_string_lossy()) {
            Ok(note) => cx.update(|cx| root::show_note(note.id, true, cx)),
            Err(e) => eprintln!("nudge: saving the screenshot failed: {e}"),
        }
    })
    .detach();
}

pub struct NotesView {
    store: Store,
    /// Newest first.
    notes: Vec<Note>,
    now: ZonedDateTime,
    selected: Option<NoteId>,
    open: Option<NoteId>,
    new_note: Entity<TextInput>,
    title: Entity<TextInput>,
    body: Entity<TextInput>,
    list_focus: FocusHandle,
    note_focus: FocusHandle,
    list_scroll: ScrollHandle,
    note_scroll: ScrollHandle,
    /// Pixel size of each screenshot, read from its file once.
    shot_sizes: HashMap<ShotId, Option<(u32, u32)>>,
    error: Option<SharedString>,
    /// The last deleted note, while it can still be brought back.
    deleted: Option<(Note, Instant)>,
    all_hints: bool,
}

impl NotesView {
    pub fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let new_note = cx.new(|cx| TextInput::new("New note", cx));
        let title = cx.new(|cx| TextInput::new("Untitled", cx));
        let body = cx.new(|cx| TextInput::multiline("Write something", cx));
        cx.subscribe_in(&new_note, window, Self::on_new_note_event)
            .detach();
        cx.subscribe_in(&title, window, Self::on_title_event)
            .detach();
        cx.subscribe_in(&body, window, Self::on_body_event).detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();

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
            store,
            notes: Vec::new(),
            now: ZonedDateTime::now(),
            selected: None,
            open: None,
            new_note,
            title,
            body,
            list_focus: cx.focus_handle(),
            note_focus: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
            note_scroll: ScrollHandle::new(),
            shot_sizes: HashMap::new(),
            error: None,
            deleted: None,
            all_hints: false,
        };
        view.reload();
        view
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = ZonedDateTime::now();
        let new_minute = now.minute() != self.now.minute();
        self.now = now;
        if self
            .deleted
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= UNDO_FOR)
        {
            self.deleted = None;
            cx.notify();
        } else if new_minute {
            cx.notify();
        }
    }

    fn reload(&mut self) {
        match self.store.list_notes() {
            Ok(notes) => self.notes = notes,
            Err(e) => self.error = Some(e.to_string().into()),
        }
        let dir = self.store.shots_dir().to_owned();
        for shot in self.notes.iter().flat_map(|n| &n.shots) {
            self.shot_sizes
                .entry(shot.id)
                .or_insert_with(|| png_size(&dir.join(&shot.file)));
        }
        if !self.selected.is_some_and(|id| self.note(id).is_some()) {
            self.selected = self.notes.first().map(|n| n.id);
        }
        if self.open.is_some_and(|id| self.note(id).is_none()) {
            self.open = None;
        }
    }

    fn note(&self, id: NoteId) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }

    fn ids(&self) -> Vec<NoteId> {
        self.notes.iter().map(|n| n.id).collect()
    }

    fn shot_path(&self, file: &str) -> PathBuf {
        self.store.shots_dir().join(file)
    }

    /// Opens a note full-window. With `select_title`, the title is selected
    /// so typing replaces it; otherwise the cursor goes to the end of the text.
    pub fn open_note(
        &mut self,
        id: NoteId,
        select_title: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reload();
        let Some(note) = self.note(id).cloned() else {
            return;
        };
        self.open = Some(id);
        self.selected = Some(id);
        self.title
            .update(cx, |input, cx| input.set_text(note.title, window, cx));
        self.body
            .update(cx, |input, cx| input.set_text(note.body, window, cx));
        if select_title {
            self.title
                .update(cx, |input, cx| input.select_all_text(window, cx));
            window.focus(&self.title.focus_handle(cx), cx);
        } else {
            window.focus(&self.body.focus_handle(cx), cx);
        }
        self.note_scroll.scroll_to_item(0);
        cx.notify();
    }

    fn close_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.focus_list(window, cx);
    }

    fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_none() {
            self.selected = self.notes.first().map(|n| n.id);
        }
        window.focus(&self.list_focus, cx);
        self.reveal();
        cx.notify();
    }

    /// Scrolls the selected row into view. Rows sit after the box and a header.
    fn reveal(&self) {
        let today = self.notes.iter().filter(|n| self.is_today(n)).count();
        let Some(ix) = self
            .selected
            .and_then(|id| self.notes.iter().position(|n| n.id == id))
        else {
            return;
        };
        let headers = if ix < today || today == 0 { 1 } else { 2 };
        self.list_scroll.scroll_to_item(ix + headers);
    }

    fn is_today(&self, note: &Note) -> bool {
        day_offset(note.created_at, &self.now) == 0
    }

    fn save(&mut self, id: NoteId, edit: NoteEdit, cx: &mut Context<Self>) {
        match self.store.edit_note(id, edit) {
            Ok(Some(saved)) => {
                if let Some(note) = self.notes.iter_mut().find(|n| n.id == id) {
                    *note = saved;
                }
            }
            Ok(None) => {}
            Err(e) => self.error = Some(e.to_string().into()),
        }
        cx.notify();
    }

    fn on_new_note_event(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = input.read(cx).text().trim().to_owned();
        match event {
            InputEvent::Changed => {}
            InputEvent::Submit | InputEvent::SubmitOpen => {
                if text.is_empty() {
                    self.focus_list(window, cx);
                    return;
                }
                match self.store.add_note(&text, "") {
                    Ok(note) => {
                        input.update(cx, |input, cx| input.set_text("", window, cx));
                        self.open_note(note.id, false, window, cx);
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

    fn on_title_event(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.open else {
            return;
        };
        match event {
            InputEvent::Changed => {
                let text = input.read(cx).text().to_owned();
                if self.note(id).is_some_and(|n| n.title != text) {
                    let edit = NoteEdit {
                        title: Some(text),
                        ..NoteEdit::default()
                    };
                    self.save(id, edit, cx);
                }
            }
            InputEvent::Submit | InputEvent::SubmitOpen => {
                window.focus(&self.body.focus_handle(cx), cx);
            }
            InputEvent::Cancel => window.focus(&self.note_focus, cx),
        }
    }

    fn on_body_event(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.open else {
            return;
        };
        match event {
            InputEvent::Changed => {
                let text = input.read(cx).text().to_owned();
                if self.note(id).is_some_and(|n| n.body != text) {
                    let edit = NoteEdit {
                        body: Some(text),
                        ..NoteEdit::default()
                    };
                    self.save(id, edit, cx);
                }
            }
            InputEvent::Submit | InputEvent::SubmitOpen | InputEvent::Cancel => {
                window.focus(&self.note_focus, cx)
            }
        }
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(1, cx);
    }

    fn select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(-1, cx);
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let ids = self.ids();
        if ids.is_empty() {
            return;
        }
        self.selected = Some(ids[moved(&ids, self.selected, delta)]);
        self.reveal();
        cx.notify();
    }

    fn open_selected(&mut self, _: &OpenNote, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.open_note(id, false, window, cx);
        }
    }

    fn close(&mut self, _: &CloseNote, window: &mut Window, cx: &mut Context<Self>) {
        self.close_note(window, cx);
    }

    fn delete(&mut self, _: &DeleteNote, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note) = self
            .open
            .or(self.selected)
            .and_then(|id| self.note(id))
            .cloned()
        else {
            return;
        };
        let ids = self.ids();
        let ix = ids.iter().position(|id| *id == note.id).unwrap_or(0);
        let land_on = ids
            .get(ix + 1)
            .or(ix.checked_sub(1).and_then(|i| ids.get(i)))
            .copied();
        if let Err(e) = self.store.delete_note(note.id) {
            self.error = Some(e.to_string().into());
            cx.notify();
            return;
        }
        self.deleted = Some((note, Instant::now()));
        self.selected = land_on;
        self.reload();
        self.close_note(window, cx);
    }

    /// Makes a task from the open note, its title as the text to be reminded about.
    fn remind(&mut self, _: &RemindNote, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(note) = self.open.and_then(|id| self.note(id)) {
            remind::open(&note.title, false, cx);
        }
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        let Some((note, _)) = self.deleted.take() else {
            return;
        };
        if let Err(e) = self.store.restore_note(&note) {
            self.error = Some(e.to_string().into());
        }
        self.reload();
        self.selected = Some(note.id);
        self.reveal();
        cx.notify();
    }

    fn focus_new_note(&mut self, _: &FocusAdd, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        window.focus(&self.new_note.focus_handle(cx), cx);
        cx.notify();
    }

    /// Down from the New note box goes to the list, and from a note's title
    /// to its text.
    fn on_focus_list(&mut self, _: &FocusList, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.is_some() {
            window.focus(&self.body.focus_handle(cx), cx);
        } else {
            self.focus_list(window, cx);
        }
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }

    fn toggle_hints(&mut self, _: &ToggleHints, _: &mut Window, cx: &mut Context<Self>) {
        self.all_hints = !self.all_hints;
        cx.notify();
    }

    fn hints(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> &'static [(&'static str, &'static str)] {
        let editing = self.title.focus_handle(cx).is_focused(window)
            || self.body.focus_handle(cx).is_focused(window);
        if self.new_note.focus_handle(cx).is_focused(window) {
            &[("⏎", "create"), ("↓", "list"), ("esc", "clear")]
        } else if self.open.is_some() && editing {
            &[("esc", "done"), ("⌘R", "remind me")]
        } else if self.open.is_some() {
            &[("esc", "back"), ("⌘R", "remind me"), ("⌘⌫", "delete")]
        } else {
            // Most used first: the footer cuts these at HINTS_SHOWN.
            &[
                ("j k", "move"),
                ("⏎", "open"),
                ("⌘⌫", "delete"),
                ("⌘1", "tasks"),
                ("n", "new note"),
            ]
        }
    }

    fn render_row(
        &self,
        note: &Note,
        theme: Theme,
        list_focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = note.id;
        let selected = list_focused && self.selected == Some(id);
        let thumb =
            div()
                .flex_none()
                .w(px(44.))
                .h(px(28.))
                .when_some(note.shots.first(), |el, shot| {
                    el.rounded(px(4.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            img(self.shot_path(&shot.file))
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                });
        let title = note.title.trim();
        div()
            .id(ElementId::NamedInteger("note".into(), id.0 as u64))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(36.))
            .mx(px(12.))
            .px(px(10.))
            .rounded(px(6.))
            .when(selected, |el| el.bg(theme.accent))
            .when(!selected, |el| {
                el.hover(|el| el.bg(theme.accent.opacity(0.5)))
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    this.open_note(id, false, window, cx);
                } else {
                    this.selected = Some(id);
                    this.focus_list(window, cx);
                }
            }))
            .child(thumb)
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(title.is_empty(), |el| el.text_color(theme.muted_foreground))
                    .child(if title.is_empty() {
                        "Untitled".to_owned()
                    } else {
                        title.to_owned()
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(list_time(note.created_at, &self.now)),
            )
            .into_any_element()
    }

    fn render_list(&self, window: &Window, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let list_focused = self.list_focus.is_focused(window);
        let adding = self.new_note.focus_handle(cx).is_focused(window);
        let header = |label: &'static str| {
            div()
                .flex_none()
                .px(px(22.))
                .pt(px(16.))
                .pb(px(4.))
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.muted_foreground)
                .child(label)
                .into_any_element()
        };

        let mut list = div()
            .id("notes")
            .flex_1()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .mt(px(6.))
            .pb(px(12.));
        if self.notes.is_empty() {
            list = list.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .text_color(theme.muted_foreground)
                    .child("No notes yet.")
                    .child(
                        div()
                            .text_size(px(12.))
                            .child("Type above, or capture your screen from any app."),
                    ),
            );
        }
        let mut current = None;
        for note in &self.notes {
            let today = self.is_today(note);
            if current != Some(today) {
                list = list.child(header(if today { "Today" } else { "Earlier" }));
                current = Some(today);
            }
            list = list.child(self.render_row(note, theme, list_focused, cx));
        }

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                // Matches quick add on the Tasks tab.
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
                    .child(div().flex_1().child(self.new_note.clone())),
            )
            .child(list)
            .into_any_element()
    }

    fn render_note(
        &self,
        note: &Note,
        window: &Window,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shots = note.shots.len();
        let mut meta = stamp(note.created_at, &self.now);
        if shots > 0 {
            let noun = if shots == 1 {
                "screenshot"
            } else {
                "screenshots"
            };
            meta.push_str(&format!(" · {shots} {noun}"));
        }
        // Full width, never larger than the capture itself.
        let room = window.viewport_size().width - px(44.);
        let scale = window.scale_factor();
        let pictures = note.shots.iter().map(|shot| {
            let path = self.shot_path(&shot.file);
            let (width, height) = match self.shot_sizes.get(&shot.id).copied().flatten() {
                Some((w, h)) => {
                    let width = room.min(px(w as f32 / scale));
                    (width, width * (h as f32 / w as f32))
                }
                None => (room, room * 0.6),
            };
            div()
                .id(ElementId::NamedInteger("shot".into(), shot.id.0 as u64))
                .flex_none()
                .w(width)
                .h(height)
                .rounded(px(6.))
                .overflow_hidden()
                .border_1()
                .border_color(theme.border)
                .cursor_pointer()
                .on_click(move |_, _, _| system::open_file(&path))
                .child(
                    img(self.shot_path(&shot.file))
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
        });

        div()
            .id("note")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.note_scroll)
            .pb(px(22.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.title.focus_handle(cx).is_focused(window)
                        && !this.body.focus_handle(cx).is_focused(window)
                    {
                        window.focus(&this.note_focus, cx);
                    }
                }),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(22.))
                    .pt(px(6.))
                    .pb(px(2.))
                    .overflow_hidden()
                    .text_size(px(20.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(22.))
                    .pb(px(10.))
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(meta),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(22.))
                    .line_height(relative(1.5))
                    .child(self.body.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .px(px(22.))
                    .pt(px(14.))
                    .children(pictures),
            )
            .into_any_element()
    }
}

impl Focusable for NotesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        if self.open.is_some() {
            self.note_focus.clone()
        } else {
            self.list_focus.clone()
        }
    }
}

impl Render for NotesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_appearance(window.appearance());
        let open = self.open.and_then(|id| self.note(id)).cloned();
        let context = match &open {
            Some(_) if self.note_focus.is_focused(window) => "NoteOpen idle",
            Some(_) => "NoteOpen",
            None if self.list_focus.is_focused(window) => "NoteList",
            None => "Notes",
        };
        let content = match &open {
            Some(note) => self.render_note(note, window, theme, cx),
            None => self.render_list(window, theme, cx),
        };
        let notice = match (&self.error, &self.deleted) {
            (Some(error), _) => Notice::Error(error),
            (None, Some((note, _))) => Notice::Deleted(match note.title.trim() {
                "" => "Untitled",
                title => title,
            }),
            (None, None) => Notice::Hints(ui::fold_hints(self.hints(window, cx), self.all_hints)),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .key_context(context)
            .track_focus(if open.is_some() {
                &self.note_focus
            } else {
                &self.list_focus
            })
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_prev))
            .on_action(cx.listener(Self::open_selected))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::remind))
            .on_action(cx.listener(Self::focus_new_note))
            .on_action(cx.listener(Self::on_focus_list))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::toggle_hints))
            .child(content)
            .child(ui::footer(notice, theme))
    }
}

/// Whole days from `at` back to today: 0 today, 1 yesterday.
fn day_offset(at: Timestamp, now: &ZonedDateTime) -> i64 {
    let at = at.to_zoned_datetime(now.time_zone().clone());
    (now.date() - at.date()).get_days().into()
}

/// The time on a list row: `14:32` today, `Fri` this week, else `12 Dec`.
fn list_time(at: Timestamp, now: &ZonedDateTime) -> String {
    let zoned = at.to_zoned_datetime(now.time_zone().clone());
    match day_offset(at, now) {
        0 => zoned.strftime("%H:%M").to_string(),
        1..=6 => zoned.strftime("%a").to_string(),
        _ => zoned.strftime("%-d %b").to_string(),
    }
}

/// When a note was made, for its header: `Today 14:32`, `Fri 09:05`.
fn stamp(at: Timestamp, now: &ZonedDateTime) -> String {
    let zoned = at.to_zoned_datetime(now.time_zone().clone());
    let day = match day_offset(at, now) {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        2..=6 => zoned.strftime("%a").to_string(),
        _ => zoned.strftime("%-d %b").to_string(),
    };
    format!("{day} {}", zoned.strftime("%H:%M"))
}

/// Width and height from a PNG's header, without decoding the image.
fn png_size(path: &Path) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    let mut header = [0; 24];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    if header[..8] != SIGNATURE || &header[12..16] != b"IHDR" {
        return None;
    }
    let word = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    let (width, height) = (word(16), word(20));
    (width > 0 && height > 0).then_some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_times_get_coarser_with_age() {
        let now: ZonedDateTime = "2026-12-15T16:00[Europe/London]".parse().unwrap();
        let at = |s: &str| s.parse::<ZonedDateTime>().unwrap().timestamp();
        assert_eq!(
            list_time(at("2026-12-15T14:32[Europe/London]"), &now),
            "14:32"
        );
        assert_eq!(
            list_time(at("2026-12-11T09:00[Europe/London]"), &now),
            "Fri"
        );
        assert_eq!(
            list_time(at("2026-12-01T09:00[Europe/London]"), &now),
            "1 Dec"
        );
        assert_eq!(
            stamp(at("2026-12-15T14:32[Europe/London]"), &now),
            "Today 14:32"
        );
    }
}

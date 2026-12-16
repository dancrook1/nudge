// The demo window's state: a pure reducer over the same model as
// crates/core (tasks, steps, notes) and the app's view state
// (crates/app/src/view.rs, notes.rs). Nothing here touches the DOM.

import { isSameDay, parseWhen, splitQuickAdd } from "./when";

type Brand<T, B extends string> = T & { readonly __brand: B };
export type TaskId = Brand<number, "TaskId">;
export type StepId = Brand<number, "StepId">;
export type NoteId = Brand<number, "NoteId">;

export type Reminder =
  | { kind: "none" }
  | { kind: "pending"; at: Date }
  /** Already notified. Kept so the task still reads as overdue. */
  | { kind: "fired"; at: Date };

export type Author = { kind: "you" } | { kind: "agent"; name: string };
export type Step = { id: StepId; title: string; done: boolean };
export type Task = {
  id: TaskId;
  title: string;
  notes: string;
  reminder: Reminder;
  doneAt: Date | null;
  createdAt: Date;
  author: Author;
  steps: Step[];
};
export type Note = { id: NoteId; title: string; body: string; createdAt: Date; screenshots: number };

export type Field = { kind: "title" } | { kind: "when" } | { kind: "step"; step: StepId } | { kind: "newStep" };
export type RowMode =
  | { kind: "idle" }
  | { kind: "snoozing"; task: TaskId }
  | { kind: "editing"; task: TaskId; field: Field };

/** What has keyboard focus inside the window. `null` when the page has it. */
export type Focus = "quickAdd" | "list" | "editor" | "newNote" | "noteTitle" | "noteBody" | "remind";
export type Tab = "tasks" | "notes";
export type TextField = Exclude<Focus, "list">;

export type Banner = { id: number; task: TaskId; title: string };

export type State = {
  now: Date;
  nextId: number;
  tab: Tab;
  focus: Focus | null;
  tasks: Task[];
  selected: TaskId | null;
  open: { task: TaskId; step: StepId | null } | null;
  mode: RowMode;
  quickText: string;
  editorText: string;
  error: string | null;
  deletedTask: { task: Task; at: Date } | null;
  allHints: boolean;
  notes: Note[];
  noteSelected: NoteId | null;
  noteOpen: NoteId | null;
  newNoteText: string;
  deletedNote: { note: Note; at: Date } | null;
  remind: { note: NoteId; title: string; text: string; error: boolean } | null;
  banners: Banner[];
};

export const SNOOZE = [
  { key: "1", label: "15m", phrase: "in 15m" },
  { key: "2", label: "1h", phrase: "in 1h" },
  { key: "3", label: "3h", phrase: "in 3h" },
  { key: "4", label: "Tomorrow", phrase: "tomorrow" },
] as const;

const UNDO_FOR_MS = 10_000;

export const SECTIONS = ["Now", "Today", "Later", "Anytime", "Done today"] as const;
export type Section = (typeof SECTIONS)[number];

export const reminderAt = (r: Reminder) => (r.kind === "none" ? null : r.at);

export function sectionOf(task: Task, now: Date): Section {
  if (task.doneAt) return "Done today";
  const at = reminderAt(task.reminder);
  if (!at) return "Anytime";
  if (at <= now) return "Now";
  return isSameDay(at, now) ? "Today" : "Later";
}

/** Open tasks soonest first, then today's done ones, grouped by section. */
export function taskRows(state: State): { section: Section; task: Task }[] {
  const time = (t: Task) => reminderAt(t.reminder)?.getTime() ?? Infinity;
  const open = state.tasks
    .filter((t) => !t.doneAt)
    .sort((a, b) => time(a) - time(b) || b.createdAt.getTime() - a.createdAt.getTime() || b.id - a.id);
  const done = state.tasks
    .filter((t) => t.doneAt && isSameDay(t.doneAt, state.now))
    .sort((a, b) => b.doneAt!.getTime() - a.doneAt!.getTime() || b.id - a.id);
  return [...open, ...done]
    .map((task) => ({ section: sectionOf(task, state.now), task }))
    .sort((a, b) => SECTIONS.indexOf(a.section) - SECTIONS.indexOf(b.section));
}

export const notesNewestFirst = (state: State) =>
  [...state.notes].sort((a, b) => b.createdAt.getTime() - a.createdAt.getTime() || b.id - a.id);

/** The index `delta` places from `current`, kept inside the list. The first index when nothing is current. */
function moved<T>(ids: T[], current: T | null, delta: number) {
  const ix = current === null ? -1 : ids.indexOf(current);
  return ix < 0 ? 0 : Math.max(0, Math.min(ids.length - 1, ix + delta));
}

// ---------- seed ----------

export function initialState(now: Date): State {
  let nextId = 1;
  const id = <T extends number>() => nextId++ as T;
  const minutes = (n: number) => new Date(now.getTime() + n * 60_000);
  const when = (phrase: string): Reminder => {
    const at = parseWhen(phrase, now);
    return at ? { kind: "pending", at } : { kind: "none" };
  };
  const task = (title: string, rest: Partial<Task> = {}): Task => ({
    id: id(), title, notes: "", reminder: { kind: "none" }, doneAt: null,
    createdAt: minutes(-600 + nextId * 10), author: { kind: "you" }, steps: [], ...rest,
  });
  const agent = (name: string): Author => ({ kind: "agent", name });
  const step = (title: string, done = false): Step => ({ id: id(), title, done });
  const shotAt = minutes(-38);

  // The same list as the screenshots on the page.
  return {
    now, tab: "tasks", focus: null,
    tasks: [
      task("Reply to Sam about the invoice", { reminder: { kind: "fired", at: minutes(-62) } }),
      task("Put the bins out", { reminder: { kind: "pending", at: minutes(45) } }),
      task("Check the staging deploy went out", {
        notes: "Release 0.4.2. Migrations ran on the copy first.", reminder: when("tomorrow 9am"), author: agent("claude-code"),
        steps: [step("Run the smoke tests", true), step("Check Sentry for new errors"), step("Post the changelog in #releases")],
      }),
      task("Look at the flaky checkout test", { reminder: when("tomorrow 2pm"), author: agent("codex") }),
      task("Renew the domain", { reminder: when("fri 10am") }),
      task("Read the GPUI text input example"),
      task("Order more coffee beans"),
      task("Write up the release notes", { doneAt: minutes(-40), author: agent("claude-code") }),
      task("Call the dentist", { doneAt: minutes(-90), reminder: { kind: "fired", at: minutes(-180) } }),
    ],
    selected: null, open: null, mode: { kind: "idle" },
    quickText: "", editorText: "", error: null, deletedTask: null, allHints: false,
    notes: [
      { id: id(), title: `Screenshot ${String(shotAt.getHours()).padStart(2, "0")}:${String(shotAt.getMinutes()).padStart(2, "0")}`, body: "Only fails on CI. A retry passes, so probably a timing thing in the cart fixture.", createdAt: shotAt, screenshots: 1 },
      { id: id(), title: "Landing page ideas", body: "Put the real app in the hero.\nLet people type a task and watch the time chip appear.", createdAt: minutes(-160), screenshots: 0 },
      { id: id(), title: "Standup", body: "Shipped steps. Notes search next, maybe.", createdAt: minutes(-60 * 26), screenshots: 0 },
      { id: id(), title: "Books Sam mentioned", body: "The Design of Everyday Things\nA Philosophy of Software Design", createdAt: minutes(-60 * 24 * 5), screenshots: 0 },
    ],
    noteSelected: null, noteOpen: null, newNoteText: "", deletedNote: null,
    remind: null, banners: [], nextId,
  };
}

// ---------- actions ----------

export type Action =
  | { type: "tick"; now: Date }
  | { type: "focus"; focus: Focus | null }
  | { type: "tab"; tab: Tab }
  | { type: "type"; field: TextField; value: string }
  | { type: "submit"; open?: boolean }
  | { type: "cancel" }
  | { type: "focusList" }
  | { type: "focusAdd" }
  | { type: "move"; delta: number }
  | { type: "toggleDone" }
  | { type: "toggleTask"; task: TaskId }
  | { type: "toggleStep"; step: StepId }
  | { type: "selectTask"; task: TaskId }
  | { type: "selectStep"; step: StepId }
  | { type: "openTask" }
  | { type: "snooze" }
  | { type: "reschedule"; task: TaskId; phrase: string }
  | { type: "edit" }
  | { type: "startEditing"; task: TaskId; field: Field }
  | { type: "delete" }
  | { type: "undo" }
  | { type: "dismiss" }
  | { type: "toggleHints" }
  | { type: "addStep" }
  | { type: "selectNote"; note: NoteId }
  | { type: "openNote"; note: NoteId }
  | { type: "closeNote" }
  | { type: "remindNote" }
  | { type: "remindWith"; phrase: string }
  | { type: "agentAdd"; author: string; text: string; notes?: string; steps?: string[] }
  | { type: "remindIn"; title: string; ms: number }
  | { type: "banner"; id: number; action: "done" | "snooze" | "dismiss" };

const mapTask = (s: State, id: TaskId, f: (t: Task) => Task): State => ({
  ...s, tasks: s.tasks.map((t) => (t.id === id ? f(t) : t)),
});
const mapStep = (s: State, id: StepId, f: (st: Step) => Step): State => ({
  ...s, tasks: s.tasks.map((t) => (t.steps.some((st) => st.id === id) ? { ...t, steps: t.steps.map((st) => (st.id === id ? f(st) : st)) } : t)),
});
const takeId = <T extends number>(s: State): [T, State] => [s.nextId as T, { ...s, nextId: s.nextId + 1 }];

const selectedTask = (s: State) => s.tasks.find((t) => t.id === s.selected) ?? null;
const openStep = (s: State) =>
  s.open ? (s.tasks.find((t) => t.id === s.open!.task)?.steps.find((st) => st.id === s.open!.step) ?? null) : null;

/** The row to land on after `id` leaves the list. */
function neighbour(s: State, id: TaskId) {
  const ids = taskRows(s).map((r) => r.task.id);
  const ix = ids.indexOf(id);
  return ids[ix + 1] ?? ids[ix - 1] ?? null;
}

const focusList = (s: State): State => ({ ...s, focus: "list", mode: s.mode.kind === "editing" ? { kind: "idle" } : s.mode });

function startEditing(s: State, task: TaskId, field: Field, text: string): State {
  return { ...s, mode: { kind: "editing", task, field }, editorText: text, focus: "editor" };
}

/** Opens a task under its row on its first unticked step. With no steps yet, starts typing the first. */
function expand(s: State, id: TaskId): State {
  const task = s.tasks.find((t) => t.id === id);
  const first = (task?.steps.find((st) => !st.done) ?? task?.steps[0])?.id ?? null;
  const next = { ...s, open: { task: id, step: first }, selected: id };
  return first === null ? startEditing(next, id, { kind: "newStep" }, "") : focusList(next);
}

function toggleTask(s: State, id: TaskId): State {
  const task = s.tasks.find((t) => t.id === id);
  if (!task) return s;
  // Finishing a task moves it to the bottom, so keep the cursor where the eye is.
  const landOn = task.doneAt ? id : neighbour(s, id);
  const next = mapTask(s, id, (t) => ({ ...t, doneAt: t.doneAt ? null : s.now }));
  return { ...next, mode: { kind: "idle" }, selected: landOn ?? s.selected };
}

function reschedule(s: State, id: TaskId, phrase: string): State {
  const at = parseWhen(phrase, s.now);
  if (!at) return { ...s, error: `Couldn't read "${phrase}" as a time` };
  return { ...mapTask(s, id, (t) => ({ ...t, reminder: { kind: "pending", at } })), mode: { kind: "idle" }, selected: id };
}

function insertTask(s: State, fields: Omit<Task, "id" | "createdAt" | "doneAt">): [Task, State] {
  const [id, next] = takeId<TaskId>(s);
  const task: Task = { id, createdAt: s.now, doneAt: null, ...fields };
  return [task, { ...next, tasks: [...next.tasks, task] }];
}

/** Adds a task typed the quick add way: a title, optionally ending in a time. */
function addTask(s: State, text: string, author: Author, extra: Partial<Pick<Task, "notes" | "steps">> = {}): [Task | null, State] {
  const parsed = splitQuickAdd(text, s.now);
  const title = parsed.title.trim();
  if (!title) return [null, s];
  return insertTask(s, {
    title, notes: "", steps: [], author, ...extra,
    reminder: parsed.at ? { kind: "pending", at: parsed.at } : { kind: "none" },
  });
}

function submitEditor(s: State): State {
  if (s.mode.kind !== "editing") return s;
  const { task: id, field } = s.mode;
  const text = s.editorText.trim();
  switch (field.kind) {
    // Enter adds the step and stays ready for the next. Enter on an empty line stops.
    case "newStep": {
      if (!text) return focusList(s);
      const [stepId, next] = takeId<StepId>(s);
      const added = mapTask(next, id, (t) => ({ ...t, steps: [...t.steps, { id: stepId, title: text, done: false }] }));
      return { ...added, editorText: "", open: added.open && { ...added.open, step: stepId } };
    }
    case "step":
      return focusList(text ? mapStep(s, field.step, (st) => ({ ...st, title: text })) : s);
    case "when": {
      const next = reschedule(s, id, s.editorText);
      return next.error ? next : focusList(next);
    }
    case "title": {
      // Saving untouched text must not reparse a title like "Call Sam tomorrow".
      if (s.tasks.some((t) => t.id === id && t.title === s.editorText)) return focusList(s);
      const parsed = splitQuickAdd(s.editorText, s.now);
      if (!parsed.title.trim()) return s;
      return focusList(mapTask(s, id, (t) => ({
        ...t, title: parsed.title.trim(), reminder: parsed.at ? { kind: "pending", at: parsed.at } : t.reminder,
      })));
    }
  }
}

function deleteSelected(s: State): State {
  const step = openStep(s);
  if (s.open && step) {
    const steps = s.tasks.find((t) => t.id === s.open!.task)!.steps;
    const ix = steps.indexOf(step);
    const landOn = steps[ix + 1] ?? steps[ix - 1] ?? null;
    const next = mapTask(s, s.open.task, (t) => ({ ...t, steps: t.steps.filter((st) => st.id !== step.id) }));
    return { ...next, open: { ...s.open, step: landOn?.id ?? null }, mode: { kind: "idle" } };
  }
  const task = selectedTask(s);
  if (!task) return s;
  return {
    ...s,
    tasks: s.tasks.filter((t) => t.id !== task.id),
    deletedTask: { task, at: s.now },
    selected: neighbour(s, task.id),
    open: s.open?.task === task.id ? null : s.open,
    mode: { kind: "idle" },
  };
}

function deleteNote(s: State): State {
  const id = s.noteOpen ?? s.noteSelected;
  const note = s.notes.find((n) => n.id === id);
  if (!note) return s;
  const ids = notesNewestFirst(s).map((n) => n.id);
  const ix = ids.indexOf(note.id);
  return {
    ...s, notes: s.notes.filter((n) => n !== note), deletedNote: { note, at: s.now },
    noteSelected: ids[ix + 1] ?? ids[ix - 1] ?? null, noteOpen: null, focus: "list",
  };
}

function remindWith(s: State, phrase: string): State {
  if (!s.remind) return s;
  const at = parseWhen(phrase, s.now);
  if (!at) return { ...s, remind: { ...s.remind, error: true } };
  const note = s.notes.find((n) => n.id === s.remind!.note);
  const [task, next] = insertTask(s, {
    title: s.remind.title, notes: note?.body ?? "", steps: [], author: { kind: "you" }, reminder: { kind: "pending", at },
  });
  return { ...next, remind: null, noteOpen: null, tab: "tasks", selected: task.id, focus: "list" };
}

/** Marks due reminders fired and raises a notification for each. */
function fireDue(s: State): State {
  const due = s.tasks.filter((t) => !t.doneAt && t.reminder.kind === "pending" && t.reminder.at <= s.now);
  if (!due.length) return s;
  let next = s;
  const banners: Banner[] = [];
  for (const t of due) {
    next = mapTask(next, t.id, (x) => ({ ...x, reminder: { kind: "fired", at: reminderAt(x.reminder)! } }));
    banners.push({ id: next.nextId, task: t.id, title: t.title });
    next = { ...next, nextId: next.nextId + 1 };
  }
  return { ...next, banners: [...banners, ...next.banners] };
}

export function reducer(s: State, action: Action): State {
  switch (action.type) {
    case "tick": {
      const now = action.now;
      const expired = (d: { at: Date } | null) => d && now.getTime() - d.at.getTime() > UNDO_FOR_MS;
      return fireDue({
        ...s, now,
        deletedTask: expired(s.deletedTask) ? null : s.deletedTask,
        deletedNote: expired(s.deletedNote) ? null : s.deletedNote,
      });
    }
    case "focus":
      if (action.focus === s.focus) return s;
      // Leaving an editor any way but Enter cancels it, as in the app.
      return { ...s, focus: action.focus, mode: s.mode.kind === "editing" && action.focus !== "editor" ? { kind: "idle" } : s.mode };
    case "tab":
      return { ...s, tab: action.tab, remind: null, focus: "list", mode: { kind: "idle" } };
    case "type": {
      const v = action.value;
      switch (action.field) {
        case "quickAdd": return { ...s, quickText: v };
        case "editor": return { ...s, editorText: v };
        case "newNote": return { ...s, newNoteText: v };
        case "noteTitle": return { ...s, notes: s.notes.map((n) => (n.id === s.noteOpen ? { ...n, title: v } : n)) };
        case "noteBody": return { ...s, notes: s.notes.map((n) => (n.id === s.noteOpen ? { ...n, body: v } : n)) };
        case "remind": return s.remind ? { ...s, remind: { ...s.remind, text: v, error: false } } : s;
      }
      return s;
    }
    case "submit":
      switch (s.focus) {
        case "quickAdd": {
          const [task, next] = addTask(s, s.quickText, { kind: "you" });
          if (!task) return focusList(s);
          const added = { ...next, quickText: "", selected: task.id };
          return action.open ? expand(added, task.id) : added;
        }
        case "editor": return submitEditor(s);
        case "newNote": {
          const title = s.newNoteText.trim();
          if (!title) return { ...s, focus: "list" };
          const [id, next] = takeId<NoteId>(s);
          return {
            ...next, notes: [...next.notes, { id, title, body: "", createdAt: s.now, screenshots: 0 }],
            newNoteText: "", noteOpen: id, noteSelected: id, focus: "noteBody",
          };
        }
        case "noteTitle": return { ...s, focus: "noteBody" };
        case "remind": return remindWith(s, s.remind?.text ?? "");
        default: return s;
      }
    case "cancel":
      switch (s.focus) {
        case "quickAdd": return s.quickText ? { ...s, quickText: "" } : focusList(s);
        case "newNote": return s.newNoteText ? { ...s, newNoteText: "" } : { ...s, focus: "list" };
        case "remind": return { ...s, remind: null, focus: "list" };
        default: return focusList(s);
      }
    case "focusList":
      return focusList(s);
    case "focusAdd":
      return { ...s, mode: { kind: "idle" }, focus: s.tab === "tasks" ? "quickAdd" : "newNote" };
    case "move": {
      if (s.tab === "notes") {
        const ids = notesNewestFirst(s).map((n) => n.id);
        return ids.length ? { ...s, noteSelected: ids[moved(ids, s.noteSelected, action.delta)] } : s;
      }
      const steps = s.open ? (s.tasks.find((t) => t.id === s.open!.task)?.steps ?? []) : [];
      if (s.open && steps.length) {
        const ids = steps.map((st) => st.id);
        return { ...s, open: { ...s.open, step: ids[moved(ids, s.open.step, action.delta)] } };
      }
      const ids = taskRows(s).map((r) => r.task.id);
      if (!ids.length) return s;
      return { ...s, selected: ids[moved(ids, s.selected, action.delta)], mode: s.mode.kind === "snoozing" ? { kind: "idle" } : s.mode };
    }
    case "toggleDone": {
      const step = openStep(s);
      if (step) return mapStep(s, step.id, (st) => ({ ...st, done: !st.done }));
      return s.selected === null ? s : toggleTask(s, s.selected);
    }
    case "toggleTask":
      return { ...toggleTask(s, action.task), focus: "list" };
    case "toggleStep":
      return { ...mapStep(s, action.step, (st) => ({ ...st, done: !st.done })), focus: "list" };
    case "selectTask":
      return { ...focusList(s), selected: action.task };
    case "selectStep":
      return s.open ? { ...focusList(s), open: { ...s.open, step: action.step } } : s;
    case "openTask":
      if (s.selected === null) return s;
      return s.open?.task === s.selected ? focusList({ ...s, open: null }) : expand(s, s.selected);
    case "snooze": {
      const task = selectedTask(s);
      if (!task || task.doneAt) return s;
      const on = s.mode.kind === "snoozing" && s.mode.task === task.id;
      return { ...s, mode: on ? { kind: "idle" } : { kind: "snoozing", task: task.id } };
    }
    case "reschedule":
      return { ...reschedule(s, action.task, action.phrase), focus: "list" };
    case "edit": {
      if (s.open) {
        const step = openStep(s);
        return step
          ? startEditing(s, s.open.task, { kind: "step", step: step.id }, step.title)
          : startEditing(s, s.open.task, { kind: "newStep" }, "");
      }
      const task = selectedTask(s);
      return task ? startEditing(s, task.id, { kind: "title" }, task.title) : s;
    }
    case "startEditing":
      return startEditing({ ...s, selected: action.task }, action.task, action.field, "");
    case "delete":
      return s.tab === "tasks" ? deleteSelected(s) : deleteNote(s);
    case "undo":
      if (s.tab === "notes") {
        return s.deletedNote ? { ...s, notes: [...s.notes, s.deletedNote.note], noteSelected: s.deletedNote.note.id, deletedNote: null } : s;
      }
      return s.deletedTask ? { ...s, tasks: [...s.tasks, s.deletedTask.task], selected: s.deletedTask.task.id, deletedTask: null } : s;
    case "dismiss":
      if (s.tab === "notes") return s.noteOpen !== null ? { ...s, noteOpen: null } : { ...s, noteSelected: null };
      // Esc peels back one layer at a time.
      return { ...s, open: s.mode.kind === "idle" && !s.error ? null : s.open, mode: { kind: "idle" }, error: null };
    case "toggleHints":
      return { ...s, allHints: !s.allHints };
    case "addStep":
      return s.open ? startEditing(s, s.open.task, { kind: "newStep" }, "") : s;
    case "selectNote":
      return { ...s, noteSelected: action.note, focus: "list" };
    case "openNote":
      return { ...s, noteOpen: action.note, noteSelected: action.note, focus: "list" };
    case "closeNote":
      return { ...s, noteOpen: null, focus: "list" };
    case "remindNote": {
      const note = s.notes.find((n) => n.id === s.noteOpen);
      return note ? { ...s, remind: { note: note.id, title: note.title.trim() || "Untitled", text: "", error: false }, focus: "remind" } : s;
    }
    case "remindWith":
      return remindWith(s, action.phrase);
    case "agentAdd": {
      let next = s;
      const steps: Step[] = [];
      for (const title of action.steps ?? []) {
        const [id, n] = takeId<StepId>(next);
        steps.push({ id, title, done: false });
        next = n;
      }
      return addTask(next, action.text, { kind: "agent", name: action.author }, { notes: action.notes ?? "", steps })[1];
    }
    case "remindIn": {
      const at = new Date(s.now.getTime() + action.ms);
      return insertTask(s, { title: action.title, notes: "", steps: [], author: { kind: "you" }, reminder: { kind: "pending", at } })[1];
    }
    case "banner": {
      const banner = s.banners.find((b) => b.id === action.id);
      const next = { ...s, banners: s.banners.filter((b) => b.id !== action.id) };
      if (!banner || action.action === "dismiss") return next;
      if (action.action === "done") return mapTask(next, banner.task, (t) => ({ ...t, doneAt: s.now }));
      return reschedule(next, banner.task, "in 15m");
    }
  }
}

// ---------- keys ----------

type Key = { key: string; meta: boolean };
type Binding = readonly [key: string, meta: boolean, action: Action];

// The app's keymaps (view.rs and notes.rs `bindings`), by where focus is.
const TEXT_INPUT: Binding[] = [
  ["Enter", false, { type: "submit" }],
  ["Escape", false, { type: "cancel" }],
  ["ArrowDown", false, { type: "focusList" }],
];
const TASK_LIST: Binding[] = [
  ["j", false, { type: "move", delta: 1 }],
  ["ArrowDown", false, { type: "move", delta: 1 }],
  ["k", false, { type: "move", delta: -1 }],
  ["ArrowUp", false, { type: "move", delta: -1 }],
  ["x", false, { type: "toggleDone" }],
  [" ", false, { type: "toggleDone" }],
  ["s", false, { type: "snooze" }],
  ["Enter", false, { type: "edit" }],
  ["Enter", true, { type: "openTask" }],
  ["Backspace", true, { type: "delete" }],
  ["z", true, { type: "undo" }],
  ["?", false, { type: "toggleHints" }],
  ["a", false, { type: "addStep" }],
  ["n", false, { type: "focusAdd" }],
  ["/", false, { type: "focusAdd" }],
  ["Escape", false, { type: "dismiss" }],
];
const NOTE_LIST: Binding[] = [
  ["j", false, { type: "move", delta: 1 }],
  ["ArrowDown", false, { type: "move", delta: 1 }],
  ["k", false, { type: "move", delta: -1 }],
  ["ArrowUp", false, { type: "move", delta: -1 }],
  ["Backspace", true, { type: "delete" }],
  ["z", true, { type: "undo" }],
  ["?", false, { type: "toggleHints" }],
  ["n", false, { type: "focusAdd" }],
  ["/", false, { type: "focusAdd" }],
  ["Escape", false, { type: "dismiss" }],
];
const NOTE_OPEN: Binding[] = [
  ["Escape", false, { type: "closeNote" }],
  ["Backspace", true, { type: "delete" }],
  ["r", true, { type: "remindNote" }],
];
const NOTE_EDITING: Binding[] = [
  ["Escape", false, { type: "focusList" }],
  ["Enter", false, { type: "submit" }],
  ["r", true, { type: "remindNote" }],
];
const EVERYWHERE: Binding[] = [
  ["1", true, { type: "tab", tab: "tasks" }],
  ["2", true, { type: "tab", tab: "notes" }],
];

// Shift or caps lock can upper-case a letter under ⌘, so ⌘Z still matches "z".
const find = (bindings: Binding[], { key, meta }: Key) => {
  const pressed = meta && key.length === 1 ? key.toLowerCase() : key;
  return bindings.find(([k, m]) => m === meta && k === pressed)?.[2] ?? null;
};

/** What a key press does, or `null` to let the browser have it. */
export function actionForKey(s: State, k: Key): Action | null {
  const global = find(EVERYWHERE, k);
  if (global) return global;
  const plain = !k.meta;
  switch (s.focus) {
    case null:
      return null;
    case "quickAdd":
      return k.key === "Enter" ? { type: "submit", open: k.meta } : find(TEXT_INPUT, k);
    case "editor":
    case "newNote":
      return find(TEXT_INPUT, k);
    case "noteTitle":
      return find(NOTE_EDITING, k);
    case "noteBody":
      // Enter makes a new line in the body.
      return k.key === "Enter" ? null : find(NOTE_EDITING, k);
    case "remind": {
      const snooze = SNOOZE.find((x) => x.key === k.key);
      if (plain && snooze && !s.remind?.text) return { type: "remindWith", phrase: snooze.phrase };
      return find(TEXT_INPUT.filter(([key]) => key !== "ArrowDown"), k);
    }
    case "list": {
      if (s.tab === "notes") {
        if (s.noteOpen !== null) return find(NOTE_OPEN, k);
        if (k.key === "Enter" && plain) return s.noteSelected === null ? null : { type: "openNote", note: s.noteSelected };
        return find(NOTE_LIST, k);
      }
      // Digits and "t" mean something only while the snooze strip is open.
      if (s.mode.kind === "snoozing" && plain) {
        const snooze = SNOOZE.find((x) => x.key === k.key);
        if (snooze) return { type: "reschedule", task: s.mode.task, phrase: snooze.phrase };
        if (k.key === "t") return { type: "startEditing", task: s.mode.task, field: { kind: "when" } };
      }
      return find(TASK_LIST, k);
    }
  }
}

/** The footer's keys for where focus is. Most used first: the footer shows four until "?". */
export function hints(s: State): (readonly [string, string])[] {
  if (s.tab === "notes") {
    if (s.focus === "newNote") return [["⏎", "create"], ["↓", "list"], ["esc", "clear"]];
    if (s.noteOpen !== null && (s.focus === "noteTitle" || s.focus === "noteBody" || s.focus === "remind")) return [["esc", "done"], ["⌘R", "remind me"]];
    if (s.noteOpen !== null) return [["esc", "back"], ["⌘R", "remind me"], ["⌘⌫", "delete"]];
    return [["j k", "move"], ["⏎", "open"], ["⌘⌫", "delete"], ["⌘1", "tasks"], ["n", "new note"]];
  }
  if (s.focus === "quickAdd") return [["⏎", "add"], ["⌘⏎", "add with steps"], ["↓", "list"], ["esc", "clear"]];
  if (s.mode.kind === "snoozing") return [["1–4", "snooze"], ["t", "type a time"], ["esc", "cancel"]];
  if (s.mode.kind === "editing") return s.mode.field.kind === "newStep" ? [["⏎", "add step"], ["esc", "done"]] : [["⏎", "save"], ["esc", "cancel"]];
  if (s.open) return [["j k", "step"], ["x", "tick"], ["a", "add step"], ["esc", "close"], ["⏎", "edit"], ["⌘⌫", "delete"]];
  return [["j k", "move"], ["x", "done"], ["⏎", "edit"], ["⌘⏎", "open"], ["s", "snooze"], ["⌘⌫", "delete"]];
}

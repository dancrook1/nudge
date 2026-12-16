"use client";

import { type Dispatch, type FocusEvent, type KeyboardEvent, type ReactNode, useEffect, useLayoutEffect, useRef } from "react";
import {
  type Action, type Focus, type Note, type Section, type State, type Task, type TextField,
  SNOOZE, actionForKey, hints, notesNewestFirst, reminderAt, taskRows,
} from "./model";
import { ago, describe, isSameDay, listTime, parseWhen, splitQuickAdd, stamp } from "./when";
import "./demo.css";

type Props = { state: State; dispatch: Dispatch<Action> };

const HINTS_SHOWN = 4;

/** Where focus is, from the element that has it. A clicked button counts as the window itself. */
const focusOf = (el: EventTarget | null, root: HTMLElement): Focus | null => {
  if (!(el instanceof HTMLElement) || !root.contains(el)) return null;
  return (el.dataset.focus as Focus | undefined) ?? "list";
};

/** The app's main window: title bar with the two tabs, the tab on show and its key bar. */
export function NudgeWindow({ state, dispatch }: Props) {
  const root = useRef<HTMLDivElement>(null);

  // State says where focus should be; move the DOM there when they differ.
  useEffect(() => {
    const el = root.current;
    if (!el || state.focus === null) return;
    const target = state.focus === "list" ? el : el.querySelector<HTMLElement>(`[data-focus="${state.focus}"]`);
    if (!target || document.activeElement === target) return;
    target.focus({ preventScroll: true });
    if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
      target.setSelectionRange(target.value.length, target.value.length);
    }
  }, [state.focus, state.mode, state.tab, state.noteOpen, state.remind]);

  // Keep the selected row or step inside the list without scrolling the page.
  useLayoutEffect(() => {
    const list = root.current?.querySelector<HTMLElement>(".nd-list");
    const el = list?.querySelector<HTMLElement>(".nd-row.sel, .nd-line.cur, .nd-hl input");
    if (!list || !el) return;
    const r = el.getBoundingClientRect();
    const lr = list.getBoundingClientRect();
    if (r.bottom > lr.bottom) list.scrollTop += r.bottom - lr.bottom + 8;
    else if (r.top < lr.top) list.scrollTop -= lr.top - r.top + 8;
  }, [state.selected, state.open, state.mode, state.noteSelected]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    const action = actionForKey(state, { key: e.key, meta: e.metaKey || e.ctrlKey });
    if (!action) return;
    e.preventDefault();
    dispatch(action);
  };
  const onFocus = (e: FocusEvent) => {
    const focus = focusOf(e.target, e.currentTarget as HTMLElement);
    if (focus !== state.focus) dispatch({ type: "focus", focus });
  };
  const onBlur = (e: FocusEvent) => {
    if (!e.currentTarget.contains(e.relatedTarget as Node | null)) dispatch({ type: "focus", focus: null });
  };

  return (
    <div
      ref={root}
      className="nd-window"
      tabIndex={0}
      role="application"
      aria-label="Nudge, running in your browser"
      onKeyDown={onKeyDown}
      onFocus={onFocus}
      onBlur={onBlur}
    >
      <div className="nd-titlebar">
        <div className="nd-lights" aria-hidden><i /><i /><i /></div>
        <div className="nd-tabs" role="tablist">
          {(["tasks", "notes"] as const).map((tab) => (
            <button key={tab} role="tab" tabIndex={-1} aria-selected={state.tab === tab} onClick={() => dispatch({ type: "tab", tab })}>
              {tab === "tasks" ? "Tasks" : "Notes"}
            </button>
          ))}
        </div>
      </div>
      {state.tab === "tasks" ? <TasksTab state={state} dispatch={dispatch} /> : <NotesTab state={state} dispatch={dispatch} />}
    </div>
  );
}

// ---------- shared pieces ----------

function Kbd({ children }: { children: string }) {
  return <span className="nd-kbd">{children}</span>;
}

type Notice = { kind: "error"; text: string } | { kind: "deleted"; title: string } | { kind: "hints"; keys: (readonly [string, string])[]; all: boolean };

function Footer({ notice }: { notice: Notice }) {
  if (notice.kind === "error") return <div className="nd-footer"><span className="nd-error">{notice.text}</span></div>;
  if (notice.kind === "deleted") {
    return (
      <div className="nd-footer">
        <span className="nd-hint"><span className="nd-ell">Deleted &quot;{notice.title}&quot;</span><Kbd>⌘Z</Kbd>undo</span>
      </div>
    );
  }
  const long = notice.keys.length > HINTS_SHOWN;
  const keys = long && !notice.all ? notice.keys.slice(0, HINTS_SHOWN) : notice.keys;
  const shown = long ? [...keys, ["?", notice.all ? "less" : "more"] as const] : keys;
  return (
    <div className="nd-footer">
      {shown.map(([key, label]) => <span className="nd-hint" key={key + label}><Kbd>{key}</Kbd>{label}</span>)}
    </div>
  );
}

/** A one-line input. With `phraseStart`, the text from there on shows in grey, as quick add does with a time. */
function HighlightInput({ field, value, placeholder, phraseStart = null, dispatch }: {
  field: TextField; value: string; placeholder: string; phraseStart?: number | null; dispatch: Dispatch<Action>;
}) {
  const mirror = useRef<HTMLDivElement>(null);
  const sync = (e: { currentTarget: HTMLInputElement }) => {
    if (mirror.current) mirror.current.scrollLeft = e.currentTarget.scrollLeft;
  };
  return (
    <div className="nd-hl">
      <div className="nd-mirror" ref={mirror} aria-hidden>
        {phraseStart === null ? value : <>{value.slice(0, phraseStart)}<span>{value.slice(phraseStart)}</span></>}
      </div>
      <input
        data-focus={field}
        value={value}
        placeholder={placeholder}
        spellCheck={false}
        autoComplete="off"
        aria-label={placeholder}
        onChange={(e) => { dispatch({ type: "type", field, value: e.target.value }); sync(e); }}
        onSelect={sync}
        onScroll={sync}
      />
    </div>
  );
}

function SnoozeChips({ onPick, children }: { onPick: (phrase: string) => void; children?: ReactNode }) {
  return (
    <div className="nd-chips">
      {SNOOZE.map(({ key, label, phrase }) => (
        <button key={key} className="nd-chip" tabIndex={-1} onClick={() => onPick(phrase)}><span>{key}</span>{label}</button>
      ))}
      {children}
    </div>
  );
}

// ---------- tasks ----------

function TasksTab({ state, dispatch }: Props) {
  const adding = state.focus === "quickAdd";
  const quick = state.quickText ? splitQuickAdd(state.quickText, state.now) : null;
  const rows = taskRows(state);
  const notice: Notice = state.error
    ? { kind: "error", text: state.error }
    : state.deletedTask ? { kind: "deleted", title: state.deletedTask.task.title }
    : { kind: "hints", keys: hints(state), all: state.allHints };

  return (
    <>
      <div className="nd-panel">
        {/* Lined up with the rows: "+" sits in the checkbox column. */}
        <div className={`nd-quick ${adding ? "on" : ""}`}>
          <div className="nd-plus">+</div>
          <div className="nd-grow">
            <HighlightInput field="quickAdd" value={state.quickText} placeholder="Add a task" phraseStart={quick?.phraseStart} dispatch={dispatch} />
          </div>
          {quick?.at && <span className="nd-timechip">{describe(quick.at, state.now)}</span>}
        </div>
        <div className="nd-list" onMouseDown={(e) => { if (e.target === e.currentTarget) dispatch({ type: "focusList" }); }}>
          {rows.length === 0 && (
            <div className="nd-empty"><div>Nothing to do</div><div className="nd-soft">Type above, or ask an agent to add something.</div></div>
          )}
          {rows.map(({ section, task }, i) => (
            <TaskItem key={task.id} section={section} task={task} header={i === 0 || rows[i - 1].section !== section} state={state} dispatch={dispatch} />
          ))}
        </div>
      </div>
      <Footer notice={notice} />
    </>
  );
}

function TaskItem({ section, task, header, state, dispatch }: Props & { section: Section; task: Task; header: boolean }) {
  const { mode, now } = state;
  const listFocused = state.focus === "list";
  const open = state.open?.task === task.id;
  const selected = state.selected === task.id && (listFocused || mode.kind !== "idle");
  const editing = mode.kind === "editing" && mode.task === task.id && (mode.field.kind === "title" || mode.field.kind === "when") ? mode.field.kind : null;
  const done = task.doneAt !== null;
  const at = reminderAt(task.reminder);

  let when: { label: string; tone: "" | "late" | "ink" } | null = null;
  if (editing) {
    const preview = editing === "title" ? splitQuickAdd(state.editorText, now).at : parseWhen(state.editorText, now);
    when = preview && { label: describe(preview, now), tone: "ink" };
  } else if (at && section !== "Done today") {
    // The "Today" header already says the day.
    when = section === "Now" ? { label: ago(at, now), tone: "late" }
      : { label: section === "Today" ? describe(at, now).replace(/^Today /, "") : describe(at, now), tone: "" };
  }
  const ticked = task.steps.filter((s) => s.done).length;
  const fresh = now.getTime() - task.createdAt.getTime() < 1500;

  return (
    <>
      {header && <div className="nd-section">{section}</div>}
      <div
        className={`nd-row ${open ? "open" : selected ? "sel" : ""} ${fresh ? "fresh" : ""}`}
        onClick={() => { if (!editing) dispatch({ type: "selectTask", task: task.id }); }}
        onDoubleClick={() => { dispatch({ type: "selectTask", task: task.id }); dispatch({ type: "edit" }); }}
      >
        <button
          className={`nd-check ${done ? "on" : ""}`}
          tabIndex={-1}
          aria-label={done ? `Mark "${task.title}" not done` : `Mark "${task.title}" done`}
          onClick={(e) => { e.stopPropagation(); dispatch({ type: "toggleTask", task: task.id }); }}
        >{done && "✓"}</button>
        {editing ? (
          <div className="nd-grow">
            <HighlightInput
              field="editor"
              value={state.editorText}
              placeholder={editing === "title" ? "Task title, optionally ending in a time" : "When? in 2h, fri 2pm, tomorrow"}
              phraseStart={editing === "title" ? splitQuickAdd(state.editorText, now).phraseStart : null}
              dispatch={dispatch}
            />
          </div>
        ) : (
          <div className={`nd-grow nd-ell ${done ? "nd-done" : ""}`}>{task.title}</div>
        )}
        {task.author.kind === "agent" && <span className="nd-agent">{task.author.name}</span>}
        {task.steps.length > 0 && <span className="nd-progress">{ticked}/{task.steps.length}</span>}
        {when && <span className={`nd-when ${when.tone}`}>{when.label}</span>}
      </div>
      {open && <TaskDetail task={task} state={state} dispatch={dispatch} />}
      {mode.kind === "snoozing" && mode.task === task.id && (
        <SnoozeChips onPick={(phrase) => dispatch({ type: "reschedule", task: task.id, phrase })}>
          <button className="nd-chip" tabIndex={-1} onClick={() => dispatch({ type: "startEditing", task: task.id, field: { kind: "when" } })}>
            <span>t</span>type a time…
          </button>
        </SnoozeChips>
      )}
    </>
  );
}

function TaskDetail({ task, state, dispatch }: Props & { task: Task }) {
  const field = state.mode.kind === "editing" ? state.mode.field : null;
  const cursor = state.focus === "list" ? state.open?.step : null;
  return (
    <div className="nd-detail">
      {task.notes && <div className="nd-tnotes">{task.notes}</div>}
      {task.steps.map((step) => (
        <div key={step.id} className={`nd-line ${cursor === step.id ? "cur" : ""}`} onClick={() => dispatch({ type: "selectStep", step: step.id })}>
          <button
            className={`nd-check sm ${step.done ? "on" : ""}`}
            tabIndex={-1}
            aria-label={`Tick "${step.title}"`}
            onClick={(e) => { e.stopPropagation(); dispatch({ type: "toggleStep", step: step.id }); }}
          >{step.done && "✓"}</button>
          {field?.kind === "step" && field.step === step.id ? (
            <div className="nd-grow"><HighlightInput field="editor" value={state.editorText} placeholder="Step" dispatch={dispatch} /></div>
          ) : (
            <div className={`nd-grow nd-ell ${step.done ? "nd-done" : ""}`}>{step.title}</div>
          )}
        </div>
      ))}
      {field?.kind === "newStep" ? (
        <div className="nd-line">
          <div className="nd-plus">+</div>
          <div className="nd-grow"><HighlightInput field="editor" value={state.editorText} placeholder="Add a step" dispatch={dispatch} /></div>
        </div>
      ) : (
        <button className="nd-line add" tabIndex={-1} onClick={() => dispatch({ type: "startEditing", task: task.id, field: { kind: "newStep" } })}>
          <div className="nd-plus">+</div>Add a step
        </button>
      )}
    </div>
  );
}

// ---------- notes ----------

/** A fake capture: what "capture an area" would have grabbed. */
function Terminal() {
  return (
    <div className="nd-term">
      <div><span className="dim">$</span> pnpm test checkout</div>
      <div className="red"> FAIL  src/cart/checkout.test.ts</div>
      <div className="dim">  ● applies the voucher once</div>
      <div>    expect(total).toBe(1800)</div>
      <div className="red">    Received: 1620</div>
      <div className="dim">Tests: 1 failed, 41 passed</div>
    </div>
  );
}

function NotesTab({ state, dispatch }: Props) {
  const open = state.notes.find((n) => n.id === state.noteOpen);
  const notice: Notice = state.deletedNote
    ? { kind: "deleted", title: state.deletedNote.note.title.trim() || "Untitled" }
    : { kind: "hints", keys: hints(state), all: state.allHints };
  return (
    <>
      {open ? <OpenNote note={open} state={state} dispatch={dispatch} /> : <NoteList state={state} dispatch={dispatch} />}
      <Footer notice={notice} />
    </>
  );
}

function NoteList({ state, dispatch }: Props) {
  const notes = notesNewestFirst(state);
  const listFocused = state.focus === "list";
  return (
    <div className="nd-panel">
      <div className={`nd-quick ${state.focus === "newNote" ? "on" : ""}`}>
        <div className="nd-plus">+</div>
        <div className="nd-grow"><HighlightInput field="newNote" value={state.newNoteText} placeholder="New note" dispatch={dispatch} /></div>
      </div>
      <div className="nd-list">
        {notes.length === 0 && (
          <div className="nd-empty"><div>No notes yet</div><div className="nd-soft">Type above, or capture your screen from any app.</div></div>
        )}
        {notes.map((note, i) => {
          const today = isSameDay(note.createdAt, state.now);
          const header = i === 0 || isSameDay(notes[i - 1].createdAt, state.now) !== today;
          const title = note.title.trim();
          return (
            <div key={note.id} style={{ display: "contents" }}>
              {header && <div className="nd-section">{today ? "Today" : "Earlier"}</div>}
              <div
                className={`nd-row note ${listFocused && state.noteSelected === note.id ? "sel" : ""}`}
                onClick={() => dispatch({ type: "selectNote", note: note.id })}
                onDoubleClick={() => dispatch({ type: "openNote", note: note.id })}
              >
                <div className={`nd-thumb ${note.screenshots ? "" : "none"}`}>{note.screenshots > 0 && <Terminal />}</div>
                <div className={`nd-grow nd-ell ${title ? "" : "nd-soft"}`}>{title || "Untitled"}</div>
                <span className="nd-when">{listTime(note.createdAt, state.now)}</span>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

function OpenNote({ note, state, dispatch }: Props & { note: Note }) {
  const body = useRef<HTMLTextAreaElement>(null);
  // Grow the body with its text, so the note scrolls as one page.
  useLayoutEffect(() => {
    const el = body.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [note.body]);
  const shots = note.screenshots;
  const meta = stamp(note.createdAt, state.now) + (shots ? ` · ${shots} screenshot${shots > 1 ? "s" : ""}` : "");
  return (
    <div className="nd-panel sheen">
      <div className="nd-note" onMouseDown={(e) => { if (e.target === e.currentTarget) dispatch({ type: "focusList" }); }}>
        <input
          className="nd-ntitle" data-focus="noteTitle" value={note.title} placeholder="Untitled" spellCheck={false} aria-label="Note title"
          onChange={(e) => dispatch({ type: "type", field: "noteTitle", value: e.target.value })}
        />
        <div className="nd-nmeta">{meta}</div>
        <textarea
          ref={body} className="nd-nbody" data-focus="noteBody" value={note.body} rows={1} placeholder="Write something" spellCheck={false} aria-label="Note text"
          onChange={(e) => dispatch({ type: "type", field: "noteBody", value: e.target.value })}
        />
        {Array.from({ length: shots }, (_, i) => <div className="nd-shot" key={i}><Terminal /></div>)}
      </div>
      {state.remind && <RemindPopup state={state} dispatch={dispatch} />}
    </div>
  );
}

/** ⌘R on a note: the app's remind popup, inside the window. */
function RemindPopup({ state, dispatch }: Props) {
  const remind = state.remind!;
  const at = remind.text ? parseWhen(remind.text, state.now) : null;
  const notice: Notice = remind.error
    ? { kind: "error", text: `Couldn't read "${remind.text}" as a time` }
    : { kind: "hints", keys: [["⏎", "remind me"], ["esc", "cancel"]], all: false };
  return (
    <div className="nd-scrim">
      <div className="nd-remind">
        <div className="nd-quote">{remind.title}</div>
        <div className="nd-rbox">
          <span className="nd-soft">Remind me</span>
          <div className="nd-grow"><HighlightInput field="remind" value={remind.text} placeholder="in 30m, 3pm, tomorrow 9am" dispatch={dispatch} /></div>
          {at && <span className="nd-timechip">{describe(at, state.now)}</span>}
        </div>
        <SnoozeChips onPick={(phrase) => dispatch({ type: "remindWith", phrase })} />
        <Footer notice={notice} />
      </div>
    </div>
  );
}

import { expect, test } from "vitest";
import { type Action, type State, actionForKey, initialState, reducer, taskRows } from "./model";

const now = new Date(2026, 11, 10, 14, 30);

/** Presses keys the way the window does: through the keymap, then the reducer. */
function press(state: State, ...keys: string[]) {
  return keys.reduce((s, combo) => {
    const meta = combo.startsWith("⌘");
    const action = actionForKey(s, { key: meta ? combo.slice(1) : combo, meta });
    return action ? reducer(s, action) : s;
  }, state);
}
const titles = (s: State) => taskRows(s).map(({ section, task }) => `${section}: ${task.title}`);
const run = (s: State, ...actions: Action[]) => actions.reduce(reducer, s);

test("quick add splits off the time and files the task under its section", () => {
  let s = run(initialState(now), { type: "focus", focus: "quickAdd" }, { type: "type", field: "quickAdd", value: "Call Sam tomorrow 3pm" });
  s = press(s, "Enter");
  expect(titles(s)).toContain("Later: Call Sam");
  expect(s.quickText).toBe("");
});

test("⌘ with a named key reaches its binding", () => {
  const s = run(initialState(now), { type: "focus", focus: "list" });
  const first = taskRows(s)[0].task.title;
  const opened = press(s, "j", "⌘Enter");
  expect(opened.open?.task).toBe(opened.selected);
  const deleted = press(s, "j", "⌘Backspace");
  expect(titles(deleted).some((t) => t.endsWith(first))).toBe(false);
  expect(titles(press(deleted, "⌘Z"))).toContain(`Now: ${first}`);
});

test("keys do nothing while the page, not the window, has focus", () => {
  const s = initialState(now);
  expect(actionForKey(s, { key: "x", meta: false })).toBeNull();
});

test("a due reminder fires once and raises one banner", () => {
  let s = run(initialState(now), { type: "remindIn", title: "Bread", ms: 5_000 });
  s = reducer(s, { type: "tick", now: new Date(now.getTime() + 6_000) });
  s = reducer(s, { type: "tick", now: new Date(now.getTime() + 7_000) });
  expect(s.banners.map((b) => b.title)).toEqual(["Bread"]);
  expect(titles(s)).toContain("Now: Bread");
});

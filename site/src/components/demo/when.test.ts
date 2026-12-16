// The cases from the tests in crates/core/src/when.rs, run against the port.
import { describe as group, expect, test } from "vitest";
import { describe, parseWhen, splitQuickAdd } from "./when";

process.env.TZ = "Europe/London";

/** Thursday 10 Dec 2026, 14:30. */
const now = new Date(2026, 11, 10, 14, 30);
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const pad = (n: number) => String(n).padStart(2, "0");
const fmt = (d: Date | null) => d && `${DAYS[d.getDay()]} ${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;

group("parseWhen", () => {
  test.each([
    ["in 30m", "Thu 10 15:00"],
    ["in 2 hours", "Thu 10 16:30"],
    ["in an hour", "Thu 10 15:30"],
    ["3pm", "Thu 10 15:00"],
    ["2pm", "Fri 11 14:00"],
    ["15:45", "Thu 10 15:45"],
    ["tomorrow", "Fri 11 09:00"],
    ["tomorrow 9:30am", "Fri 11 09:30"],
    ["at 5pm tomorrow", "Fri 11 17:00"],
    ["tomorrow morning", "Fri 11 09:00"],
    ["tonight", "Thu 10 20:00"],
    ["thu", "Thu 17 09:00"],
    ["thu 4pm", "Thu 10 16:00"],
    ["3.30pm", "Thu 10 15:30"],
    ["1.23", null],
    ["in 999999999 hours", null],
    ["mon 2pm", "Mon 14 14:00"],
    ["2026-12-24T09:00", "Thu 24 09:00"],
    ["today 9am", "Thu 10 09:00"],
    ["today", null],
    ["3", null],
    ["in 0m", null],
    ["banana", null],
  ])("%s", (input, expected) => {
    expect(fmt(parseWhen(input, now))).toBe(expected);
  });
});

test("quick add takes the trailing time phrase", () => {
  const split = (s: string) => {
    const q = splitQuickAdd(s, now);
    return [q.title, q.at && fmt(q.at)!.replace(/ \d\d /, " ")];
  };
  expect(split("Call Sam tomorrow 3pm")).toEqual(["Call Sam", "Fri 15:00"]);
  expect(split("Ship it in 2h")).toEqual(["Ship it", "Thu 16:30"]);
  expect(split("Read chapter 3")).toEqual(["Read chapter 3", null]);
  expect(split("Bump deps to 1.23")).toEqual(["Bump deps to 1.23", null]);
  expect(split("Call Sam today at 9am"), "a past time is not moved to tomorrow").toEqual(["Call Sam", "Thu 09:00"]);
  expect(split("Review plans for tomorrow in 2h")).toEqual(["Review plans for tomorrow", "Thu 16:30"]);
  expect(split("tomorrow"), "title keeps a word").toEqual(["tomorrow", null]);
  expect(splitQuickAdd("Call  Sam  at 3pm", now).phraseStart).toBe(11);
});

test("describes times relative to now", () => {
  const at = (mo: number, d: number, h: number, mi: number, s = 0) => new Date(2026, mo - 1, d, h, mi, s);
  expect(describe(at(12, 10, 14, 55), now)).toBe("in 25m");
  expect(describe(at(12, 10, 14, 30, 20), now)).toBe("in 1m");
  expect(describe(at(12, 10, 18, 0), now)).toBe("Today 6pm");
  expect(describe(at(12, 11, 9, 30), now)).toBe("Tomorrow 9:30am");
  expect(describe(at(12, 14, 12, 0), now)).toBe("Mon 12pm");
  expect(describe(at(12, 24, 9, 0), now)).toBe("24 Dec 9am");
});

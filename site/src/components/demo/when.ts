// A port of crates/core/src/when.rs, the time grammar quick add and the MCP
// server share. Runs in the visitor's time zone. Keep the two in step: the
// cases in when.test.ts are the Rust tests.

const DEFAULT_HOUR = 9;
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

type Clock = readonly [hour: number, minute: number];

type Day =
  | { kind: "today" }
  | { kind: "tonight" }
  | { kind: "tomorrow" }
  | { kind: "next"; weekday: number };

const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
const addDays = (d: Date, n: number) =>
  new Date(d.getFullYear(), d.getMonth(), d.getDate() + n, d.getHours(), d.getMinutes(), d.getSeconds(), d.getMilliseconds());
const at = (date: Date, [h, m]: Clock) => new Date(date.getFullYear(), date.getMonth(), date.getDate(), h, m);
const dayDiff = (a: Date, b: Date) => Math.round((startOfDay(a).getTime() - startOfDay(b).getTime()) / 86_400_000);

export function parseWhen(input: string, now: Date): Date | null {
  const trimmed = input.trim();
  if (!trimmed) return null;
  const iso = parseIso(trimmed);
  if (iso) return iso;
  const tokens = trimmed.toLowerCase().split(/\s+/);
  if (tokens[0] === "at" || tokens[0] === "on" || tokens[0] === "by") tokens.shift();
  return parseRelative(tokens, now) ?? parseDayTime(tokens, now);
}

function parseIso(input: string): Date | null {
  if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:\d{2})$/i.test(input)) {
    const d = new Date(input);
    return Number.isNaN(d.getTime()) ? null : d;
  }
  const m = input.match(/^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})(?::(\d{2}))?$/i);
  if (!m) return null;
  const [y, mo, d, h, mi, s] = m.slice(1).map((part) => Number(part ?? 0));
  const out = new Date(y, mo - 1, d, h, mi, s);
  return out.getMonth() === mo - 1 && out.getDate() === d && h < 24 && mi < 60 ? out : null;
}

const UNITS: Record<string, "minutes" | "hours" | "days" | "weeks"> = {
  m: "minutes", min: "minutes", mins: "minutes", minute: "minutes", minutes: "minutes",
  h: "hours", hr: "hours", hrs: "hours", hour: "hours", hours: "hours",
  d: "days", day: "days", days: "days",
  w: "weeks", wk: "weeks", week: "weeks", weeks: "weeks",
};

function parseRelative(tokens: string[], now: Date): Date | null {
  if (tokens[0] !== "in") return null;
  const joined = tokens.slice(1).map((t) => (t === "a" || t === "an" ? "1" : t)).join("");
  const digits = /^\d*/.exec(joined)?.[0] ?? "";
  const amount = Number(digits);
  if (!digits || amount === 0) return null;
  const unit = UNITS[joined.slice(digits.length)];
  if (!unit) return null;
  const out =
    unit === "minutes" ? new Date(now.getTime() + amount * MINUTE)
    : unit === "hours" ? new Date(now.getTime() + amount * HOUR)
    : addDays(now, unit === "days" ? amount : amount * 7);
  // jiff refuses spans past year 9999, so "in 999999999 hours" stays a title.
  return Number.isNaN(out.getTime()) || out.getFullYear() > 9999 ? null : out;
}

const WEEKDAYS: Record<string, number> = {
  sun: 0, sunday: 0, mon: 1, monday: 1, tue: 2, tues: 2, tuesday: 2, wed: 3, wednesday: 3,
  thu: 4, thur: 4, thurs: 4, thursday: 4, fri: 5, friday: 5, sat: 6, saturday: 6,
};

function parseDay(token: string): Day | null {
  if (token === "today") return { kind: "today" };
  if (token === "tonight") return { kind: "tonight" };
  if (token === "tomorrow" || token === "tmr" || token === "tmrw") return { kind: "tomorrow" };
  if (token in WEEKDAYS) return { kind: "next", weekday: WEEKDAYS[token] };
  return null;
}

const NAMED_TIMES: Record<string, Clock> = {
  noon: [12, 0], morning: [9, 0], afternoon: [14, 0], evening: [18, 0], night: [20, 0],
};

/** Needs am/pm, a colon, or a named part of the day. "3.30pm" works, a bare "1.23" does not. */
function parseTime(token: string): Clock | null {
  if (token in NAMED_TIMES) return NAMED_TIMES[token];
  const pm = token.endsWith("pm") ? true : token.endsWith("am") ? false : null;
  const clock = pm === null ? token : token.slice(0, -2);
  const number = (s: string) => (/^\d+$/.test(s) ? Number(s) : Number.NaN);
  const split = clock.search(pm === null ? /:/ : /[:.]/);
  let hour: number;
  let minute: number;
  if (split >= 0) {
    const minutes = clock.slice(split + 1);
    if (minutes.length !== 2) return null;
    hour = number(clock.slice(0, split));
    minute = number(minutes);
  } else if (pm !== null) {
    hour = number(clock);
    minute = 0;
  } else {
    return null;
  }
  if (Number.isNaN(hour) || Number.isNaN(minute) || minute >= 60) return null;
  if (pm !== null) return hour >= 1 && hour <= 12 ? [(hour % 12) + (pm ? 12 : 0), minute] : null;
  return hour < 24 ? [hour, minute] : null;
}

function parseDayTime(all: string[], now: Date): Date | null {
  const tokens = all.filter((t) => t !== "at");
  const first = tokens[0];
  const last = tokens[tokens.length - 1];
  let day: Day | null = null;
  let time: Clock | null = null;
  if (tokens.length === 1) {
    day = parseDay(first);
    if (!day && !(time = parseTime(first))) return null;
  } else if (tokens.length > 1 && parseDay(first)) {
    day = parseDay(first);
    if (!(time = parseTime(tokens.slice(1).join("")))) return null;
  } else if (tokens.length > 1 && parseDay(last)) {
    day = parseDay(last);
    if (!(time = parseTime(tokens.slice(0, -1).join("")))) return null;
  } else if (!(time = parseTime(tokens.join("")))) {
    return null;
  }

  const today = startOfDay(now);
  if (!day) {
    const candidate = at(today, time!);
    return candidate > now ? candidate : at(addDays(today, 1), time!);
  }
  // A day with a time is taken as written, even if already past, so
  // "today 9am" at noon never loses "today" and becomes tomorrow.
  const explicit = time !== null;
  const clock = time ?? (day.kind === "tonight" ? [20, 0] : [DEFAULT_HOUR, 0]);
  let date: Date;
  if (day.kind === "today" || day.kind === "tonight") date = today;
  else if (day.kind === "tomorrow") date = addDays(today, 1);
  // "fri 2pm" on Friday morning means today.
  else if (today.getDay() === day.weekday && at(today, clock) > now) date = today;
  else date = addDays(today, ((day.weekday - today.getDay() + 6) % 7) + 1);
  const result = at(date, clock);
  return !explicit && result <= now ? null : result;
}

export type QuickAdd = {
  title: string;
  at: Date | null;
  /** Index in the input where the time phrase starts. */
  phraseStart: number | null;
};

/** Splits "Call Sam tomorrow 3pm" by the longest trailing phrase that parses. The title keeps a word. */
export function splitQuickAdd(input: string, now: Date): QuickAdd {
  const words = [...input.matchAll(/\S+/g)].map((m) => ({ start: m.index, word: m[0] }));
  const join = (ws: typeof words) => ws.map((w) => w.word).join(" ");
  const longest = Math.min(Math.max(words.length - 1, 0), 5);
  for (let take = longest; take >= 1; take--) {
    const phrase = words.slice(words.length - take);
    const when = parseWhen(join(phrase), now);
    if (when) return { title: join(words.slice(0, words.length - take)), at: when, phraseStart: phrase[0].start };
  }
  return { title: join(words), at: null, phraseStart: null };
}

const DAY_NAMES = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_NAMES = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const dayMonth = (d: Date) => `${d.getDate()} ${MONTH_NAMES[d.getMonth()]}`;
const pad = (n: number) => String(n).padStart(2, "0");
const hhmm = (d: Date) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;

function clock(hour: number, minute: number) {
  const suffix = hour < 12 ? "am" : "pm";
  const h = hour % 12 === 0 ? 12 : hour % 12;
  return minute === 0 ? `${h}${suffix}` : `${h}:${pad(minute)}${suffix}`;
}

/** "in 25m", "Today 3pm", "Tomorrow 9:30am", "Fri 2pm", "24 Dec 9am". */
export function describe(when: Date, now: Date): string {
  const secs = Math.trunc((when.getTime() - now.getTime()) / 1000);
  // Round up, so a reminder 59.5 minutes away never reads as "in 59m".
  const mins = Math.floor((secs + 59) / 60);
  if (secs > 0 && mins < 60) return `in ${mins}m`;
  const days = dayDiff(when, now);
  const day =
    days === 0 ? "Today"
    : days === 1 ? "Tomorrow"
    : days === -1 ? "Yesterday"
    : days >= 2 && days <= 6 ? DAY_NAMES[when.getDay()]
    : dayMonth(when);
  return `${day} ${clock(when.getHours(), when.getMinutes())}`;
}

/** How late an overdue reminder is: "now", "12m ago", "3h ago". */
export function ago(when: Date, now: Date): string {
  const mins = Math.max(0, Math.floor((now.getTime() - when.getTime()) / MINUTE));
  if (mins === 0) return "now";
  if (mins < 60) return `${mins}m ago`;
  if (mins < 1440) return `${Math.floor(mins / 60)}h ago`;
  return describe(when, now);
}

/** A note row's time: "14:32" today, "Fri" this week, else "12 Dec". */
export function listTime(when: Date, now: Date): string {
  const offset = dayDiff(now, when);
  if (offset === 0) return hhmm(when);
  if (offset >= 1 && offset <= 6) return DAY_NAMES[when.getDay()];
  return dayMonth(when);
}

/** When a note was made, for its header: "Today 14:32", "Fri 09:05". */
export function stamp(when: Date, now: Date): string {
  const offset = dayDiff(now, when);
  const day =
    offset === 0 ? "Today"
    : offset === 1 ? "Yesterday"
    : offset >= 2 && offset <= 6 ? DAY_NAMES[when.getDay()]
    : dayMonth(when);
  return `${day} ${hhmm(when)}`;
}

export const isSameDay = (a: Date, b: Date) => dayDiff(a, b) === 0;

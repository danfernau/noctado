import type { Todo } from "./api";
import { DAY, midnight, isoDay } from "./format";
import { t } from "./i18n";

const NAMES = ["suggested", "overdue", "today", "tomorrow", "week", "nextWeek", "later", "undated", "waiting", "done"] as const;
export type Name = (typeof NAMES)[number];
export type Group = { name: Name; todos: Todo[] };

export const heading = (name: Name) =>
  ({
    suggested: t("Vorschläge", "Suggestions"),
    overdue: t("Überfällig", "Overdue"),
    today: t("Heute", "Today"),
    tomorrow: t("Morgen", "Tomorrow"),
    week: t("Diese Woche", "This week"),
    nextWeek: t("Nächste Woche", "Next week"),
    later: t("Später", "Later"),
    undated: t("Ohne Datum", "No date"),
    waiting: t("Warte auf", "Waiting for"),
    done: t("Erledigt", "Done"),
  })[name];

/** Weeks begin on Monday. */
const weekday = (d: Date) => (d.getDay() + 6) % 7;
const plus = (d: Date, days: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + days);

export const tomorrow = (now = new Date()) => isoDay(plus(now, 1));
export const nextMonday = (now = new Date()) => isoDay(plus(now, 7 - weekday(now)));

function when(due: string | null, now: Date): Name {
  if (!due) return "undated";
  const [y, m, d] = due.split("-").map(Number) as [number, number, number];
  // Rounded: days are 23 or 25 hours long when the clocks change.
  const days = Math.round((new Date(y, m - 1, d).getTime() - midnight(now).getTime()) / DAY);
  if (days < 0) return "overdue";
  if (days === 0) return "today";
  if (days === 1) return "tomorrow";
  const sunday = 6 - weekday(now);
  if (days <= sunday) return "week";
  if (days <= sunday + 7) return "nextWeek";
  return "later";
}

/** First what needs an answer, then by day, then what others have to do, last what seems done. */
export function groups(todos: Todo[], now = new Date()): Group[] {
  const by = new Map<Name, Todo[]>(NAMES.map((n) => [n, []]));
  for (const todo of todos) {
    const name = todo.settled !== null ? "done" : todo.status === "suggested" ? "suggested" : todo.kind === "waiting" ? "waiting" : when(todo.due, now);
    by.get(name)?.push(todo);
  }
  return NAMES.map((name) => ({ name, todos: by.get(name) ?? [] })).filter((g) => g.todos.length > 0);
}

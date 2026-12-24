import type { Todo } from "./api";
import { DAY, midnight, isoDay } from "./format";

export type Group = { name: string; todos: Todo[] };

const NAMES = ["Vorschläge", "Überfällig", "Heute", "Morgen", "Diese Woche", "Nächste Woche", "Später", "Ohne Datum", "Warte auf", "Erledigt"] as const;
type Name = (typeof NAMES)[number];

/** Weeks begin on Monday. */
const weekday = (d: Date) => (d.getDay() + 6) % 7;
const plus = (d: Date, days: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + days);

export const tomorrow = (now = new Date()) => isoDay(plus(now, 1));
export const nextMonday = (now = new Date()) => isoDay(plus(now, 7 - weekday(now)));

function when(due: string | null, now: Date): Name {
  if (!due) return "Ohne Datum";
  const [y, m, d] = due.split("-").map(Number) as [number, number, number];
  // Rounded: days are 23 or 25 hours long when the clocks change.
  const days = Math.round((new Date(y, m - 1, d).getTime() - midnight(now).getTime()) / DAY);
  if (days < 0) return "Überfällig";
  if (days === 0) return "Heute";
  if (days === 1) return "Morgen";
  const sunday = 6 - weekday(now);
  if (days <= sunday) return "Diese Woche";
  if (days <= sunday + 7) return "Nächste Woche";
  return "Später";
}

/** First what needs an answer, then by day, then what others have to do, last what seems done. */
export function groups(todos: Todo[], now = new Date()): Group[] {
  const by = new Map<Name, Todo[]>(NAMES.map((n) => [n, []]));
  for (const t of todos) {
    const name = t.settled !== null ? "Erledigt" : t.status === "suggested" ? "Vorschläge" : t.kind === "waiting" ? "Warte auf" : when(t.due, now);
    by.get(name)?.push(t);
  }
  return NAMES.map((name) => ({ name, todos: by.get(name) ?? [] })).filter((g) => g.todos.length > 0);
}

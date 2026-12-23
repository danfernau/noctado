import type { Every, Schedule } from "./api";

export const DAY = 86_400_000;

export const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());

/** "Heute", "Morgen", "Mi", "4. Jan"; past dates say so. */
export function dueLabel(due: string | null, now = new Date()): string {
  if (!due) return "";
  const [y, m, d] = due.split("-").map(Number) as [number, number, number];
  const date = new Date(y, m - 1, d);
  // Rounded: days are 23 or 25 hours long when the clocks change.
  const days = Math.round((date.getTime() - midnight(now).getTime()) / DAY);
  if (days < 0) return "Überfällig";
  if (days === 0) return "Heute";
  if (days === 1) return "Morgen";
  if (days < 7) return date.toLocaleDateString("de", { weekday: "short" });
  return date.toLocaleDateString("de", { day: "numeric", month: "short" });
}

/** Day as "YYYY-MM-DD" where the user is, not in UTC. */
export const isoDay = (d: Date) =>
  [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => String(n).padStart(2, "0")).join("-");

export const REPEATS: { every: Every; label: string }[] = [
  { every: "day", label: "täglich" },
  { every: "workday", label: "werktags" },
  { every: "week", label: "wöchentlich" },
  { every: "month", label: "monatlich" },
  { every: "year", label: "jährlich" },
];

export const LEADS = [
  { minutes: 0, label: "keine" },
  { minutes: 10, label: "10 min vorher" },
  { minutes: 60, label: "1 h vorher" },
  { minutes: 1440, label: "1 Tag vorher" },
  { minutes: 10_080, label: "1 Woche vorher" },
];

/** The same below a heading that names the day already; what is overdue says since when. */
export function rowLabel(s: Pick<Schedule, "due" | "time" | "repeat">, group: string, now = new Date()): string {
  if (group === "Überfällig" && s.due) {
    const [y, m, d] = s.due.split("-").map(Number) as [number, number, number];
    return new Date(y, m - 1, d).toLocaleDateString("de", { day: "numeric", month: "short" });
  }
  if (group !== "Heute" && group !== "Morgen") return scheduleLabel(s, now);
  return [s.time, REPEATS.find((r) => r.every === s.repeat)?.label].filter(Boolean).join(", ");
}

/** "Morgen 14:00, wöchentlich"; empty without a date. */
export function scheduleLabel(s: Pick<Schedule, "due" | "time" | "repeat">, now = new Date()): string {
  if (!s.due) return "";
  const day = [dueLabel(s.due, now), s.time].filter(Boolean).join(" ");
  const repeat = REPEATS.find((r) => r.every === s.repeat)?.label;
  return repeat ? `${day}, ${repeat}` : day;
}

export function agoLabel(unix: number, now = Date.now()): string {
  const min = Math.floor((now / 1000 - unix) / 60);
  if (min < 1) return "gerade eben";
  if (min < 60) return `vor ${min} min`;
  if (min < 1440) return `vor ${Math.floor(min / 60)} h`;
  const days = Math.floor(min / 1440);
  return days === 1 ? "vor 1 Tag" : `vor ${days} Tagen`;
}

export const gb = (bytes: number) =>
  (bytes / 1e9).toLocaleString("de", { maximumFractionDigits: 1, minimumFractionDigits: 1 });

/** ", noch etwa 4 min" from the speed so far; empty while that is a guess. */
export function leftLabel(start: { at: number; bytes: number }, bytes: number, total: number, now = Date.now()): string {
  const took = now - start.at;
  if (took < 4000 || bytes <= start.bytes) return "";
  const min = ((total - bytes) * took) / (bytes - start.bytes) / 60_000;
  return min < 1 ? ", noch unter 1 min" : `, noch etwa ${Math.ceil(min)} min`;
}

/** Empty for what the user added. */
export const sourceLabel = (s: string) =>
  s === "typed" || s === "voice" ? "" : s.charAt(0).toUpperCase() + s.slice(1);

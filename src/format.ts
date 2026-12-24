import type { Every, Schedule } from "./api";
import type { Name } from "./groups";
import { locale, t } from "./i18n";

export const DAY = 86_400_000;

export const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());

/** "Today", "Tomorrow", "Wed", "4 Jan"; past dates say so. */
export function dueLabel(due: string | null, now = new Date()): string {
  if (!due) return "";
  const [y, m, d] = due.split("-").map(Number) as [number, number, number];
  const date = new Date(y, m - 1, d);
  // Rounded: days are 23 or 25 hours long when the clocks change.
  const days = Math.round((date.getTime() - midnight(now).getTime()) / DAY);
  if (days < 0) return t("Überfällig", "Overdue");
  if (days === 0) return t("Heute", "Today");
  if (days === 1) return t("Morgen", "Tomorrow");
  if (days < 7) return date.toLocaleDateString(locale(), { weekday: "short" });
  return date.toLocaleDateString(locale(), { day: "numeric", month: "short" });
}

/** Day as "YYYY-MM-DD" where the user is, not in UTC. */
export const isoDay = (d: Date) =>
  [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => String(n).padStart(2, "0")).join("-");

export const repeats = (): { every: Every; label: string }[] => [
  { every: "day", label: t("täglich", "daily") },
  { every: "workday", label: t("werktags", "on workdays") },
  { every: "week", label: t("wöchentlich", "weekly") },
  { every: "month", label: t("monatlich", "monthly") },
  { every: "year", label: t("jährlich", "yearly") },
];

export const leads = () => [
  { minutes: 0, label: t("keine", "none") },
  { minutes: 10, label: t("10 min vorher", "10 min before") },
  { minutes: 60, label: t("1 h vorher", "1 h before") },
  { minutes: 1440, label: t("1 Tag vorher", "1 day before") },
  { minutes: 10_080, label: t("1 Woche vorher", "1 week before") },
];

/** The same below a heading that names the day already; what is overdue says since when. */
export function rowLabel(s: Pick<Schedule, "due" | "time" | "repeat">, group: Name, now = new Date()): string {
  if (group === "overdue" && s.due) {
    const [y, m, d] = s.due.split("-").map(Number) as [number, number, number];
    return new Date(y, m - 1, d).toLocaleDateString(locale(), { day: "numeric", month: "short" });
  }
  if (group !== "today" && group !== "tomorrow") return scheduleLabel(s, now);
  return [s.time, repeats().find((r) => r.every === s.repeat)?.label].filter(Boolean).join(", ");
}

/** "Tomorrow 14:00, weekly"; empty without a date. */
export function scheduleLabel(s: Pick<Schedule, "due" | "time" | "repeat">, now = new Date()): string {
  if (!s.due) return "";
  const day = [dueLabel(s.due, now), s.time].filter(Boolean).join(" ");
  const repeat = repeats().find((r) => r.every === s.repeat)?.label;
  return repeat ? `${day}, ${repeat}` : day;
}

export function agoLabel(unix: number, now = Date.now()): string {
  const min = Math.floor((now / 1000 - unix) / 60);
  if (min < 1) return t("gerade eben", "just now");
  if (min < 60) return t(`vor ${min} min`, `${min} min ago`);
  if (min < 1440) {
    const h = Math.floor(min / 60);
    return t(`vor ${h} h`, `${h} h ago`);
  }
  const days = Math.floor(min / 1440);
  return days === 1 ? t("vor 1 Tag", "1 day ago") : t(`vor ${days} Tagen`, `${days} days ago`);
}

export const gb = (bytes: number) =>
  (bytes / 1e9).toLocaleString(locale(), { maximumFractionDigits: 1, minimumFractionDigits: 1 });

/** ", about 4 min left" from the speed so far; empty while that is a guess. */
export function leftLabel(start: { at: number; bytes: number }, bytes: number, total: number, now = Date.now()): string {
  const took = now - start.at;
  if (took < 4000 || bytes <= start.bytes) return "";
  const min = ((total - bytes) * took) / (bytes - start.bytes) / 60_000;
  return min < 1 ? t(", noch unter 1 min", ", less than 1 min left") : t(`, noch etwa ${Math.ceil(min)} min`, `, about ${Math.ceil(min)} min left`);
}

/** Empty for what the user added. */
export const sourceLabel = (s: string) =>
  s === "typed" || s === "voice" ? "" : s.charAt(0).toUpperCase() + s.slice(1);

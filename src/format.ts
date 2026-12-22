const DAY = 86_400_000;

const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());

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

export function agoLabel(unix: number, now = Date.now()): string {
  const min = Math.floor((now / 1000 - unix) / 60);
  if (min < 1) return "gerade eben";
  if (min < 60) return `vor ${min} min`;
  return `vor ${Math.floor(min / 60)} h`;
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

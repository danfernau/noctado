import { useEffect, useEffectEvent, useRef, useState } from "react";
import { api, type Every, type Todo } from "./api";
import { LEADS, REPEATS, isoDay } from "./format";

/** Date, time, rhythm and reminder of one to-do. Enter saves, Esc leaves it as it was. */
export function Schedule({ todo, usual, usualTime, onClose }: { todo: Todo; usual: number; usualTime: string; onClose: () => void }) {
  const [due, setDue] = useState(todo.due ?? isoDay(new Date()));
  const [time, setTime] = useState(todo.time ?? "");
  const [repeat, setRepeat] = useState<Every | "">(todo.repeat ?? "");
  const [before, setBefore] = useState(todo.before === null ? "" : String(todo.before));
  const [error, setError] = useState<string>();

  // Less than a day before needs a time to count from.
  const leads = LEADS.filter((l) => l.minutes === 0 || l.minutes >= 1440 || time);
  const known = leads.some((l) => String(l.minutes) === before);
  const usualLabel = LEADS.find((l) => l.minutes === usual)?.label ?? "keine";

  const save = (cleared = false) =>
    api
      .setSchedule(
        todo.id,
        cleared
          ? { due: null, time: null, repeat: null, before: null }
          : { due: due || null, time: time || null, repeat: repeat || null, before: known ? Number(before) : null },
      )
      .then(onClose, (e) => setError(String(e)));

  // On the window: a click beside the fields takes the focus, Enter and Esc must still work.
  const form = useRef<HTMLFormElement>(null);
  const onKey = useEffectEvent((e: KeyboardEvent) => {
    // Esc in the line for a new to-do is only for that one.
    if (e.target instanceof Element && e.target.closest("form.new")) return;
    if (e.key === "Escape") onClose();
    // Focused fields and buttons handle their own Enter.
    else if (e.key === "Enter" && e.target === document.body && !e.repeat) form.current?.requestSubmit();
    else return;
    e.preventDefault();
  });
  useEffect(() => {
    const handler = (e: KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, []);

  return (
    <form
      ref={form}
      className="schedule"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <label>
        Fällig
        <input type="date" value={due} onChange={(e) => setDue(e.target.value)} autoFocus />
      </label>
      <label>
        Uhrzeit
        {time ? (
          <span>
            <input type="time" value={time} onChange={(e) => setTime(e.target.value)} />
            <button type="button" aria-label="Uhrzeit entfernen" onClick={() => setTime("")}>
              ×
            </button>
          </span>
        ) : (
          <button type="button" className="field" onClick={() => setTime(usualTime)}>
            keine
          </button>
        )}
      </label>
      <label>
        Wiederholen
        <select value={repeat} onChange={(e) => setRepeat(e.target.value as Every | "")}>
          <option value="">nie</option>
          {REPEATS.map((r) => (
            <option key={r.every} value={r.every}>
              {r.label}
            </option>
          ))}
        </select>
      </label>
      <label>
        Vorab
        <select value={known ? before : ""} onChange={(e) => setBefore(e.target.value)}>
          <option value="">üblich: {usualLabel}</option>
          {leads.map((l) => (
            <option key={l.minutes} value={l.minutes}>
              {l.label}
            </option>
          ))}
        </select>
      </label>
      {error ? <p className="error">{error}</p> : null}
      <div>
        <button type="submit">
          <kbd>↵</kbd> Sichern
        </button>
        {todo.due ? (
          <button type="button" onClick={() => void save(true)}>
            Datum entfernen
          </button>
        ) : null}
      </div>
    </form>
  );
}

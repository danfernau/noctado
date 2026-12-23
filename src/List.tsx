import { useEffect, useEffectEvent, useRef, useState } from "react";
import { api, connected, type Status, type Todo, type View } from "./api";
import { type Mode, NewTodo } from "./NewTodo";
import { Schedule } from "./Schedule";
import { agoLabel, rowLabel, scheduleLabel, sourceLabel } from "./format";
import { groups, nextMonday, tomorrow } from "./groups";

/** Click into the text to change it. Enter or leaving saves, Esc brings the old one back. */
function Title({ todo, onSave }: { todo: Todo; onSave: (title: string) => void }) {
  return (
    <p
      className="name"
      contentEditable="plaintext-only"
      suppressContentEditableWarning
      role="textbox"
      aria-label="To-do bearbeiten"
      tabIndex={0}
      spellCheck={false}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.nativeEvent.isComposing) return;
        if (e.key === "Escape") e.currentTarget.textContent = todo.title;
        if (e.key !== "Enter" && e.key !== "Escape") return;
        e.preventDefault();
        e.currentTarget.blur();
      }}
      onBlur={(e) => {
        const title = (e.currentTarget.textContent ?? "").trim();
        if (title && title !== todo.title) onSave(title);
        else e.currentTarget.textContent = todo.title;
      }}
    >
      {todo.title}
    </p>
  );
}

type Undo = { id: number; text: string; back: () => Promise<unknown> };

const isDone = (t: Todo) => t.settled !== null || t.status === "open";
const acceptLabel = (t: Todo) => (isDone(t) ? "Erledigt" : "Annehmen");

function who(t: Todo): string {
  if (!t.author) return "Von dir";
  if (t.kind === "waiting") return `Von dir an ${t.author}`;
  return t.kind === "promised" ? `Zugesagt an ${t.author}` : t.author;
}

export function List({
  view,
  selected,
  onSelect,
  adding,
  onAdd,
  onSetup,
  onLog,
}: {
  view: View;
  selected?: number;
  onSelect: (id?: number) => void;
  adding?: Mode;
  onAdd: (mode?: Mode) => void;
  onSetup: () => void;
  onLog: () => void;
}) {
  const { speech } = view;
  // The keys follow the order on the screen.
  const sections = groups(view.todos);
  const todos = sections.flatMap((s) => s.todos);
  const [editing, setEditing] = useState<number>();
  const [undo, setUndo] = useState<Undo[]>([]);
  const [error, setError] = useState<string>();
  const [toast, setToast] = useState(false);
  const list = useRef<HTMLDivElement>(null);

  // New mail reorders the list; the selection stays on its to-do, not on a row number,
  // and follows it into the one it was merged with.
  const index = Math.max(
    0,
    todos.findIndex((t) => t.id === selected || t.also.some((a) => a.id === selected)),
  );
  const current = todos[index];
  const original = current && [current, ...current.also].find((t) => t.url);

  /** Moving to another to-do closes the date form, or it would be back on return. */
  function setSelected(id?: number) {
    if (id !== current?.id) setEditing(undefined);
    onSelect(id);
  }

  function run(action: Promise<unknown>) {
    setError(undefined);
    action.catch((e) => setError(String(e)));
  }

  function act(todo: Todo, text: string, action: Promise<unknown>, back: Undo["back"]) {
    if (todo.id === current?.id) setSelected((todos[index + 1] ?? todos[index - 1])?.id);
    setUndo((u) => [...u, { id: todo.id, text, back }]);
    setToast(true);
    run(action);
  }
  const move = (t: Todo, to: Status, text: string) =>
    act(t, text, api.setStatus(t.id, to), () => api.setStatus(t.id, t.status));
  const accept = (t: Todo) => (isDone(t) ? move(t, "done", "Erledigt.") : move(t, "open", "Angenommen."));
  const dismiss = (t: Todo) => {
    if (t.settled !== null) act(t, "Bleibt offen.", api.declineDone(t.id, true), () => api.declineDone(t.id, false));
    else if (t.status === "suggested") move(t, "dismissed", "Verworfen.");
  };
  const postpone = (t: Todo, due: string, text: string) => {
    if (t.due !== due) act(t, text, api.postpone(t.id, due), () => api.postpone(t.id, t.due));
  };
  const toTomorrow = (t: Todo) => postpone(t, tomorrow(), "Auf morgen verschoben.");
  const toNextWeek = (t: Todo) => postpone(t, nextMonday(), "Auf Montag verschoben.");
  function revert() {
    const last = undo.at(-1);
    if (!last) return;
    setUndo((u) => u.slice(0, -1));
    setToast(false);
    setSelected(last.id);
    run(last.back());
  }

  // The hint makes room for the status again; Z keeps working.
  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(false), 8000);
    return () => clearTimeout(t);
  }, [toast, undo]);

  const onKey = useEffectEvent((e: KeyboardEvent) => {
    if (e.target instanceof HTMLElement && e.target.isContentEditable) return;
    if (adding || e.metaKey || e.ctrlKey || e.altKey) return;
    // The date form keeps its own keys. After a click beside it the others still work,
    // except those of the actions it hides.
    if (e.target instanceof Element && e.target.closest(".schedule")) return;
    if (current && editing === current.id && ["enter", "x", "d", "o", "m", "w"].includes(e.key.toLowerCase())) return;
    // A focused button handles its own Enter; a held key must not clear the whole list.
    if (e.key === "Enter" && e.target instanceof HTMLButtonElement) return;
    const key = e.key.toLowerCase();
    if (key === "arrowdown" || key === "j") setSelected(todos[index + 1]?.id ?? current?.id);
    else if (key === "arrowup" || key === "k") setSelected(todos[index - 1]?.id ?? current?.id);
    else if (e.repeat) return;
    else if (key === "enter" && current) accept(current);
    else if (key === "x" && current) dismiss(current);
    else if (key === "d" && current) setEditing(current.id);
    else if (key === "m" && current) toTomorrow(current);
    else if (key === "w" && current) toNextWeek(current);
    else if (key === "o" && original) run(api.openSource(original.id));
    else if (key === "z") revert();
    else if (key === "n") onAdd("type");
    else if (key === "s" && speech) onAdd("speak");
    else return;
    e.preventDefault();
  });
  useEffect(() => {
    const handler = (e: KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, []);

  useEffect(() => {
    list.current?.querySelector("[aria-current=true]")?.scrollIntoView({ block: "nearest" });
  }, [current?.id]);

  const rows = sections.map((s) => (
    <section key={s.name}>
      <h2>{s.name}</h2>
      <ul>
        {s.todos.map((t) => (
          <li key={t.id} aria-current={t.id === current?.id} onClick={() => setSelected(t.id)}>
            <button
              className={`dot ${t.settled !== null ? "settled" : t.status}`}
              tabIndex={-1}
              aria-label={`${acceptLabel(t)}: ${t.title}`}
              onClick={(e) => {
                e.stopPropagation();
                e.currentTarget.blur();
                accept(t);
              }}
            />
            <span className="title">{t.title}</span>
            <span className="meta">
              {[sourceLabel(t.source), rowLabel(t, s.name)].filter(Boolean).join(" · ")}
            </span>
          </li>
        ))}
      </ul>
    </section>
  ));

  const add = adding ? (
    <NewTodo
      start={adding}
      speech={speech}
      onClose={(id) => {
        onAdd(undefined);
        if (id !== undefined) setSelected(id);
      }}
    />
  ) : (
    <div className="add">
      <button onClick={() => onAdd("type")}>
        <kbd>N</kbd> Neues To-do
      </button>
      {speech ? (
        <button onClick={() => onAdd("speak")}>
          <kbd>S</kbd> Sprechen
        </button>
      ) : null}
    </div>
  );

  return (
    <>
      {add}
      {current ? (
        <main className="cols">
          <div className="list" ref={list}>
            {rows}
          </div>
          <aside>
            <p className="who">{[who(current), sourceLabel(current.source)].filter(Boolean).join(", ")}</p>
            <Title key={`${current.id} ${current.title}`} todo={current} onSave={(title) => run(api.renameTodo(current.id, title))} />
            {!current.author || current.quote === current.title ? null : <p className="quote">„{current.quote}“</p>}
            {current.settled !== null ? (
              <p className="settled">
                Scheint erledigt: „{current.settled}“
              </p>
            ) : null}
            {current.id === editing ? (
              <Schedule key={current.id} todo={current} usual={view.remind_before} usualTime={view.remind_at} onClose={() => setEditing(undefined)} />
            ) : (
              <div className="acts">
                <button onClick={() => accept(current)}>
                  <kbd>↵</kbd> {acceptLabel(current)}
                </button>
                {current.settled !== null || current.status === "suggested" ? (
                  <button onClick={() => dismiss(current)}>
                    <kbd>X</kbd> {current.settled !== null ? "Noch offen" : "Verwerfen"}
                  </button>
                ) : null}
                <button onClick={() => setEditing(current.id)}>
                  <kbd>D</kbd> {scheduleLabel(current) ? `${current.kind === "waiting" ? "Nachfragen: " : ""}${scheduleLabel(current)}` : "Datum setzen"}
                </button>
                {current.due === tomorrow() ? null : (
                  <button onClick={() => toTomorrow(current)}>
                    <kbd>M</kbd> Auf morgen
                  </button>
                )}
                {current.due === nextMonday() ? null : (
                  <button onClick={() => toNextWeek(current)}>
                    <kbd>W</kbd> Auf nächste Woche
                  </button>
                )}
                {original ? (
                  <button onClick={() => run(api.openSource(original.id))}>
                    <kbd>O</kbd> Original öffnen
                  </button>
                ) : null}
              </div>
            )}
            {current.also.map((a) => (
              <section key={a.id} className="also">
                <p className="who">
                  {a.author ? `Auch von ${a.author}, ${sourceLabel(a.source)}` : "Auch von dir notiert"}
                </p>
                <p>„{a.quote}“</p>
                <div>
                  {a.url && a.id !== original?.id ? (
                    <button className="link" onClick={() => run(api.openSource(a.id))}>
                      Öffnen
                    </button>
                  ) : null}
                  <button className="link" onClick={() => run(api.splitTodo(a.id))}>
                    Als eigenes To-do
                  </button>
                </div>
              </section>
            ))}
          </aside>
        </main>
      ) : (
        <main className="empty">
          <strong>Nichts offen.</strong>
          Neue Vorschläge erscheinen hier von selbst.
        </main>
      )}
      <Footer view={view} error={error} undo={toast ? undo.at(-1) : undefined} onUndo={revert} onSetup={onSetup} onLog={onLog} />
    </>
  );
}

function Footer(p: {
  view: View;
  error?: string;
  undo?: Undo;
  onUndo: () => void;
  onSetup: () => void;
  onLog: () => void;
}) {
  const { live, waiting, failed, model_ready } = p.view;
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((n) => n + 1), 30_000);
    return () => clearInterval(t);
  }, []);

  const broken = (!model_ready && live.downloading === null) || !connected(p.view) || live.outlook_error || live.mail_error || live.teams_error;
  const status = live.downloading !== null
    ? `Modell lädt, ${Math.floor((100 * live.downloading) / p.view.model_size)} %.`
    : !model_ready
    ? "Modell fehlt."
    : !connected(p.view)
      ? "Keine Quelle verbunden."
      : (live.outlook_error ??
        live.mail_error ??
        live.teams_error ??
        live.error ??
        (waiting > 0
          ? `Liest ${waiting} ${waiting === 1 ? "Nachricht" : "Nachrichten"} …`
          : failed > 0
            ? `${failed} ${failed === 1 ? "Nachricht" : "Nachrichten"} nicht lesbar.`
          : live.update_error
            ? live.update_error
          : live.update
            ? live.updating ? `Noctado ${live.update} wird geladen …` : `Noctado ${live.update} ist da.`
          : live.checked_at
            ? `Läuft lokal. Zuletzt geprüft ${agoLabel(live.checked_at)}`
            : "Läuft lokal."));
  return (
    <footer aria-live="polite">
      <span>{p.error ?? p.undo?.text ?? status}</span>
      {p.undo ? (
        <button onClick={p.onUndo}>
          Rückgängig <kbd>Z</kbd>
        </button>
      ) : broken ? (
        <button onClick={p.onSetup}>Einrichten</button>
      ) : failed > 0 && waiting === 0 ? (
        <button onClick={p.onLog}>Ansehen</button>
      ) : live.update && !live.updating && !live.error && waiting === 0 ? (
        <button onClick={() => void api.installUpdate()}>{live.update_error ? "Erneut versuchen" : "Aktualisieren"}</button>
      ) : null}
    </footer>
  );
}

import { useEffect, useEffectEvent, useRef, useState } from "react";
import { api, connected, type Status, type Todo, type View } from "./api";
import { type Mode, NewTodo } from "./NewTodo";
import { Schedule } from "./Schedule";
import { agoLabel, scheduleLabel, sourceLabel } from "./format";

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

type Undo = { id: number; from: Status; text: string };

export function List({
  view,
  selected,
  onSelect,
  adding,
  onAdd,
  onSetup,
}: {
  view: View;
  selected?: number;
  onSelect: (id?: number) => void;
  adding?: Mode;
  onAdd: (mode?: Mode) => void;
  onSetup: () => void;
}) {
  const { todos, speech } = view;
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

  function move(todo: Todo, to: Status, text: string) {
    if (todo.id === current?.id) setSelected((todos[index + 1] ?? todos[index - 1])?.id);
    setUndo((u) => [...u, { id: todo.id, from: todo.status, text }]);
    setToast(true);
    run(api.setStatus(todo.id, to));
  }
  const accept = (t: Todo) =>
    t.status === "suggested" ? move(t, "open", "Angenommen.") : move(t, "done", "Erledigt.");
  const dismiss = (t: Todo) => {
    if (t.status === "suggested") move(t, "dismissed", "Verworfen.");
  };
  function revert() {
    const last = undo.at(-1);
    if (!last) return;
    setUndo((u) => u.slice(0, -1));
    setToast(false);
    setSelected(last.id);
    run(api.setStatus(last.id, last.from));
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
    if (current && editing === current.id && ["enter", "x", "d", "o"].includes(e.key.toLowerCase())) return;
    // A focused button handles its own Enter; a held key must not clear the whole list.
    if (e.key === "Enter" && e.target instanceof HTMLButtonElement) return;
    const key = e.key.toLowerCase();
    if (key === "arrowdown" || key === "j") setSelected(todos[index + 1]?.id ?? current?.id);
    else if (key === "arrowup" || key === "k") setSelected(todos[index - 1]?.id ?? current?.id);
    else if (e.repeat) return;
    else if (key === "enter" && current) accept(current);
    else if (key === "x" && current) dismiss(current);
    else if (key === "d" && current) setEditing(current.id);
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

  const group = (status: Todo["status"], name: string) => {
    const rows = todos.filter((t) => t.status === status);
    return rows.length > 0 ? (
      <>
        <h2>{name}</h2>
        <ul>
          {rows.map((t) => (
            <li key={t.id} aria-current={t.id === current?.id} onClick={() => setSelected(t.id)}>
              <button
                className={`dot ${t.status}`}
                tabIndex={-1}
                aria-label={`${t.status === "suggested" ? "Annehmen" : "Erledigt"}: ${t.title}`}
                onClick={(e) => {
                  e.stopPropagation();
                  e.currentTarget.blur();
                  accept(t);
                }}
              />
              <span className="title">{t.title}</span>
              <span className="meta">
                {[sourceLabel(t.source), scheduleLabel(t)].filter(Boolean).join(" · ")}
              </span>
            </li>
          ))}
        </ul>
      </>
    ) : null;
  };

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
            {group("suggested", "Vorschläge")}
            {group("open", "Offen")}
          </div>
          <aside>
            <p className="who">{[current.author || "Von dir", sourceLabel(current.source)].filter(Boolean).join(", ")}</p>
            <Title key={`${current.id} ${current.title}`} todo={current} onSave={(title) => run(api.renameTodo(current.id, title))} />
            {!current.author || current.quote === current.title ? null : <p className="quote">„{current.quote}“</p>}
            {current.id === editing ? (
              <Schedule key={current.id} todo={current} usual={view.remind_before} usualTime={view.remind_at} onClose={() => setEditing(undefined)} />
            ) : (
              <div className="acts">
                <button onClick={() => accept(current)}>
                  <kbd>↵</kbd> {current.status === "suggested" ? "Annehmen" : "Erledigt"}
                </button>
                {current.status === "suggested" ? (
                  <button onClick={() => dismiss(current)}>
                    <kbd>X</kbd> Verwerfen
                  </button>
                ) : null}
                <button onClick={() => setEditing(current.id)}>
                  <kbd>D</kbd> {scheduleLabel(current) || "Datum setzen"}
                </button>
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
      <Footer view={view} error={error} undo={toast ? undo.at(-1) : undefined} onUndo={revert} onSetup={onSetup} />
    </>
  );
}

function Footer(p: {
  view: View;
  error?: string;
  undo?: Undo;
  onUndo: () => void;
  onSetup: () => void;
}) {
  const { live, waiting, model_ready } = p.view;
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
      ) : null}
    </footer>
  );
}

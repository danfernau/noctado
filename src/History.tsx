import { useEffect, useState } from "react";
import { api, on, type Past, type Quality, type Read, type View } from "./api";
import { agoLabel, sourceLabel } from "./format";

export type Look = "todos" | "log";

const STATUS: Record<Past["status"], string> = { suggested: "Vorschlag", open: "Offen", done: "Erledigt", dismissed: "Verworfen" };

/** The finished to-dos and what Noctado has read, both searchable. */
export function History(p: { view: View; look: Look; onLook: (look: Look) => void; onShow: (id: number) => void }) {
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string>();
  const run = (action: Promise<unknown>) => {
    setError(undefined);
    action.catch((e) => setError(String(e)));
  };
  return (
    <main className="history">
      <header>
        {(["todos", "log"] as const).map((l) => (
          <button key={l} aria-pressed={p.look === l} onClick={() => p.onLook(l)}>
            {l === "todos" ? "Erledigt" : "Gelesen"}
          </button>
        ))}
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Suchen"
          placeholder={p.look === "todos" ? "Alle To-dos durchsuchen" : "Nachrichten durchsuchen"}
          autoComplete="off"
          spellCheck={false}
          autoFocus
        />
      </header>
      {error ? <p className="error">{error}</p> : null}
      {/* Its own scroll area, new for each view, so it starts at the top. */}
      <div className="scroll" key={p.look}>
        {p.look === "todos" ? <Todos query={query} run={run} onShow={p.onShow} /> : <Log query={query} run={run} onShow={p.onShow} />}
      </div>
    </main>
  );
}

/** Loads again with every change; an answer to an older question is dropped. */
export function useLoaded<T>(load: () => Promise<T>, query: string, run: (action: Promise<unknown>) => void) {
  const [value, setValue] = useState<T>();
  useEffect(() => {
    let current = 0;
    const get = () => {
      const mine = ++current;
      run(load().then((v) => {
        if (mine === current) setValue(v);
      }));
    };
    get();
    const off = on("changed", get);
    return () => {
      current = -1;
      off();
    };
    // Only the query makes a new question.
  }, [query]);
  return value;
}

type ListProps = { query: string; run: (action: Promise<unknown>) => void; onShow: (id: number) => void };

function Todos({ query, run, onShow }: ListProps) {
  const past = useLoaded(() => api.pastTodos(query), query, run);
  if (!past) return null;
  if (past.length === 0) return <p className="none">{query.trim() ? "Nichts gefunden." : "Noch nichts erledigt."}</p>;
  return (
    <ul>
      {past.map((t) => {
        const closed = t.status === "done" || t.status === "dismissed";
        return (
          <li key={t.id}>
            <div>
              <p className="title">{t.title}</p>
              <p className="meta">
                {[STATUS[t.status] + (t.closed_at ? ` ${agoLabel(t.closed_at)}` : ""), t.author, sourceLabel(t.source)].filter(Boolean).join(" · ")}
              </p>
            </div>
            <button className="link" onClick={() => (closed ? run(api.reopenTodo(t.id)) : onShow(t.id))}>
              {closed ? "Wieder öffnen" : "Zeigen"}
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function outcome(m: Read): string {
  if (m.todos.length > 0) return `→ ${m.todos.join(", ")}`;
  if (m.state === "failed") return "Konnte nicht gelesen werden";
  if (m.state === "pending") return "Wird noch gelesen";
  return m.state === "skipped" ? "Übersprungen, automatische oder leere Nachricht" : "Kein To-do";
}

function Log({ query, run, onShow }: ListProps) {
  const log = useLoaded(() => api.readLog(query), query, run);
  const failed = log?.messages.some((m) => m.state === "failed");
  useEffect(() => {
    if (failed) void api.failuresSeen();
  }, [failed]);
  if (!log) return null;
  return (
    <>
      {query.trim() ? null : <Numbers quality={log.quality} />}
      {log.messages.length === 0 ? <p className="none">{query.trim() ? "Nichts gefunden." : "Noch nichts gelesen."}</p> : null}
      <ul>
        {log.messages.map((m) => (
          <li key={m.id}>
            <div>
              <p className="title">{m.subject || m.snippet || "Ohne Betreff"}</p>
              <p className="meta">{[m.mine ? `Von dir an ${m.author}` : m.author, sourceLabel(m.source), agoLabel(m.sent_at)].filter(Boolean).join(" · ")}</p>
              <p className={m.state === "failed" && m.todos.length === 0 ? "error" : "meta"}>{outcome(m)}</p>
            </div>
            <span>
              {m.state === "failed" ? (
                <button className="link" onClick={() => run(api.retryMessage(m.id))}>
                  Erneut lesen
                </button>
              ) : null}
              {m.todos.length === 0 && m.state !== "pending" ? (
                <button className="link" onClick={() => run(api.todoFromMessage(m.id).then(onShow))}>
                  To-do daraus machen
                </button>
              ) : null}
              {m.link ? (
                <button className="link" onClick={() => run(api.openMessage(m.id))}>
                  Öffnen
                </button>
              ) : null}
            </span>
          </li>
        ))}
      </ul>
    </>
  );
}

/** How often the suggestions were right, from the user's own decisions. */
function Numbers({ quality }: { quality: Quality[] }) {
  const decided = quality.filter((q) => q.accepted + q.dismissed + q.missed + q.done_right + q.done_wrong > 0);
  if (decided.length === 0) return null;
  return (
    <section className="numbers">
      <h2>Letzte 30 Tage</h2>
      {decided.map((q) => {
        const answers = q.done_right + q.done_wrong;
        return (
          <p key={q.source}>
            <strong>{sourceLabel(q.source)}</strong>{" "}
            {[
              q.accepted + q.dismissed > 0 ? `${q.accepted} von ${q.accepted + q.dismissed} Vorschlägen angenommen` : "",
              q.reworded > 0 ? `${q.reworded} umformuliert` : "",
              q.missed > 0 ? `${q.missed} übersehen` : "",
              answers > 0 ? `„Erledigt“ ${q.done_right} von ${answers} richtig` : "",
            ].filter(Boolean).join(", ")}
          </p>
        );
      })}
    </section>
  );
}

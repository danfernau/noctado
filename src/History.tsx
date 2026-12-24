import { useEffect, useState } from "react";
import { api, on, type Past, type Quality, type Read, type View } from "./api";
import { agoLabel, sourceLabel } from "./format";
import { t as tr } from "./i18n";

export type Look = "todos" | "log";

const statusLabel = (s: Past["status"]) =>
  ({ suggested: tr("Vorschlag", "Suggestion"), open: tr("Offen", "Open"), done: tr("Erledigt", "Done"), dismissed: tr("Verworfen", "Dismissed") })[s];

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
            {l === "todos" ? tr("Erledigt", "Done") : tr("Gelesen", "Read")}
          </button>
        ))}
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label={tr("Suchen", "Search")}
          placeholder={p.look === "todos" ? tr("Alle To-dos durchsuchen", "Search all to-dos") : tr("Nachrichten durchsuchen", "Search messages")}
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
  if (past.length === 0) return <p className="none">{query.trim() ? tr("Nichts gefunden.", "Nothing found.") : tr("Noch nichts erledigt.", "Nothing done yet.")}</p>;
  return (
    <ul>
      {past.map((t) => {
        const closed = t.status === "done" || t.status === "dismissed";
        return (
          <li key={t.id}>
            <div>
              <p className="title">{t.title}</p>
              <p className="meta">
                {[statusLabel(t.status) + (t.closed_at ? ` ${agoLabel(t.closed_at)}` : ""), t.author, sourceLabel(t.source)].filter(Boolean).join(" · ")}
              </p>
            </div>
            <button className="link" onClick={() => (closed ? run(api.reopenTodo(t.id)) : onShow(t.id))}>
              {closed ? tr("Wieder öffnen", "Reopen") : tr("Zeigen", "Show")}
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function outcome(m: Read): string {
  if (m.todos.length > 0) return `→ ${m.todos.join(", ")}`;
  if (m.state === "failed") return tr("Konnte nicht gelesen werden", "Could not be read");
  if (m.state === "pending") return tr("Wird noch gelesen", "Still to be read");
  return m.state === "skipped" ? tr("Übersprungen, automatische oder leere Nachricht", "Skipped, automatic or empty message") : tr("Kein To-do", "No to-do");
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
      {log.messages.length === 0 ? <p className="none">{query.trim() ? tr("Nichts gefunden.", "Nothing found.") : tr("Noch nichts gelesen.", "Nothing read yet.")}</p> : null}
      <ul>
        {log.messages.map((m) => (
          <li key={m.id}>
            <div>
              <p className="title">{m.subject || m.snippet || tr("Ohne Betreff", "No subject")}</p>
              <p className="meta">{[m.mine ? tr(`Von dir an ${m.author}`, `By you to ${m.author}`) : m.author, sourceLabel(m.source), agoLabel(m.sent_at)].filter(Boolean).join(" · ")}</p>
              <p className={m.state === "failed" && m.todos.length === 0 ? "error" : "meta"}>{outcome(m)}</p>
            </div>
            <span>
              {m.state === "failed" ? (
                <button className="link" onClick={() => run(api.retryMessage(m.id))}>
                  {tr("Erneut lesen", "Read again")}
                </button>
              ) : null}
              {m.todos.length === 0 && m.state !== "pending" ? (
                <button className="link" onClick={() => run(api.todoFromMessage(m.id).then(onShow))}>
                  {tr("To-do daraus machen", "Make it a to-do")}
                </button>
              ) : null}
              {m.link ? (
                <button className="link" onClick={() => run(api.openMessage(m.id))}>
                  {tr("Öffnen", "Open")}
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
      <h2>{tr("Letzte 30 Tage", "Last 30 days")}</h2>
      {decided.map((q) => {
        const answers = q.done_right + q.done_wrong;
        return (
          <p key={q.source}>
            <strong>{sourceLabel(q.source)}</strong>{" "}
            {[
              q.accepted + q.dismissed > 0 ? tr(`${q.accepted} von ${q.accepted + q.dismissed} Vorschlägen angenommen`, `${q.accepted} of ${q.accepted + q.dismissed} suggestions accepted`) : "",
              q.reworded > 0 ? tr(`${q.reworded} umformuliert`, `${q.reworded} reworded`) : "",
              q.missed > 0 ? tr(`${q.missed} übersehen`, `${q.missed} missed`) : "",
              answers > 0 ? tr(`„Erledigt“ ${q.done_right} von ${answers} richtig`, `“Done” right ${q.done_right} of ${answers} times`) : "",
            ].filter(Boolean).join(", ")}
          </p>
        );
      })}
    </section>
  );
}

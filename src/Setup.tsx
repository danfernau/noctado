import { type ReactNode, useState } from "react";
import { api, type Microsoft, type View } from "./api";
import { LEADS, gb } from "./format";

function Row(p: { name: string; note: string; ok?: boolean; error?: string | null; children?: ReactNode }) {
  return (
    <div className="row">
      <div>
        <h2>{p.name}</h2>
        <p className={p.ok ? "ok" : undefined}>{p.note}</p>
        {p.error ? <p className="error">{p.error}</p> : null}
      </div>
      {p.children}
    </div>
  );
}

/** Outlook and Teams sign in separately, so each only gets the right it needs. */
function MicrosoftSource(p: {
  view: View;
  source: Microsoft;
  name: string;
  note: string;
  account: string | null;
  error: string | null;
}) {
  const { connecting } = p.view.live;
  const [clientId, setClientId] = useState(p.view.client_id ?? "");
  const [form, setForm] = useState(p.error !== null);
  if (p.account !== null && !p.error)
    return (
      <Row name={p.name} ok note={`Verbunden als ${p.account}`}>
        <button className="link" onClick={() => void api.disconnectMicrosoft(p.source)}>
          Trennen
        </button>
      </Row>
    );
  const waiting = connecting === p.source;
  const input = `client-${p.source}`;
  return (
    <>
      <Row name={p.name} note={p.note} error={p.error}>
        {form ? null : (
          <button className="primary" onClick={() => setForm(true)}>
            Verbinden
          </button>
        )}
      </Row>
      {form ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void api.connectMicrosoft(p.source, clientId);
          }}
        >
          <label htmlFor={input}>Anwendungs-ID aus Microsoft Entra</label>
          <input
            id={input}
            value={clientId}
            onChange={(e) => setClientId(e.target.value)}
            placeholder="00000000-0000-0000-0000-000000000000"
            pattern="\s*[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}\s*"
            title="Format: 00000000-0000-0000-0000-000000000000"
            autoComplete="off"
            spellCheck={false}
            required
          />
          <div>
            <button className="primary" disabled={connecting !== null}>
              {waiting ? "Weiter im Browser …" : "Mit Microsoft anmelden"}
            </button>
            <button
              type="button"
              className="link"
              onClick={() => {
                if (waiting) void api.cancelLogin();
                else setForm(false);
              }}
            >
              Abbrechen
            </button>
          </div>
          {waiting ? (
            <p>Verlangt Microsoft eine Administratorgenehmigung, dort anfragen und hier später noch einmal anmelden.</p>
          ) : null}
        </form>
      ) : null}
    </>
  );
}

function Reminders({ view }: { view: View }) {
  const [error, setError] = useState<string>();
  const run = (action: Promise<unknown>) => {
    setError(undefined);
    action.catch((e) => setError(String(e)));
  };
  return (
    <section>
      <h1>Erinnerungen</h1>
      <Row name="Uhrzeit" note="Für To-dos, die nur einen Tag haben.">
        <input
          type="time"
          aria-label="Übliche Uhrzeit"
          defaultValue={view.remind_at}
          onChange={(e) => {
            if (e.target.value) run(api.setReminders(e.target.value, view.remind_before));
          }}
        />
      </Row>
      <Row name="Vorab" note="Zusätzlich zur Erinnerung, wenn es fällig ist. Stunden und Minuten nur bei To-dos mit Uhrzeit.">
        <select
          aria-label="Übliche Vorab-Erinnerung"
          value={view.remind_before}
          onChange={(e) => run(api.setReminders(view.remind_at, Number(e.target.value)))}
        >
          {LEADS.map((l) => (
            <option key={l.minutes} value={l.minutes}>
              {l.label}
            </option>
          ))}
        </select>
      </Row>
      <Row name="Ausprobieren" note="Kommt nichts an: Systemeinstellungen → Mitteilungen → Noctado." error={error}>
        <button className="link" onClick={() => run(api.testReminder())}>
          Test senden
        </button>
      </Row>
      <p>Noctado erinnert, solange es läuft, auch bei geschlossenem Fenster. Nach dem Beenden erst beim nächsten Start.</p>
    </section>
  );
}

function Version({ view }: { view: View }) {
  const { update, updating, update_error } = view.live;
  return (
    <section>
      <h1>Version</h1>
      <Row name={`Noctado ${view.version}`} note={update ? `Version ${update} ist da. Noctado startet danach neu.` : "Fragt alle sechs Stunden nach einer neuen Version. Deine Inhalte bleiben hier."} error={update_error}>
        <button className={update ? "primary" : "link"} disabled={updating} onClick={() => void (update ? api.installUpdate() : api.checkUpdate())}>
          {updating ? "Moment …" : update ? "Aktualisieren" : "Jetzt suchen"}
        </button>
      </Row>
    </section>
  );
}

export function Setup({ view, onDone, onWelcome }: { view: View; onDone: () => void; onWelcome: () => void }) {
  const { live } = view;
  const [asking, setAsking] = useState(false);
  const [mailError, setMailError] = useState<string>();

  function connectMail() {
    setAsking(true);
    setMailError(undefined);
    api
      .connectMail()
      .catch((e) => setMailError(String(e)))
      .finally(() => setAsking(false));
  }

  return (
    <main className="setup">
      <section>
        <h1>Quellen</h1>
        {view.apple_mail ? (
          <Row name="Apple Mail" ok note="Verbunden, mit allen Konten dort" error={live.mail_error}>
            <button className="link" onClick={() => void api.disconnectMail()}>
              Trennen
            </button>
          </Row>
        ) : (
          <Row name="Apple Mail" note="Alle Konten, die dort eingerichtet sind, auch Gmail." error={mailError}>
            <button className="primary" disabled={asking} onClick={connectMail}>
              {asking ? "Im Dialog erlauben …" : "Verbinden"}
            </button>
          </Row>
        )}
        <MicrosoftSource
          view={view}
          source="outlook"
          name="Outlook"
          note="Direkt bei Microsoft, ohne Apple Mail. Braucht eine Anwendungs-ID."
          account={view.account}
          error={live.outlook_error}
        />
        <MicrosoftSource
          view={view}
          source="teams"
          name="Teams"
          note="Einzel- und Gruppenchats, keine Kanäle. Braucht eine Anwendungs-ID."
          account={view.teams}
          error={live.teams_error}
        />
        <p>Noctado liest Empfangenes und Gesendetes, sonst nichts. Es kann nichts senden, ändern oder löschen.</p>
      </section>

      <section>
        <h1>Modell</h1>
        <Row
          name="Qwen3.5 4B"
          ok={view.model_ready}
          note={view.model_ready ? "Bereit" : "Liest deine Nachrichten auf diesem Mac."}
          error={live.model_error}
        >
          {view.model_ready || live.downloading !== null ? null : (
            <button className="primary" onClick={() => void api.downloadModel()}>
              {gb(view.model_size)} GB laden
            </button>
          )}
        </Row>
        {live.downloading !== null ? (
          <div className="progress">
            <progress value={live.downloading} max={view.model_size} aria-label="Modell wird geladen" />
            <span>
              {gb(live.downloading)} von {gb(view.model_size)} GB
            </span>
          </div>
        ) : null}
      </section>

      <Reminders view={view} />

      {view.updates ? <Version view={view} /> : null}

      <div className="done">
        <button className="link" onClick={onDone}>
          Zur Liste
        </button>
        <button className="link" onClick={onWelcome}>
          Einführung ansehen
        </button>
      </div>
    </main>
  );
}

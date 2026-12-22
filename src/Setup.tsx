import { type ReactNode, useState } from "react";
import { api, type View } from "./api";
import { gb } from "./format";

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

export function Setup({ view, onDone, onWelcome }: { view: View; onDone: () => void; onWelcome: () => void }) {
  const { live } = view;
  const outlook = view.account !== null && !live.outlook_error;
  const [clientId, setClientId] = useState(view.client_id ?? "");
  const [form, setForm] = useState(live.outlook_error !== null);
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
        {outlook ? (
          <Row name="Outlook" ok note={`Verbunden als ${view.account}`}>
            <button className="link" onClick={() => void api.disconnectOutlook()}>
              Trennen
            </button>
          </Row>
        ) : (
          <Row
            name="Outlook"
            note="Direkt bei Microsoft, ohne Apple Mail. Braucht eine Anwendungs-ID."
            error={live.outlook_error}
          >
            {form ? null : (
              <button className="primary" onClick={() => setForm(true)}>
                Verbinden
              </button>
            )}
          </Row>
        )}
        {form && !outlook ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void api.connectOutlook(clientId);
            }}
          >
            <label htmlFor="client">Anwendungs-ID aus Microsoft Entra</label>
            <input
              id="client"
              value={clientId}
              onChange={(e) => setClientId(e.target.value)}
              placeholder="00000000-0000-0000-0000-000000000000"
              pattern="\s*[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}\s*"
              title="Format: 00000000-0000-0000-0000-000000000000"
              autoComplete="off"
              spellCheck={false}
              required
            />
            <button className="primary" disabled={live.connecting}>
              {live.connecting ? "Weiter im Browser …" : "Mit Microsoft anmelden"}
            </button>
          </form>
        ) : null}
        <p>Nox liest nur. Es kann nichts senden, ändern oder löschen.</p>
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

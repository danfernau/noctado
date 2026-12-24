import { type ReactNode, useState } from "react";
import { api, type Microsoft, type View } from "./api";
import { gb, leads } from "./format";
import { type Language, t } from "./i18n";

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
      <Row name={p.name} ok note={t(`Verbunden als ${p.account}`, `Connected as ${p.account}`)}>
        <button className="link" onClick={() => void api.disconnectMicrosoft(p.source)}>
          {t("Trennen", "Disconnect")}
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
            {t("Verbinden", "Connect")}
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
          <label htmlFor={input}>{t("Anwendungs-ID aus Microsoft Entra", "Application ID from Microsoft Entra")}</label>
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
              {waiting ? t("Weiter im Browser …", "Continue in the browser …") : t("Mit Microsoft anmelden", "Sign in with Microsoft")}
            </button>
            <button
              type="button"
              className="link"
              onClick={() => {
                if (waiting) void api.cancelLogin();
                else setForm(false);
              }}
            >
              {t("Abbrechen", "Cancel")}
            </button>
          </div>
          {waiting ? (
            <p>{t("Verlangt Microsoft eine Administratorgenehmigung, dort anfragen und hier später noch einmal anmelden.", "If Microsoft asks for admin approval, request it there and sign in here again later.")}</p>
          ) : null}
        </form>
      ) : null}
    </>
  );
}

function LanguageChoice({ view }: { view: View }) {
  const [error, setError] = useState<string>();
  return (
    <section>
      <h1>{t("Sprache", "Language")}</h1>
      <Row name={t("Oberfläche", "Interface")} note={t("To-dos bleiben in der Sprache der Nachricht. Gilt auch, wenn du To-dos einsprichst.", "To-dos keep the language of the message. Also used when you dictate to-dos.")} error={error}>
        <select
          aria-label={t("Sprache", "Language")}
          value={view.language_choice ?? ""}
          onChange={(e) => api.setLanguage((e.target.value || null) as Language | null).catch((x) => setError(String(x)))}
        >
          <option value="">{t("Wie der Mac", "Same as Mac")}</option>
          <option value="de">Deutsch</option>
          <option value="en">English</option>
        </select>
      </Row>
    </section>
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
      <h1>{t("Erinnerungen", "Reminders")}</h1>
      <Row name={t("Uhrzeit", "Time")} note={t("Für To-dos, die nur einen Tag haben.", "For to-dos that only have a day.")}>
        <input
          type="time"
          aria-label={t("Übliche Uhrzeit", "Usual time")}
          defaultValue={view.remind_at}
          onChange={(e) => {
            if (e.target.value) run(api.setReminders(e.target.value, view.remind_before));
          }}
        />
      </Row>
      <Row name={t("Vorab", "Early")} note={t("Zusätzlich zur Erinnerung, wenn es fällig ist. Stunden und Minuten nur bei To-dos mit Uhrzeit.", "In addition to the reminder when it is due. Hours and minutes only for to-dos with a time.")}>
        <select
          aria-label={t("Übliche Vorab-Erinnerung", "Usual early reminder")}
          value={view.remind_before}
          onChange={(e) => run(api.setReminders(view.remind_at, Number(e.target.value)))}
        >
          {leads().map((l) => (
            <option key={l.minutes} value={l.minutes}>
              {l.label}
            </option>
          ))}
        </select>
      </Row>
      <Row name={t("Ausprobieren", "Try it")} note={t("Kommt nichts an: Systemeinstellungen → Mitteilungen → Noctado.", "Nothing arrives? System Settings → Notifications → Noctado.")} error={error}>
        <button className="link" onClick={() => run(api.testReminder())}>
          {t("Test senden", "Send a test")}
        </button>
      </Row>
      <p>{t("Noctado erinnert, solange es läuft, auch bei geschlossenem Fenster. Nach dem Beenden erst beim nächsten Start.", "Noctado reminds you while it runs, even with the window closed. After quitting, only at the next start.")}</p>
    </section>
  );
}

function Version({ view }: { view: View }) {
  const { update, updating, update_error } = view.live;
  return (
    <section>
      <h1>Version</h1>
      <Row name={`Noctado ${view.version}`} note={update ? t(`Version ${update} ist da. Noctado startet danach neu.`, `Version ${update} is out. Noctado restarts afterwards.`) : t("Fragt alle sechs Stunden nach einer neuen Version. Deine Inhalte bleiben hier.", "Asks for a new version every six hours. Your contents stay here.")} error={update_error}>
        <button className={update ? "primary" : "link"} disabled={updating} onClick={() => void (update ? api.installUpdate() : api.checkUpdate())}>
          {updating ? t("Moment …", "One moment …") : update ? t("Aktualisieren", "Update") : t("Jetzt suchen", "Look now")}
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
        <h1>{t("Quellen", "Sources")}</h1>
        {view.apple_mail ? (
          <Row name="Apple Mail" ok note={t("Verbunden, mit allen Konten dort", "Connected, with all accounts there")} error={live.mail_error}>
            <button className="link" onClick={() => void api.disconnectMail()}>
              {t("Trennen", "Disconnect")}
            </button>
          </Row>
        ) : (
          <Row name="Apple Mail" note={t("Alle Konten, die dort eingerichtet sind, auch Gmail.", "All accounts set up there, Gmail included.")} error={mailError}>
            <button className="primary" disabled={asking} onClick={connectMail}>
              {asking ? t("Im Dialog erlauben …", "Allow it in the dialog …") : t("Verbinden", "Connect")}
            </button>
          </Row>
        )}
        <MicrosoftSource
          view={view}
          source="outlook"
          name="Outlook"
          note={t("Direkt bei Microsoft, ohne Apple Mail. Braucht eine Anwendungs-ID.", "Straight from Microsoft, without Apple Mail. Needs an application ID.")}
          account={view.account}
          error={live.outlook_error}
        />
        <MicrosoftSource
          view={view}
          source="teams"
          name="Teams"
          note={t("Einzel- und Gruppenchats, keine Kanäle. Braucht eine Anwendungs-ID.", "One-to-one and group chats, no channels. Needs an application ID.")}
          account={view.teams}
          error={live.teams_error}
        />
        <p>{t("Noctado liest Empfangenes und Gesendetes, sonst nichts. Es kann nichts senden, ändern oder löschen.", "Noctado reads what you receive and send, nothing else. It cannot send, change or delete anything.")}</p>
      </section>

      <section>
        <h1>{t("Modell", "Model")}</h1>
        <Row
          name="Qwen3.5 4B"
          ok={view.model_ready}
          note={view.model_ready ? t("Bereit", "Ready") : t("Liest deine Nachrichten auf diesem Mac.", "Reads your messages on this Mac.")}
          error={live.model_error}
        >
          {view.model_ready || live.downloading !== null ? null : (
            <button className="primary" onClick={() => void api.downloadModel()}>
              {t(`${gb(view.model_size)} GB laden`, `Load ${gb(view.model_size)} GB`)}
            </button>
          )}
        </Row>
        {live.downloading !== null ? (
          <div className="progress">
            <progress value={live.downloading} max={view.model_size} aria-label={t("Modell wird geladen", "Loading the model")} />
            <span>
              {gb(live.downloading)} {t("von", "of")} {gb(view.model_size)} GB
            </span>
          </div>
        ) : null}
      </section>

      <LanguageChoice view={view} />

      <Reminders view={view} />

      {view.updates ? <Version view={view} /> : null}

      <div className="done">
        <button className="link" onClick={onDone}>
          {t("Zur Liste", "To the list")}
        </button>
        <button className="link" onClick={onWelcome}>
          {t("Einführung ansehen", "Watch the introduction")}
        </button>
      </div>
    </main>
  );
}

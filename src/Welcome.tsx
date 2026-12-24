import { type ReactNode, useEffect, useEffectEvent, useState } from "react";
import { api, connected as anySource, type View } from "./api";
import { gb, leftLabel } from "./format";
import { t } from "./i18n";
import { Moon } from "./Moon";

type Page = {
  picture: ReactNode;
  title: string;
  text: string;
  main: string;
  act: () => void;
  later?: () => void;
  outlook?: boolean;
  error?: string;
};

const now = () => Math.floor(Date.now() / 1000);
/** So that screen readers start at the new page. */
const focus = (el: HTMLElement | null) => el?.focus();

const icon = (path: ReactNode) => (
  <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
    {path}
  </svg>
);
const demo = () => (
  <div className="demo">
    <p>
      {t(<>Jana: „Schickst du mir <mark>das Angebot bis Mittwoch</mark>?“</>, <>Jana: “Can you send me <mark>the offer by Wednesday</mark>?”</>)}
    </p>
    <div>
      <span className="dot suggested" />
      <span className="title">{t("Angebot an Jana schicken", "Send the offer to Jana")}</span>
      <span className="meta">{t("Mi", "Wed")}</span>
    </div>
  </div>
);
const LAPTOP = (
  <svg width="168" height="108" viewBox="0 0 168 108" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round">
    <rect x="28" y="6" width="112" height="78" rx="8" />
    <path d="M8 92h152l-6 9H14z" />
    <path d="M13.5 10.2A6 6 0 0 1 5.8 2.5a6 6 0 1 0 7.7 7.7Z" transform="translate(65 26) scale(2.4)" fill="currentColor" stroke="none" />
  </svg>
);
const sources = () => (
  <div className="sources">
    <span>
      {icon(<path d="M3 6h18v12H3zM3 7l9 6 9-6" />)}
      Mail
    </span>
    <span>
      {icon(<path d="M3 6h18v12H3zM7 10h.01M12 10h.01M17 10h.01M8 14h8" />)}
      {t("Tippen", "Type")}
    </span>
    <span>
      {icon(<path d="M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM6 11a6 6 0 0 0 12 0M12 17v4" />)}
      {t("Sprechen", "Speak")}
    </span>
  </div>
);

/** What Noctado does in three short pages, then the wait until it is ready. */
export function Welcome({ view, onDone }: { view: View; onDone: (settings: boolean) => void }) {
  const { live } = view;
  const [page, setPage] = useState(0);
  const [asking, setAsking] = useState(false);
  const [mailError, setMailError] = useState<string>();
  // Set once there is something to wait for: a check that ends later has seen everything.
  const [since, setSince] = useState<number>();
  const [start, setStart] = useState<{ at: number; bytes: number }>();
  const [most, setMost] = useState(0);
  const connected = anySource(view);

  const [wasReady, setWasReady] = useState(view.model_ready);
  if (wasReady !== view.model_ready) {
    setWasReady(view.model_ready);
    if (connected) setSince(now());
  }
  if (view.waiting > most) setMost(view.waiting);
  useEffect(() => {
    if (live.downloading !== null && !start) setStart({ at: Date.now(), bytes: live.downloading });
    if (live.downloading === null && start) setStart(undefined);
  }, [live.downloading, start]);

  const reading =
    view.model_ready &&
    since !== undefined &&
    (live.busy || view.waiting > 0 || (live.checked_at ?? 0) < since);
  const loading = live.downloading !== null || (!view.model_ready && live.model_error !== null) || reading;

  const finish = useEffectEvent(() => onDone(false));
  useEffect(() => {
    if (page === 3 && !loading) finish();
  }, [page, loading]);

  const next = () => setPage((p) => p + 1);
  function loadModel() {
    void api.downloadModel();
    next();
  }
  function connect() {
    setAsking(true);
    setMailError(undefined);
    api
      .connectMail()
      .then(
        () => {
          setSince(now());
          next();
        },
        (e) => setMailError(String(e)),
      )
      .finally(() => setAsking(false));
  }

  const pages: Page[] = [
    {
      picture: demo(),
      title: t("Deine To-dos finden sich selbst.", "Your to-do list that fills itself."),
      text: t("Noctado liest im Hintergrund deine Mails und Chats und schlägt dir vor, was für dich zu tun ist. Du sagst nur noch Ja oder Nein. Damit es nicht wieder spät wird.", "Noctado reads your mail and chats in the background and suggests what there is for you to do. You only say yes or no. So that it does not get late again."),
      main: t("Weiter", "Next"),
      act: next,
    },
    {
      picture: LAPTOP,
      title: t("Alles bleibt auf deinem Mac.", "Everything stays on your Mac."),
      text: t("Ein Sprachmodell liest direkt hier, ohne Cloud. Noctado kann nichts senden, ändern oder löschen.", "A language model reads right here, without a cloud. Noctado cannot send, change or delete anything."),
      ...(view.model_ready || live.downloading !== null
        ? { main: t("Weiter", "Next"), act: next }
        : { main: t(`Modell laden, ${gb(view.model_size)} GB`, `Load the model, ${gb(view.model_size)} GB`), act: loadModel, later: next }),
    },
    {
      picture: sources(),
      title: t("Woher kommen deine To-dos?", "Where do your to-dos come from?"),
      text: t("Aus allen Konten in Apple Mail, ab den letzten 24 Stunden. Eigene To-dos tippst oder sprichst du einfach ein.", "From all accounts in Apple Mail, starting with the last 24 hours. Your own to-dos you simply type or dictate."),
      ...(connected
        ? { main: t("Fertig", "Done"), act: next }
        : { main: asking ? t("Im Dialog erlauben …", "Allow it in the dialog …") : t("Apple Mail verbinden", "Connect Apple Mail"), act: connect, later: next, outlook: true }),
      error: mailError,
    },
  ];
  const p = page < 3 ? pages[page] : undefined;

  const onEnter = useEffectEvent((e: KeyboardEvent) => {
    if (e.key !== "Enter" || e.repeat || e.metaKey || e.target instanceof HTMLButtonElement) return;
    e.preventDefault();
    if (!p) onDone(false);
    else if (!asking) p.act();
  });
  useEffect(() => {
    const handler = (e: KeyboardEvent) => onEnter(e);
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, []);

  let body: ReactNode;
  if (p) {
    body = (
      <div className="page" key={page}>
        <div className="picture" aria-hidden="true">
          {p.picture}
        </div>
        <h1 tabIndex={-1} ref={focus}>
          {p.title}
        </h1>
        <p>{p.text}</p>
        <div className="next">
          <button className="light" disabled={asking} onClick={p.act}>
            {p.main} <kbd>↵</kbd>
          </button>
          {p.later ? <button onClick={p.later}>{t("Später", "Later")}</button> : null}
          {p.outlook ? <button onClick={() => onDone(true)}>{t("Outlook oder Teams", "Outlook or Teams")}</button> : null}
        </div>
        {p.error ? <p className="error">{p.error}</p> : null}
        <div className="dots" role="img" aria-label={t(`Schritt ${page + 1} von 3`, `Step ${page + 1} of 3`)}>
          {pages.map((q, i) => (
            <i key={q.title} className={i === page ? "on" : undefined} />
          ))}
        </div>
      </div>
    );
  } else {
    const failed = !view.model_ready && live.downloading === null;
    const lit =
      live.downloading !== null ? live.downloading / view.model_size : most > 0 ? 1 - view.waiting / most : 0;
    const left = live.downloading !== null && start ? leftLabel(start, live.downloading, view.model_size) : "";
    body = (
      <div className="page" key="loading">
        <Moon lit={failed ? 0 : lit} pulse={!failed} />
        <h1 tabIndex={-1} ref={focus}>
          {failed ? t("Modell konnte nicht geladen werden.", "The model could not be loaded.") : reading ? t("Noctado liest deine letzten Nachrichten.", "Noctado is reading your latest messages.") : t("Noctado macht sich bereit.", "Noctado is getting ready.")}
        </h1>
        <p className={failed ? "error" : "count"}>
          {failed
            ? live.model_error
            : live.downloading !== null
              ? `${gb(live.downloading)} ${t("von", "of")} ${gb(view.model_size)} GB${left}`
              : view.waiting > 0
                ? t(`Noch ${view.waiting}`, `${view.waiting} to go`)
                : (live.error ?? t("Schaut nach neuen Nachrichten …", "Looking for new messages …"))}
        </p>
        <div className="next">
          {failed ? (
            <button className="light" onClick={() => void api.downloadModel()}>
              {t("Weiter laden", "Go on loading")}
            </button>
          ) : null}
          <button className={failed ? undefined : "light"} onClick={() => onDone(false)}>
            {t("Zur Liste", "To the list")}
          </button>
        </div>
        <p className="keys">
          <span>
            <kbd>N</kbd> {t("neues To-do", "new to-do")}
          </span>
          {view.speech ? (
            <span>
              <kbd>S</kbd> {t("einsprechen", "dictate")}
            </span>
          ) : null}
          <span>
            <kbd>↵</kbd> {t("annehmen", "accept")}
          </span>
        </p>
      </div>
    );
  }
  return (
    <main className="welcome">
      <div className="titlebar" data-tauri-drag-region />
      {body}
    </main>
  );
}

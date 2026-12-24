import { useCallback, useEffect, useEffectEvent, useState } from "react";
import { api, connected, on, onSelect, type View } from "./api";
import { History, type Look } from "./History";
import { List } from "./List";
import type { Mode } from "./NewTodo";
import { setLanguage, t } from "./i18n";
import { Moon } from "./Moon";
import { Setup } from "./Setup";
import { Welcome } from "./Welcome";

const GEAR = (
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <circle cx="12" cy="12" r="3" />
    <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-2.9 1.2V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-2.9-1.2l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0-1.2-2.9H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.2-2.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 2.9-1.2V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 2.9 1.2l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0 1.2 2.9h.1a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.6 1z" />
  </svg>
);

const CLOCK = (
  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <circle cx="12" cy="12" r="9" />
    <path d="M12 7v5l3 2" />
  </svg>
);

export function App() {
  const [view, setView] = useState<View>();
  const [error, setError] = useState<string>();
  // Undecided: the setup shows until there is something to list.
  const [setup, setSetup] = useState<boolean>();
  /** Looking back instead of at the list. */
  const [look, setLook] = useState<Look>();
  const [adding, setAdding] = useState<Mode>();
  // Here and not in the list, so that a notification can pick one while the settings show.
  const [selected, setSelected] = useState<number>();
  /** Whether the pane beside the list shows. Here, so that it stays closed after a look at the settings. */
  const [details, setDetails] = useState(true);
  // Undecided: shown once, then only when asked for.
  const [intro, setIntro] = useState<boolean>();

  /** Settings or list. An unfinished entry goes away, so nothing may keep listening. */
  const show = useCallback((settings: boolean) => {
    void api.speechCancel();
    setAdding(undefined);
    setSetup(settings);
    setLook(undefined);
    setIntro(false);
  }, []);
  const lookBack = useCallback((at: Look) => {
    show(false);
    setLook(at);
  }, [show]);
  const pick = useCallback((id: number) => {
    show(false);
    if (!id) return;
    setSelected(id);
    setDetails(true);
  }, [show]);
  const load = useCallback(() => {
    api.view().then(
      (v) => {
        setLanguage(v.language);
        setView(v);
      },
      (e) => setError(String(e)),
    );
  }, []);

  useEffect(() => {
    load();
    const offChanged = on("changed", load);
    const offSetup = on("setup", () => show(true));
    const offNew = on("new", () => {
      setSetup(false);
      setLook(undefined);
      setIntro(false);
      setAdding("type");
    });
    const offSelect = onSelect(pick);
    return () => {
      offSelect();
      offNew();
      offChanged();
      offSetup();
    };
  }, [load, show, pick]);

  const ready = view?.model_ready && connected(view);
  const settings = setup ?? (!ready && view?.todos.length === 0);

  const welcome = intro ?? view?.welcome;

  const onKey = useEffectEvent((e: KeyboardEvent) => {
    if (e.key === "," && e.metaKey) show(welcome || look !== undefined || !settings);
    else if (e.key === "f" && e.metaKey && !welcome) lookBack("todos");
    else if (e.key === "Escape" && (settings || look) && !welcome) show(false);
    else return;
    e.preventDefault();
  });
  useEffect(() => {
    const handler = (e: KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, []);

  if (!view) return <div className="empty splash">{error ?? <Moon lit={0.3} size={48} pulse />}</div>;
  if (welcome)
    return (
      <Welcome
        view={view}
        onDone={(settings) => {
          void api.welcomed();
          show(settings);
        }}
      />
    );
  const body = look ? (
    <History view={view} look={look} onLook={setLook} onShow={pick} />
  ) : settings ? (
    <Setup view={view} onDone={() => show(false)} onWelcome={() => setIntro(true)} />
  ) : (
    <List view={view} selected={selected} onSelect={setSelected} details={details} onDetails={setDetails} adding={adding} onAdd={setAdding} onSetup={() => show(true)} onLog={() => lookBack("log")} />
  );
  return (
    <>
      <div className="titlebar" data-tauri-drag-region>
        <button aria-label={t("Erledigt und Gelesen", "Done and read")} aria-pressed={look !== undefined} title={t("Suchen, Erledigtes, Gelesenes ⌘F", "Search, done, read ⌘F")} onClick={() => (look ? show(false) : lookBack("todos"))}>
          {CLOCK}
        </button>
        <button aria-label={t("Einstellungen", "Settings")} aria-pressed={settings && !look} title={t("Einstellungen ⌘,", "Settings ⌘,")} onClick={() => show(look !== undefined || !settings)}>
          {GEAR}
        </button>
      </div>
      {body}
    </>
  );
}

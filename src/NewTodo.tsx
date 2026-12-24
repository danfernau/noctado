import { useEffect, useEffectEvent, useRef, useState } from "react";
import { api, onSpeech } from "./api";
import { t } from "./i18n";

export type Mode = "type" | "speak";

/** One line to type or dictate a to-do. Enter saves, Esc throws it away. */
export function NewTodo(p: { start: Mode; speech: boolean; onClose: (id?: number) => void }) {
  const [text, setText] = useState("");
  const [voice, setVoice] = useState(false);
  const [listening, setListening] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const input = useRef<HTMLInputElement>(null);

  function listen() {
    setError(undefined);
    setText("");
    setVoice(true);
    setListening(true);
    api.speechStart().catch((e) => {
      setListening(false);
      setError(String(e));
    });
  }

  const onHeard = useEffectEvent((kind: string, heard?: string) => {
    if (kind === "closed") p.onClose();
    else if (kind === "error") {
      setListening(false);
      setVoice(false);
      setError(heard);
    } else setText(heard ?? "");
  });
  const onStart = useEffectEvent(() => {
    input.current?.focus();
    if (p.start === "speak") listen();
  });
  useEffect(() => {
    const off = onSpeech((h) => onHeard(h.kind, "text" in h ? h.text : undefined));
    onStart();
    return off;
  }, []);

  /** Ends the recording and returns what was said. */
  async function finish() {
    setListening(false);
    const said = await api.speechStop();
    setText(said);
    return said;
  }

  async function run(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError(undefined);
    await action().catch((e) => setError(String(e)));
    setBusy(false);
  }
  const save = () =>
    run(async () => {
      const final = (listening ? await finish() : text).trim();
      if (final) p.onClose(await api.addTodo(final, voice));
      else if (voice) setError(t("Nichts verstanden.", "Nothing understood."));
      else p.onClose();
    });
  const cancel = () => {
    if (listening) void api.speechCancel();
    p.onClose();
  };

  return (
    <form
      className="new"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <span className={listening ? "dot live" : "dot"} />
      <input
        ref={input}
        value={text}
        readOnly={listening || busy}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") cancel();
        }}
        aria-label={t("Neues To-do", "New to-do")}
        placeholder={listening ? t("Ich höre zu …", "Listening …") : t("Was ist zu tun?", "What needs doing?")}
        autoComplete="off"
        maxLength={2000}
      />
      {error ? <span className="error">{error}</span> : null}
      {p.speech ? (
        <button type="button" onClick={() => (listening ? void run(async () => void (await finish())) : listen())}>
          {listening ? t("Stopp", "Stop") : t("Sprechen", "Speak")}
        </button>
      ) : null}
      <button type="submit" disabled={busy}>
        <kbd>↵</kbd> {t("Sichern", "Save")}
      </button>
    </form>
  );
}

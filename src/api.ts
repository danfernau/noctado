import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Status = "suggested" | "open" | "done" | "dismissed";

/** The same task from elsewhere, merged into the to-do on the list. */
export type Also = { id: number; quote: string; author: string; source: string; url: string };

export type Todo = {
  id: number;
  title: string;
  due: string | null;
  quote: string;
  status: "suggested" | "open";
  author: string;
  source: string;
  url: string;
  also: Also[];
};

/** Sources behind a Microsoft login. */
export type Microsoft = "outlook" | "teams";

export const connected = (v: View) => v.apple_mail || v.account !== null || v.teams !== null;

export type View = {
  todos: Todo[];
  waiting: number;
  model_ready: boolean;
  model_size: number;
  client_id: string | null;
  account: string | null;
  apple_mail: boolean;
  teams: string | null;
  speech: boolean;
  /** Not seen the introduction yet. */
  welcome: boolean;
  live: {
    downloading: number | null;
    model_error: string | null;
    connecting: Microsoft | null;
    outlook_error: string | null;
    teams_error: string | null;
    mail_error: string | null;
    busy: boolean;
    error: string | null;
    checked_at: number | null;
  };
};

export const api = {
  view: () => invoke<View>("view"),
  setStatus: (id: number, status: Status) => invoke("set_status", { id, status }),
  splitTodo: (id: number) => invoke("split_todo", { id }),
  addTodo: (text: string, voice: boolean) => invoke<number>("add_todo", { text, voice }),
  speechStart: () => invoke("speech_start"),
  speechStop: () => invoke<string>("speech_stop"),
  speechCancel: () => invoke("speech_cancel"),
  checkNow: () => invoke("check_now"),
  openSource: (id: number) => invoke("open_source", { id }),
  welcomed: () => invoke("welcomed"),
  downloadModel: () => invoke("download_model"),
  connectMicrosoft: (source: Microsoft, clientId: string) => invoke(`connect_${source}`, { clientId }),
  disconnectMicrosoft: (source: Microsoft) => invoke(`disconnect_${source}`),
  cancelLogin: () => invoke("cancel_login"),
  connectMail: () => invoke("connect_mail"),
  disconnectMail: () => invoke("disconnect_mail"),
};

export type Heard = { kind: "text" | "error"; text: string } | { kind: "closed" };

function subscribe<T>(event: string, run: (payload: T) => void) {
  const off = listen<T>(event, (e) => run(e.payload));
  return () => void off.then((f) => f());
}

export const on = (event: "changed" | "setup" | "new", run: () => void) => subscribe(event, run);
export const onSpeech = (run: (heard: Heard) => void) => subscribe("speech", run);

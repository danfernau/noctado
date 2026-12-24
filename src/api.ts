import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Language } from "./i18n";

export type Status = "suggested" | "open" | "done" | "dismissed";

export type Every = "day" | "workday" | "week" | "month" | "year";

/** When a to-do is due. `before`: minutes of the early reminder, null for the usual. */
export type Schedule = { due: string | null; time: string | null; repeat: Every | null; before: number | null };

/** Asked by others or noted, promised by the user, or awaited from somebody else. */
export type Kind = "asked" | "promised" | "waiting";

/** The same task from elsewhere, merged into the to-do on the list. */
export type Also = { id: number; quote: string; author: string; source: string; url: string };

export type Todo = Schedule & {
  id: number;
  title: string;
  quote: string;
  status: "suggested" | "open";
  kind: Kind;
  /** Words of a later message that say it is done; null without or once answered. */
  settled: string | null;
  author: string;
  source: string;
  url: string;
  also: Also[];
};

/** A message Noctado has looked at. */
export type Read = {
  id: number;
  author: string;
  subject: string;
  snippet: string;
  source: string;
  sent_at: number;
  mine: boolean;
  state: "pending" | "done" | "skipped" | "failed";
  todos: string[];
  link: boolean;
};

export type Past = { id: number; title: string; status: Status; author: string; source: string; closed_at: number | null };

export type Quality = {
  source: string;
  accepted: number;
  dismissed: number;
  reworded: number;
  missed: number;
  done_right: number;
  done_wrong: number;
};

/** Sources behind a Microsoft login. */
export type Microsoft = "outlook" | "teams";

export const connected = (v: View) => v.apple_mail || v.account !== null || v.teams !== null;

export type View = {
  todos: Todo[];
  waiting: number;
  /** Messages that could not be read, until seen in the log. */
  failed: number;
  model_ready: boolean;
  model_size: number;
  client_id: string | null;
  account: string | null;
  apple_mail: boolean;
  teams: string | null;
  speech: boolean;
  /** Not seen the introduction yet. */
  welcome: boolean;
  language: Language;
  /** What the user chose; null goes by the Mac. */
  language_choice: Language | null;
  /** "HH:MM" and minutes, for to-dos without their own. */
  remind_at: string;
  remind_before: number;
  version: string;
  /** Whether this build looks for newer ones. */
  updates: boolean;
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
    /** A newer version that can be installed. */
    update: string | null;
    updating: boolean;
    update_error: string | null;
  };
};

export const api = {
  view: () => invoke<View>("view"),
  setStatus: (id: number, status: Status) => invoke("set_status", { id, status }),
  renameTodo: (id: number, title: string) => invoke("rename_todo", { id, title }),
  setSchedule: (id: number, schedule: Schedule) => invoke("set_schedule", { id, schedule }),
  setReminders: (at: string, before: number) => invoke("set_reminders", { at, before }),
  setLanguage: (language: Language | null) => invoke("set_language", { language }),
  declineDone: (id: number, no: boolean) => invoke("decline_done", { id, no }),
  postpone: (id: number, due: string | null) => invoke("postpone", { id, due }),
  reopenTodo: (id: number) => invoke("reopen_todo", { id }),
  /** `done`: only finished ones, nothing dismissed. */
  pastTodos: (query: string, done = false) => invoke<Past[]>("past_todos", { query, done }),
  readLog: (query: string) => invoke<{ messages: Read[]; quality: Quality[] }>("read_log", { query }),
  failuresSeen: () => invoke("failures_seen"),
  todoFromMessage: (id: number) => invoke<number>("todo_from_message", { id }),
  retryMessage: (id: number) => invoke("retry_message", { id }),
  openMessage: (id: number) => invoke("open_message", { id }),
  testReminder: () => invoke("test_reminder"),
  splitTodo: (id: number) => invoke("split_todo", { id }),
  addTodo: (text: string, voice: boolean) => invoke<number>("add_todo", { text, voice }),
  speechStart: () => invoke("speech_start"),
  speechStop: () => invoke<string>("speech_stop"),
  speechCancel: () => invoke("speech_cancel"),
  checkNow: () => invoke("check_now"),
  checkUpdate: () => invoke("check_update"),
  installUpdate: () => invoke("install_update"),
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
/** A click on a notification; 0 if it was about several to-dos. */
export const onSelect = (run: (id: number) => void) => subscribe("select", run);
export const onSpeech = (run: (heard: Heard) => void) => subscribe("speech", run);

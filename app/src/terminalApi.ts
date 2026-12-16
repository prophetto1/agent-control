import { invoke } from "@tauri-apps/api/core";

export type Profile = { id: string; name: string; available: boolean };
export type Session = { session: string; profile: string };
export type Address = { host: string; session: string };
type Controlled = Address & { lease: string };
export type Size = { rows: number; columns: number };
type Frame =
  | ({ status: "snapshot"; data: string; alternate: boolean; end: number } & Size)
  | { status: "output"; start: number; end: number; bytes: number[]; gap: boolean };

type Operations = {
  connect: [{}, { status: "running"; host: string; terminals: Session[] }];
  list: [{}, { status: "running"; host: string; terminals: Session[] }];
  catalog: [{ host: string }, { status: "catalog"; profiles: Profile[] }];
  launch: [{ host: string; profile: string; cwd: string }, { status: "started"; host: string; terminal: Session }];
  watch: [Address & { lease: string | null; cursor: number | null; viewport: [number, number] | null }, Frame];
  acquire: [Address, { status: "granted"; lease: string }];
  release: [Controlled, { status: "released" }];
  keys: [Controlled & { text: string }, { status: "keys_written" }];
  resize: [Controlled & Size, { status: "resized" }];
  stop: [Controlled, { status: "stopped" }];
};

const messages: Record<string, string> = {
  invalid_directory: "Choose an existing folder with a full Windows path.",
  unavailable: "Couldn’t start the local terminal host. Try refreshing.",
  disabled: "Terminals are unavailable in this window.",
  picker: "Couldn’t open the picker. Type the full folder path instead.",
  control_busy: "Another client is in control. You can still watch.",
  control_lost: "Control expired. Reopen this terminal to take control again.",
  stale_host: "The host restarted. Return to the list to check running terminals.",
  unknown_terminal: "This session ended. Return to the terminal list.",
  capacity: "The terminal host reached its limit. Stop unused sessions and restart the host.",
  busy: "The session is busy. Check the session before trying again.",
  launch_failed: "Launch failed. Check the harness installation and working folder.",
  unsupported_profile: "This harness is unavailable. Refresh the list.",
  resize_failed: "Resize failed. Reopen the terminal to reconnect.",
  read_failed: "Couldn’t read the screen. Reopen the terminal to reconnect.",
  incompatible_version: "The terminal host is outdated. Restart it after closing its sessions.",
  bad_request: "The host rejected the request. Check the host version and settings.",
  outcome_unknown: "Input or stop could not be confirmed. Check the session before retrying.",
};

export function explain(error: unknown) {
  return (typeof error === "string" && messages[error]) ||
    "Connection interrupted. Check the terminal list before retrying. No input was replayed.";
}

export async function call<K extends keyof Operations>(
  op: K, fields: Operations[K][0],
): Promise<Operations[K][1]> {
  type Result = Operations[K][1];
  const reply = await invoke<Result | { status: "failed"; reason: string } | { status: "pending" }>(
    "terminal_call", { action: { op, ...fields } },
  );
  if (reply.status === "failed") throw reply.reason;
  if (reply.status === "pending") throw "outcome_unknown";
  return reply;
}

import { invoke } from "@tauri-apps/api/core";
import type { Chat, Frame } from "./chatState";
import { call } from "./terminalApi";

export type Profile = { id: string; name: string };
type Target = { session: string };
type Actions = {
  list: [object, {status: "conversations"; host: string; conversations: Chat[]}];
  read: [Target & {cursor: number}, Frame & {status: "transcript"; conversation: Chat}];
  open: [{profile: string; cwd: string}, {status: "conversation_opened"; host: string; conversation: Chat}];
  prompt: [Target & {text: string}, {status: "turn_accepted"; turn: string}];
  cancel: [Target & {turn: string}, {status: "cancellation_requested"; turn: string}];
  close: [Target, {status: "stopped"}];
};

export async function chatCall<K extends keyof Actions>(
  host: string, op: K, fields: Actions[K][0],
): Promise<Actions[K][1]> {
  const reply = await invoke<Actions[K][1] | {status: "failed"; reason: string} | {status: "pending"}>(
    "chat_call", {host, action: {op, ...fields}},
  );
  if (reply.status === "failed") throw reply.reason;
  if (reply.status === "pending") throw "outcome_unknown";
  return reply;
}

export async function connect() {
  const {host} = await call("connect", {});
  const profiles = await invoke<Profile[]>("chat_profiles");
  return {host, profiles: profiles.sort((a,b) => a.name.localeCompare(b.name))};
}

const messages: Record<string, string> = {
  unavailable: "Couldn’t reach the Windows host.",
  disabled: "Managed chats are unavailable in this window.",
  invalid_directory: "Choose an existing folder with a full Windows path.",
  invalid_prompt: "Check the message. Use at most 16 KiB of plain text.",
  unsupported_profile: "This harness doesn’t have a supported chat adapter.",
  launch_failed: "Chat couldn’t start. Check the installed ACP adapter and folder.",
  stale_host: "The host restarted. Earlier chats are no longer connected.",
  unknown_conversation: "This chat was closed. Choose another chat.",
  wrong_turn: "That reply already ended. The current reply was left alone.",
  interrupted: "This worker disconnected. Review the available history.",
  busy: "The chat is busy. Wait for the current operation to finish.",
  capacity: "The host is at capacity. Close unused chats or terminals.",
  bad_request: "The host rejected this action. Check the adapter and folder.",
  incompatible_version: "This host needs an update. Finish its sessions before restarting it.",
  picker: "Couldn’t open the folder picker. Enter the full path instead.",
};

export function chatError(reason: unknown, mutation = false) {
  return (typeof reason === "string" && Object.prototype.hasOwnProperty.call(messages, reason) && messages[reason]) ||
    (mutation ? "Couldn’t confirm this action. Check the chat before trying again. Nothing was retried."
      : "Lost contact with the host. Reconnect to check your chats.");
}

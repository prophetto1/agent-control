export type Chat = {
  session: string;
  profile: string;
  active: string | null;
  closing: boolean;
  interrupted: boolean;
};

export type Line = {
  turn: string;
  sequence: number;
  event: {kind: "prompt" | "assistant"; text: string}
    | {kind: "end"; reason: string} | {kind: "interrupted"};
};
type Log = {lines: Line[]; cursor: number; truncated: boolean};
export type Frame = {events: Line[]; end: number; gap: boolean};
export const emptyLog: Log = {lines: [], cursor: 0, truncated: false};

const encoder = new TextEncoder();
export function validPrompt(text: string) {
  return !!text.trim() && !text.includes("\0") && encoder.encode(text).length <= 16384;
}

export function canSend(chat: Chat) {
  return chat.active === null && !chat.closing && !chat.interrupted;
}

// The host uses an exclusive event cursor. Its retained window can slide
// even when we haven't missed an event, so also enforce both limits here.
export function mergeLog(log: Log, {events, end, gap}: Frame): Log {
  const first = end - events.length;
  if (first < 0 || (!gap && first !== log.cursor) ||
      events.some((e, i) => e.sequence !== first + i))
    throw new Error("Invalid transcript cursor");
  if (!gap && !events.length) return log;
  const lines = gap ? events : log.lines.concat(events);
  let start = Math.max(0, lines.length - 1024);
  let bytes = 0;
  for (let i = lines.length - 1; i >= start; --i) {
    const event = lines[i].event;
    if ("text" in event) bytes += encoder.encode(event.text).length;
    if (bytes > 128 * 1024) { start = i + 1; break; }
  }
  return {lines: lines.slice(start), cursor: end, truncated: gap || start > 0 || log.truncated};
}

export function groupLines(lines: Line[]) {
  const groups: Line[] = [];
  for (const line of lines) {
    const last = groups[groups.length - 1];
    if (last?.turn === line.turn && last.event.kind === "assistant" && line.event.kind === "assistant") {
      last.event.text += line.event.text;
    } else {
      groups.push({...line, event: {...line.event}});
    }
  }
  return groups;
}

// Retire a poll before a mutation, a navigation or unmount. A read already
// sent to the host may finish, but can no longer publish or reschedule itself.
export class ChatReader {
  private generation = 0;
  private pending = Promise.resolve();

  retire() { this.generation++; }

  read<T>(fetch: () => Promise<T>, apply: (value: T) => void, onError: (reason: unknown) => void) {
    const generation = this.generation;
    this.pending = this.pending.then(async () => {
      if (generation !== this.generation) return;
      try {
        const value = await fetch();
        if (this.generation === generation) apply(value);
      } catch (error) {
        if (this.generation === generation) onError(error);
      }
    });
    return this.pending;
  }
}

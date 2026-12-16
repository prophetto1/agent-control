import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { call, explain, type Address, type Size } from "./terminalApi";

export type Mode = "connecting" | "watching" | "changing" | "writing" | "interrupted";
type Events = {
  mode: (mode: Mode) => void;
  message: (message: string) => void;
  size: (size: Size) => void;
  stopped: () => void;
};

// One instance per attachment. Neither the session target nor its host ever
// changes. A new attachment always starts with an authoritative screen.
export function attach(element: HTMLElement, address: Address, fresh: boolean, events: Events) {
  const term = new Terminal({
    fontFamily: 'Consolas, "Cascadia Mono", monospace',
    fontSize: 13,
    lineHeight: 1.1,
    disableStdin: true,
    cursorBlink: true,
    scrollback: 1500,
    theme: { background: "#1c2025", foreground: "#f6f5eb", cursor: "#e5eee7" },
    linkHandler: { activate: () => {} },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(element);
  let live = true;
  let lease: string | null = null;
  let cursor: number | null = null;
  let mode: Mode = "connecting";
  let timer: number;
  let queue = Promise.resolve();
  let waiting = 0;

  // Async completions can arrive after a control change or an interruption.
  const is = (expected: Mode) => mode === expected;

  function change(next: Mode) {
    mode = next;
    term.options.disableStdin = next !== "writing";
    events.mode(next);
  }

  function release() {
    const token = lease;
    lease = null;
    if (!token) return Promise.resolve();
    return call("release", { ...address, lease: token }).then(() => {});
  }

  function interrupt(reason: unknown) {
    if (!live || mode === "interrupted") return;
    change("interrupted");
    clearTimeout(timer);
    events.message(explain(reason));
    void release().catch(() => {});
  }

  // Serialize control operations. Fail closed on ambiguity. Do not retry or
  // transfer queued keys to a later controller, including on this same screen.
  function enqueue(job: (token: string) => Promise<void>) {
    const token = lease;
    if (!live || mode !== "writing" || !token) return;
    if (waiting >= 128) { interrupt("outcome_unknown"); return; }
    waiting++;
    queue = queue.then(async () => {
      waiting--;
      if (live && token === lease) await job(token);
    }).catch(interrupt);
  }

  function resize() {
    if (!live || mode !== "writing") return;
    const dims = fit.proposeDimensions();
    if (!dims) return;
    const rows = Math.min(300, Math.max(1, dims.rows));
    const columns = Math.min(500, Math.max(2, dims.cols));
    if (term.cols === columns && term.rows === rows) return;
    term.resize(columns, rows);
    events.size({ columns, rows });
    enqueue(async (token) => {
      await call("resize", { ...address, lease: token, rows, columns });
    });
  }

  async function take() {
    if (!live || mode !== "watching") return;
    change("changing");
    events.message("");
    try {
      const granted = await call("acquire", address);
      if (!live || !is("changing")) {
        void call("release", { ...address, lease: granted.lease }).catch(() => {});
        return;
      }
      lease = granted.lease;
      change("writing");
      resize();
      term.focus();
    } catch (reason) {
      if (!live) return;
      if (reason !== "control_busy") { interrupt(reason); return; }
      change("watching");
      events.message(explain(reason));
    }
  }

  async function relinquish(stop: boolean) {
    if (mode !== "writing" || !lease) return;
    change("changing");
    await queue;
    if (!live || !lease) return;
    try {
      if (stop) {
        await call("stop", { ...address, lease });
        lease = null;
        if (live) events.stopped();
      } else {
        await release();
        if (live) change("watching");
      }
    } catch (reason) { interrupt(reason); }
  }

  async function poll() {
    if (!live || mode === "interrupted") return;
    const token = lease;
    let delay = 90;
    try {
      if (mode === "changing" || document.hidden) { delay = 250; return; }
      const frame = await call("watch", {
        ...address, lease: token, cursor,
        viewport: token ? null : [term.rows, term.cols],
      });
      if (!live || token !== lease) return;
      if (frame.status === "snapshot") {
        term.reset();
        term.resize(frame.columns, frame.rows);
        events.size({ rows: frame.rows, columns: frame.columns });
        term.write((frame.alternate ? "\x1b[?1049h" : "") + frame.data);
        cursor = frame.end;
        if (mode === "connecting") {
          change("watching");
          if (fresh) await take();
        } else {
          resize();
        }
      } else if (frame.gap || frame.start !== cursor) {
        cursor = null;
        events.message("Some output expired. The terminal is showing the latest screen.");
        delay = 0;
      } else if (frame.bytes.length) {
        term.write(Uint8Array.from(frame.bytes));
        cursor = frame.end;
        delay = 35;
      }
    } catch (reason) {
      if (token === lease && mode !== "changing") interrupt(reason);
    } finally {
      if (live && !is("interrupted")) timer = window.setTimeout(poll, delay);
    }
  }

  function send(text: string) {
    if (!text || mode !== "writing") return;
    enqueue(async (token) => { await call("keys", { ...address, lease: token, text }); });
  }

  // Never forward onData. It includes terminal-generated device reports.
  term.onKey(({ key, domEvent }) => {
    if (!domEvent.isComposing) send(key);
  });
  function composition(event: CompositionEvent) { send(event.data); }
  function paste(event: ClipboardEvent) {
    event.preventDefault();
    event.stopPropagation();
    if (mode !== "writing") return;
    const text = event.clipboardData?.getData("text/plain") ?? "";
    if (/[\x00-\x1f\x7f-\x9f]/.test(text) || new TextEncoder().encode(text).length > 16384) {
      events.message("Paste one line of plain text up to 16 KiB. Use Enter to submit.");
      return;
    }
    events.message("");
    send(text);
  }

  const observer = new ResizeObserver(resize);
  observer.observe(element);
  element.addEventListener("paste", paste, true);
  element.addEventListener("compositionend", composition, true);
  timer = window.setTimeout(poll, 0);

  return {
    take, relinquish,
    key(text: string) { send(text); term.focus(); },
    dispose() {
      live = false;
      clearTimeout(timer);
      observer.disconnect();
      element.removeEventListener("paste", paste, true);
      element.removeEventListener("compositionend", composition, true);
      void release().catch(() => {});
      term.dispose();
    },
  };
}

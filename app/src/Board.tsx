import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  Bookmark,
  Bot,
  Brain,
  Check,
  Circle,
  Mic,
  Pin,
  PinOff,
  Plus,
  Radio,
  SendHorizontal,
  Terminal,
  User,
  Wrench,
  X,
} from "lucide-react";
import "./styles.css";

type Family = "hermes" | "codex";
type Status = "working" | "idle" | "unknown";
type Filter = "all" | Family;

interface SessionRow {
  family: Family;
  id: string;
  title: string | null;
  status: Status;
  status_source: "authoritative" | "inferred";
  model: string | null;
  last_active: number | null;
  message_count: number | null;
  cwd?: string | null;
}

interface TranscriptRow {
  role: string;
  text: string;
  at_ms: number | null;
  key: string;
}

interface Snapshot {
  hermes: SessionRow[];
  codex: SessionRow[];
  hermes_error: string | null;
  codex_error: string | null;
  updated_at: number | null;
  selected: string | null;
  transcript: TranscriptRow[];
}

interface SendOutcome {
  key: string;
  ok: boolean;
  submission_id: string;
  error: string | null;
}

interface Chip {
  key: string;
  title: string;
  ok: boolean;
  error: string | null;
}

const MAX_TARGETS = 8;

const keyOf = (row: SessionRow) => `${row.family}:${row.id}`;

function age(seconds: number | null): string {
  if (!seconds) return "";
  const delta = Date.now() / 1000 - seconds;
  if (delta < 60) return "now";
  if (delta < 3600) return `${Math.floor(delta / 60)}m`;
  if (delta < 86400) return `${Math.floor(delta / 3600)}h`;
  return `${Math.floor(delta / 86400)}d`;
}

function roleIcon(role: string) {
  switch (role) {
    case "user":
      return <User size={11} />;
    case "assistant":
      return <Bot size={11} />;
    case "tool":
      return <Wrench size={11} />;
    case "reasoning":
      return <Brain size={11} />;
    default:
      return <Circle size={11} />;
  }
}

export default function Board() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [pinned, setPinned] = useState(false);
  const [filter, setFilter] = useState<Filter>("all");
  const [picked, setPicked] = useState<string[]>([]);
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [chips, setChips] = useState<Chip[]>([]);
  const [prompts, setPrompts] = useState<string[]>(() => {
    try {
      const raw = JSON.parse(localStorage.getItem("hc.prompts") ?? "[]");
      return Array.isArray(raw) ? raw.filter((p) => typeof p === "string") : [];
    } catch {
      return [];
    }
  });
  const [gateKey, setGateKey] = useState<string | null>(() =>
    localStorage.getItem("hc.gate"),
  );
  const [shelfOpen, setShelfOpen] = useState(false);

  useEffect(() => {
    localStorage.setItem("hc.prompts", JSON.stringify(prompts));
  }, [prompts]);

  useEffect(() => {
    if (gateKey) localStorage.setItem("hc.gate", gateKey);
    else localStorage.removeItem("hc.gate");
  }, [gateKey]);

  useEffect(() => {
    let alive = true;
    const tick = async () => {
      try {
        const next = await invoke<Snapshot>("snapshot");
        if (alive) setSnap(next);
      } catch (error) {
        console.error("snapshot failed", error);
      }
    };
    tick();
    const timer = setInterval(tick, 1500);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, []);

  const allRows = useMemo(() => {
    const all = [...(snap?.hermes ?? []), ...(snap?.codex ?? [])];
    return all.sort((a, b) => (b.last_active ?? 0) - (a.last_active ?? 0));
  }, [snap]);

  const rows = useMemo(
    () =>
      filter === "all"
        ? allRows
        : allRows.filter((row) => row.family === filter),
    [allRows, filter],
  );

  const byKey = useMemo(() => {
    const map = new Map<string, SessionRow>();
    for (const row of allRows) map.set(keyOf(row), row);
    return map;
  }, [allRows]);

  const selectedRow = allRows.find((row) => keyOf(row) === snap?.selected) ?? null;
  const targets = picked.length ? picked : snap?.selected ? [snap.selected] : [];

  const choose = async (row: SessionRow) => {
    await invoke("select_session", { key: keyOf(row) });
    setSnap((current) =>
      current ? { ...current, selected: keyOf(row), transcript: [] } : current,
    );
  };

  const togglePick = (key: string) => {
    setPicked((current) => {
      if (current.includes(key)) return current.filter((item) => item !== key);
      if (current.length >= MAX_TARGETS) return current;
      return [...current, key];
    });
  };

  const togglePin = async () => {
    const next = !pinned;
    await invoke("set_always_on_top", { enabled: next });
    setPinned(next);
  };

  const savePrompt = () => {
    const body = text.trim();
    if (!body) return;
    setPrompts((current) =>
      current.includes(body) ? current : [...current, body].slice(-12),
    );
    setShelfOpen(true);
  };

  const removePrompt = (value: string) => {
    setPrompts((current) => current.filter((item) => item !== value));
  };

  const gateSelected = selectedRow != null && keyOf(selectedRow) === gateKey;

  const toggleGate = () => {
    if (!selectedRow) return;
    const key = keyOf(selectedRow);
    setGateKey(gateKey === key ? null : key);
  };

  const send = async () => {
    const body = text.trim();
    if (!body || targets.length === 0 || sending) return;
    setSending(true);
    const results = await Promise.all(
      targets.map(async (key) => {
        const [family, ...rest] = key.split(":");
        const id = rest.join(":");
        try {
          return await invoke<SendOutcome>("send_message", {
            family,
            id,
            text: body,
          });
        } catch (error) {
          return {
            key,
            ok: false,
            submission_id: "",
            error: String(error),
          } satisfies SendOutcome;
        }
      }),
    );
    setChips(
      results.map((result) => ({
        key: result.key,
        title: byKey.get(result.key)?.title || result.key,
        ok: result.ok,
        error: result.error,
      })),
    );
    setSending(false);
    if (results.every((result) => result.ok)) {
      setText("");
      setPicked([]);
    }
  };

  const hermesCount = snap?.hermes.length ?? 0;
  const codexCount = snap?.codex.length ?? 0;

  return (
    <div className="app">
      <header className="topbar">
        <span className="brand">
          <Activity size={12} />
          <b>Hermes Control</b>
        </span>
        <button
          className={`icon ${pinned ? "on" : ""}`}
          onClick={togglePin}
          title="Always on top"
          aria-pressed={pinned}
        >
          {pinned ? <Pin size={12} /> : <PinOff size={12} />}
        </button>
      </header>

      <nav className="tabs" aria-label="Filter sessions">
        <button
          className={filter === "all" ? "on" : ""}
          onClick={() => setFilter("all")}
        >
          All <b>{allRows.length}</b>
        </button>
        <button
          className={filter === "hermes" ? "on" : ""}
          onClick={() => setFilter("hermes")}
        >
          H <b>{hermesCount}</b>
        </button>
        <button
          className={filter === "codex" ? "on" : ""}
          onClick={() => setFilter("codex")}
        >
          C <b>{codexCount}</b>
        </button>
      </nav>

      {(snap?.hermes_error || snap?.codex_error) && (
        <div className="banner">
          {snap?.hermes_error && <span>H: {snap.hermes_error}</span>}
          {snap?.codex_error && <span>C: {snap.codex_error}</span>}
        </div>
      )}

      <div className="sessions" role="listbox" aria-label="Sessions">
        {rows.length === 0 && <p className="empty">No sessions.</p>}
        {rows.map((row) => {
          const key = keyOf(row);
          const isPicked = picked.includes(key);
          return (
            <div
              key={key}
              role="option"
              tabIndex={0}
              aria-selected={key === snap?.selected}
              title={`${row.title ?? row.id} · ${row.model ?? "—"}${row.cwd ? ` · ${row.cwd}` : ""}`}
              className={`item ${key === snap?.selected ? "selected" : ""} ${isPicked ? "picked" : ""}`}
              onClick={() => choose(row)}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  event.preventDefault();
                  choose(row);
                }
              }}
            >
              <button
                className={`tick ${isPicked ? "on" : ""}`}
                onClick={(event) => {
                  event.stopPropagation();
                  togglePick(key);
                }}
                aria-label="Select for multi-send"
                aria-pressed={isPicked}
              >
                {isPicked && <Check size={9} />}
              </button>
              <span className={`dot ${row.status}`} aria-hidden="true" />
              <span className="fam">
                {row.family === "hermes" ? (
                  <Terminal size={11} />
                ) : (
                  <Bot size={11} />
                )}
              </span>
              {key === gateKey && (
                <span className="gate-mark" title="Communication agent">
                  <Radio size={9} />
                </span>
              )}
              <span className="title">{row.title || "(untitled)"}</span>
              <span className="meta">
                {row.status_source === "inferred" ? "~" : ""}
                {age(row.last_active)}
                {row.message_count != null ? ` · ${row.message_count}` : ""}
              </span>
            </div>
          );
        })}
      </div>

      <div className="thead">
        {selectedRow ? (
          <>
            <strong>{selectedRow.title || selectedRow.id}</strong>
            <span>
              {selectedRow.status}
              {selectedRow.status_source === "inferred" ? "~" : ""} ·{" "}
              {selectedRow.model ?? "—"}
              {selectedRow.message_count != null
                ? ` · ${selectedRow.message_count} msgs`
                : ""}
            </span>
            <button
              className={`icon gate ${gateSelected ? "on" : ""}`}
              onClick={toggleGate}
              title="Communication agent"
              aria-pressed={gateSelected}
            >
              <Radio size={11} />
            </button>
          </>
        ) : (
          <span className="muted">Select a session</span>
        )}
      </div>

      <main className="transcript" aria-live="polite">
        {(snap?.transcript ?? []).map((row) => (
          <div key={row.key} className={`trow ${row.role}`}>
            <span className="ticon">{roleIcon(row.role)}</span>
            <p title={row.text}>{row.text}</p>
          </div>
        ))}
        {snap?.selected && (snap?.transcript ?? []).length === 0 && (
          <p className="empty">Loading…</p>
        )}
      </main>

      {chips.length > 0 && (
        <div className="chips">
          {chips.map((chip) => (
            <span
              key={chip.key}
              className={`chip ${chip.ok ? "ok" : "fail"}`}
              title={chip.error ?? ""}
            >
              {chip.title} · {chip.ok ? "queued" : "failed"}
            </span>
          ))}
        </div>
      )}

      <div className={`shelf ${shelfOpen ? "open" : ""}`}>
        <button
          className={`icon ${shelfOpen ? "on" : ""}`}
          onClick={() => setShelfOpen((open) => !open)}
          title="Prompt shelf"
          aria-pressed={shelfOpen}
        >
          <Bookmark size={11} />
        </button>
        {shelfOpen ? (
          <>
            <div className="shelf-list">
              {prompts.length === 0 && (
                <span className="shelf-empty">Write text, then ＋ to save</span>
              )}
              {prompts.map((prompt) => (
                <span className="shelf-chip" key={prompt} title={prompt}>
                  <button
                    className="shelf-load"
                    onClick={() => setText(prompt)}
                    title="Load into composer"
                  >
                    {prompt.length > 24 ? `${prompt.slice(0, 24)}…` : prompt}
                  </button>
                  <button
                    className="shelf-del"
                    onClick={() => removePrompt(prompt)}
                    aria-label="Delete prompt"
                  >
                    <X size={8} />
                  </button>
                </span>
              ))}
            </div>
            <button
              className="icon"
              onClick={savePrompt}
              disabled={!text.trim()}
              title="Save composer text as a prompt"
            >
              <Plus size={11} />
            </button>
          </>
        ) : (
          <span className="shelf-hint">
            {prompts.length ? `${prompts.length} prompts` : "Prompt shelf"}
          </span>
        )}
      </div>

      <form
        className="composer"
        onSubmit={(event) => {
          event.preventDefault();
          send();
        }}
      >
        <button
          type="button"
          className="icon mic"
          title="Voice input (next)"
          aria-label="Voice input (next)"
          disabled
        >
          <Mic size={12} />
        </button>
        <textarea
          value={text}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey) {
              event.preventDefault();
              send();
            }
          }}
          rows={1}
          placeholder={
            picked.length
              ? `Message ${picked.length} separately…`
              : selectedRow
                ? `Message ${selectedRow.title || "session"}…`
                : "Pick a session…"
          }
        />
        <button
          type="submit"
          className="icon send"
          title="Send"
          aria-label="Send"
          disabled={sending || !text.trim() || targets.length === 0}
        >
          <SendHorizontal size={13} />
        </button>
      </form>

      <footer className="footer">
        <span>
          {snap?.updated_at
            ? `upd ${Math.max(0, Math.round(Date.now() / 1000 - snap.updated_at))}s`
            : "connecting…"}
        </span>
        <span>Ctrl+Alt+H</span>
      </footer>
    </div>
  );
}

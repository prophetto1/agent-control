import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  Bookmark,
  Bot,
  Brain,
  Check,
  Circle,
  MessageSquare,
  Mic,
  Pin,
  PinOff,
  Plus,
  Radio,
  Save,
  SendHorizontal,
  Terminal,
  User,
  Wrench,
  X,
} from "lucide-react";
import { useAppState, type Family, type PromptSlot } from "./useAppState";
import InboxPilotEntry from "./InboxPilot";
import "./styles.css";

const Terminals = lazy(() => import("./Terminals"));
const Chats = lazy(() => import("./Chats"));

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
  shortcut_available: boolean;
  selected: string | null;
  transcript: TranscriptRow[];
  latest_assistant: string | null;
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

interface SendBatch {
  body: string;
  chips: Chip[];
}

const MAX_TARGETS = 8;
const VISIBLE_SLOTS = 5;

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
  const [hasTerminals, setHasTerminals] = useState(false);
  const [surface, setSurface] = useState<"board" | "terminals" | "chats">("board");
  const [chatBusy, setChatBusy] = useState(false);
  const terminalOpen = surface === "terminals";
  const chatOpen = surface === "chats";
  useEffect(() => {
    void invoke<boolean>("terminals_available").then(setHasTerminals, () => setHasTerminals(false));
  }, []);
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [pinned, setPinned] = useState(false);
  const [filter, setFilter] = useState<Filter>("all");
  const [picked, setPicked] = useState<string[]>([]);
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [lastSend, setLastSend] = useState<SendBatch | null>(null);
  const [shelfOpen, setShelfOpen] = useState(false);
  const [editingPromptId, setEditingPromptId] = useState<string | null>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const { state: appState, update: updateAppState, settingsBusy, settingsError } = useAppState();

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
  const firstPickedFamily = picked[0]?.startsWith("hermes:") ? "hermes" : "codex";
  const pickedFamily =
    picked.length > 0 && picked.every((key) => key.startsWith(`${firstPickedFamily}:`))
      ? firstPickedFamily
      : null;
  const visiblePrompts = useMemo(
    () =>
      appState.prompts.filter(
        (slot) =>
          !slot.families?.length ||
          slot.families.some((family) => family === filter || family === pickedFamily),
      ),
    [appState.prompts, filter, pickedFamily],
  );
  const editingSlot = visiblePrompts.find((slot) => slot.id === editingPromptId && slot.text);
  const promptCount = appState.prompts.filter((slot) => slot.text).length;
  const chips = lastSend?.chips ?? [];

  const loadPrompt = useCallback(
    (slot: PromptSlot) => {
      if (sending) return;
      setText(slot.text);
      setEditingPromptId(slot.id);
      composer.current?.focus();
    },
    [sending],
  );

  useEffect(() => {
    if (surface !== "board") return;
    const loadShortcut = (event: KeyboardEvent) => {
      if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || event.repeat) return;
      if (!/^Digit[1-5]$/.test(event.code)) return;
      const slot = visiblePrompts[Number(event.code.slice(-1)) - 1];
      if (!slot?.text) return;
      event.preventDefault();
      loadPrompt(slot);
    };
    window.addEventListener("keydown", loadShortcut);
    return () => window.removeEventListener("keydown", loadShortcut);
  }, [loadPrompt, visiblePrompts, surface]);

  const choose = async (row: SessionRow) => {
    const key = keyOf(row);
    await invoke("select_session", { key });
    setSnap((current) =>
      current && current.selected !== key
        ? { ...current, selected: key, transcript: [], latest_assistant: null }
        : current,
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

  const savePrompt = async (slot?: PromptSlot, emptySlotsBefore = 0) => {
    const body = text.trim();
    if (!body || sending) return;

    const id = slot?.id ?? crypto.randomUUID();
    const saved = await updateAppState((current) => ({
      ...current,
      prompts: slot
        ? current.prompts.map((prompt) => (prompt.id === id ? { ...prompt, text: body } : prompt))
        : [
            ...current.prompts,
            ...Array.from({ length: emptySlotsBefore }, () => ({ id: crypto.randomUUID(), text: "" })),
            { id, text: body },
          ],
    }));
    if (saved) {
      setEditingPromptId(id);
      setShelfOpen(true);
    }
  };

  const removePrompt = async (id: string) => {
    const cleared = await updateAppState((current) => ({
      ...current,
      prompts: current.prompts.map((slot) => (slot.id === id ? { id, text: "" } : slot)),
    }));
    if (cleared) setEditingPromptId((current) => (current === id ? null : current));
  };

  const coordinatorSelected =
    selectedRow != null && keyOf(selectedRow) === appState.coordinator;

  const toggleCoordinator = () => {
    if (!selectedRow) return;
    const key = keyOf(selectedRow);
    void updateAppState((current) => ({
      ...current,
      coordinator: current.coordinator === key ? null : key,
    }));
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
    const newChips = results.map((result) => ({
      key: result.key,
      title: byKey.get(result.key)?.title || result.key,
      ok: result.ok,
      error: result.error,
    }));
    const retrying =
      lastSend?.body === body &&
      targets.every((key) => lastSend.chips.some((chip) => chip.key === key && !chip.ok));
    setLastSend({
      body,
      chips: retrying
        ? lastSend.chips.map((chip) => newChips.find(({ key }) => key === chip.key) ?? chip)
        : newChips,
    });
    setSending(false);
    const failed = results.filter((result) => !result.ok).map(({ key }) => key);
    setPicked(failed);
    if (failed.length === 0) {
      setText("");
      setEditingPromptId(null);
    }
  };

  const hermesCount = snap?.hermes.length ?? 0;
  const codexCount = snap?.codex.length ?? 0;

  return (
    <div className={terminalOpen ? "app terminal-open" : chatOpen ? "app chat-open" : "app"}>
      <header className="topbar">
        <span className="brand">
          <Activity size={12} />
          <b>Agent Control</b>
        </span>
        {hasTerminals && <div className="desktop-views">
          <button className="terminal-toggle" aria-pressed={chatOpen} disabled={chatBusy}
            onClick={() => setSurface(chatOpen ? "board" : "chats")}
            title={chatOpen ? "Return to board and leave chats running" : "Managed chats"}>
            <MessageSquare size={13} />{chatOpen ? "Board" : "Chats"}
          </button>
          <button
            className="terminal-toggle" disabled={chatBusy}
            aria-pressed={terminalOpen}
            onClick={() => setSurface(terminalOpen ? "board" : "terminals")}
            title={terminalOpen ? "Return to board and leave terminals running" : "Manage local terminals"}
          >
            <Terminal size={13} />{terminalOpen ? "Board" : "Terminals"}
          </button>
        </div>}
        <button
          className={`icon ${pinned ? "on" : ""}`}
          onClick={togglePin}
          title="Always on top"
          aria-pressed={pinned}
        >
          {pinned ? <Pin size={12} /> : <PinOff size={12} />}
        </button>
      </header>

      {chatOpen && (
        <Suspense fallback={<div className="chat-panel">Opening chats…</div>}>
          <Chats onBusy={setChatBusy} />
        </Suspense>
      )}
      {terminalOpen && (
        <Suspense fallback={<div className="terminal-panel">Opening terminals…</div>}>
          <Terminals />
        </Suspense>
      )}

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

      <InboxPilotEntry />

      {(snap?.hermes_error || snap?.codex_error || settingsError) && (
        <div className="banner">
          {snap?.hermes_error && <span>H: {snap.hermes_error}</span>}
          {snap?.codex_error && <span>C: {snap.codex_error}</span>}
          {settingsError && <span role="status">{settingsError}</span>}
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
                disabled={sending}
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
              {key === appState.coordinator && (
                <span className="coordinator-mark" title="Coordinator" role="img" aria-label="Coordinator">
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
            <strong title={selectedRow.title || selectedRow.id}>
              {selectedRow.title || selectedRow.id}
            </strong>
            <span>
              {selectedRow.family === "hermes" ? "Hermes" : "Codex"} · {selectedRow.status}
              {selectedRow.status_source === "inferred" ? "~" : ""} ·{" "}
              {selectedRow.model ?? "—"}
              {selectedRow.message_count != null
                ? ` · ${selectedRow.message_count} msgs`
                : ""}
            </span>
            <button
              className={`icon coordinator ${coordinatorSelected ? "on" : ""}`}
              onClick={toggleCoordinator}
              title={coordinatorSelected ? "Clear Coordinator" : "Set as Coordinator"}
              aria-label={coordinatorSelected ? "Clear Coordinator" : "Set as Coordinator"}
              aria-pressed={coordinatorSelected}
              disabled={settingsBusy}
            >
              <Radio size={11} />
            </button>
          </>
        ) : (
          <span className="muted">Select a session</span>
        )}
      </div>

      {coordinatorSelected && (
        <div className="briefing">
          <strong>Coordinator</strong>
          <span title={snap?.latest_assistant ?? undefined}>
            {snap?.latest_assistant ?? "No assistant reply yet"}
          </span>
        </div>
      )}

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
            <div className="shelf-list" aria-label="Prompt slots">
              {Array.from({ length: Math.max(VISIBLE_SLOTS, visiblePrompts.length) }, (_, index) => {
                const slot = visiblePrompts[index];
                const number = index + 1;
                const shortcut = number <= VISIBLE_SLOTS ? `Alt+${number}` : undefined;
                const label = slot?.label || slot?.text;
                return (
                  <div
                    className={`shelf-chip ${slot && editingSlot?.id === slot.id ? "editing" : ""}`}
                    key={slot?.id ?? `empty-${number}`}
                  >
                    <span className="shelf-number" aria-hidden="true">{number}</span>
                    {slot?.text ? (
                      <>
                        <button
                          className="shelf-load"
                          onClick={() => loadPrompt(slot)}
                          title={shortcut ? `${shortcut} · ${slot.text}` : slot.text}
                          aria-label={`Load prompt ${number}, ${label}`}
                          aria-keyshortcuts={shortcut}
                          disabled={sending}
                        >
                          {label}
                        </button>
                        <button
                          className="shelf-action"
                          onClick={() => { void removePrompt(slot.id); }}
                          title={`Clear prompt slot ${number}`}
                          aria-label={`Clear prompt slot ${number}`}
                          disabled={settingsBusy}
                        >
                          <X size={8} />
                        </button>
                      </>
                    ) : (
                      <button
                        className="shelf-action empty-slot"
                        onClick={() => { void savePrompt(slot, Math.max(0, index - visiblePrompts.length)); }}
                        title={`Save draft to slot ${number}`}
                        aria-label={`Save draft to slot ${number}`}
                        disabled={!text.trim() || settingsBusy || sending}
                      >
                        <Plus size={10} />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
            {editingSlot && (
              <button
                className="icon"
                onClick={() => { void savePrompt(editingSlot); }}
                disabled={!text.trim() || text.trim() === editingSlot.text || settingsBusy || sending}
                title="Update loaded prompt"
                aria-label="Update loaded prompt"
              >
                <Save size={11} />
              </button>
            )}
            <button
              className="icon"
              onClick={() => { void savePrompt(visiblePrompts.find((slot) => !slot.text)); }}
              disabled={!text.trim() || settingsBusy || sending}
              title="Save draft as a new prompt"
              aria-label="Save draft as a new prompt"
            >
              <Plus size={11} />
            </button>
          </>
        ) : (
          <span className="shelf-hint">
            {promptCount ? `${promptCount} prompts` : "Prompt shelf"}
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
          ref={composer}
          value={text}
          readOnly={sending}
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
        <span>{snap?.shortcut_available ? "Ctrl+Alt+H" : "Tray"}</span>
      </footer>
    </div>
  );
}

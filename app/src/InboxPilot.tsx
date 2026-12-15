import { useCallback, useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Inbox, X } from "lucide-react";
import type { Family } from "./useAppState";
import "./inbox.css";

interface Address {
  family: Family;
  session_ref: string;
}

interface EnrolledSession {
  address: Address;
  label: string;
}

interface Page<T> {
  items: T[];
  next_cursor: number | null;
}

interface Pending {
  confirmation_id: string;
  state: "pending";
  sender_ref: Address;
  recipient_ref: Address;
  text: string;
  reason: string;
  expires_at: number;
  payload_digest: string;
}

type Detail = Pending | {
  confirmation_id: string;
  state: "approved" | "denied" | "expired" | "invalidated";
  message_id?: string;
};

interface Message {
  id: string;
  sender_ref: Address;
  text: string;
  state: "sent" | "fetched" | "received";
  created_at: number;
}

type SelectedMessage = Pick<Message, "id"> & Partial<Pick<Message, "sender_ref" | "text">>;

interface HistoryEvent {
  id: number;
  at: number;
  state: Message["state"];
  basis?: "runtime_confirm" | "turn_evidence";
}

type Choice = "approve" | "deny";

const statusCopy = { sent: "Sent", fetched: "Fetched", received: "Received" };
const terminalCopy = {
  approved: "Send approved",
  denied: "Send denied",
  expired: "Request expired",
  invalidated: "Sender binding changed",
};
const time = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString([], {
  hour: "2-digit", minute: "2-digit", second: "2-digit",
});

export default function InboxPilotEntry() {
  const [sessions, setSessions] = useState<EnrolledSession[] | null>(null);
  const [error, setError] = useState(false);
  const [open, setOpen] = useState(false);
  const entry = useRef<HTMLButtonElement>(null);

  const probe = useCallback(async () => {
    if (!isTauri()) return true;
    try {
      setSessions(await invoke<EnrolledSession[] | null>("inbox_pilot"));
      setError(false);
    } catch (reason) {
      if (reason === "pilot_starting") {
        return false;
      }
      setError(true);
    }
    return true;
  }, []);

  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function connect() {
      if (!await probe() && active) timer = setTimeout(connect, 200);
    }
    connect();
    return () => { active = false; clearTimeout(timer); };
  }, [probe]);

  if (error) return <div className="inbox-entry" role="alert">
    <span>Inbox pilot unavailable.</span>
    <button type="button" onClick={probe}>Retry</button>
  </div>;
  if (!sessions) return null;

  function close() {
    setOpen(false);
    entry.current?.focus();
  }

  return <>
    <div className="inbox-entry">
      <button ref={entry} type="button" onClick={() => setOpen(true)} aria-expanded={open}>
        <Inbox size={13} /> Inbox
      </button>
    </div>
    {open && <InboxPilot sessions={sessions} onClose={close} />}
  </>;
}

function InboxPilot({ sessions, onClose }: { sessions: EnrolledSession[]; onClose: () => void }) {
  const [view, setView] = useState<"inbox" | "requests">("inbox");
  const [recipient, setRecipient] = useState(sessions[0]);
  const [pending, setPending] = useState<Pending[]>([]);
  const [pendingCursor, setPendingCursor] = useState<number | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [messages, setMessages] = useState<Message[]>([]);
  const [messageCursor, setMessageCursor] = useState<number | null>(null);
  const [selected, setSelected] = useState<SelectedMessage | null>(null);
  const [history, setHistory] = useState<HistoryEvent[]>([]);
  const [loading, setLoading] = useState(false);
  const [deciding, setDeciding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [historyError, setHistoryError] = useState(false);
  const messageId = useRef<string | null>(null);
  const historyRefresh = useRef(0);
  const requestId = useRef<string | null>(null);
  const operation = useRef<{ id: string; choice: Choice; key: string } | null>(null);
  const refresh = useRef(0);
  const closeButton = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);

  function name(address: Address) {
    return sessions.find((session) => session.address.family === address.family
      && session.address.session_ref === address.session_ref)?.label ?? address.family;
  }

  const reloadHistory = useCallback(async (id: string) => {
    const generation = ++historyRefresh.current;
    setHistoryError(false);
    try {
      const data = await invoke<{ events: HistoryEvent[] }>("inbox_trail", { id });
      if (generation === historyRefresh.current) setHistory(data.events);
    } catch {
      if (generation === historyRefresh.current) setHistoryError(true);
    }
  }, []);

  const reload = useCallback(async () => {
    const generation = ++refresh.current;
    setLoading(true);
    setError(null);
    try {
      const [queue, inbox] = await Promise.all([
        invoke<Page<Pending>>("inbox_pending_confirmations", { cursor: null }),
        invoke<Page<Message>>("inbox_messages", { address: recipient.address, cursor: null }),
      ]);
      const request = requestId.current;
      const current = request ? queue.items.find((card) => card.confirmation_id === request)
        ?? await invoke<Detail>("inbox_confirmation", { id: request }) : null;
      if (generation !== refresh.current) return;
      setPending(queue.items);
      setPendingCursor(queue.next_cursor);
      setMessages(inbox.items);
      setMessageCursor(inbox.next_cursor);
      setDetail(current);
      if (messageId.current) void reloadHistory(messageId.current);
    } catch {
      if (generation === refresh.current) setError("Inbox unavailable. Retry to reload its current state.");
    } finally {
      if (generation === refresh.current) setLoading(false);
    }
  }, [recipient, reloadHistory]);

  useEffect(() => {
    dialog.current?.showModal();
    closeButton.current?.focus();
    const openDialog = dialog.current;
    return () => { openDialog?.close(); };
  }, []);

  useEffect(() => {
    reload();
    const reopen = listen("inbox-reopened", reload);
    const visibility = () => { if (!document.hidden) reload(); };
    document.addEventListener("visibilitychange", visibility);
    return () => {
      refresh.current++;
      historyRefresh.current++;
      reopen.then((remove) => remove()).catch(() => {});
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [reload]);

  async function decide(choice: Choice) {
    if (!detail || detail.state !== "pending" || deciding || loading || error) return;
    const id = detail.confirmation_id;
    operation.current ??= { id, choice, key: crypto.randomUUID() };
    const request = operation.current;
    if (request.id !== id || request.choice !== choice) return;
    setDeciding(true);
    try {
      await invoke("inbox_decide", {
        id, decision: choice, payloadDigest: detail.payload_digest, operationId: request.key,
      });
      operation.current = null;
    } catch (failure) {
      if (failure !== "service_unavailable") operation.current = null;
    } finally {
      await reload();
      setDeciding(false);
    }
  }

  function selectRequest(item: Pending) {
    requestId.current = item.confirmation_id;
    operation.current = null;
    setDetail(item);
  }

  function selectMessage(item: SelectedMessage | null) {
    messageId.current = item?.id ?? null;
    historyRefresh.current++;
    setSelected(item);
    setHistory([]);
    setHistoryError(false);
    if (item) void reloadHistory(item.id);
  }

  async function moreRequests() {
    try {
      const page = await invoke<Page<Pending>>("inbox_pending_confirmations", { cursor: pendingCursor });
      setPending((current) => [...current, ...page.items]);
      setPendingCursor(page.next_cursor);
    } catch { setError("Requests unavailable. Retry to reload them."); }
  }

  async function moreMessages() {
    try {
      const page = await invoke<Page<Message>>("inbox_messages", { address: recipient.address, cursor: messageCursor });
      setMessages((current) => [...current, ...page.items]);
      setMessageCursor(page.next_cursor);
    } catch { setError("Messages unavailable. Retry to reload them."); }
  }

  return <dialog ref={dialog} className="pilot-inbox" aria-label="Session inbox"
    onCancel={(event) => { event.preventDefault(); onClose(); }}>
    <header className="inbox-bar">
      <strong>Agent Control</strong>
      <div className="inbox-views">
        <button type="button" aria-pressed={view === "inbox"} onClick={() => { setView("inbox"); reload(); }}>Inbox</button>
        <button type="button" aria-pressed={view === "requests"} onClick={() => { setView("requests"); reload(); }}>
          Requests{pending.length > 0 && <b> {pending.length}{pendingCursor ? "+" : ""}</b>}
        </button>
        <button ref={closeButton} type="button" className="inbox-close" onClick={onClose} aria-label="Close inbox"><X size={15}/></button>
      </div>
    </header>
    <div className="inbox-pair" role="group" aria-label="Enrolled sessions">
      {sessions.map((session) => <button type="button" key={session.address.family}
        aria-pressed={recipient === session}
        onClick={() => { selectMessage(null); setRecipient(session); setView("inbox"); }}>
        <span>{session.address.family === "codex" ? "C" : "H"}</span>{session.label}
      </button>)}
    </div>
    {error && <div className="inbox-alert" role="alert">{error} <button type="button" onClick={reload}>Retry</button></div>}
    {view === "requests" ? <>
      <header className="inbox-section">
        <h2>{detail ? "Review requested send" : "Pending requests"}</h2>
        {detail && <button type="button" onClick={() => {
          requestId.current = null; operation.current = null; setDetail(null);
        }}>All requests</button>}
      </header>
      <div className="inbox-body" tabIndex={0} aria-busy={loading}>
        {detail?.state === "pending" ? <>
          <dl className="inbox-participants"><dt>From</dt><dd>{name(detail.sender_ref)}</dd>
            <dt>To</dt><dd>{name(detail.recipient_ref)}</dd></dl>
          <div className="inbox-label">Message</div><p className="inbox-payload">{detail.text}</p>
          <div className="inbox-label">Reason</div><p className="inbox-reason">{detail.reason}</p>
        </> : detail ? <>
          <p role="status">{terminalCopy[detail.state]}</p>
          {detail.message_id && <button type="button" onClick={() => {
            selectMessage({ id: detail.message_id! });
            setView("inbox");
          }}>View message history</button>}
        </> :
          pending.length === 0 ? <p className="inbox-empty">{loading ? "Loading requests…" : "No pending requests."}</p> :
            pending.map((item) => <button className="inbox-item" type="button" key={item.confirmation_id}
              onClick={() => selectRequest(item)}>
              <strong>{name(item.sender_ref)} → {name(item.recipient_ref)}</strong>
              <span>{item.text}</span>
            </button>)}
        {!detail && pendingCursor !== null && <button type="button" onClick={moreRequests}>More requests</button>}
      </div>
      {detail?.state === "pending" && <footer className="inbox-actions">
        <time>Expires at {time(detail.expires_at)}</time>
        <button data-inbox-decision="deny" type="button" disabled={loading || deciding || !!error ||
          (operation.current !== null && operation.current.choice !== "deny")} onClick={() => decide("deny")}>Deny</button>
        <button data-inbox-decision="approve" type="button" className="inbox-approve" disabled={loading || deciding || !!error ||
          (operation.current !== null && operation.current.choice !== "approve")} onClick={() => decide("approve")}>Approve send</button>
      </footer>}
    </> : <>
      <header className="inbox-section">
        <h2>{selected ? "Message and receipt history" : recipient.label}</h2>
        {selected && <button type="button" onClick={() => selectMessage(null)}>Back to inbox</button>}
      </header>
      <div className="inbox-body" tabIndex={0} aria-busy={loading}>
        {selected ? <>
          {selected.sender_ref && <p className="inbox-label">From {name(selected.sender_ref)}</p>}
          {selected.text && <p className="inbox-payload">{selected.text}</p>}
          <h3>History</h3>
          {historyError && <div className="inbox-alert" role="alert">Receipt history unavailable. <button type="button"
            onClick={() => reloadHistory(selected.id)}>Retry</button></div>}
          <ol className="inbox-history">
            {history.map((event) => <li key={event.id}>
              <div><strong>{statusCopy[event.state]}</strong>
                <span>{event.basis === "runtime_confirm" ? "Verified in the recipient turn"
                  : event.basis === "turn_evidence" ? "Confirmed by turn evidence"
                  : event.state === "fetched" ? "Tool response issued" : "Approved by owner"}</span></div>
              <time>{time(event.at)}</time>
            </li>)}
          </ol>
        </> : messages.length === 0 ? <p className="inbox-empty">{loading ? "Loading messages…" : "No messages for this session."}</p> :
          messages.map((message) => <button className="inbox-item" type="button" key={message.id}
            onClick={() => selectMessage(message)}>
            <strong>{name(message.sender_ref)} · {statusCopy[message.state]}</strong><span>{message.text}</span>
          </button>)}
        {!selected && messageCursor !== null && <button type="button" onClick={moreMessages}>More messages</button>}
      </div>
    </>}
  </dialog>;
}

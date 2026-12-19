import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowLeft, ArrowUp, ChevronRight, FolderOpen, MessagesSquare, Plus, RefreshCw, Square, X } from "lucide-react";
import { chatCall, chatError, connect, type Profile } from "./chatApi";
import { canSend, ChatReader, emptyLog, groupLines, mergeLog, validPrompt, type Chat } from "./chatState";
import "./chats.css";

// Only unsent drafts and pending cancellations survive a trip to the board.
// Never write the transcript to settings or browser storage.
const drafts = new Map<string, string>();
const cancelling = new Map<string, string>();
const reasonLabels: Record<string, string> = {
  cancelled: "Reply cancelled", cancelled_before_send: "Cancelled before sending",
  max_tokens: "Token limit reached", max_turn_requests: "Request limit reached",
  refusal: "Request declined", other: "Turn ended",
};
const label = (c: Chat) => c.closing ? "Closing" : c.interrupted ? "Interrupted" : c.active ? "Working" : "Ready";
const code = (id: string) => id.slice(0,8);
type Host = {host: string; profiles: Profile[]};
type Props = { onBusy: (value: boolean) => void };

export default function Chats({ onBusy }: Props) {
  const [reader] = useState(() => new ChatReader());
  const [server, setServer] = useState<Host>();
  const [list, setList] = useState<Chat[]>();
  const [chat, setChat] = useState<Chat>();
  const [creating, setCreating] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [profile, setProfile] = useState("");
  const [folder, setFolder] = useState("");
  const [draft, setDraft] = useState("");
  const [log, setLog] = useState(emptyLog);
  const [notice, setNotice] = useState("");
  const [disconnected, setDisconnected] = useState(false);
  const [busy, setBusy] = useState(false);
  const [ready, setReady] = useState(false);
  const [revision, refresh] = useState(0);
  const locked = useRef(false);
  const history = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const host = server?.host;
  const session = chat?.session;
  const address = host + "/" + session;
  const name = (id: string) => server?.profiles.find(p => p.id === id)?.name ?? id;
  const groups = useMemo(() => groupLines(log.lines), [log.lines]);
  const stopping = !!chat?.active && cancelling.get(address) === chat.active;
  const writable = !!chat && ready && !busy && !disconnected && !confirm;
  const sendable = writable && canSend(chat!) && validPrompt(draft);

  useEffect(() => {
    if (follow.current && history.current) history.current.scrollTop = history.current.scrollHeight;
  }, [log, session]);

  function choose(next?: Chat, targetHost = host) {
    reader.retire();
    setReady(false);
    setConfirm(false);
    setCreating(false);
    setChat(next);
    setLog(emptyLog);
    if (!disconnected) setNotice("");
    setDraft(next ? drafts.get(targetHost + "/" + next.session) ?? "" : "");
    follow.current = true;
    refresh(i => i + 1);
  }

  function lost(error: unknown, writing = false) {
    setReady(false);
    setNotice(chatError(error, writing));
    setDisconnected(true);
    if (error === "stale_host" || error === "unknown_conversation") {
      setChat(undefined);
      setList(undefined);
      setLog(emptyLog);
      setConfirm(false);
    }
  }

  function reconnect() {
    // Reconnect only on an explicit click. Never retarget an old mutation.
    setDisconnected(false);
    setNotice("");
    setServer(undefined);
    setList(undefined);
    choose();
  }

  useEffect(() => {
    if (busy || disconnected) return;
    let retired = false;
    let timer: number;
    let cursor = log;
    let iteration = 0;
    const poll = () => {
      if (!host) {
        void reader.read(connect, endpoint => {
          setServer(endpoint);
          setProfile(current => endpoint.profiles.find(p => p.id === current)?.id ?? "");
        }, lost);
        return;
      }
      void reader.read(async () => {
        const readList = !session || (iteration++ % 5 === 0);
        let rows: Chat[] | undefined;
        if (readList) {
          const reply = await chatCall(host, "list", {});
          if (reply.status !== "conversations" || reply.host !== host) throw "stale_host";
          rows = reply.conversations;
          if (session && !rows.some(r => r.session === session)) throw "unknown_conversation";
        }
        const frame = session && !retired ? await chatCall(host, "read", {session, cursor: cursor.cursor}) : undefined;
        if (frame && (frame.status !== "transcript" || frame.conversation.session !== session))
          throw "unknown_conversation";
        return {rows, frame};
      }, ({rows, frame}) => {
        if (rows) setList(rows);
        if (frame) {
          cursor = mergeLog(cursor, frame);
          setLog(cursor);
          setChat(frame.conversation);
          if (cancelling.get(address) !== frame.conversation.active) cancelling.delete(address);
        }
        setReady(true);
        timer = window.setTimeout(poll, frame?.conversation.active ? 350 : session ? 1250 : 2200);
      }, lost);
    };
    timer = window.setTimeout(poll, 0);
    return () => { retired = true; reader.retire(); window.clearTimeout(timer); };
    // The poll owns its cursor until navigation or an explicit refresh.
  }, [host, session, revision, busy, disconnected, reader]);

  async function run(action: () => Promise<void>) {
    if (!host || !ready || disconnected || locked.current) return;
    locked.current = true;
    reader.retire();
    setBusy(true);
    onBusy(true);
    setReady(false);
    setNotice("");
    try {
      await action();
    } catch (e) {
      if (typeof e === "string" && ["invalid_directory","unsupported_profile","launch_failed","invalid_prompt",
        "wrong_turn","busy","capacity","bad_request","picker","interrupted"].includes(e)) setNotice(chatError(e));
      else lost(e, true);
    } finally {
      setConfirm(false);
      locked.current = false;
      setBusy(false);
      onBusy(false);
      refresh(i => i + 1);
    }
  }

  function update(value: string) {
    setDraft(value);
    if (value) drafts.set(address, value);
    else drafts.delete(address);
  }

  function submit() {
    if (!sendable || !host || !session) return;
    void run(async () => {
      const reply = await chatCall(host, "prompt", {session, text: draft});
      if (reply.status !== "turn_accepted") throw "outcome_unknown";
      update("");
      follow.current = true;
    });
  }

  async function closeChat() {
    if (!host || !chat || chat.active || chat.closing || !confirm) return;
    try {
      const result = await chatCall(host, "close", {session: chat.session});
      if (result.status !== "stopped") throw "outcome_unknown";
    } catch (error) {
      // Close also removes the activation when its worker had already exited.
      if (error !== "interrupted") throw error;
    }
    drafts.delete(address);
    cancelling.delete(address);
    setList(rows => rows?.filter(row => row.session !== chat.session));
    choose();
  }

  const validPath = /^(?:[a-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+)/i.test(folder.trim());
  const canOpen = !!profile && validPath && !!host && ready && !disconnected && !busy;
  const status = stopping ? "Cancel requested" : chat ? label(chat) : "";
  const problem = notice && <div role="alert" className="mc-alert">{notice}
    {disconnected && <button type="button" onClick={reconnect}><RefreshCw size={14}/>Reconnect</button>}
  </div>;
  const back = <button type="button" className="mc-back" aria-label="All chats" disabled={busy} onClick={() => choose()}><ArrowLeft size={17}/></button>;
  return <section aria-label="Managed chats" className={"chat-panel" + (creating || chat ? " detail" : "")}>
    <aside className="mc-list">
      <div className="mc-head"><h2>Chats</h2>
        <button className="mc-primary" disabled={!server || busy || disconnected} onClick={() => { choose(); setCreating(true); }}>
          <Plus size={15}/>New chat
        </button>
      </div>
      {list?.map(row => {
        const item = row.session === session && chat ? chat : row;
        return <button className="mc-row" key={item.session} disabled={busy || disconnected}
          aria-current={item.session === session} title={item.session} onClick={() => choose(item)}>
          <span className="mc-avatar">{name(item.profile)[0]?.toUpperCase()}</span>
          <span className="mc-grow"><b>{name(item.profile)}</b><small>{label(item)} · {code(item.session)}</small></span>
          {item.active ? <span className="mc-dot"/> : <ChevronRight size={15}/>}
        </button>;
      })}
      {!chat && !creating && problem}
      {!list && !disconnected && <p role="status">Connecting to the Windows host…</p>}
      {list?.length === 0 && <div className="mc-empty"><MessagesSquare size={26}/>
        <strong>No running chats</strong><span>Start a chat here and return to it after quitting the desktop app.</span></div>}
      <div className="mc-host"><span className={disconnected || !ready ? "" : "mc-dot"}/>
        {disconnected ? "Disconnected" : !host ? "Connecting…" : "Windows host"}
      </div>
    </aside>
    {creating && <form className="mc-create" onSubmit={e => {
      e.preventDefault();
      if (!canOpen || !host) return;
      void run(async () => {
        const result = await chatCall(host, "open", {profile, cwd: folder.trim()});
        if (result.status !== "conversation_opened" || result.host !== host) throw "outcome_unknown";
        choose(result.conversation);
      });
    }}>
      <div className="mc-head">{back}<h2>New chat</h2></div>
      <div className="mc-fields">
        <label>Harness<select value={profile} disabled={busy} onChange={e => setProfile(e.target.value)}>
          <option value="">Choose a harness</option>
          {server?.profiles.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
        </select></label>
        <small>Requires an installed ACP adapter for this harness.</small>
        <label htmlFor="chatFolder">Working folder</label>
        <div className="mc-path">
          <input id="chatFolder" disabled={busy} placeholder="C:\Projects\Example" value={folder} onChange={e => setFolder(e.target.value)}/>
          <button type="button" disabled={busy || !ready} onClick={() => void run(async () => {
            try {
              const path = await invoke<string | null>("terminal_folder");
              if (path) setFolder(path);
            } catch { throw "picker"; }
          })}><FolderOpen size={15}/>Browse</button>
        </div>
        <small>Choose a trusted folder. The harness keeps its configured access. This chat declines new ACP permission requests.</small>
        <button className="mc-primary" disabled={!canOpen} type="submit">{busy ? "Opening…" : "Start chat"}</button>
        {problem}
      </div>
    </form>}
    {chat && host && <div className="mc-session">
      <div className="mc-head">{back}
        <span className="mc-grow"><b>{name(chat.profile)}</b>
          <small title={chat.session}>{chat.active && !disconnected && <span className="mc-dot"/>}
            {disconnected ? "Disconnected" : status} · {code(chat.session)}</small></span>
        <button title="Close chat" aria-label="Close chat" disabled={!writable || !!chat.active || chat.closing}
          onClick={() => setConfirm(true)}><X size={16}/></button>
      </div>
      {confirm && <div className="mc-confirm">{chat.interrupted
        ? "Remove this interrupted chat and its history from the host?"
        : "Stop this worker and remove its chat history from the host?"}
        <div><button disabled={busy} onClick={() => setConfirm(false)}>Keep open</button>
        <button disabled={busy || !ready || !!chat.active || chat.closing || disconnected}
          onClick={() => void run(closeChat)}>Close chat</button></div>
      </div>}
      <div role="log" aria-label="Transcript" className="mc-log" ref={history}
        onScroll={e => {const el=e.currentTarget; follow.current=el.scrollHeight-el.clientHeight-el.scrollTop < 36;}}>
        {log.truncated && <small>Showing recent activity. Older messages are no longer available.</small>}
        {!log.lines.length && !disconnected && <div className="mc-empty"><MessagesSquare size={26}/>
          <strong>{ready ? "Ready for a message" : "Opening chat…"}</strong>
          {ready && <span>Replies keep running while the Windows host is active.</span>}</div>}
        {groups.map(({event,sequence}) => {
          if (event.kind === "interrupted") return <small key={sequence}>Worker disconnected</small>;
          if (event.kind === "end") return event.reason === "end_turn" ? null :
            <small key={sequence}>{reasonLabels[event.reason] ?? "Turn ended"}</small>;
          return <article key={sequence} className={event.kind}><b>{event.kind === "prompt" ? "You" : name(chat.profile)}</b>
            <div>{event.text}</div></article>;
        })}
      </div>
      {problem}
      {chat.interrupted && <div className="mc-alert">This worker stopped. Its retained messages are read-only.</div>}
      <form className="mc-compose" onSubmit={e => {e.preventDefault(); submit();}}>
        <textarea aria-label="Message" rows={2} placeholder={"Message " + name(chat.profile) + "…"}
          value={draft} readOnly={busy} disabled={confirm || chat.closing || chat.interrupted} onChange={e => update(e.target.value)}
          onKeyDown={e => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              if (!e.repeat) submit();
            }
          }}/>
        {draft.trim() && !validPrompt(draft) && <small>Use plain text up to 16 KiB without null characters.</small>}
        <div className="mc-actions">
          <small>{chat.active && !disconnected ? status : "To " + name(chat.profile)}</small>
          {chat.active ? <button disabled={!writable || stopping} onClick={() => {
            const turn = chat.active;
            if (turn) void run(async () => {
              const result = await chatCall(host, "cancel", {session: chat.session, turn});
              if (result.status !== "cancellation_requested" || result.turn !== turn) throw "outcome_unknown";
              cancelling.set(address,turn);
            });
          }} type="button"><Square size={12}/>Cancel reply</button> :
          <button className="mc-primary" type="submit" disabled={!sendable}>Send<ArrowUp size={15}/></button>}
        </div>
      </form>
    </div>}
    {!chat && !creating && <div className="mc-welcome mc-empty"><MessagesSquare size={32}/>
      <strong>{list?.length ? "Choose a chat" : "Managed chats"}</strong>
      <span>Select a running session or start one in a trusted folder.</span>
    </div>}
  </section>;
}

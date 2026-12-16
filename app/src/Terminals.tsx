import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronRight, Plus, RefreshCw } from "lucide-react";
import { call, explain, type Profile, type Session } from "./terminalApi";
import TerminalView from "./TerminalView";
import "./terminals.css";

type Selection = { terminal: Session; fresh: boolean };
type Catalog = { host: string; profiles: Profile[] };

export default function Terminals() {
  const [catalog, setCatalog] = useState<Catalog>();
  const [sessions, setSessions] = useState<Session[]>([]);
  const [selection, setSelection] = useState<Selection>();
  const [profile, setProfile] = useState("");
  const [folder, setFolder] = useState("");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const picker = useRef<HTMLSelectElement>(null);

  // Bootstrap only on explicit entry or refresh. A background poll or failed
  // operation must never replace a lost host.
  useEffect(() => {
    if (selection) return;
    let disposed = false;
    let timer: number;
    let host = catalog?.host;
    async function refresh() {
      try {
        const result = await call(host ? "list" : "connect", {});
        if (disposed) return;
        if (host && host !== result.host) throw "stale_host";
        if (!host) {
          const { profiles } = await call("catalog", { host: result.host });
          if (disposed) return;
          profiles.sort((a, b) => Number(b.available) - Number(a.available) || a.name.localeCompare(b.name));
          host = result.host;
          setCatalog({ host, profiles });
          setProfile((current) => profiles.find((p) => p.id === current && p.available)?.id
            ?? profiles.find((p) => p.available)?.id ?? "");
        }
        setSessions(result.terminals);
        timer = window.setTimeout(refresh, 2500);
      } catch (reason) {
        if (disposed) return;
        setError(explain(reason));
        setSessions([]);
        setCatalog(undefined);
      }
    }
    timer = window.setTimeout(refresh, 0);
    return () => { disposed = true; clearTimeout(timer); };
  }, [attempt, selection]);

  const name = (id: string) => catalog?.profiles.find((p) => p.id === id)?.name ?? id;
  const validPath = /^(?:[a-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+)/i.test(folder.trim());

  async function browse() {
    setPending(true);
    setError("");
    try {
      const path = await invoke<string | null>("terminal_folder");
      if (path) setFolder(path);
    } catch {
      setError(explain("picker"));
    } finally {
      setPending(false);
    }
  }

  async function launch() {
    if (!catalog || pending || !validPath || !profile) return;
    setPending(true);
    setError("");
    try {
      const { terminal } = await call("launch", { host: catalog.host, profile, cwd: folder.trim() });
      setSelection({ terminal, fresh: true });
    } catch (reason) {
      setError(explain(reason));
    } finally {
      setPending(false);
    }
  }

  if (selection && catalog) {
    const { terminal, fresh } = selection;
    return (
      <TerminalView host={catalog.host} session={terminal.session} name={name(terminal.profile)}
        fresh={fresh} onLeave={() => { setSelection(undefined); setSessions([]); setError(""); }} />
    );
  }

  return (
    <main className="terminal-panel" aria-label="Local terminals">
      <div className="terminal-line">
        <h2>Terminals</h2>
        <button aria-label="Refresh terminals" title="Refresh terminals" disabled={pending || (!catalog && !error)}
          onClick={() => { setCatalog(undefined); setSessions([]); setError(""); setAttempt((n) => n + 1); }}>
          <RefreshCw size={13} />
        </button>
        <button className="primary push" disabled={pending || !catalog}
          onClick={() => picker.current?.focus()}><Plus size={13} /> New terminal</button>
      </div>
      {error && <div className="terminal-notice" role="alert">{error}</div>}
      {!catalog && !error && <span role="status">Connecting to local host…</span>}
      {catalog && <>
        <div className="terminal-list">
          {sessions.length === 0 && <span>No terminals running on this computer.</span>}
          {sessions.map((row) => (
            <button className="terminal-row" key={row.session} disabled={pending} title={row.session}
              onClick={() => { setError(""); setSelection({ terminal: row, fresh: false }); }}>
              <span className="terminal-dot" /><b>{name(row.profile)}</b>
              <span className="terminal-id">{row.session.slice(0, 8)}</span>
              <span className="push">Open</span><ChevronRight size={12} />
            </button>
          ))}
        </div>
        <form onSubmit={(event) => { event.preventDefault(); void launch(); }}>
          <h2>New terminal</h2>
          <label htmlFor="terminal-harness">Harness</label>
          <select id="terminal-harness" ref={picker} value={profile} disabled={pending}
            onChange={(event) => setProfile(event.target.value)}>
            {!profile && <option value="">No native harness found on PATH</option>}
            {catalog.profiles.map((p) => (
              <option value={p.id} key={p.id} disabled={!p.available}>
                {p.name}{p.available ? "" : " — unavailable"}
              </option>
            ))}
          </select>
          <label htmlFor="terminal-folder">Working folder</label>
          <div className="terminal-folder">
            <input id="terminal-folder" value={folder} placeholder="C:\Work\project" autoComplete="off"
              spellCheck={false} disabled={pending} onChange={(event) => setFolder(event.target.value)} />
            <button type="button" disabled={pending} onClick={browse}>Browse</button>
          </div>
          <div className="terminal-line">
            <span>{folder && !validPath ? "Enter a full Windows path." : "Runs on this computer"}</span>
            <button className="primary push" disabled={!profile || pending || !validPath}>Launch</button>
          </div>
        </form>
      </>}
    </main>
  );
}

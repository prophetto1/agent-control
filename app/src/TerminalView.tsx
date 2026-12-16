import { useEffect, useRef, useState } from "react";
import { ChevronLeft } from "lucide-react";
import type { Address, Size } from "./terminalApi";
import { attach, type Mode } from "./terminalController";

type Props = Address & { name: string; fresh: boolean; onLeave: () => void };
const labels: Record<Mode, string> = {
  connecting: "Connecting…", watching: "View only", writing: "In control",
  changing: "Updating…", interrupted: "Disconnected",
};

export default function TerminalView({ host, session, name, fresh, onLeave }: Props) {
  const mount = useRef<HTMLDivElement>(null);
  const controls = useRef<ReturnType<typeof attach> | null>(null);
  const [mode, setMode] = useState<Mode>("connecting");
  const [size, setSize] = useState<Size>();
  const [message, setMessage] = useState("");
  const [confirm, setConfirm] = useState(false);
  const leave = useRef(onLeave);
  leave.current = onLeave;

  useEffect(() => {
    const controller = attach(mount.current!, { host, session }, fresh, {
      mode: setMode, size: setSize, message: setMessage, stopped: () => leave.current(),
    });
    controls.current = controller;
    return () => { controls.current = null; controller.dispose(); };
  }, [host, session, fresh]);

  const writing = mode === "writing";
  return (
    <main className="terminal-panel terminal-view" aria-label="Live terminal">
      <div className="terminal-line">
        <button onClick={onLeave} title="Leave this terminal running"><ChevronLeft size={12} /> All terminals</button>
        <h2 title={session}>{name}</h2>
        <span className="terminal-id">{session.slice(0, 8)}</span>
        {writing && <button className="push danger" onClick={() => setConfirm(true)}>Stop</button>}
      </div>
      {message && <div className="terminal-notice" role="alert">{message}</div>}
      {writing && confirm && (
        <div className="terminal-notice" role="alertdialog" aria-label="Stop this terminal?">
          Stop {name} and its child processes? Unsaved work may be lost.
          <div className="terminal-line">
            <button autoFocus onClick={() => setConfirm(false)}>Keep running</button>
            <button className="danger" onClick={() => {
              setConfirm(false);
              void controls.current?.relinquish(true);
            }}>Stop terminal</button>
          </div>
        </div>
      )}
      <div className="terminal-screen" ref={mount} inert={confirm && writing} />
      <footer className="terminal-line">
        <span role="status" className={writing ? "has-control" : undefined}>{labels[mode]}</span>
        {size && <span className="terminal-id">{size.columns} × {size.rows}</span>}
        {mode === "watching" && <button className="primary push" onClick={() => controls.current?.take()}>
          Take control
        </button>}
        {writing && !confirm && <>
          <button className="push" onClick={() => controls.current?.relinquish(false)}>Release</button>
          <button onClick={() => controls.current?.key("\x1b")}>Esc</button>
          <button onClick={() => controls.current?.key("\x03")}>Ctrl+C</button>
          <button onClick={() => controls.current?.key("\r")}>Enter</button>
        </>}
      </footer>
    </main>
  );
}

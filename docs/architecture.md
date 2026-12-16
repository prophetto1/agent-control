# Agent Control architecture

```mermaid
flowchart LR
  Web["React board in WebView2"] <-->|"Tauri commands"| Shell["Rust shell and cached board"]
  Shell <--> Control["ac-adapters session controller"]
  Control <--> Core["hc-core native clients"]
  Control <-.-> ACP["Optional ac-acp via stdio"]
  Control <-.-> PTY["Optional ac-pty via ConPTY"]
  Core <-->|"Gateway WebSocket"| Hermes["Hermes Gateway"]
  Core <-->|"App Server over stdio and queue CLI"| Codex["Codex"]
```

The shell maintains one read connection per family. It reads Hermes sessions and the selected transcript without resuming either session. Codex lists threads and reads items through App Server, with a legacy thread-history fallback. Its board status comes from activity recency and displays as inferred.

The webview calls `snapshot` to display the cache and `select_session` to choose a conversation. The Coordinator preview uses the latest assistant reply from that same selected session. Each composer target gets its own `send_message` call and receipt. Hermes opens a fresh, short-lived connection with a single-use attach ticket for each send; minting the ticket is bounded by a 30-second timeout. Codex submits through its queue CLI.

The [session controller](session-control.md) resolves operations from the embedded registry. The desktop uses the native routes. Rust hosts can also opt into a structured ACP conversation or a supervised PTY. A handle's profile, transport and exact ID stay fixed even after an error. AC accepts a native queue receipt only with the runtime's admission ID. ACP returns the turn's stop reason. A successful terminal write confirms only that the bytes went to the PTY. None of these operations acknowledge an inbox item.

Each owned PTY has one reader and one writer. The reader renders the screen and queues cursor responses without waiting on the pipe. A bounded writer handles those replies and literal input in sequence. AC waits up to five seconds for a confirmed flush. Interrupted or uncertain writes disable subsequent input on that handle. The controller can still read the screen and close the process.

Windows PTY launches use the actual parent environment with explicit overrides. AC clears the builder's registry defaults before populating it. All general-purpose native, terminal and ACP launches remove `AC_INBOX_TICKET` and `AC_INBOX_PORT`. The pilot still issues them only for a dedicated session. Programs can read other inherited settings or use OS services. For restricted testing, use the [disposable startup test](session-control.md#installed-harness-setup) or a dedicated account.

## Settings

The webview's [state hook](../app/src/useAppState.ts) calls `get_app_state` and `set_app_state` with a versioned prompt list and one optional Coordinator session key. Rust owns the file at `%APPDATA%\agent-control\state.json`: it validates the shape on load, serializes reads and writes behind a lock, and rewrites the file through a temporary file. A readable-but-invalid file is preserved as `state.json.bad` (or a timestamped copy) and defaults are used. On first run the hook moves the prototype's `hc.prompts` and `hc.gate` entries into the native state; a WebView storage fallback remains for browser builds outside Tauri. The app keeps the existing `%LOCALAPPDATA%\com.jonwc.hermescontrol` WebView profile across the product identifier change.

The MCP bridge belongs to the separate backend workstream.

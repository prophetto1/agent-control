# Agent Control architecture

```mermaid
flowchart LR
  Web["React board in WebView2"] <-->|"Tauri commands"| Shell["Rust shell and cached board"]
  Shell <--> Core["hc-core adapters"]
  Core <-->|"Gateway WebSocket"| Hermes["Hermes Gateway"]
  Core <-->|"App Server over stdio and queue CLI"| Codex["Codex"]
```

The shell maintains one read connection per family. It reads Hermes sessions and the selected transcript without resuming either session. Codex lists threads and reads items through App Server, with a legacy thread-history fallback. Its board status comes from activity recency and displays as inferred.

The webview calls `snapshot` to display the cache and `select_session` to choose a conversation. The Coordinator preview uses the latest assistant reply from that same selected session. Each composer target gets its own `send_message` call and receipt. Hermes opens a fresh, short-lived connection with a single-use attach ticket for each send; minting the ticket is bounded by a 30-second timeout. Codex submits through its queue CLI.

## Settings

The webview's [state hook](../app/src/useAppState.ts) calls `get_app_state` and `set_app_state` with a versioned prompt list and one optional Coordinator session key. Rust owns the file at `%APPDATA%\agent-control\state.json`: it validates the shape on load, serializes reads and writes behind a lock, and rewrites the file through a temporary file. A readable-but-invalid file is preserved as `state.json.bad` (or a timestamped copy) and defaults are used. On first run the hook moves the prototype's `hc.prompts` and `hc.gate` entries into the native state; a WebView storage fallback remains for browser builds outside Tauri. The app keeps the existing `%LOCALAPPDATA%\com.jonwc.hermescontrol` WebView profile across the product identifier change.

The MCP bridge belongs to the separate backend workstream.

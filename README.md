# Agent Control

**Mission control for local AI agents. One tiny window for every Hermes and Codex session.**

Agent Control is a free, MIT-licensed Windows desktop companion for developers who run multiple AI coding agents in terminals. It puts live [Hermes Agent](https://hermes-agent.nousresearch.com) sessions and [OpenAI Codex](https://openai.com/codex) CLI threads on one 420 × 640 board, mirrors the selected transcript, and sends your next instruction through each runtime's own protocol — to one agent, or to several separately, with a receipt for each.

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform: Windows 10/11](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4)](#quick-start)
[![Built with Tauri 2 + Rust](https://img.shields.io/badge/built%20with-Tauri%202%20%2B%20Rust-24C8DB)](https://tauri.app)
[![Status: pre-alpha](https://img.shields.io/badge/status-pre--alpha-orange)](#status-limits-and-roadmap)

> **Pre-alpha, Windows only, built from source.** The desktop board shows Hermes and Codex. The [session controller](docs/session-control.md) also supports opt-in ACP and Windows terminal sessions for Rust callers. See the individual checks below for installed harness coverage.

## Contents

- [At a glance](#at-a-glance)
- [Technical specification](docs/agent-control-specification-v1.md)
- [Who it is for](#who-it-is-for)
- [What it does](#what-it-does)
- [How it works](#how-it-works)
- [Design considerations](#design-considerations)
- [Quick start](#quick-start)
- [Using Agent Control](#using-agent-control)
- [Repository layout](#repository-layout)
- [Tests and verification](#tests-and-verification)
- [Status, limits and roadmap](#status-limits-and-roadmap)
- [FAQ](#faq)
- [Security and privacy](#security-and-privacy)
- [Contributing](#contributing)
- [License](#license)

## At a glance

| | |
| --- | --- |
| **Runtimes** | Hermes Agent CLI and OpenAI Codex CLI in one normalized board |
| **Form factor** | 420 × 640 px (min 320 × 480), resizable, tray-resident, always-on-top option |
| **Board refresh** | Hermes every 2 s, Codex every 3 s, rendered from one cached snapshot |
| **Transcript** | Last 40 rows of the selected session, with tool and reasoning rows folded to two lines |
| **Sending** | One target, or up to 8 targets per fan-out; one native receipt per target |
| **Prompt shelf** | 5 visible slots, scrollable beyond 5, `Alt+1` … `Alt+5` |
| **State** | Preferences live in `%APPDATA%\agent-control\state.json` (WebView storage is only a browser-build fallback); no database, no account |
| **License** | MIT |

## Who it is for

- Developers who keep two or more coding agents running at once and lose track of which one is working, idle, blocked, or finished.
- Hermes and Codex users who want one place to read a transcript and send the next instruction without hunting for the right terminal tab.
- People who prefer a small, local, keyboard-and-glance tool over another browser dashboard or a heavyweight IDE.

If you run one agent at a time, you probably do not need this yet. If you run five, it is the difference between supervising your agents and babysitting terminal windows.

## What it does

### One board, two runtimes

Every active Hermes session and the 30 most recently updated Codex threads appear in a single list, sorted by last activity. Rows carry a family icon, status dot, title, age and message count; model and working directory live in the row tooltip. The `All / H / C` tabs cut the list without adding rows.

### A transcript you can read without disturbing the agent

Selecting a session mirrors its latest conversation and tool activity. The Hermes read path deliberately never attaches a viewer: it lists sessions and reads transcript rows over the Gateway WebSocket without calling `session.resume`. The Codex read path uses its own App Server connection and falls back to full thread hydration for legacy threads.

### Send to one agent — or several, separately

Type in the composer and press `Enter` to send to the selected session. Tick checkboxes on several rows to send the same text to each one **as a separate message**. Every target produces its own receipt chip (`queued` or `failed`). If one target fails, the draft and the failed targets stay selected so a retry reaches only the failures. This is a fan-out, not a group chat: recipients never share a thread, and replies stay in their own transcripts.

### A Coordinator you can see

Any Hermes or Codex session can be marked as the **Coordinator** with the radio control. The selection persists across restarts, appears on the row, and previews the session's latest assistant reply in a compact header. The Coordinator is currently a designation and a read-only briefing preview; spoken briefings and routed replies are the next milestone, not a shipped feature.

### A prompt shelf

Five visible prompt slots sit above the composer, scrollable when you save more. Save the current draft into a slot, load a slot with a click or `Alt+1` … `Alt+5`, edit it and save it back, or clear it with the cross. Slots can be tagged for a runtime so the right prompts surface when you are filtering or targeting one family.

### A desktop companion, not another window to manage

The window opens at 420 × 640, remembers its position, and closes to the system tray. `Ctrl+Alt+H` toggles it when the shortcut is available; the tray icon and menu always work. Pin it above other windows while you watch a long turn, then unpin it and return to your editor. A second launch signals the running instance instead of starting another copy.

## How it works

```mermaid
flowchart LR
  Web["React board in WebView2"] <-->|"Tauri commands"| Shell["Rust shell + cached board"]
  Shell <--> Control["ac-adapters session controller"]
  Control <--> Core["hc-core native clients"]
  Control <-.-> ACP["Optional ACP stdio"]
  Control <-.-> PTY["Optional Windows ConPTY"]
  Core <-->|"Gateway WebSocket"| Hermes["Hermes Gateway"]
  Core <-->|"App Server JSON-RPC over stdio"| Codex["Codex App Server"]
  Core <-->|"queue CLI"| CodexCli["codex queue"]
```

- **`crates/ac-adapters`** resolves each request to an existing native session, a structured ACP session or an owned terminal. Each handle keeps its original target for its entire lifetime.
- **`crates/hc-core`** implements the native gateway, app-server and queue clients with one shared row model.
- **`app/`** — the Tauri 2 shell and React board. Two background pollers keep one cached `Snapshot`; the webview polls that snapshot and never talks to a runtime directly.

### Transport contracts

| Runtime | Read path | Send path |
| --- | --- | --- |
| **Hermes** | `hermes gateway attach --json` → WebSocket with both subprotocols → `gateway.ready` → `session.active_list` → `session.transcript {limit: 40, order: "latest"}` on one long-lived connection. **Never** calls `session.resume`. | Fresh `attach` for a short-lived connection → `client.capabilities {server_requests: true}` → `session.resume` → `prompt.submit` → close. The receipt is the admission ID. |
| **Codex** | Spawn `codex app-server` → `initialize {capabilities: {experimentalApi: true}}` → `thread/list` → `thread/items/list`. Legacy threads that return `-32601` fall back to `thread/read {includeTurns: true}`. | `codex queue --thread <id> --message <text>` for stored threads (the path the panel uses). The core also supports `thread/start` + `turn/start` for threads the app owns. |

### Status provenance

| Runtime | Status source | How the UI shows it |
| --- | --- | --- |
| Hermes | Authoritative `working` / `idle` from the gateway | Normal status dot |
| Codex | Inferred from `updatedAt` recency (90 s window) | `~` prefix beside the status / age |

A fresh Codex App Server reports every stored thread as `notLoaded`; only the process that owns a thread knows whether it is running. Agent Control therefore refuses to present Codex status as authoritative, and never labels a mixed-family list "live".

## Design considerations

The interesting part of a control surface is what it refuses to do. These constraints shaped the app:

| Constraint | Decision | Why it matters |
| --- | --- | --- |
| Reading must not disturb a live agent | The read path never calls `session.resume` | Attaching a viewer changes the session's state. A status board should be invisible to the work it observes. |
| A Hermes ticket authorizes exactly one connection | Mint a fresh attach for every read connection and every send | Reusing the read socket's ticket fails with `HTTP 403`. The ticket is a credential, so it never enters a row, a log, or the webview. |
| Codex status is unknowable from outside the owning process | Infer from `updatedAt`, cap the window at 90 s, render `~` | An honest "probably working" is more useful than a confident lie. |
| The window is 420 px wide | Treat it as a phone-width instrument: 28 px rows, 10–11 px type, one line of metadata, icons instead of labels | A shrunken desktop layout wastes the only axis you have. Density is the feature. |
| The app is tray-resident | Rust owns the pollers and the state file; the webview renders a cache | Background work must not depend on the WebView being visible or alive. |
| Fan-out must not become a group chat | N targets produce N independent sends and N receipts | Each agent keeps its own context, permissions and history. There is no hidden shared memory to reconcile. |
| Partial failure is normal | Failed targets stay selected; the draft survives; the retry reaches only failures | Retrying a broadcast should never double-send to the targets that already succeeded. |
| A send receipt is admission, not delivery | Label the state `queued`; verify delivery by reading the destination transcript | A queue acknowledgement is not an answer. The UI must not pretend otherwise. |
| Local-first, zero setup | Local sockets and processes, one JSON settings file, no cloud, no account, no telemetry | Your agents already own their provider credentials and approval policies. Agent Control inherits them; it does not become another account or data silo. |

### The app is a view and a remote control — not an orchestrator

This is the load-bearing architectural rule. Agent Control reads transcripts and submits one turn at a time through each runtime's native protocol. It does not store transcripts, schedule turns, own session state, retry an agent's work, or decide what an agent should do next. If Agent Control crashes, every session keeps running. If the Hermes adapter breaks, Codex keeps working. If a runtime changes its protocol, the failure is isolated to that family and surfaced in its own error banner.

That separation is also why the app can stay small: there is no second database, no shadow queue, and no state to reconcile when the real runtime changes.

### One model, two families

Both adapters normalize into the same shapes:

```text
SessionRow   { family, id, title, status, status_source, model, last_active, message_count, cwd? }
TranscriptRow { role, text, at_ms, key }
Receipt      { family, target_id, submission_id, status, error? }
```

The only asymmetry the UI must render is `status_source`. Everything else — row ordering, filtering, fan-out, receipts — is family-agnostic. Adding another runtime means adding an adapter, not a second UI.

## Quick start

### Requirements

| Requirement | Notes |
| --- | --- |
| Windows 10/11 | The tray, window and WebView2 behavior are tested on Windows today |
| Rust stable (MSVC toolchain) | Builds `hc-core` and the Tauri shell |
| Node.js 24+ with pnpm 11+ | Frontend build and Tauri CLI |
| Hermes CLI and/or Codex CLI | Installed, signed in, and on `PATH`; the app uses your existing local sessions |
| Tauri prerequisites | WebView2 runtime and Visual Studio Build Tools (C++ workload) |

### Run from source

```powershell
git clone https://github.com/prophetto1/agent-control
cd agent-control

# adapter tests
cargo test

# desktop app (development)
cd app
pnpm install
pnpm tauri dev
```

### Build a debug executable

```powershell
cd app
pnpm tauri build --debug --no-bundle
.\src-tauri\target\debug\app.exe
```

There is no signed installer or release yet. The app needs at least one runtime on `PATH`; a missing runtime shows an error banner for that family without breaking the other.

### Check the Windows terminal host

From the repository root, list the built-in profiles. Run a check for any of the five probe-enabled CLIs you have installed.

```powershell
cargo run --locked -p ac-adapters --bin ac-terminal-check -- --list
cargo run --locked -p ac-adapters --bin ac-terminal-check -- codex
cargo run --locked -p ac-adapters --bin ac-terminal-check -- hermes
cargo run --locked -p ac-adapters --bin ac-terminal-check -- claude-code
cargo run --locked -p ac-adapters --bin ac-terminal-check -- grok-build
cargo run --locked -p ac-adapters --bin ac-terminal-check -- omp
```

`--list` shows 17 configured profiles, 12 with screen rules. It does not check installation. Each version check opens a fresh ConPTY session, verifies the selected CLI's banner and exit code, then closes the session. No prompt is sent. Windows requires a native executable. AC skips shell shims and can locate the packaged Claude Code executable under an npm directory on PATH.

Rust callers can launch a new interactive session through [AgentTerminal](crates/ac-adapters/src/lib.rs). The desktop board continues to use the Hermes gateway and Codex app-server. See the [integration and test handoff](docs/windows-terminal-catalog.md) for the coverage of each path and how to add a profile. AC builds independently of the [source repositories](THIRD_PARTY.md).

With Grok Build, Oh My Pi and Claude Code installed on Windows, run the [interactive startup test](docs/session-control.md#installed-harness-setup) to check setup screens, resize and shutdown. This opt-in check launches the installed programs with disposable homes. It sends no keys or prompts.

```powershell
cargo test --locked -p ac-adapters --test windows_startup -- --ignored --nocapture
```

### Keep a Windows terminal running across client restarts

[The Windows session manager](docs/windows-session-host.md) keeps live harness terminals outside the desktop process. Open **Terminals** in the Windows app, pick an installed harness and a trusted folder, and choose **Launch**. **All terminals** leaves the worker running. Reopen it to watch or choose **Take control** to type. The optional `ac-host` CLI shares the same host. A host restart ends live terminals.

For a [managed conversation](docs/windows-session-host.md#use-chats), select **Chats → New chat**, choose an installed ACP harness and a trusted folder, then select **Start chat**. You can quit the desktop during a reply. While the Windows host and worker are still running, reopen **Chats** and select the same session ID to continue. **Cancel reply** targets one turn. **Close chat** stops an idle worker and removes the host’s retained history. Desktop chat prompts decline new ACP permission requests.

### Check the session controller

The catalog reads embedded configuration. The two native checks connect through the same reader as the desktop and print counts only. They do not select a thread, read a transcript or send a message.

```powershell
cargo run --locked -p ac-adapters --bin ac-session-check -- --list
cargo run --locked -p ac-adapters --bin ac-session-check -- --native codex
cargo run --locked -p ac-adapters --bin ac-session-check -- --native hermes
```

Use `--acp` to query one installed harness's ACP catalog in a disposable process. This prints a count, whether AC stopped at a limit, and whether the harness advertises loading. The ACP catalog can differ from a native runtime's active list. No session is created or resumed.

```powershell
cargo run --locked -p ac-adapters --bin ac-session-check -- --acp grok-build
cargo run --locked -p ac-adapters --bin ac-session-check -- --acp omp
cargo run --locked -p ac-adapters --bin ac-session-check -- --acp hermes
```

When a submission cannot be confirmed, check the destination before retrying. AC requires a native admission ID and never retries a send automatically.

### Check local ACP support

List the configured ACP commands, then choose one installed adapter. Each check starts one local process, negotiates ACP v1, prints the advertised session capabilities and shuts down. The command creates no agent session and sends no prompt. Use the [ACP integration guide](docs/acp-integration.md) for session APIs and verification limits.

```powershell
cargo run --locked -p ac-adapters --bin ac-acp-check -- --list
cargo run --locked -p ac-adapters --bin ac-acp-check -- grok-build
cargo run --locked -p ac-adapters --bin ac-acp-check -- omp
cargo run --locked -p ac-adapters --bin ac-acp-check -- hermes
```

The Windows launcher looks for native executables on PATH. Codex and Claude Code require their own ACP adapters for this optional path. AC does not invoke package installers. The desktop continues to use its existing Codex and Hermes connections.

### Run the optional session inbox pilot

Build the desktop as above and run `cargo build -p amsd` from the repository root. The pilot supervisor uses one existing thread created under a dedicated Codex home outside the system temp directory and one controlled Hermes ACP session. Use absolute paths to the installed runtime executables, the built desktop, and the pilot directories in a local `pilot.json` file.

```json
{
  "data_dir": "C:/Pilot/inbox-data",
  "desktop": "C:/Source/agent-control/app/src-tauri/target/debug/app.exe",
  "codex": "C:/Runtimes/codex.exe",
  "codex_home": "C:/Pilot/codex",
  "codex_thread": "replace-with-the-controlled-thread-uuid",
  "hermes": "C:/Runtimes/hermes.exe",
  "hermes_home": "C:/Pilot/hermes",
  "working_dir": "C:/Pilot/work"
}
```

Run `./target/debug/amsd.exe pilot C:/Pilot/pilot.json`. Configure the two runtimes in their own profiles. Use `codex <prompt>` and `hermes <prompt>` to run controlled turns. Open **Inbox → Requests** to approve or deny exact sends. A recipient turn can call `ams_inbox` and `ams_read`. **History** shows when the message was sent, fetched, and verified as received.

Close the pilot window and type `open` to reopen it, or `restart` to restart the local service and test that queued messages survive. Type `quit` to revoke the pilot bindings and stop the service. The SQLite store stays in `data_dir`. Launch `app.exe` normally to use the standard board.

## Using Agent Control

1. **Launch it.** Agent Control starts in the tray. The board populates from whichever runtimes are available.
2. **Pick a session.** Click a row to mirror its transcript. Use `All`, `H` or `C` to cut the list.
3. **Send.** Type in the composer and press `Enter`. `Shift+Enter` inserts a newline.
4. **Fan out.** Tick up to eight rows and send once. Each target gets a separate message and its own chip.
5. **Mark a Coordinator.** Select the session you want to keep in view and press the radio control. Its latest assistant reply appears in the briefing header.
6. **Save a prompt.** Open the bookmark shelf, press `+` in an empty slot, and edit it later by loading it and pressing **Update loaded prompt**.
7. **Hide it.** Close the window or press `Ctrl+Alt+H`. Quit from the tray menu.

### Shortcuts

| Action | Control |
| --- | --- |
| Show / hide the window | `Ctrl+Alt+H` (when registered) or left-click the tray icon |
| Always on top | Pin icon in the header |
| Filter sessions | `All` / `H` / `C` tabs |
| Select a session | Click the row, or focus it and press `Enter` / `Space` |
| Add a fan-out target | Checkbox on the row (up to 8) |
| Send | `Enter` in the composer |
| New line | `Shift+Enter` |
| Load prompt slot 1–5 | `Alt+1` … `Alt+5` |
| Clear a prompt slot | `×` on the shelf chip |
| Quit | Tray menu → Quit (closing hides) |

## Repository layout

```text
agent-control/
├─ crates/ac-core/               # built-in agent manifests and transport choices
├─ crates/ac-pty/                # local terminal, VT rendering and Windows Job ownership
├─ crates/ac-acp/                # ACP v1 initialization, sessions, updates and turns
├─ crates/ac-adapters/           # shared session control, screen hints and CLI checks
├─ crates/ac-host/               # Windows session host, named pipe client and CLI
├─ crates/amsd/                  # optional local inbox daemon and MCP bridge
├─ crates/hc-core/               # transport core; no Tauri, no UI
│  ├─ src/model.rs               # Family, SessionRow, TranscriptRow, Receipt
│  ├─ src/hermes.rs              # Hermes Gateway WebSocket adapter
│  ├─ src/codex.rs               # Codex App Server adapter + queue CLI
│  ├─ src/bin/fake_app_server.rs # test-only Codex transport
│  └─ tests/                     # fake gateway + fake app-server suites
├─ app/                          # Tauri 2 + React 19 desktop shell
│  ├─ src/Board.tsx              # board, transcript, composer, shelf, receipts
│  ├─ src/useAppState.ts         # native state seam + migration/fallback
│  ├─ src/styles.css             # 420 px paper-instrument design tokens
│  └─ src-tauri/src/lib.rs       # pollers, commands, tray, hotkey, state file
├─ docs/
│  ├─ architecture.md            # process and settings seam map
│  ├─ agent-control-specification-v1.md # full technical specification
│  └─ 2026-12-13-codex-work-order-01.md
├─ README.dev.md                 # developer notes, proofs and transport detail
└─ LICENSE
```

## Tests and verification

```bash
# From the repository root
cargo test

# Tauri shell tests
cd app/src-tauri && cargo test

# Frontend type-check + production build
cd app && pnpm build

# Debug desktop build
cd app && pnpm tauri build --debug --no-bundle
```

What the suites assert:

- **`tests/hermes_fake_gateway.rs`** — an in-process WebSocket server implements the documented seam. It asserts that the read path's method list is exactly `session.active_list` and `session.transcript` (no `session.resume`), that both subprotocols are sent on the handshake, and that the send path is a separate connection doing `client.capabilities` → `session.resume` → `prompt.submit`.
- **`tests/codex_client.rs`** — spawns the fake App Server and asserts thread listing, status inference, item normalization (empty reasoning dropped) and a queue receipt.
- **`tests/hermes_attach_timeout.rs`** — spawns a deliberately slow fake CLI and asserts that `attach` returns a typed timeout instead of hanging; the child is configured with `kill_on_drop`.
- **`app/src-tauri/src/lib.rs` tests** — assert that a late transcript from a previously selected session is rejected after a selection change, that the settings schema validates and round-trips, and that an invalid `state.json` is quarantined as `state.json.bad` while valid state loads unchanged.

### Verified during the build

- **Board:** 34–37 live rows from both families in one window at 420 × 640.
- **Hermes send:** a disposable session received the user row and replied `ACK-HC-HERMES-7b31` in 4 seconds.
- **Codex send:** a disposable thread received the user row and replied `ACK-HC-CODEX-7b31` in 6 seconds; a queued message was also verified through `thread/queue/list`.
- **UI fan-out:** the composer delivered to one Hermes and one Codex target; both chips reported `queued`, and the Hermes transcript showed the reply `ACK-HC-UI-7b31`.
- **Persistence:** the Coordinator mark and a saved prompt survived a full app restart; the old `hc.prompts` / `hc.gate` WebView entries migrated on first run.
- **Window behavior:** closing hid the window while the process stayed alive; relaunching restored it.

The Rust test suites and the web build were re-run while preparing this README (4/4 and 2/2 passing; `pnpm build` green).

## Status, limits and roadmap

Agent Control is a young, working prototype — hours old at the time of the first public commit, not a polished daily driver.

### Known limits

- **No voice yet.** The microphone button is a placeholder; local dictation and speech are the next feature lane.
- **No session lifecycle.** You cannot create, pair, stop, compact, archive or rename a session from the panel yet.
- **No MCP bridge yet.** Sessions cannot yet call the board as a tool; the Coordinator pulls nothing on its own.
- **Codex status is inferred.** The `~` marker is deliberate; the app cannot see inside a Codex process it does not own.
- **Codex send has runtime caveats.** `codex queue` refuses archived threads and threads with no rollout, and delivery to a thread owned by another live Codex process is admission-only until the owning process consumes it.
- **Windows only.** The transport core is portable, but the shell's tray, hotkey and window behavior are only tested on Windows.
- **No installer or signed release.** Build from source; the state format and commands may change.
- **CSP is currently unset** in `tauri.conf.json`. Tighten it before distributing a packaged build.
- **No audit log yet.** Sends are visible as per-target receipts, but not persisted as an audit trail.

### Roadmap

Ordered by dependency, not enthusiasm:

| | Milestone | What it unlocks |
| --- | --- | --- |
| 1 | **Coordinator brief + voice loop** | A spoken briefing from the selected session, local Handy-style dictation, KittenTTS Nano 0.8 int8 speech, and a reply routed back through the native adapter. The brief uses an app-composed digest; it does not require the MCP bridge. |
| 2 | **MCP bridge** (`ac_list`, `ac_read`, `ac_send`, `ac_send_many`, `ac_notify`) | Any Hermes or Codex session can call the board as tools; replaces the v0.2 digest. Per-session tokens, Confirm-by-default sends, and a scoped read matrix. |
| 3 | **Session lifecycle and aliases** | Create and archive where the runtime permits (see the spec capability matrix); stable names for voice targeting. |
| 4 | **Delta bus with Mute / Digest / Interrupt** | Wake the Coordinator only on meaningful state changes; zero scheduled model calls while everything is quiet. |
| 5 | **Handoff capsule** | Distill a bloated session into a fresh Hermes or Codex session with goal, decisions, files and blocker intact. |
| 6 | **Pairs and a two-screen compact chat** | Treat a Hermes + Codex workstream as one unit, with explicit lead and separate-send semantics. |

Beyond that: the docked prompt **Wing**, a `Cmd/Ctrl+K` session switcher, list virtualization past ~100 sessions, and richer activity labels per row.

## FAQ

**Is Agent Control an AI agent orchestrator?**
No. It is a view and a remote control. It does not schedule agents, assign work, or decide what happens next; you do. The runtimes remain the source of truth.

**Does it store my transcripts?**
No. It reads a 40-row tail for the selected session to render the mirror, then discards it. The only persisted data is your prompt slots and the Coordinator key in `%APPDATA%\agent-control\state.json`.

**Does it send my data anywhere?**
No. It talks to the local Hermes Gateway, the local `codex app-server` process, and the `codex` CLI. Any provider calls are made by the agents themselves, under their own credentials.

**Why does Codex show a `~` beside its status?**
Because a fresh Codex App Server reports stored threads as `notLoaded`. The app infers activity from `updatedAt` inside a 90-second window and labels that inference rather than presenting it as authoritative.

**Can it message a Codex thread I already have open?**
Yes, through `codex queue --thread <id> --message <text>` when the thread has a rollout. The receipt means the daemon accepted the message. For a thread owned by a live Codex TUI, delivery is proven by the queue and the destination transcript, not by the app watching the TUI consume it.

**Does it work with Claude Code, Grok, Gemini CLI, or other agents?**
The desktop board supports existing Hermes and Codex sessions. Rust callers can also request a terminal for 17 profiles and structured ACP for 11 of those profiles. Each needs its own installed executable. Check [the catalog](docs/windows-terminal-catalog.md) and [session control evidence](docs/session-control.md) before relying on a particular operation.

**Do I need API keys or an account?**
No. Agent Control uses whatever authentication the installed Hermes and Codex CLIs already use. It has no account system, no telemetry, and no cloud dependency.

**Why 420 × 640?**
It is a deliberate companion-sized surface, not a shrunken desktop app. The layout is designed around one line per session, a transcript tail and a single-row composer so it can sit beside an editor without taking over the screen. It is resizable, with a 320 × 480 minimum.

**Does it run on macOS or Linux?**
The Rust core is portable, but only Windows has been exercised. Tray, global shortcut and window-state behavior would need platform-specific testing before claiming support.

**Why is it called Agent Control and not Hermes Control?**
It coordinates two runtime families. Naming it after one of them aged badly within hours; the original prototype directory is kept only as a frozen backup.

## Security and privacy

- The Hermes attach ticket is a single-use credential. It is never logged, stored in a row, or exposed to the webview; every connection mints a fresh one.
- No secrets are committed to the repository. Provider credentials stay in the agents' own stores.
- The Tauri handler provides board commands and opt-in inbox commands. The inbox owner capability stays in the native desktop process. Session capabilities reach the bound MCP shims and can request a send for the owner to review.
- Messages are sent under the agents' existing permissions and approval policies. Agent Control does not auto-approve, bypass, or escalate them.
- The app is local-only: no telemetry, no cloud sync, no remote server.

## Contributing

Issues and pull requests are welcome. The most useful contributions right now are:

- **Adapter work** — extend the registry and session controller with a disposable test peer and the same read and write guarantees.
- **Failure modes** — reproducible cases where a send reports `queued` but never arrives, or where a transcript falls out of order.
- **Density and accessibility** — the 420 px board is a design constraint; improvements that keep it legible and keyboard-accessible are valuable.
- **Tests** — especially around archived Codex threads, legacy history fallback, and partial fan-out retries.

Before opening a pull request:

```bash
cargo test
cd app/src-tauri && cargo test
cd app && pnpm build
```

Please preserve the transport invariants in [docs/architecture.md](docs/architecture.md) and the work order: read paths never resume a Hermes session, tickets are single-use, Codex status is rendered as inferred, and fan-out remains N independent sends with per-target receipts.

## License

Agent Control uses the [MIT License](LICENSE). See [third-party source notices](THIRD_PARTY.md) for the CCCC and Agent of Empires components.

Built with [Tauri](https://tauri.app), [React](https://react.dev), and [lucide](https://lucide.dev). Hermes is a project of [Nous Research](https://nousresearch.com); Codex is a project of [OpenAI](https://openai.com/codex). The planned local speech lane follows the [Handy](https://github.com/cjpais/Handy) / `transcribe.cpp` approach.

Developer notes, transport proofs and the architecture map live in [README.dev.md](README.dev.md) and [docs/](docs/).

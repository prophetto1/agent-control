# Agent Control — Technical Specification

| | |
| --- | --- |
| **Document** | Agent Control technical specification |
| **Version** | 1.0 — draft for review |
| **Date** | 2026-12-13 (America/Phoenix) |
| **Owner** | Jon (prophetto1) |
| **Author** | Hermes Agent |
| **Reviewer** | Codex (Kodak session) — pending |
| **Repository** | https://github.com/prophetto1/agent-control (MIT) |
| **Status** | Draft. Sections marked **Implemented** describe shipped code and verified behaviour; **Planned** sections are design commitments, not shipped features. |

---

## 1. Summary

Agent Control is a Windows desktop companion for developers who run several AI coding agents at once. It puts live **Hermes Agent** sessions and **OpenAI Codex** threads on one 420 × 640 board, mirrors the selected transcript without disturbing the session, and sends the next instruction through each runtime's own protocol — to one agent, or to several separately, with a per-target receipt.

The product is deliberately a **view and a remote control**, not an orchestrator. The runtimes remain the source of truth; Agent Control never owns a transcript, schedules a turn, or decides what an agent should do next. If Agent Control crashes, every session keeps running.

The long-term shape adds a user-designated **Coordinator** session (Hermes or Codex) that can brief the user aloud, a local speech loop (Parakeet STT, KittenTTS), and an MCP bridge so any session can call the board as tools. Those are planned; this document fixes their contracts before they are built.

## 2. Problem

A developer running five agents does not have a supervision problem; they have a **locating** problem. Work is spread across terminal tabs and scrollback, status is invisible from outside, and the only way to learn that an agent finished, stalled, or is waiting for approval is to visit each window.

Existing answers fail in predictable ways:

- A terminal multiplexer shows output but not state, and demands the same tab-hunting.
- An IDE integrates one vendor's agent and ignores the other.
- A browser dashboard adds a second account, a second copy of the transcript, and a network hop.

Agent Control addresses the locating problem with the smallest surface that solves it: one glanceable board, one transcript tail, one composer, and a native send path per runtime.

## 3. Goals and non-goals

### 3.1 Goals

| ID | Goal | Measure |
| --- | --- | --- |
| G1 | See every active Hermes session and Codex thread in one window | 100 % of sessions returned by each runtime appear within one poll interval |
| G2 | Read a transcript without changing the session | Read paths issue no `session.resume` and no turn; verified by fake-transport tests |
| G3 | Send one instruction to one agent, or the same instruction to several separately | N targets → N native submissions and N receipts; no shared thread |
| G4 | Never present inferred state as authoritative | Codex status always carries `~` and `status_source: inferred` |
| G5 | Stay small enough to sit beside an editor | Default 420 × 640, 28 px rows, one line of metadata per row |
| G6 | Keep the user's data local | No account, no telemetry, no cloud; one local JSON settings file |

### 3.2 Non-goals

| Non-goal | Why |
| --- | --- |
| Orchestration, task assignment, or agent-to-agent planning | The user decides what work happens; the runtimes execute it. Adding a scheduler would create a second source of truth. |
| Storing transcripts or building a searchable history database | The runtime owns history. Agent Control reads a 40-row tail for the selected session and discards it. |
| A group chat or shared context between sessions | Each agent keeps its own context, permissions, and history. Fan-out is N independent sends. |
| Auto-approval or policy bypass | Sends inherit each runtime's existing approval policy. The app never approves on the user's behalf. |
| Cloud sync, accounts, telemetry | Local-first is the product's trust story. |
| macOS/Linux support in v1 | The core is portable, but tray, hotkey, and window behaviour are only tested on Windows. |
| A general chat client or IDE | The surface stays a 420 px instrument; features that do not reduce supervision time are out of scope. |

## 4. Users and jobs

**Primary user:** a solo developer (the owner) running Hermes and Codex on Windows, often five or more sessions in parallel, who wants to supervise without visiting each terminal.

| Job | Current pain | Agent Control response |
| --- | --- | --- |
| "Which agent needs me?" | Scan tabs and scrollback | One board with status, age, message count, family |
| "What did it just say?" | Click the tab and scroll | Selected transcript tail, no viewer attach |
| "Send this to three agents" | Copy/paste three times | Tick targets, one composer, per-target receipts |
| "Keep one agent in view" | Pin a terminal | Coordinator mark plus briefing preview |
| "Reuse a standing instruction" | Retype or keep a notes file | Five-slot prompt shelf with `Alt+1..5` |
| "Hear the state while working" | Read the board | *Planned:* spoken Coordinator brief and toggle push-to-talk |

## 5. Scope and release stages

| Stage | Contents | State |
| --- | --- | --- |
| **v0.1** | Board, transcript tail, fan-out, receipts, Coordinator mark/preview, prompt shelf, native settings, 420 px density | **Implemented** |
| **v0.2** | Local speech: toggle push-to-talk, Parakeet STT, KittenTTS playback, barge-in, spoken Coordinator brief | Planned |
| **v0.3** | MCP bridge: `ac_list`, `ac_read`, `ac_send`, `ac_send_many`, `ac_notify`; audit log; rate limits | Planned |
| **v0.4** | Session lifecycle: create/resume/stop/compact/archive, aliases | Planned |
| **v1.0** | Delta bus (Mute/Digest/Interrupt), standing orders, handoff capsule, installer, signed release | Planned |

Each stage must keep the invariants in §7 and the acceptance criteria in §22 green.

## 6. Architecture

### 6.1 Process and trust boundaries

```text
WebView2 (React board)
   │  Tauri invoke: snapshot / select_session / send_message / get_app_state / set_app_state
   ▼
Rust shell (cached board · pollers · settings · tray)
   │  hc-core
   ├── Hermes Gateway ◀── WebSocket ── gateway.ready → session.active_list → session.transcript
   │                                   (send: fresh attach → client.capabilities → session.resume → prompt.submit)
   ├── codex app-server ◀── JSON-RPC over stdio ── thread/list → thread/items/list
   └── codex CLI ◀── queue ── codex queue --thread <id> --message <text>
   │
   └── %APPDATA%\agent-control\state.json  (native settings)

Planned: Hermes / Codex session ── MCP ──▶ ac-mcp stdio shim ── 127.0.0.1 + token ──▶ Rust shell
```

Boundaries:

- The **webview** can only call the commands registered in the Tauri handler. It never opens a socket or spawns a process.
- The **Rust shell** owns polling, the cached snapshot, the settings file, and (planned) the bridge endpoint.
- **`hc-core`** owns the transport protocols and the normalized model. It has no Tauri dependency and no UI.
- **Runtimes** own session state, approval policy, credentials, and history.

### 6.2 Crates and responsibilities

| Path | Responsibility |
| --- | --- |
| `crates/hc-core/src/model.rs` | `Family`, `SessionStatus`, `StatusSource`, `SessionRow`, `TranscriptRow`, `Receipt`, `ReceiptStatus` |
| `crates/hc-core/src/hermes.rs` | Hermes Gateway WebSocket adapter: attach, read, send |
| `crates/hc-core/src/codex.rs` | Codex App Server adapter and `codex queue` send path |
| `crates/hc-core/src/bin/fake_app_server.rs` | Test-only App Server for the Codex suite |
| `crates/hc-core/tests/` | Fake gateway and fake App Server conformance suites |
| `app/src/Board.tsx` | Board, transcript, composer, fan-out, shelf, Coordinator UI |
| `app/src/useAppState.ts` | Native state seam, validation, migration, WebView fallback |
| `app/src-tauri/src/lib.rs` | Pollers, cached snapshot, Tauri commands, tray, hotkey, state file |

### 6.3 Data flow

1. The shell spawns two pollers at startup (`hermes_loop`, `codex_loop`).
2. Each poller keeps one long-lived read connection per family and refreshes its row set on a timer (Hermes 2 s, Codex 3 s).
3. When a session is selected, the same poller reads a 40-row transcript tail and stores it with the latest assistant reply.
4. The webview polls `snapshot` (invoke, mutex read) every 1.5 s and renders the cached data.
5. A send is a separate, short-lived operation per target: Hermes mints a fresh attach; Codex invokes the queue CLI.
6. Settings are read once at startup and written on each change through `get_app_state` / `set_app_state`.

### 6.4 Runtime isolation

A failure in one family must not affect the other. Each poller catches its own errors into `hermes_error` / `codex_error` and keeps retrying with backoff. The UI renders both errors in a banner without dropping the healthy family's rows.

## 7. Transport contracts

### 7.1 Hermes Gateway (implemented)

**Attach**

```
hermes gateway attach --json
→ { "url": "ws://127.0.0.1:<port>/...", "ticket": "<single-use>" }
```

The ticket authorizes exactly **one** WebSocket connection. It is a credential: never logged, never stored in a row, never sent to the webview.

**Read path**

One long-lived connection with both subprotocols offered by the CLI. Method order:

```
gateway.ready
session.active_list
session.transcript { session_id, limit: 40, order: "latest" }
```

**The read path MUST NOT call `session.resume`.** Resuming attaches a viewer and changes session state; a status board must be invisible to the work it observes.

**Send path**

A fresh attach, then a short-lived connection:

```
client.capabilities { server_requests: true }
session.resume { session_id }
prompt.submit { session_id, text }
```

The receipt is the admission id returned by `prompt.submit`. Reusing the read connection's ticket fails with `HTTP 403`; this is why sends mint a fresh attach.

**Normalization**

- `row_id` becomes `key: "row:<id>"`.
- Status is authoritative: `working` / `idle` / `unknown`.

### 7.2 Codex App Server and queue CLI (implemented)

**Read path**

```
codex app-server            (stdio JSON-RPC)
initialize { clientInfo: { name: "agent-control", version }, capabilities: { experimentalApi: true } }
thread/list { limit: 30 }
thread/items/list { threadId, limit: 40, sortDirection: "desc" }
```

Legacy threads reject `thread/items/list` with `-32601` / "not supported"; the adapter falls back to `thread/read { threadId, includeTurns: true }` and walks turns.

**Send path (stored threads)**

```
codex queue --thread <id> --message <text>
```

Receipts are admission, not delivery. Known refusals:

- archived threads (`session … is archived`) — unarchive first;
- threads with no rollout (`no rollout found for thread id`).

**Owned threads (core capability)**

`thread/start` + `turn/start` for threads the app creates. `turn/interrupt` exists in the App Server schema but is not exercised yet (see §14).

**Item normalization**

- `userMessage` → `role: "user"`, `key: "item:<id>"`.
- `agentMessage` → `role: "assistant"`.
- `commandExecution` → `role: "tool"`.
- Empty `reasoning` summaries are dropped.
- `latest_assistant` is the first assistant row under `desc`.

### 7.3 Normalized model

```text
Family        = hermes | codex
SessionStatus = working | idle | unknown
StatusSource  = authoritative | inferred

SessionRow {
  family, id, title, status, status_source,
  model, last_active, message_count, cwd?
}

TranscriptRow { role, text, at_ms?, key }
Receipt { family, target_id, submission_id, status, error? }
```

The only asymmetry the UI renders is `status_source`. Adding a runtime means adding an adapter, not a second UI.

### 7.4 Status provenance

| Family | Source | UI |
| --- | --- | --- |
| Hermes | Gateway `working` / `idle` | Solid dot |
| Codex | `updatedAt` within 90 s (inferred) | `~` prefix beside status/age |

A fresh App Server reports every stored thread `notLoaded`; only the owning process knows whether a turn is running. The app MUST NOT label Codex status as live.

### 7.5 Error taxonomy

| Class | Example | Handling |
| --- | --- | --- |
| Transport down | Gateway unreachable, app-server exit | Family error banner; retry with backoff; other family unaffected |
| Protocol refusal | `-32601` on `thread/items/list` | Legacy fallback path |
| Credential refused | `HTTP 403` on send | Surface as failed receipt; mint a fresh attach on retry |
| Target refused | Archived thread, no rollout | Failed receipt with the runtime's message |
| Partial fan-out | 1 of 3 targets failed | Keep draft and failed targets selected; retry reaches only failures |

## 8. Persistence and state

### 8.1 `state.json` v1 (implemented)

Path: `%APPDATA%\agent-control\state.json`

```json
{
  "version": 1,
  "prompts": [
    {
      "id": "legacy-1",
      "text": "Summarize the board in five lines and flag anything stuck.",
      "label": null,
      "families": null
    }
  ],
  "coordinator": "hermes:<session-id>"
}
```

Rules:

- `version` MUST be `1`; unknown versions are rejected by validation.
- `coordinator` MUST be `hermes:<id>` or `codex:<id>`, or `null`.
- Prompt ids are 1–128 chars; text ≤ 8 KiB; at most 64 slots; `families` ⊆ {`hermes`,`codex`}.
- Reads and writes are serialized behind a mutex.
- Writes go to `state.json.tmp` and replace `state.json`; a failed replace is retried once after removing the target.
- An unreadable file is ignored (logged to stderr) and defaults are used. **Open question Q7** asks whether to preserve the bad file as `state.json.bad` instead.

### 8.2 Migration

On first run the webview hook:

1. calls `get_app_state`;
2. if native state is empty and the prototype's WebView keys exist, writes them through `set_app_state`;
3. records `ac.appState.migrated`;
4. falls back to WebView storage only when the Tauri command is unavailable (browser build).

### 8.3 Future: audit log

Planned alongside the MCP bridge: `%APPDATA%\agent-control\audit.jsonl`, append-only, one record per send or routed action:

```json
{"at":"2026-12-13T23:40:12Z","actor":"bridge|ui","tool":"ac_send","family":"hermes","id":"local-…","chars":42,"result":"queued","submission_id":"…"}
```

No ticket, no message body by default; a `--log-bodies` opt-in is an open question (Q8).

## 9. User interface specification

### 9.1 Window

- Default 420 × 640; minimum 320 × 480; resizable; remembers position and size.
- Tray-resident; close hides; quit only from the tray menu.
- Always-on-top toggle in the header.
- `Ctrl+Alt+H` toggles visibility when the shortcut registers; the tray always works.

### 9.2 Density tokens (implemented)

| Token | Value |
| --- | --- |
| Body type | 10–11 px; 9–9.5 px for metadata/tool rows |
| Session row | 28 px, one line |
| Top bar | 30 px |
| Filter tabs | 24 px |
| Selected-session header | 22 px |
| Composer | One row, 26 px controls |
| Footer | 14 px |
| Palette | paper `#fbf8f2`, ink `#23221c`, line `#ddd4c5`, accent `#8a5a2b`, working `#3f7d4a` |
| Icons | lucide-react, 9–13 px |

### 9.3 Session list

Row anatomy: checkbox (13 px) · status dot (6 px) · family icon · Coordinator mark · title (ellipsized) · age and message count (9 px, tabular).

- Sort: last activity desc.
- Filters: `All` / `H` / `C`; counts in the tab labels.
- Tooltip: full title, model, working directory.
- Selected row: accent background. Ticked row: accent title plus checked box.

### 9.4 Transcript

- 40-row tail of the selected session; newest-first as returned by both runtimes (`order: latest` / `sortDirection: desc`).
- Role icon column (user / assistant / tool / reasoning); no role text labels.
- Tool and reasoning rows use a mono 9.5 px face and clamp to two lines with the full text in the tooltip.
- Empty state: "Loading…" while the first fetch is in flight.
- **Open question Q1:** whether newest-first is the intended reading direction; the legacy Codex fallback currently returns oldest-first and is not reversed.

### 9.5 Composer, fan-out, receipts

- Enter sends; Shift+Enter inserts a newline.
- With no checkboxes ticked, the target is the selected session.
- With checkboxes ticked, the target set is the ticked rows (max 8); the selected row is ignored.
- Each target receives an independent `send_message` invocation; results render as chips (`queued` / `failed`) with the target title.
- If any target fails, the draft and the failed targets remain; a retry reaches only failures.
- The mic control is a disabled placeholder until v0.2.

### 9.6 Coordinator

- Any Hermes or Codex session can be marked; one at a time.
- Control: radio icon in the selected-session header; mark appears on the row.
- Persisted through the state seam.
- Briefing strip: the latest assistant reply of the selected session when it is the Coordinator; otherwise hidden.
- No automatic messages, sweeps, or voice in v0.1.

### 9.7 Prompt shelf

- Five visible numbered slots, horizontally scrollable beyond five.
- Save: `+` in an empty slot, or "Save draft as a new prompt".
- Load: click a chip or `Alt+1..5`.
- Edit: load, change the composer, press "Update loaded prompt".
- Clear: `×` empties the slot but keeps its position.
- Optional `families` tag filters display against the active filter or the ticked target family.
- The shelf strip is 24 px closed and expands in place; it never adds rows to the session list.

### 9.8 Keyboard and accessibility

| Action | Control |
| --- | --- |
| Show/hide | `Ctrl+Alt+H` or tray |
| Select row | Click; `Enter` / `Space` when focused |
| Filter | `All` / `H` / `C` |
| Send | `Enter` |
| Newline | `Shift+Enter` |
| Load prompt 1–5 | `Alt+1..5` |
| Clear slot | `×` |
| Quit | Tray menu |

Rows expose `role="option"` with `aria-selected`; the transcript is `aria-live="polite"`; icon-only buttons carry `aria-label`; the settings banner is `role="status"`.

## 10. Coordinator specification

### 10.1 Current (implemented)

A persisted designation (`hermes:<id>` or `codex:<id>`) plus a read-only preview of the selected Coordinator's latest assistant reply. It does not send, schedule, or speak.

### 10.2 Planned (v0.2–v0.3)

- The Coordinator is the voice persona and summarizer, not a second source of truth.
- It reads board state through the MCP bridge (`ac_list`, `ac_read`) on demand; the app does not push periodic sweeps.
- A "Brief me" action composes a bounded digest from the cache and asks the Coordinator for a short spoken brief.
- Every Coordinator-initiated send is a tool call with a risk class, a receipt, and an audit entry.
- The app remains the transport and state owner; the Coordinator never becomes the only place state lives.

## 11. Fan-out and receipts

- Fan-out is N independent sends, never a group thread.
- Max 8 targets per action.
- Receipts are per target and show the native submission id in the tooltip.
- Failure semantics: keep draft, keep failed targets, retry only failures.
- A successful queue receipt is not delivery; delivery is proven by the destination transcript.
- No automatic retry: a retry is a user action.

## 12. Speech subsystem (planned, v0.2)

### 12.1 Interaction model

- One **toggle** push-to-talk control: press once to start listening, press again to stop and transcribe. This replaces Handy's hold-a-key model; the button is the app-native equivalent of key-down/key-up.
- A global tap of `Right Alt` mirrors the same toggle. A bare modifier requires a low-level keyboard hook; if that is deferred, the global shortcut is a combination (e.g. `Ctrl+Alt+Space`) or a mouse thumb button.
- `Esc` cancels the take without sending.
- VAD ends the take on silence, but the button always wins.
- Starting to listen cuts TTS immediately (barge-in).
- Half-duplex: the microphone is muted while TTS plays, unless barge-in is armed.

### 12.2 Capture and STT

- Capture: 16 kHz mono float samples via `handy-recorder` (MIT) or an equivalent Rust capture path.
- Engine: `transcribe-rs` 0.3.x (MIT), ONNX feature, **Parakeet TDT 0.6B v3 int8** — the model Handy uses (`parakeet-tdt-0.6b-v3`, CC-BY-4.0, several hundred MB int8). The "110M / 120 MB" Parakeet figures in secondary comparisons are a different model.
- Endpointing: Silero VAD (~2 MB, MIT) or an energy gate for the first cut.
- Output: editable draft `{ text, model, audio_ms, decode_ms }`; the user reviews before sending, except in the explicit voice-reply path.
- STT MUST run locally; no audio leaves the machine.

### 12.3 TTS

- Engine: **KittenTTS Nano 0.8 int8** (`KittenML/kitten-tts-nano-0.8-int8`, 25 MB, Apache-2.0 weights, CPU ONNX, 8 voices). Owner-approved voice quality.
- Phonemization requires **espeak-ng** (GPL-3.0). Verified: `kitten-tts-rs` 0.2.2 builds on Windows but fails at runtime with `Failed to run espeak-ng` when it is absent.
- Packaging options, in order of preference:

  1. **External prerequisite:** document/install eSpeak NG (winget `eSpeak-NG.eSpeak-NG`) and call `kitten-tts-rs`. The app remains MIT; the dependency is not bundled.
  2. **Python sidecar:** reuse Hermes's KittenTTS install (`espeakng-loader` brings its own library) and play the WAV in Rust. Keeps the voice, adds a Python runtime.
  3. **Pocket TTS** (Kyutai): MIT repo, CC-BY-4.0 weights, Rust crate MIT/Apache, streaming ~200 ms first chunk; no espeak. Different voice; requires an audition.

- Bundling espeak-ng inside an MIT installer is a GPL distribution obligation and is **not** approved.
- Kokoro weights are Apache-2.0, but `kokorox` is GPL-3.0 and `kokoro-en` defaults to an espeak feature; not a clean MIT path.
- Output: 24 kHz mono WAV; playback through the app so the app can duck and cut it.

### 12.4 Latency budgets

| Stage | Target |
| --- | --- |
| TTS first audio (streaming engine) | < 500 ms |
| TTS whole short sentence (batch) | < 2 s |
| STT after stop, short utterance | < 1 s on CPU |
| Barge-in stop | < 100 ms |

### 12.5 Failure modes

| Failure | Behaviour |
| --- | --- |
| No microphone / permission denied | Banner; toggle disabled with reason |
| STT model missing | Offer download; dictation disabled |
| TTS engine missing / espeak absent | Fall back to Windows SAPI; banner names the missing dependency |
| Audio device change mid-take | Cancel the take; do not send partial text |
| Misheard instruction | Draft is editable; destructive verbs require confirmation (§13.3) |

## 13. MCP bridge (planned, v0.3)

### 13.1 Transport and lifecycle

- A small stdio MCP server (`ac-mcp`) proxies JSON-RPC to the running app over `127.0.0.1` with a bearer token read from `%APPDATA%\agent-control\bridge.json`.
- If the app is not running, the shim either launches it (single-instance already handles focus) or returns a clear "app not running" error. Decision: launch, unless Q3 resolves otherwise.
- The bridge endpoint is never exposed beyond loopback; the token file is user-scoped.

### 13.2 Tool contract

| Tool | Input | Output | Class |
| --- | --- | --- | --- |
| `ac_list` | `family?`, `limit?` | rows: family, id, title, status, status_source, model, last_active, message_count | Safe |
| `ac_read` | `family`, `id`, `limit?` | transcript rows + latest assistant | Safe |
| `ac_send` | `family`, `id`, `text`, `reason` | receipt | Safe† |
| `ac_send_many` | `targets[]`, `text`, `reason` | receipts[] | Confirm if > 2 targets |
| `ac_notify` | `text`, `level?` | ack | Safe |

† `ac_send` is safe only for a single target; any text classified as destructive (git push/reset, delete, install, credential change) becomes Confirm.

- Text limit: 8 KiB per call.
- Rate limits: 20 sends/minute and 120 reads/minute per app instance; excess returns a retry-after error.
- Every call writes an audit record (§8.3).

### 13.3 Risk classes and confirmation

- **Safe:** list, read, notify, single send of non-destructive text.
- **Confirm:** stop/pause, broadcast > 2 targets, handoff, any destructive verb.
- Confirmation is a pre-execution latch that names the exact target and action; it never auto-executes on a timeout.
- Idempotency: each confirmable action carries an idempotency key so a double "Go" cannot double-execute.
- The latch lives in the app/bridge, not in the Coordinator's judgement.

### 13.4 Registration

- Hermes: `mcp_servers.ac-mcp` in `%LOCALAPPDATA%\hermes\config.yaml` (stdio command/args).
- Codex: `[mcp_servers.ac-mcp]` in `~/.codex/config.toml` or `codex mcp add`.
- MCP tools are discovered at session start; **running sessions do not see the bridge until restarted**. This is a documented limitation, not a bug.

### 13.5 Caller identity

MCP carries no caller identity. The audit can record tool arguments, timestamps, and an optional `caller` field the model fills; it cannot independently attest which session called. If attribution becomes a requirement, the design is per-session bridge tokens or process-tree correlation (Q4).

## 14. Session lifecycle and handoff (planned, v0.4)

### 14.1 Verbs

| Verb | Hermes | Codex |
| --- | --- | --- |
| Create | `session.create` (exists in the installed gateway source; not yet exercised by this app) | `thread/start` |
| Resume | `session.resume` (send path only) | Open thread |
| Stop | Terminate the owning CLI process / detach | `turn/interrupt` (in schema; not exercised) |
| Compact | Runtime-specific compression | Runtime-specific |
| Archive | Runtime-specific | `codex archive` |

### 14.2 Aliases

A per-session alias (`state.aliases`, schema v2) gives voice a stable target ("Release prep") instead of a 90-char title or a UUID. Aliases are user-set, unique, and shown in the row tooltip and the briefing.

### 14.3 Handoff capsule

A workflow the Coordinator composes from primitives, not a single Rust verb:

1. read the source tail;
2. write a capsule: goal, decisions, files touched, exact blocker, next step;
3. create a session in the target family with the capsule as seed;
4. archive the source;
5. link parent and child in state;
6. confirm aloud and in the audit log.

## 15. Delta bus and standing orders (planned, v1.0)

### 15.1 Observable edges

The bus compares consecutive snapshots and fires only on observable changes:

- new assistant row;
- new tool row;
- message-count change;
- Hermes status transition (`working` ↔ `idle`);
- long silence while Hermes reports `working`;
- error row.

Codex status is inferred; the bus MUST NOT treat `updatedAt` alone as a state transition. Approval prompts are not observable for stored Codex threads.

### 15.2 Squelch

Per-session mode: **Mute** / **Digest** / **Interrupt** (default Digest).

- Mute: no events surfaced.
- Digest: events accumulate in a Rust ring buffer for a user-requested brief.
- Interrupt: a matching edge wakes the Coordinator immediately (blocked approval, failing build, error).

### 15.3 Standing orders

Three fixed templates before any rule DSL:

1. on finish → pipe the diff summary to a named reviewer session;
2. on two consecutive failures → pause the session and chime;
3. on blocked → chime.

Rules are stored in state, evaluated by the bus, executed through the bridge primitives, and audited. Default deny; every rule names its target and action.

## 16. Security and privacy

| Threat | Control |
| --- | --- |
| Hermes ticket leakage | Single-use; never logged, stored, or sent to the webview; fresh attach per connection |
| Prompt injection through the bridge | Confirm class for destructive/broadcast actions; rate limits; audit; no auto-approve |
| Local token theft | Loopback-only endpoint; user-scoped token file; no network listener beyond 127.0.0.1 |
| Transcript privacy | Only a 40-row tail is read; nothing persisted except prompts and Coordinator key |
| Voice misrecognition | Editable draft; destructive verbs require a named confirmation; no auto-send on silence |
| Clipboard exfiltration | Dynamic `{{clipboard}}` macros are deferred; if added, a preview shows exactly what will be sent |
| Dependency license contamination | espeak-ng (GPL-3.0) is an external prerequisite, never bundled into the MIT installer; CC-BY weights carry attribution |

The app has no account system, no telemetry, and no cloud dependency. Provider credentials stay in each runtime's own store.

## 17. Performance and reliability

| Metric | Target |
| --- | --- |
| Snapshot command (cached mutex read) | < 5 ms |
| UI frame during scrolling | 60 fps at 10k rows (list is small today; virtualization at ~100 sessions) |
| State write | < 10 ms |
| Poll intervals | Hermes 2 s, Codex 3 s |
| Memory (idle) | < 150 MB working set |
| Startup to first board | < 3 s with both runtimes running |
| Failure isolation | One family down leaves the other fully functional |

The shell must survive WebView reloads: pollers and state are in Rust, not in the webview.

## 18. Testing and verification

| Layer | What it proves |
| --- | --- |
| `tests/hermes_fake_gateway.rs` | Read path method list excludes `session.resume`; both subprotocols; send path is a separate connection doing capabilities → resume → submit |
| `tests/codex_client.rs` | Thread listing, status inference, item normalization, legacy fallback, queue receipt |
| `app/src-tauri` tests | Late transcript rejection after selection change; settings validation/round-trip |
| Live proofs | Hermes ACK in 4 s; Codex ACK in 6 s; UI fan-out queued for both; queued text verified via `thread/queue/list` |
| UI verification | 420 × 640 board, title, migration, Coordinator persistence across restart |
| Planned v0.2 | STT transcript matches a recorded phrase; TTS WAV plays; toggle stops/transcribes; barge-in stops audio |
| Planned v0.3 | Bridge tool calls from a live Hermes and a live Codex session; rate limit; audit entries |

Every stage's definition of done includes `cargo test` (core and app), `pnpm build`, `pnpm tauri build --debug --no-bundle`, and a live proof recorded in the repository.

## 19. Build, release, operations

- **Toolchain:** Windows 10/11, Rust stable (MSVC), Node 24+, pnpm 11+, Tauri 2, WebView2.
- **Build:** `cargo test`; `cd app && pnpm install && pnpm build`; `pnpm tauri build --debug --no-bundle`.
- **Install:** none yet; source build only. A signed installer is a v1.0 criterion.
- **Logs:** stderr for family errors and state problems; no remote logging.
- **Config:** one state file; no environment variables required for the shipped app.
- **CSP:** currently unset; tighten before distributing a packaged build.

## 20. Risks

| Risk | Likelihood | Impact | Mitigation |
| --- | --- | --- | --- |
| Codex protocol drift (app-server methods) | Medium | Transcript/send breaks for one family | Adapter isolation, fake server, version pin, error banner |
| Hermes ticket semantics change | Low | Send fails | Single-use assumption documented; fresh attach per send; 403 test |
| MCP bridge prompt injection | Medium | Destructive send | Confirm class, rate limits, audit, no auto-approve |
| espeak-ng licensing | High for distribution | MIT story weakened | External prerequisite or Pocket TTS; never bundle |
| Speech latency/quality | Medium | Voice loop feels slow | Streaming TTS, VAD, benchmark budgets |
| Scope creep into an IDE | High | Product loses focus | Non-goals in §3.2; every feature must cut supervision time |
| Two agents editing one repo (meta-risk) | Medium | Merge conflicts | Branch discipline and explicit lane ownership |

## 21. Open questions (for review)

| ID | Question | Owner | Blocking? |
| --- | --- | --- | --- |
| Q1 | Transcript reading direction: newest-first everywhere, or chronological? Legacy Codex is currently oldest-first while normal Codex and Hermes are newest-first. | Product | No, but fix before v0.2 |
| Q2 | Should the Coordinator briefing be a persistent strip for the marked session, or only visible when that session is selected? | Product | No |
| Q3 | MCP transport: stdio shim (recommended) vs embedded HTTP endpoint; and should the shim launch the app when it is closed? | Engineering | Yes, before v0.3 |
| Q4 | Caller attribution: accept best-effort `caller` field, or introduce per-session bridge tokens? | Security | Yes, before v0.3 |
| Q5 | TTS packaging: external eSpeak NG prerequisite (recommended), Python sidecar, or switch to Pocket TTS? | Product/Engineering | Yes, before v0.2 |
| Q6 | Hermes `session.create`: which client identity and folder/model parameters are permitted for an attach-scoped caller? | Engineering | Yes, before v0.4 |
| Q7 | On corrupt `state.json`, preserve it as `.bad` or silently default? | Engineering | No |
| Q8 | Audit log: metadata only, or opt-in message bodies? Retention? | Product/Security | No |
| Q9 | Confirmation thresholds: > 2 targets for broadcast? Which verbs count as destructive? | Product | Yes, before v0.3 |
| Q10 | Is Windows-only acceptable through v1.0? | Product | No |

## 22. Acceptance criteria

### v0.1 (met)

- [x] Both families appear on one board with family, status, age, count.
- [x] Selecting a session mirrors a 40-row tail; the read path never resumes.
- [x] One target and up to 8 targets receive independent sends with per-target receipts.
- [x] Failed targets keep the draft and can be retried alone.
- [x] Any Hermes or Codex session can be marked Coordinator; the mark persists across restart.
- [x] Five prompt slots save, load, edit, clear, and respond to `Alt+1..5`.
- [x] Settings live in `%APPDATA%\agent-control\state.json`; legacy WebView entries migrate.
- [x] `cargo test` (core and app), `pnpm build`, and the debug Tauri build pass.

### v1.0 (target)

- [ ] Local toggle push-to-talk transcribes an utterance and inserts editable text; starting to talk cuts TTS.
- [ ] Coordinator brief is spoken in the KittenTTS voice at an acceptable latency.
- [ ] MCP bridge exposes the five tools; a live Hermes and a live Codex session can call them.
- [ ] Destructive and broadcast actions require a named confirmation; every routed action is audited.
- [ ] Session lifecycle and aliases work for both families where the transport permits.
- [ ] Delta bus produces zero scheduled model calls while the board is quiet.
- [ ] Signed installer, CSP set, and an upgrade path that preserves `state.json`.

## 23. Glossary

| Term | Meaning |
| --- | --- |
| **Session / thread** | A Hermes session or a Codex thread; the unit shown on the board |
| **Family** | Hermes or Codex |
| **Tail** | The last 40 transcript rows, read for display |
| **Fan-out** | The same text sent to several targets as independent messages |
| **Receipt** | The runtime's admission acknowledgement for one send |
| **Coordinator** | The user-designated session that will brief and route by voice |
| **Bridge** | The planned MCP surface that lets sessions call the app |
| **Delta bus** | The planned observable-change detector that wakes the Coordinator |
| **Capsule** | A compact handoff document used to seed a fresh session |

## Appendix A — Verified evidence (2026-12-13)

- Hermes read: 6 live sessions listed; transcript rows read; zero writes; read path never resumed.
- Hermes send: disposable session received `ACK-HC-HERMES-7b31` in 4 s; receipt queued.
- Codex send: disposable thread received `ACK-HC-CODEX-7b31` in 6 s; queued text verified through `thread/queue/list`.
- UI fan-out: one Hermes and one Codex target, both chips `queued`; Hermes transcript showed `ACK-HC-UI-7b31`.
- Density: 420 × 640 shows 7–8 session rows plus the transcript, at 28 px per row.
- State: `state.json` created with the migrated prompt; Coordinator set through the UI wrote `hermes:<id>`; a full restart retained the mark.
- KittenTTS: `kitten-tts-rs` 0.2.2 compiled on Windows in 4 m 02 s; model and 8 voices loaded; synthesis failed without espeak-ng.
- Handy: source confirms STT-only (Whisper via `transcribe-cpp`, Parakeet via `transcribe-rs`), pasting into the focused window.

## Appendix B — Licensing matrix

| Component | Role | License | Notes |
| --- | --- | --- | --- |
| Agent Control | App | MIT | Repository license |
| Tauri / React / lucide | Shell, UI, icons | MIT / Apache-2.0 / ISC | Permissive |
| `transcribe-rs` | STT runtime | MIT | Handy's engine, 0.3.x |
| Parakeet TDT 0.6B v3 | STT weights | CC-BY-4.0 | Attribution required |
| Silero VAD | Endpointing | MIT | ~2 MB |
| KittenTTS Nano 0.8 int8 | TTS weights | Apache-2.0 | 25 MB |
| `kitten-tts-rs` | TTS runtime | Apache-2.0 | Requires espeak-ng |
| espeak-ng | Phonemizer | GPL-3.0 | External prerequisite; do not bundle |
| Pocket TTS | TTS alternative | MIT repo / CC-BY-4.0 weights / Rust crate MIT OR Apache-2.0 | No espeak; audition |
| Kokoro-82M | TTS alternative | Apache-2.0 weights | `kokorox` is GPL-3.0; `kokoro-en` defaults to espeak |
| sherpa-onnx | Alternative runtime | Apache-2.0 | 2.x removed bundled espeak |

## Appendix C — Decision register

| ID | Decision | Date | State |
| --- | --- | --- | --- |
| D1 | Product name is Agent Control; repo `prophetto1/agent-control`, MIT | 2026-12-13 | Locked |
| D2 | Tauri 2 + React 19 + Rust core; one cached board | 2026-12-13 | Locked |
| D3 | Read paths never resume a Hermes session; one read connection per family | 2026-12-13 | Locked |
| D4 | Hermes ticket is single-use; fresh attach per connection | 2026-12-13 | Locked |
| D5 | Codex status is inferred and rendered with `~` | 2026-12-13 | Locked |
| D6 | Fan-out is N independent sends with per-target receipts | 2026-12-13 | Locked |
| D7 | Any session can be Coordinator; one at a time | 2026-12-13 | Locked |
| D8 | Push-to-talk is a toggle (press to start, press to stop), not a hold | 2026-12-13 | Locked |
| D9 | State lives in `%APPDATA%\agent-control\state.json` | 2026-12-13 | Implemented |
| D10 | STT is `transcribe-rs` + Parakeet 0.6B v3 | 2026-12-13 | Selected |
| D11 | TTS is KittenTTS Nano 0.8 int8 | 2026-12-13 | Selected |
| D12 | espeak-ng is an external prerequisite, never bundled | 2026-12-13 | Proposed |
| D13 | MCP bridge is a stdio shim over a loopback token API | 2026-12-13 | Proposed |
| D14 | Lifecycle and handoff follow the bridge | 2026-12-13 | Proposed |

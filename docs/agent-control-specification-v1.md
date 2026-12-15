# Agent Control — Technical Specification

| | |
| --- | --- |
| **Document** | Agent Control technical specification |
| **Version** | 1.0 — revised after review and owner amendment (correction pass and 16:15 amendment 2026-12-14; no version 2) |
| **Date** | 2026-12-13; revised 2026-12-14 (America/Phoenix) |
| **Owner** | Jon (prophetto1) |
| **Author** | Hermes Agent |
| **Reviewer** | Independent review: Hermes Agent (review session), 2026-12-14, `docs/2026-12-14-agent-control-specification-v1-review.md`; Codex (Kodak session) re-review pending |
| **Owner amendment** | 2026-12-14 16:15 Phoenix — `C:/Work/LIBRARY/projects/agent-control/decisions/2026-12-14-agent-control-review-decisions-v1.md#december-14-governing-amendment` (supersedes the earlier C3/C4 decisions; specifies C1/C5/S18 follow-ups) |
| **Repository** | https://github.com/prophetto1/agent-control (MIT) |
| **Status** | Reviewed draft. **Implemented** means shipped and reconciled with code and tests at the correction pass; **Planned** means design commitment, not shipped; **Open defect** means current behaviour differs and is tracked in Appendix E. All 41 review findings are dispositioned in Appendix E, and the 2026-12-14 16:15 owner amendment is incorporated in this revision. C5 hardening and S18 are separate follow-up commits after publication `2ca38d2` and remain pending. |

---

## 1. Summary

Agent Control is a Windows desktop companion for developers who run several AI coding agents at once. It puts live **Hermes Agent** sessions and **OpenAI Codex** threads on one 420 × 640 board, mirrors the selected transcript without disturbing the session, and sends the next instruction through each runtime's own protocol — to one agent, or to several separately, with a per-target receipt.

The product is deliberately a **view and a remote control**, not an orchestrator. The runtimes remain the source of truth; Agent Control never owns a transcript, schedules a turn, or decides what an agent should do next. If Agent Control crashes, every session keeps running.

The long-term shape adds a user-designated **Coordinator** session (Hermes or Codex) that can brief the user aloud, a local speech loop (Parakeet STT, KittenTTS), and an MCP bridge so any session can call the board as tools. Those are planned; this document fixes their contracts before they are built. The v0.1 surface is implemented and is reconciled with the code in this revision; the independent review of 2026-12-14 and its resolution are recorded in Appendix E.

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
| G1 | See all active Hermes sessions and the 30 most recently updated Codex threads in one window | 100 % of rows returned by each runtime appear within one poll interval. Hermes: sessions returned by `session.active_list`. Codex: stored threads sorted by `updatedAt` descending, maximum 30 (`thread/list { limit: 30, sortDirection: "desc" }`; `nextCursor` is not read — S2, M14) |
| G2 | Read a transcript tail without changing the session | Read paths issue no `session.resume` and no turn. Hermes: asserted by `tests/hermes_fake_gateway.rs`. Codex: read path uses read methods only; a method-log assertion is still required (S15, §18) |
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
| "Which agent needs me?" | Scan tabs and scrollback | One board with status, age, message count where the runtime supplies it, family |
| "What did it just say?" | Click the tab and scroll | Selected transcript tail, no viewer attach |
| "Send this to three agents" | Copy/paste three times | Tick targets, one composer, per-target receipts |
| "Keep one agent in view" | Pin a terminal | Coordinator mark plus briefing preview |
| "Reuse a standing instruction" | Retype or keep a notes file | Five-slot prompt shelf with `Alt+1..5` |
| "Hear the state while working" | Read the board | *Planned:* spoken Coordinator brief and toggle push-to-talk |

## 5. Scope and release stages

| Stage | Contents | State |
| --- | --- | --- |
| **v0.1** | Board, transcript tail, fan-out, receipts, Coordinator mark/preview, prompt shelf, native settings, 420 px density | **Implemented** (exceptions in §22) |
| **v0.2** | Local speech: toggle push-to-talk, Parakeet STT, KittenTTS playback, barge-in, and the app-composed spoken Coordinator brief (`§10.2`; **no MCP bridge required**) | Planned |
| **v0.3** | MCP bridge: `ac-mcp` stdio shim plus `ac_list`, `ac_read`, `ac_send`, `ac_send_many`, `ac_notify`; revocable per-session tokens; owner-authorized reads; human confirmation for every free-text send; **zero auto-send grants in v0.3** (named-action grants only where needed); audit; rate limits. The bridge **replaces** the v0.2 digest read path | Planned |
| **v0.4** | Session lifecycle as defined by the capability matrix (`§14.1`), aliases | Planned |
| **v1.0** | Delta bus (Mute/Digest/Interrupt), standing orders, handoff capsule, installer, signed release | Planned |

**Stage dependencies**

| Capability | Stage | Depends on | Notes |
| --- | --- | --- | --- |
| Board, read, send, receipts, Coordinator mark, shelf, settings | v0.1 | Hermes gateway attach; Codex app-server and queue CLI | Implemented |
| Toggle push-to-talk, STT, TTS, barge-in | v0.2 | Local models; Q5 TTS packaging; playback engine selection | Independent of the bridge |
| Spoken Coordinator brief | v0.2 | `§10.2` app-composed digest contract | The app sends one prompt; the Coordinator does not call the bridge |
| MCP bridge tools | v0.3 | `ac-mcp` stdio shim, loopback bearer token, revocable per-session tokens, owner-authorized read scope, confirmation tokens | Replaces the v0.2 digest; see D17–D21 and D24 (16:15 amendment) |
| Lifecycle verbs and aliases | v0.4 | Capability matrix (`§14.1`); Q6 for Hermes create; state v2 for aliases | Codex create/archive; Hermes create pending Q6 |
| Delta bus, squelch, standing orders | v1.0 | Watched-session tail observation (`§15.1`); bridge; state v2 | No scheduled model calls while quiet |
| Handoff capsule | v1.0 | Bridge primitives; create/archive where the matrix permits | Source archive is not available for Hermes |

The bridge is **not** a prerequisite for v0.2 speech. Each stage must keep the invariants in §7 and the acceptance criteria in §22 green.

## 6. Architecture

### 6.1 Process and trust boundaries

```text
WebView2 (React board)
   │  Tauri invoke: snapshot / select_session / send_message /
   │                 get_app_state / set_app_state / set_always_on_top
   ▼
Rust shell (cached board · pollers · settings · tray)
   │  hc-core  (internal crate name; the user-facing bridge is ac-mcp)
   ├── Hermes Gateway ◀── WebSocket ── gateway.ready → session.active_list → session.transcript
   │                                   (send: fresh attach → client.capabilities → session.resume → prompt.submit)
   ├── codex app-server ◀── JSON-RPC over stdio ── thread/list → thread/items/list
   └── codex CLI ◀── queue ── codex queue --thread <id> --message <text>
   │
   └── state.json  (%APPDATA%\agent-control\state.json via Tauri path resolver; fail closed)

Planned v0.3: Hermes / Codex session ── MCP ──▶ ac-mcp stdio shim ── 127.0.0.1 + bearer token ──▶ Rust shell
```

Boundaries:

- The **webview** can only call the commands registered in the Tauri handler. It never opens a socket or spawns a process.
- The **Rust shell** owns polling, the cached snapshot, the settings file, and (planned) the bridge endpoint.
- **`hc-core`** owns the transport protocols and the normalized model. It has no Tauri dependency and no UI. The crate name is historical (S8/D21); all user-facing bridge names are `ac-`.
- **Runtimes** own session state, approval policy, credentials, and history.

### 6.2 Crates and responsibilities

| Path | Responsibility |
| --- | --- |
| `crates/hc-core/src/model.rs` | `Family`, `SessionStatus`, `StatusSource`, `SessionRow`, `TranscriptRow`, `Receipt`, `ReceiptStatus` |
| `crates/hc-core/src/hermes.rs` | Hermes Gateway WebSocket adapter: bounded attach, read, send |
| `crates/hc-core/src/codex.rs` | Codex App Server adapter and `codex queue` send path |
| `crates/hc-core/src/bin/fake_app_server.rs` | Test-only App Server for the Codex suite |
| `crates/hc-core/src/bin/fake_slow_cli.rs` | Test-only hung attach CLI for the timeout test (C7) |
| `crates/hc-core/tests/` | Fake gateway, fake App Server, and attach-timeout suites |
| `app/src/Board.tsx` | Board, transcript, composer, fan-out, shelf, Coordinator UI |
| `app/src/useAppState.ts` | Native state seam, validation, migration, WebView fallback |
| `app/src-tauri/src/lib.rs` | Pollers, cached snapshot, Tauri commands, tray, hotkey, state file load validation and quarantine |

### 6.3 Data flow

1. The shell spawns two pollers at startup (`hermes_loop`, `codex_loop`).
2. Each poller keeps one long-lived read connection per family and refreshes its row set on a timer (Hermes 2 s, Codex 3 s).
3. Only the **selected** session's 40-row transcript tail and latest assistant reply are read and stored in the snapshot. Unselected sessions carry row metadata only — no tail, no per-row events (this is the baseline that constrains the delta bus; C2).
4. The webview polls `snapshot` (invoke, mutex read) every 1.5 s and renders the cached data.
5. A send is a separate, short-lived operation per target: Hermes mints a fresh attach (bounded by 30 s); Codex invokes the queue CLI.
6. Settings are read once at startup and written on each change through `get_app_state` / `set_app_state`.
7. There are no periodic model calls and no bridge in v0.1.

### 6.4 Runtime isolation

A failure in one family must not affect the other. Each poller catches its own errors into `hermes_error` / `codex_error`, shows them in the UI banner, and retries after a **fixed 5 s delay** (there is no exponential backoff today — S13). `hermes gateway attach` is bounded by a **30 s timeout**; the child is killed on timeout and the call returns `Error::Timeout("hermes gateway attach")` (C7/D16). Codex App Server JSON-RPC calls have a 20 s RPC timeout; an explicit spawn/initialize process watchdog is still required before v0.2 (C7 follow-up, §18).

## 7. Transport contracts

### 7.1 Hermes Gateway (implemented)

**Attach**

```
hermes gateway attach --json
→ { "url": "ws://127.0.0.1:<port>/...", "ticket": "<single-use>" }
```

The CLI call is bounded by **30 s** (`ATTACH_TIMEOUT`). On timeout the child is killed (`kill_on_drop`) and the call returns `Error::Timeout("hermes gateway attach")`. The error surfaces in the family banner on the read poller and as a failed receipt on the send path (C7/D16, test `tests/hermes_attach_timeout.rs`).

The ticket authorizes exactly **one** WebSocket connection. It is a credential: never logged, never stored in a row, never sent to the webview.

**Read path**

One long-lived connection with both subprotocols offered by the CLI. Method order:

```
gateway.ready
session.active_list
session.transcript { session_id, limit: 40, order: "latest" }
```

**The read path MUST NOT call `session.resume`.** Resuming attaches a viewer and changes session state; a status board must be invisible to the work it observes. The same read connection may carry `session.transcript` for a session being watched by an active Coordinator brief (v0.2) or the delta bus (v1.0); this is still a read and does not resume.

**Send path**

A fresh attach, then a short-lived connection:

```
client.capabilities { server_requests: true }
session.resume { session_id }
prompt.submit { session_id, submission_id, text }
```

`submission_id` is a fresh UUID generated per send and sent to the gateway for idempotency/correlation (S6). The receipt is the admission id returned by `prompt.submit`.

Reusing the read connection's ticket fails with `HTTP 403`; this is why sends mint a fresh attach. The 403 was observed in live proof (Appendix A). The fake-gateway test asserts the fresh-connection method order; it does **not** assert a 403 (S13).

**Normalization**

- `row_id` becomes `key: "row:<id>"`.
- Status is authoritative: `working` / `idle` / `unknown`.

### 7.2 Codex App Server and queue CLI (implemented)

**Read path**

```
codex app-server            (stdio JSON-RPC)
initialize { clientInfo: { name: "agent-control", version }, capabilities: { experimentalApi: true } }
thread/list { limit: 30, sortDirection: "desc" }
thread/items/list { threadId, limit: 40, sortDirection: "desc" }
```

`thread/list` returns the 30 most recently updated stored threads; `nextCursor` is ignored and there is no pagination (S2). For Codex, "active" is not knowable outside the owning process; the board lists stored threads (M14).

The legacy fallback triggers **only** when `thread/items/list` returns `-32601` **with a message containing `not supported`**; any other `-32601` error is surfaced (M9). The fallback calls `thread/read { threadId, includeTurns: true }` and walks turns **oldest-first**; the rows are not reversed. See S4 and §9.4 for the direction defect.

**Send path (stored threads)**

```
codex queue --thread <id> --message <text>
```

Receipts are admission, not delivery. Known refusals:

- archived threads (`session … is archived`) — unarchive first;
- threads with no rollout (`no rollout found for thread id`).

**Owned threads (core capability)**

`thread/start` + `turn/start` for threads the app creates. `turn/interrupt` is an owned-thread method only (it interrupts a turn in a thread this app-server instance owns); it is not a general stop for a thread owned by another Codex process, and it is not exercised yet (C6, §14.1).

**Experimental queue method (not durable)**

`thread/queue/add` is implemented in `hc-core` (`CodexClient::queue_add`) and covered by `tests/codex_client.rs`. It is experimental and **not durable across app-server exit**: a queued submission did not survive the owning app-server exiting and `thread/items/list` stayed empty (`README.dev.md`). The board's send path does not use it; it is reserved for owned-thread experiments (S7).

**Item normalization**

- `userMessage` → `role: "user"`, `key: "item:<id>"`.
- `agentMessage` → `role: "assistant"`.
- `commandExecution` → `role: "tool"`, text `exec: <command>` (M6).
- Empty rows of every role are dropped; empty `reasoning` summaries are the common case (M10).
- `latest_assistant` is the first assistant row under `desc`, bounded by the 40-row tail (M7).
- Direction: `thread/items/list` is newest-first; the legacy `thread/read` fallback is oldest-first and is not reversed (S4).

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

**Availability by family**

| Field | Hermes | Codex |
| --- | --- | --- |
| `title` | yes (gateway title) | yes (`name`) |
| `status` | authoritative (`working` / `idle` / `unknown`) | inferred (loaded status or `updatedAt`; `status_source: inferred`) |
| `model` | yes | yes |
| `last_active` | yes | yes (`updatedAt`, epoch **seconds**) |
| `message_count` | yes | **always `None`** (no count in `thread/list`; `turns` is empty for stored threads) |
| `cwd` | **always `None`** | yes |
| transcript | selected 40-row tail; read-only | selected 40-row tail; read-only; legacy fallback oldest-first |
| `latest_assistant` | within the 40-row tail | within the 40-row tail |

The UI renders `message_count` only when it is non-null and shows `cwd` in the tooltip only where available. Adding a runtime means adding an adapter and extending this matrix, not a second UI.

### 7.4 Status provenance

| Family | Source | UI |
| --- | --- | --- |
| Hermes | Gateway `working` / `idle` / `unknown` | Solid dot; `status_source: authoritative` |
| Codex | If a loaded thread reports `status.type` `idle` → Idle or `active` → Working; otherwise `updatedAt` within 90 s → Working, older → Idle, missing → Unknown. `updatedAt` is epoch seconds (live probe 2026-12-14) | `~` prefix; `status_source: inferred` always |

A fresh App Server reports every stored thread `notLoaded`, with `turns: []`; only the owning process knows whether a turn is running. Even when a loaded status is present, the app MUST NOT label Codex status as live (S16).

### 7.5 Error taxonomy

| Class | Example | Handling |
| --- | --- | --- |
| Transport down | Gateway unreachable, app-server exit | Family error banner; fixed 5 s retry; other family unaffected (S13) |
| CLI hang | `hermes gateway attach` never returns | 30 s timeout; child killed; `Error::Timeout` into banner or failed receipt (C7/D16) |
| Process watchdog | Codex app-server spawn/initialize hangs | 20 s RPC timeout today; explicit process lifecycle watchdog required before v0.2 (C7 follow-up) |
| Protocol refusal | `-32601` with message containing `not supported` on `thread/items/list` | Legacy fallback; other `-32601` errors surface (M9) |
| Credential refused | `HTTP 403` on send | Failed receipt; mint a fresh attach on retry; live proof, not a test (S13) |
| Target refused | Archived thread, no rollout | Failed receipt with the runtime's message |
| Partial fan-out | 1 of 3 targets failed | Keep draft and failed targets selected; retry reaches only failures |
| Settings unreadable | Invalid `state.json` | Quarantine as `.bad` and return defaults (C5, §8.1) |

## 8. Persistence and state

### 8.1 `state.json` v1 (implemented)

Path: `%APPDATA%\agent-control\state.json`, resolved as `app.path().data_dir()?.join("agent-control")` (D22/16:15 amendment). If resolution fails, the app fails closed: settings are unavailable with a visible error and no state is written to the process working directory. The current v0.1 code still reads `APPDATA` and falls back to `.` when it is unset; S18 is a separate follow-up commit after `2ca38d2` (implementation pending, Appendix E).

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

- `version` MUST be `1`. On load the file is parsed **and validated** with the same rules as on write. Unknown versions and malformed settings are invalid (C5).
- A readable-but-invalid file is **quarantined**: renamed to `state.json.bad`; if that exists, to `state.json.bad.<epoch-seconds>` with a numeric suffix so an earlier forensic copy is never overwritten. On successful quarantine, defaults are returned and the path is logged to stderr (C5/D15).
- **Quarantine failure (C5/16:15 amendment):** if the quarantine rename cannot be performed, the app MUST show the settings path and the error, MUST block all settings writes so a later save cannot overwrite the original file, and MUST offer an explicit **Retry** action that re-checks the file and attempts the quarantine again. Only a successful quarantine preserves the original and lets the app load defaults. The correction pass at `2ca38d2` logs the error but still returns defaults; this hardening is a separate follow-up commit with targeted tests.
- A missing file, or a file that cannot be read at all, falls back to defaults; the settings UI initializes usable in both cases.
- `coordinator` MUST be `hermes:<id>` or `codex:<id>`, or `null`.
- Prompt ids are 1–128 **UTF-8 bytes** (M4); text ≤ 8 KiB; at most 64 slots; `families` ⊆ {`hermes`,`codex`}.
- Reads and writes are serialized behind a mutex.
- **Write path:** write pretty JSON to `state.json.tmp` in the same directory, then a single `fs::rename(tmp, path)` replaces the target. On Windows `std::fs::rename` uses `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` and replaces an existing destination; this was verified by probe on 2026-12-14 (Appendix A).
- **Durability limitation (S1/D23):** there is no `fsync` of the temp file before the rename, so a power loss can lose the newly written bytes after the name switch. "Replace" is accurate; "crash-atomic" is not claimed.
- **Fallback window (S1):** if the first rename fails (for example, another handle is open), the current code removes `state.json` and retries the rename, leaving a window in which no state file exists. A crash in that window loses the prompts and Coordinator and the next launch defaults. Accepted limitation for v0.1; the planned fix is `fsync` of the temp file before the replace plus preserving/restoring `state.json.bak` instead of remove-first (v0.2 hardening).
- Q7 resolved 2026-12-14: preserve the bad file as `.bad` / timestamped copy (C5, D15).

### 8.2 Migration (WebView hook)

On first run the webview hook:

1. calls `get_app_state`;
2. if native state is empty and the prototype's WebView keys exist, writes them through `set_app_state`;
3. records `ac.appState.migrated`;
4. falls back to WebView storage only when the Tauri command is unavailable (browser build).

Native state initialization is always a valid v1 object: a missing, unreadable, or successfully quarantined file yields validated defaults, so the hook no longer receives an invalid object and does not throw (C5). If quarantine fails, the hook receives an error state carrying the settings path and error, the settings controls are disabled with writes blocked, and an explicit **Retry** action is offered (C5/16:15 amendment). A transport-level failure of `get_app_state` itself still leaves the settings controls disabled with the error banner for that session.

**WebView profile retention (M11):** the product identifier is `com.jonwc.agentcontrol`, but `tauri.conf.json` sets `appDirectoriesOverride.localData` to `%LOCALAPPDATA%\com.jonwc.hermescontrol` so the existing WebView profile (window state, legacy prompts) survives the rename. This is a deliberate migration aid; revisit before v1.0.

### 8.3 Future: audit log

Planned alongside the MCP bridge: `%APPDATA%\agent-control\audit.jsonl`, append-only, one record per send or routed action:

```json
{"at":"2026-12-13T23:40:12Z","actor":"bridge","caller":"coordinator","token_id":"tok-…","tool":"ac_send","family":"hermes","id":"local-…","chars":42,"reason":"ask for status","advisory_class":"none","result":"queued","submission_id":"…"}
```

No ticket and no message body by default; `reason` and the advisory class are always recorded. A `--log-bodies` opt-in is an open question (Q8).

## 9. User interface specification

### 9.1 Window

- Default 420 × 640; minimum 320 × 480; resizable; remembers position and size.
- Tray-resident; close hides; quit only from the tray menu.
- Always-on-top toggle in the header. Known defect S17: `set_always_on_top` returns the requested value even if the platform call fails, and the button flips unconditionally. Required: return `Result` and flip state only on success, or show a banner.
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
| Palette | paper `#fbf8f2`, ink `#23201a`, line `#ddd4c5`, accent `#8a5a2b`, working `#3f7d4a` |
| Icons | lucide-react, 9–13 px |

### 9.3 Session list

Row anatomy: checkbox (13 px) · status dot (6 px) · family icon · Coordinator mark · title (ellipsized) · age and message count **where present** (9 px, tabular). Codex rows have no message count and omit it (S3/S19).

- Sort: last activity desc.
- Filters: `All` / `H` / `C`; counts in the tab labels.
- Tooltip: full title, model, working directory **where available** (Hermes has no `cwd`).
- Selected row: accent background. Ticked row: accent title plus checked box.

### 9.4 Transcript

- 40-row tail of the selected session; Hermes `order: "latest"` and Codex `thread/items/list` `sortDirection: "desc"` are newest-first.
- **Legacy Codex defect (S4):** threads that take the `thread/read` fallback return rows **oldest-first** and the adapter does not reverse them, so an old thread reads in the opposite order from a new one. Q1 is therefore a current defect, not only a product preference; the adapter must normalize direction (and a test must cover it) before v0.2.
- Role icon column (user / assistant / tool / reasoning); no role text labels.
- Tool and reasoning rows use a mono 9.5 px face and clamp to two lines with the full text in the tooltip.
- **Empty state defect (S14):** the board renders "Loading…" whenever a session is selected and the transcript array is empty. There is no fetch-complete flag, so a session with zero rows shows "Loading…" indefinitely. Required: distinguish `loading` from `loaded-empty` and show a real empty state (Q16).
- Q1 remains open on the direction preference; the inconsistency itself is scheduled to be fixed before v0.2.

### 9.5 Composer, fan-out, receipts

- Enter sends; Shift+Enter inserts a newline.
- With no checkboxes ticked, the target is the selected session.
- With checkboxes ticked, the target set is the ticked rows (max 8); the selected row is ignored.
- Each target receives an independent `send_message` invocation; results render as chips (`queued` / `failed`) with the target title and error text.
- Receipt data (`Receipt`, `SendOutcome`) carries `submission_id`; the chip does **not** display it today (S5). Showing it in a tooltip is optional future work, not an implemented claim.
- If any target fails, the draft and the failed targets remain; a retry reaches only failures.
- The mic control is a disabled placeholder until v0.2.

### 9.6 Coordinator

- Any Hermes or Codex session can be marked; one at a time.
- Control: radio icon in the selected-session header; mark appears on the row.
- Persisted through the state seam.
- Briefing strip: the latest assistant reply of the selected session when it is the Coordinator; otherwise hidden. The reply is read from the 40-row tail, so an older reply outside the tail is not shown (M7).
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

Rows expose `role="option"` with `aria-selected`; the transcript is `aria-live="polite"`; icon-only buttons carry `aria-label`, **except** the header pin button, which currently has `title` and `aria-pressed` only (M2; add `aria-label` or soften the claim); the settings banner is `role="status"`.

## 10. Coordinator specification

### 10.1 Current (implemented)

A persisted designation (`hermes:<id>` or `codex:<id>`) plus a read-only preview of the selected Coordinator's latest assistant reply. It does not send, schedule, or speak.

### 10.2 Planned (v0.2–v0.3)

The Coordinator is the voice persona and summarizer, not a second source of truth. The app remains the transport and state owner; the Coordinator never becomes the only place state lives. The read path differs by stage:

**v0.2 — app-composed brief (no bridge; C1 option (b), S10, D17)**

- v0.2 has **no** MCP bridge. A "Brief me" action composes a bounded digest from the cached board and sends it to the Coordinator as **one prompt** through the normal send path (`prompt.submit` for Hermes, `codex queue` for stored Codex threads).
- The digest contains metadata only (no transcript bodies): a header with a timestamp for the cached board snapshot, the request id, an instruction, and up to 40 rows (one line each: family, short id, title truncated to 80 chars, status, age, `message_count` where supplied). Total is bounded by the 8 KiB send limit.
- **Request id and marker.** Every request mints a UUID and includes `[ac-brief:<uuid>]` in the prompt with the instruction: "Reply with a spoken brief of at most 120 words and begin your reply with `[ac-brief:<uuid>]`."
- **Correlation contract (Q11 resolved; 16:15 amendment):**
  1. Before sending, the app records the selected Coordinator session and its current tail baseline (row keys) and, for Hermes, `message_count`. The request is bound to that Coordinator session.
  2. While the request is in flight, the shell reads that Coordinator's 40-row tail on each poll even when the Coordinator is not the selected session (read-only; Hermes `session.transcript` does not resume; Codex `thread/items/list` or the legacy `thread/read`).
  3. A reply is accepted and played only if it comes from the selected Coordinator session, is a **new assistant row** after the baseline, **and** its text begins with `[ac-brief:<uuid>]` matching both the outstanding request ID and that Coordinator. The first match wins; later rows are ignored for this request. A reply from another session is ignored and never played.
  4. There is **no fallback to unmarked rows**. An unrelated assistant message is never spoken as the brief.
  5. The marker is stripped before playback; the remainder is spoken.
- **Busy state.** One brief at a time. A second "Brief me" while one is in flight returns Busy. If the Coordinator is Hermes and its authoritative status is `working`, return Busy without sending. If the Coordinator is Codex and its inferred status is `~working`, the send is allowed (it may queue) and the UI labels it "possibly busy"; correlation still requires the marker. Unknown status is allowed.
- **Timeout.** 60 s from send. On timeout the result is No reply: nothing is spoken, the app stops watching, and the prompt remains in the Coordinator's transcript.
- **No reply.** If the Coordinator answers without the marker, ignores the instruction, or the timeout expires, the state is No reply and no audio plays.

**v0.3 — bridge replacement (C1)**

- With the MCP bridge (`§13`), the Coordinator reads board state on demand through `ac_list` and `ac_read`; the app does not push periodic sweeps.
- The v0.2 digest is **removed**, not kept as a second path. The "Brief me" wake prompt then carries only the request id/instruction; correlation, marker, timeout, and busy rules are unchanged.
- Every Coordinator-initiated send is a tool call with a scope class, the confirmation policy, a receipt, and an audit entry.

## 11. Fan-out and receipts

- Fan-out is N independent sends, never a group thread.
- Max 8 targets per action.
- Receipts are per target; each carries `submission_id` in the data model. The board chip shows the target title, `queued` / `failed`, and the error text; it does not currently show the submission id (S5).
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
- Phonemization requires **espeak-ng** (GPL-3.0). Verified: `kitten-tts-rs` 0.2.2 builds on Windows but fails at runtime with `Failed to run espeak-ng` when it is absent (Appendix A).
- Packaging options, in order of preference:

  1. **External prerequisite:** document/install eSpeak NG (winget `eSpeak-NG.eSpeak-NG`) and call `kitten-tts-rs`. The app remains MIT; the dependency is not bundled.
  2. **Python sidecar:** reuse Hermes's KittenTTS install (`espeakng-loader` brings its own library) and play the WAV in Rust. Keeps the voice, adds a Python runtime.
  3. **Pocket TTS** (Kyutai): MIT repo, CC-BY-4.0 weights, Rust crate MIT/Apache, streaming ~200 ms first chunk; no espeak. Different voice; requires an audition.

- Bundling espeak-ng inside an MIT installer is a GPL distribution obligation and is **not** approved.
- Kokoro weights are Apache-2.0, but `kokorox` is GPL-3.0 and `kokoro-en` defaults to an espeak feature; not a clean MIT path.
- Output: 24 kHz mono WAV; playback through the app so the app can duck and cut it.
- **Playback engine:** not yet selected. Candidates are `cpal` (Apache-2.0) / `rodio` (MIT); device lifecycle, hot-unplug, and barge-in fade are v0.2 design work (review checklist).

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

- **Locked (Q3/D20):** a small stdio MCP server (`ac-mcp`) proxies JSON-RPC to the running app over **HTTP on `127.0.0.1` with a bearer token**. No embedded MCP endpoint, no other network listener.
- The app generates a random 256-bit bearer token at startup and writes `%APPDATA%\agent-control\bridge.json` (user-scoped ACL) with `{ "port": <ephemeral>, "token": "...", "pid": <pid>, "started_at": "..." }`. The port is ephemeral on loopback; there is no fixed port. The token rotates on every app start and on demand; the shim re-reads the file after a 401.
- Health check: `GET /health` on the loopback port returns the app pid and protocol version (used by the shim to confirm the file is current).
- The shim maps each MCP tool call to one `POST /rpc` request with the bearer token, a JSON body, and a 15 s client timeout. Error schema is a JSON-RPC error `{ "code", "message", "data": { "retry_after"?: seconds } }`; error codes include invalid token (401), unknown tool, scope denied (403), confirmation required (409), rate limited (429), and internal error (500).
- **App closed:** the shim returns a clear error telling the user to open Agent Control. **No auto-launch in v0.3**; optional auto-launch may be added later (Q3 closed). The shim never starts a second app instance.
- Backpressure: the app accepts at most 32 queued bridge calls and serialises sends; excess calls fail with retry-after instead of buffering without bound. The stdio shim processes one call at a time.
- The bridge endpoint is never exposed beyond loopback; the token file is user-scoped and never logged.

### 13.2 Tool contract

| Tool | Input | Output | Class |
| --- | --- | --- | --- |
| `ac_list` | `family?`, `limit?` | only rows authorized for the caller: family, id, title, status, status_source, model, last_active, message_count | Scoped read; authorization-filtered |
| `ac_read` | `family`, `id`, `limit?` (≤ 100) | last ≤ 100 transcript rows + latest assistant, only for a session the caller is authorized to read (Coordinator: owner-authorized sessions; Worker: own transcript + explicitly shared summaries) | Scoped read |
| `ac_send` | `family`, `id`, `text`, `reason` (required) | receipt | **Always Confirm** in v0.3 (zero auto-send grants); named-action grants only where needed and fully bound |
| `ac_send_many` | `targets[]` (2–8), `text`, `reason` (required) | receipts[] | **Always Confirm**; every destination checked against caller scope |
| `ac_notify` | `text`, `level?` | ack | Scoped; allowed for Coordinator and Worker, denied for Unknown |

- `reason` is required on every bridge send (`ac_send`, `ac_send_many`): 1–500 characters, non-blank; missing or blank is denied.
- Text limit: 8 KiB per call.
- **Advisory classes (C3/D18):** Rust classifies every send text deterministically as an advisory label. The classes are shell/terminal invocation, git mutation (push/reset/rebase/merge/force), file deletion, package installation, credential/secret access or change, network publication/deploy, and oversize (> 4 KiB). The class is shown on the confirmation card and recorded in the audit entry. It is **advisory only**; it never authorizes or blocks a call (the gate is the confirmation policy below).
- **Scope:** every tool checks the caller's class and token scope (`§13.5`); `ac_list` returns only authorized rows, `ac_read` requires per-session authorization, and `ac_send_many` checks every destination against the caller's scope. Unknown or absent caller token is denied for every tool.
- Rate limits: 20 sends/minute and 120 reads/minute per app instance; excess returns a retry-after error.
- Every call writes an audit record (`§8.3`), including caller, token id, reason, advisory class, and result.

### 13.3 Risk classes and confirmation

- **Every free-text bridge send requires human confirmation (D18 as amended 16:15).** Neither `ac_send` nor `ac_send_many` executes without a visible confirmation card in the UI accepted by the human. There is no general auto-send path for arbitrary text.
- **v0.3 ships with zero auto-send grants.** Add named actions only where users need them. Each named-action grant fixes the caller token id, the exact target, the named action, the approved payload (stored as its SHA-256 digest), and an expiry. A grant is created or revoked only by a human UI action, stored in state v2 `bridgeGrants`; the bridge and the model cannot create a grant. Grants are revoked when the caller token rotates or is revoked, the target is archived or changes identity, or the expiry passes. `ac_send_many` is always human-confirmed.
- **Confirmation token:** issued by the app only after the user accepts a confirmation card. It is single-use and bound to the tool, the exact target(s), the caller token id, the SHA-256 of the exact text, and an expiry (120 s). The shim must present it; the app rejects a missing, mismatched, expired, or replayed token.
- **Confirmation card:** names the exact target(s), the tool, a preview of the exact text (scrollable, full text), the reason, and the advisory class(es). It never auto-executes on a timeout; expiry becomes Denied.
- **Idempotency:** a confirmation/request id makes a double "Go" a no-op; a replayed token against a different target is rejected.
- The latch lives in the app, not in the Coordinator's judgement (C3).

### 13.4 Registration

- Hermes: `mcp_servers.ac-mcp` in `%LOCALAPPDATA%\hermes\config.yaml` (stdio command/args).
- Codex: `[mcp_servers.ac-mcp]` in `~/.codex/config.toml` or `codex mcp add`.
- Registration is enabled only for sessions whose launch carries a per-session token (`§13.5`). MCP tools are discovered at session start; **running sessions do not see the bridge until restarted**. This is a documented limitation, not a bug.

### 13.5 Caller identity and read scope

- MCP carries no caller identity. The app mints **per-session tokens**; each token id is bound in app state to one `(family, session id, class)`. The shim presents its session token; a model-supplied `caller` field is ignored (C4/D19).
- **Enrollment requirement:** the v0.3 launch integration must inject the session token into the session's `ac-mcp` launch environment for both runtimes before the bridge is enabled for that session. A session with no token, an unknown token, or a token whose class cannot be determined is **Unknown** and is denied every tool. There is no shared-token fallback that grants access.
- The Coordinator class is granted only when the human marks that session Coordinator; other enrolled sessions are Worker; revoking the mark downgrades or denies on the next call. Per-session tokens are revocable; revocation denies subsequent calls immediately.
- **Owner-authorized read scope (C4/16:15 amendment):** `ac_list` shows only rows authorized for the caller; `ac_read` requires owner authorization for each session the Coordinator can read. Workers can read their own transcript and explicitly shared summaries, and can send only to their assigned destination. Each `ac_send_many` destination is checked against the caller's scope.

| Caller class | `ac_list` | `ac_read` | `ac_send` | `ac_send_many` | `ac_notify` |
| --- | --- | --- | --- | --- | --- |
| **Coordinator** | only rows authorized for the caller | only sessions the owner authorized the Coordinator to read | allowed by scope; every free-text send human-confirmed; zero auto-send in v0.3 | every destination checked; Confirm | allowed |
| **Worker** | own row + explicitly shared summaries only | own transcript + explicitly shared summaries | assigned destination only; human-confirmed | every destination must be assigned; Confirm | allowed |
| **Unknown / absent** | deny | deny | deny | deny | deny |

Q4 and Q12 are resolved by this section (D19 as amended by D24). The bridge read path is tail-only (`ac_read` limit ≤ 100, never full history).

## 14. Session lifecycle and handoff (planned, v0.4)

### 14.1 Capability matrix

| Verb | Hermes | Codex | Authority / status |
| --- | --- | --- | --- |
| **Create** | `session.create` exists in the installed gateway source; not exercised by this app; requires Q6 (client identity, folder/model parameters) | `thread/start` for a thread this app owns | Hermes: planned v0.4 pending Q6. Codex: owned thread only |
| **Resume** | `session.resume` is the viewer attach on the send path only; it is **not** a lifecycle resume. No stored-session start API is identified | Selecting/reading a stored thread (`thread/read`) is not a lifecycle resume | No lifecycle Resume verb in v0.4 until a runtime API exists |
| **Stop** | **Unavailable.** The app does not own the Hermes CLI process and must not terminate a terminal the user started | `turn/interrupt` only for a thread owned by this app-server instance; not a general stop for a thread owned by another Codex process | Requires proven process ownership; not offered for unowned sessions |
| **Compact** | Unavailable / undefined (no gateway method identified) | Unavailable / undefined (no runtime method identified) | No placeholder verb |
| **Archive** | Unavailable (no gateway method identified) | `codex archive` CLI, explicit confirmation required | Codex CLI only; Hermes unavailable |

- Every lifecycle verb is an explicit user action; no automatic lifecycle action; the bridge cannot invoke stop, delete, compact, or archive without human confirmation where the matrix permits the verb at all.
- Errors and refusals are surfaced verbatim; every lifecycle action is audited.
- v0.4 scope is limited to what this matrix supports: Codex create and archive; Hermes create if Q6 resolves; aliases. There is no "terminate the owning CLI process" verb.

### 14.2 Aliases

A per-session alias (`state.aliases`, schema v2; Appendix D) gives voice a stable target ("Release prep") instead of a 90-char title or a UUID. Aliases are user-set, 1–40 characters after trim, no control characters, unique case-insensitively; shown in the row tooltip and the briefing. A duplicate is rejected on write with a visible error; on load a duplicate entry is dropped with a warning rather than quarantining the whole file (Appendix D).

### 14.3 Handoff capsule

A workflow the Coordinator composes from primitives, not a single Rust verb:

1. read the source tail;
2. write a capsule: goal, decisions, files touched, exact blocker, next step;
3. create a session in the target family with the capsule as seed — only where the capability matrix permits Create;
4. archive the source — only where Archive is available (Codex CLI); a Hermes source is left unarchived and the result says so;
5. link parent and child in state (v2);
6. confirm aloud and in the audit log.

Failure and rollback: capsule validation failure aborts before any create or archive; a create failure leaves the source untouched; an archive failure leaves the source intact, records the link as pending, and notifies the user. Nothing is deleted automatically.

## 15. Delta bus and standing orders (planned, v1.0)

### 15.1 Observation contract

The current snapshot holds row sets plus the **selected** transcript only (`§6.3`). Codex rows always have `message_count: None`; stored Codex threads report `updatedAt` and no live status or per-row events. The bus therefore cannot observe all the edges the first draft listed. The v1.0 contract is explicit per family:

| Family | Observable from row list | Observable only with a watched tail | Not observable |
| --- | --- | --- | --- |
| Hermes | authoritative status transitions (`working` ↔ `idle`), `message_count` change, long silence while `working` | new assistant row, new tool row, error row for watched sessions (40-row `session.transcript`, read-only, no resume) | approval prompts |
| Codex | `updatedAt` recency only (never a state-transition edge) | new assistant/tool/error rows for watched stored threads (`thread/items/list` desc, or legacy `thread/read`) | status events for stored threads; approval prompts; message-count change (no count) |

**Watched sessions.** A session is watched when it is the selected session, the Coordinator, or one of up to 10 additional sessions whose squelch is Digest or Interrupt, chosen by most recent activity; cap 12 total. Mute sessions are never watched. When more eligible sessions exist than the cap, the least recently active are unwatched and the UI marks them "not watched". The final cap and policy are Q13.

**Snapshot extension.** The snapshot carries a `watch_tails` map (key → last 40 rows) for watched sessions only. The bus keeps a Rust ring buffer of 256 events per session (4096 global), dedupes by row key, and establishes a **baseline on the first successful tail read** (no events fire from the baseline). On poller reconnect it retains the last-seen keys and suppresses duplicates; on app restart the baseline resets. A quiet board produces zero model calls.

**Acceptance:** a quiet board produces zero model calls; one new assistant row in a selected Hermes session produces exactly one event; one new row in an unselected Codex thread is observed only through a watched tail poll (otherwise it is explicitly out of scope); no event is ever derived from `updatedAt` alone.

### 15.2 Squelch

Planned v1.0 only. Per-session mode: **Mute** / **Digest** / **Interrupt** (default Digest), stored in state v2 `squelch` (`Appendix D`). There is no squelch UI or state field in v0.1 (M15).

- Mute: no events surfaced; never watched.
- Digest: events accumulate in the Rust ring buffer for a user-requested brief.
- Interrupt: a matching edge wakes the Coordinator immediately (blocked approval, failing build, error). Waking uses the bridge and therefore requires v0.3+.

### 15.3 Standing orders

Three fixed templates before any rule DSL (planned v1.0):

1. on finish → pipe the diff summary to a named reviewer session;
2. on two consecutive failures → pause the session and chime;
3. on blocked → chime.

Rules are stored in state v2 `rules` (Appendix D), evaluated by the bus, executed through the bridge primitives, and audited. Default deny; every rule names its target and action; the bridge's confirmation policy still applies to any send a rule triggers.

## 16. Security and privacy

| Threat | Control |
| --- | --- |
| Hermes ticket leakage | Single-use; never logged, stored, or sent to the webview; fresh attach per connection; 30 s bounded mint |
| Prompt injection through the bridge | Every free-text bridge send requires human confirmation; v0.3 ships zero auto-send grants; named-action grants only where needed, each fixing caller + exact target + named action + approved payload digest + expiry; advisory Rust classes never gate; confirmation token bound to caller + target(s) + tool + text hash + expiry, single-use; required reason; revocable per-session tokens; rate limits; audit; no auto-approve (C3/C4, D18/D19/D24) |
| Bridge read scope abuse | `ac_list` only authorized rows; `ac_read` requires owner authorization per session; Coordinator reads only owner-authorized sessions; Worker reads own transcript + explicitly shared summaries and sends only to assigned destination; every `ac_send_many` destination checked against caller scope; revocable per-session tokens issued by the app; model-supplied caller string ignored; unknown or absent token denied; tail-only reads (C4/16:15 amendment) |
| Confirmation replay | Token bound to exact target(s), tool, caller, SHA-256 of text, 120 s expiry; single-use; idempotency key defeats double "Go" |
| Local token theft | Loopback-only endpoint; 256-bit bearer token rotated per app start; user-scoped token file; never logged; no listener beyond 127.0.0.1 |
| Transcript privacy | UI reads a 40-row tail only for the selected session; bridge reads are bounded by the scope matrix and a ≤ 100-row tail; nothing persisted except prompts, Coordinator key, aliases/squelch/rules/grants, and the audit log |
| Lifecycle authority | No stop/terminate of processes the app did not create; archive/compact only where the capability matrix allows and with explicit confirmation |
| Voice misrecognition | Editable draft; destructive verbs require a named confirmation; no auto-send on silence |
| Clipboard exfiltration | Dynamic `{{clipboard}}` macros are deferred; if added, a preview shows exactly what will be sent |
| Dependency license contamination | espeak-ng (GPL-3.0) is an external prerequisite, never bundled into the MIT installer; CC-BY weights carry attribution |

The app has no account system, no telemetry, and no cloud dependency. Provider credentials stay in each runtime's own store. Settings contain no credentials or ticket values.

## 17. Performance and reliability

| Metric | Target |
| --- | --- |
| Snapshot command (cached mutex read) | < 5 ms at the current scale (≤ 50 rows and one 40-row tail; the command clones the row vectors and transcript) |
| UI frame during scrolling | 60 fps at the current scale (≤ 50 rows, unvirtualized); virtualization is required before roughly 100 sessions. "60 fps at 10k rows" is a future virtualized target, not a v0.1 commitment (S12) |
| State write | < 10 ms typical; single temp file + rename replace; no fsync (S1 durability limitation) |
| Poll intervals | Hermes 2 s, Codex 3 s |
| Attach timeout | 30 s hard bound; child killed; `Error::Timeout` (C7/D16) |
| Codex RPC timeout | 20 s per call; explicit process watchdog for spawn/initialize required before v0.2 |
| Failure isolation | One family down leaves the other fully functional; fixed 5 s retry |
| Memory (idle) | < 150 MB working set |
| Startup to first board | < 3 s with both runtimes running |

The shell must survive WebView reloads: pollers and state are in Rust, not in the webview. Failure isolation is not a latency guarantee: a failed family retries every 5 s (no backoff yet).

## 18. Testing and verification

| Layer | What it proves |
| --- | --- |
| `tests/hermes_fake_gateway.rs` (2) | Read path method list excludes `session.resume`; both subprotocols; send path is a separate connection doing `client.capabilities` → `session.resume` → `prompt.submit`. It does **not** return or assert a 403 (S13) |
| `tests/codex_client.rs` (2) | Thread listing, status inference, item normalization, legacy fallback, queue receipt, `thread/queue/add`; it does not record a method log or assert the read path issues no write methods (S15, open) |
| `tests/hermes_attach_timeout.rs` (1) | A hung fake CLI returns `Error::Timeout("hermes gateway attach")`; the child is `kill_on_drop`; test timeout is 200 ms and completes in under 3 s (C7) |
| `app/src-tauri` tests (5) | Late transcript rejection after selection change; settings validation/round-trip; invalid-version quarantine; invalid-coordinator quarantine; valid state loads without quarantine (C5, M13) |
| Live proofs 2026-12-13 | Hermes ACK in 4 s; Codex ACK in 6 s; UI fan-out queued for both; queued text verified via `thread/queue/list`; read path never resumed; 403 observed when reusing a ticket |
| Live probes 2026-12-14 | Codex `updatedAt` is epoch seconds; stored threads report `status: notLoaded` and `turns: []`; no `messageCount` field; `fs::rename` replaces an existing destination on Windows (S1) |
| UI verification | 420 × 640 board, title, migration, Coordinator persistence across restart |
| Planned v0.2 | STT transcript matches a recorded phrase; TTS WAV plays; toggle stops/transcribes; barge-in stops audio; brief correlation fixture (unrelated reply before the brief is not spoken; busy, timeout, no-reply states); empty transcript state; Codex read method-log assertion; pin failure surfaced |
| Planned v0.3 | Bridge tool calls from a live Hermes and a live Codex session; authorized-row `ac_list`; owner-authorized `ac_read`; Worker own/shared summary and assigned destination; every `ac_send_many` destination checked; denial for unauthorized/Worker/Unknown; every free-text send human-confirmed; zero auto-send grants; named-action grant fully bound and rejected when expired/revoked; token replay against a different target rejected; double "Go" no-op; paraphrased destructive text classified advisory; rate limit; audit entries |
| Planned follow-up settings commits (separate after `2ca38d2`) | C5 hardening: quarantine failure shows settings path + error, blocks writes, Retry re-checks and quarantines; S18: `app.path().data_dir()?.join("agent-control")` preserves `%APPDATA%\agent-control\state.json` and fails closed on resolver error |
| Planned v0.4 / v1.0 | v1→v2 state migration and unknown-version quarantine; lifecycle capability matrix behavior; watched-tail event baseline/dedupe; quarantined state tests |

**Current counts (2026-12-14):** `cargo test` at the repository root: core 5/5 (`codex_client` 2, `hermes_fake_gateway` 2, `hermes_attach_timeout` 1); `cargo test` in `app/src-tauri`: 5/5; `pnpm build`: green; `pnpm tauri build --debug --no-bundle`: green.

Every stage's definition of done includes `cargo test` (core and app), `pnpm build`, `pnpm tauri build --debug --no-bundle`, and a live proof recorded in the repository.

## 19. Build, release, operations

- **Toolchain:** Windows 10/11, Rust stable (MSVC), Node 24+, pnpm 11+, Tauri 2, WebView2.
- **Build:** `cargo test`; `cd app && pnpm install && pnpm build`; `pnpm tauri build --debug --no-bundle`.
- **Install:** none yet; source build only. A signed installer is a v1.0 criterion.
- **Logs:** family errors render in the UI banner and are **not** written to stderr today; only state problems (invalid settings, quarantine rename failure) use stderr. Structured logging is a v0.2 requirement (S13); no remote logging.
- **Config:** one state file; no environment variables for the app's own configuration. Runtime prerequisites: `hermes` and `codex` must be on `PATH` and authenticated; the Hermes gateway attach must be reachable; the Codex App Server and `codex queue` CLI must be available; TTS requires espeak-ng unless Q5 changes (M12). Supported runtime versions and drift detection are Q15.
- **CSP:** currently unset; tighten before distributing a packaged build.

## 20. Risks

| Risk | Likelihood | Impact | Mitigation |
| --- | --- | --- | --- |
| Codex protocol drift (app-server methods) | Medium | Transcript/send breaks for one family | Adapter isolation, fake server, error banner; there is **no version pin or startup version check yet** (S13); planned startup version record (Q15) |
| Hermes ticket semantics change | Low | Send fails | Single-use assumption documented; fresh attach per send; 403 observed in live proof, not asserted by a test (S13) |
| MCP bridge prompt injection | Medium | Destructive send | Human confirmation for every free-text send; zero auto-send grants in v0.3; named-action grants fully bound; advisory classes; token binding; revocable per-session tokens; rate limits; audit; no auto-approve |
| Bridge read-scope escalation | Medium | Cross-session transcript disclosure | Authorized-row `ac_list`; owner-authorized per-session `ac_read`; Worker own transcript + explicitly shared summaries; assigned send destination; every `ac_send_many` destination checked; revocable tokens; Unknown deny; tail-only reads |
| State write crash or power loss | Low | Lost prompts/Coordinator | Single rename replace; no fsync; fallback remove/rename window documented (S1/D23); planned fsync + backup before v0.2 |
| Codex app-server process hang | Low | Poller/send stalls | 20 s RPC timeout today; explicit process watchdog required before v0.2 |
| espeak-ng licensing | High for distribution | MIT story weakened | External prerequisite or Pocket TTS; never bundle |
| Speech latency/quality | Medium | Voice loop feels slow | Streaming TTS, VAD, benchmark budgets |
| Scope creep into an IDE | High | Product loses focus | Non-goals in §3.2; every feature must cut supervision time |
| Two agents editing one repo (meta-risk) | Medium | Merge conflicts | Branch discipline and explicit lane ownership |

## 21. Open questions (for review)

| ID | Question | Owner | Blocking? | Status / decision |
| --- | --- | --- | --- | --- |
| Q1 | Transcript reading direction: newest-first everywhere, or chronological? | Product | Yes, before v0.2 | **Open defect**: legacy Codex is oldest-first while normal Codex and Hermes are newest-first; normalize before v0.2 (S4) |
| Q2 | Should the Coordinator briefing be a persistent strip for the marked session, or only visible when that session is selected? | Product | No | Open |
| Q3 | MCP transport: stdio shim vs embedded HTTP endpoint; should the shim launch the app when it is closed? | Engineering | No | **Resolved 2026-12-14** (D20): stdio shim → loopback JSON-RPC + bearer token; app closed → clear "open Agent Control" error; no auto-launch in v0.3; optional later |
| Q4 | Caller attribution: best-effort `caller` field or per-session bridge tokens? | Security | No | **Resolved 2026-12-14** (D19/D24, §13.5): revocable per-session tokens; caller string ignored; owner-authorized reads; Unknown deny |
| Q5 | TTS packaging: external eSpeak NG prerequisite (recommended), Python sidecar, or switch to Pocket TTS? | Product/Engineering | Yes, before v0.2 | Open. Windows build and missing-espeak failure are recorded in Appendix A; packaging requires the prerequisite test and Windows evidence |
| Q6 | Hermes `session.create`: which client identity and folder/model parameters are permitted for an attach-scoped caller? | Engineering | Yes, before v0.4 | Open; failure behavior must be defined before any create verb |
| Q7 | On corrupt `state.json`, preserve it as `.bad` or silently default? | Engineering | No | **Resolved 2026-12-14** (D15/D24): preserve as `.bad`/timestamped copy and load defaults; if quarantine fails, show path + error, block writes, and offer Retry (C5) |
| Q8 | Audit log: metadata only, or opt-in message bodies? Retention and redaction? | Product/Security | No | Open; decide before the bridge ships |
| Q9 | Confirmation thresholds and destructive verbs | Product | No | **Resolved 2026-12-14** (D18/D24): every free-text bridge send requires human confirmation; v0.3 ships zero auto-send grants; named-action grants only where needed, each fixing caller + exact target + named action + approved payload + expiry; advisory classes listed in §13.2; token binding and required reason |
| Q10 | Is Windows-only acceptable through v1.0? | Product | No | Open |
| Q11 | Coordinator reply correlation: how does the app know which assistant row is the brief? | Engineering | No | **Resolved** by §10.2 (C1/S10): request id marker `[ac-brief:<uuid>]`, tail baseline, 60 s timeout, busy/no-reply states, unmarked replies never spoken |
| Q12 | Bridge read scope: which sessions may read which other sessions? | Security | No | **Resolved** by §13.5 (D19/D24): `ac_list` only authorized rows; `ac_read` requires owner authorization per session; Worker own transcript + explicitly shared summaries and assigned destination; Unknown deny; revocable per-session tokens |
| Q13 | Delta bus observation: which sessions are watched, how are Codex stored threads handled, and what are the buffer/dedupe rules? | Engineering | Yes, before v1.0 | Open; proposed contract in §15.1 (cap 12, 256-event ring buffer, baseline first read) |
| Q14 | State schema v2: aliases, squelch, rules, named-action grant migration and conflict rules | Engineering | Yes, before v0.4 | Open for acceptance; schema defined in Appendix D; v0.3 ships zero grants; migration and validation tests required |
| Q15 | Runtime support matrix: exactly which `codex` and `hermes` versions are supported and how drift is detected? | Engineering | Yes, before v0.2 | Open; startup version record planned; no version pin exists today (S13) |
| Q16 | Empty/loading state: what does the board render for a session with no transcript rows? | Product | Yes, before v0.2 | Open; current board shows "Loading…" indefinitely (S14); distinguish loading from loaded-empty |

## 22. Acceptance criteria

### v0.1 (implemented; exceptions recorded)

- [x] Both families appear on one board with family, status, and age; message count is shown where the runtime supplies it (Hermes) and omitted for Codex (S3/S19).
- [~] Selecting a session mirrors a 40-row tail; the Hermes read path never resumes (fake-gateway test). The Codex read path has no resume concept and uses read methods only, but the method-log assertion is still open (S15).
- [~] Transcript direction: Hermes and `thread/items/list` are newest-first; the legacy Codex `thread/read` fallback is oldest-first and not reversed (S4; Q1 defect to fix before v0.2).
- [x] One target and up to 8 targets receive independent sends with per-target receipts; receipt data carries `submission_id`; the chip does not display it (S5).
- [x] Failed targets keep the draft and can be retried alone.
- [x] Any Hermes or Codex session can be marked Coordinator; the mark persists across restart.
- [x] Five prompt slots save, load, edit, clear, and respond to `Alt+1..5`.
- [x] Settings live in `%APPDATA%\agent-control\state.json`; legacy WebView entries migrate; invalid files are quarantined and defaults returned on successful quarantine (C5/D15).
- [ ] Follow-up settings commits required by 16:15 amendment: if quarantine fails, show settings path + error, block settings writes, and offer explicit Retry; only successful quarantine preserves original and loads defaults. S18 resolves `app.path().data_dir()?.join("agent-control")` and fails closed on error with no cwd fallback.
- [~] A zero-row transcript shows "Loading…" indefinitely; no loaded-empty state exists (S14; Q16).
- [~] Always-on-top works when the platform call succeeds; failure is silent and the button flips anyway (S17).
- [~] State writes use a single temp-file replace (verified replace semantics); no `fsync` and the failed-rename remove/rename window are accepted limitations (S1/D23); the path still falls back to `.` if `APPDATA` is unset and quarantine failure still returns defaults (S18/C5 follow-up pending).
- [~] Codex App Server calls have a 20 s RPC timeout; the explicit spawn/initialize process watchdog is a v0.2 requirement (C7 follow-up).
- [x] `cargo test` passes: core 5/5 (`codex_client` 2, `hermes_fake_gateway` 2, `hermes_attach_timeout` 1); app 5/5 (late transcript rejection, settings round-trip, invalid-version quarantine, invalid-coordinator quarantine, valid-state load); `pnpm build` and the debug Tauri build are green (M13).

### v0.2 (speech)

- [ ] Local toggle push-to-talk transcribes an utterance and inserts editable text; starting to talk cuts TTS.
- [ ] Coordinator brief follows §10.2: one prompt with a digest; `[ac-brief:<uuid>]` marker; unrelated reply never spoken; busy, timeout (60 s), and no-reply states; v0.3 bridge is not required.
- [ ] Empty/loading distinction and a real empty state exist (S14/Q16).
- [ ] Legacy Codex transcript direction is normalized (S4/Q1).
- [ ] Codex read method-log test asserts no write methods (S15).
- [ ] Pin failure is surfaced; state flips only on success (S17).
- [ ] State durability: `fsync` before replace and a backup/restore fallback instead of remove-first (S1), and state path resolved via Tauri with fail-closed behavior (S18/D22).
- [ ] Q5 TTS packaging decided; eSpeak prerequisite test and Windows evidence recorded.
- [ ] Audio playback engine selected with device lifecycle and barge-in behavior.

### v0.3 (bridge)

- [ ] `ac-mcp` stdio shim proxies to the running app over 127.0.0.1 with a bearer token; app closed returns a clear "open Agent Control" error; no auto-launch.
- [ ] Revocable per-session tokens and the §13.5/D24 scope rules enforced: `ac_list` returns only authorized rows; `ac_read` requires owner authorization per session; Worker reads own transcript + explicitly shared summaries and sends only to assigned destination; every `ac_send_many` destination checked; Worker and Unknown denial tests pass; caller string is ignored.
- [ ] Every free-text bridge send requires human confirmation; v0.3 ships with zero auto-send grants; named-action grants only where needed, each fixing caller + exact target + named action + approved payload + expiry; confirmation token is single-use, bound to caller + target(s) + tool + text hash + expiry; reason required; advisory classes recorded; rate limits and audit entries work.
- [ ] A live Hermes session and a live Codex session can call all five tools within their scope.

### v1.0 (target)

- [ ] Every v0.2 and v0.3 criterion remains green.
- [ ] Coordinator brief is spoken in the KittenTTS voice at an acceptable latency.
- [ ] Session lifecycle and aliases work for both families where the capability matrix permits.
- [ ] Delta bus produces zero model calls while the board is quiet; watched sessions observe the named edges; unwatched sessions are explicitly out of scope; dedupe and baseline work.
- [ ] Destructive and broadcast actions require a named confirmation; every routed action is audited.
- [ ] Handoff capsule follows §14.3 failure and rollback semantics.
- [ ] Signed installer, CSP set, and an upgrade path that preserves `state.json` (v1→v2 migration tested).

## 23. Glossary

| Term | Meaning |
| --- | --- |
| **Session / thread** | A Hermes session or a Codex thread; the unit shown on the board |
| **Family** | Hermes or Codex |
| **Tail** | The last 40 transcript rows, read for display (or up to 100 via the bridge read) |
| **Fan-out** | The same text sent to several targets as independent messages |
| **Receipt** | The runtime's admission acknowledgement for one send |
| **Coordinator** | The user-designated session that will brief and route by voice |
| **Digest** | In v0.2, the bounded board summary the app composes and sends to the Coordinator as one prompt |
| **Request id** | The UUID in `[ac-brief:<uuid>]` that correlates a brief request with its reply |
| **Watched session** | A session whose tail is polled for delta-bus events (selected, Coordinator, or Digest/Interrupt under the cap) |
| **Bridge** | The v0.3 MCP surface (`ac-mcp`) that lets sessions call the app |
| **Scope class** | Coordinator, Worker, or Unknown; determines which bridge tools and sessions a token may reach |
| **Confirmation token** | Single-use app-issued token bound to caller, target, tool, text hash, and expiry for a bridge send |
| **Advisory class** | Deterministic Rust label (shell, git mutation, delete, install, credential, publish, oversize) shown for review; never the gate |
| **Delta bus** | The v1.0 observable-change detector that wakes the Coordinator |
| **Capsule** | A compact handoff document used to seed a fresh session |

## Appendix A — Verified evidence

**2026-12-13**

- Hermes read: 6 live sessions listed; transcript rows read; zero writes; read path never resumed.
- Hermes send: disposable session received `ACK-HC-HERMES-7b31` in 4 s; receipt queued.
- Codex send: disposable thread received `ACK-HC-CODEX-7b31` in 6 s; queued text verified through `thread/queue/list`.
- UI fan-out: one Hermes and one Codex target, both chips `queued`; Hermes transcript showed `ACK-HC-UI-7b31`.
- Density: 420 × 640 shows 7–8 session rows plus the transcript, at 28 px per row.
- State: `state.json` created with the migrated prompt; Coordinator set through the UI wrote `hermes:<id>`; a full restart retained the mark.
- KittenTTS: `kitten-tts-rs` 0.2.2 compiled on Windows in 4 m 02 s; model and 8 voices loaded; synthesis failed without espeak-ng.
- Handy: source confirms STT-only (Whisper via `transcribe-cpp`, Parakeet via `transcribe-rs`), pasting into the focused window.
- Hermes ticket reuse: reusing the read connection's ticket for a send failed with `HTTP 403` (live proof, not a test).

**2026-12-14 (correction pass)**

- Independent review delivered against code `736957e` and spec `69380a0`: 7 critical, 19 significant, 15 minor findings; verdict Revise — Both. Document: `docs/2026-12-14-agent-control-specification-v1-review.md`.
- Live Codex probe: `updatedAt` is epoch seconds; stored threads report `status: {type: "notLoaded"}` and `turns: []`; no `messageCount` field exists.
- C5: state load validates and quarantines invalid files; app tests 5/5, including invalid-version, invalid-coordinator, and valid-state cases.
- C7: `hermes gateway attach` bounded by 30 s, child killed on timeout, `Error::Timeout`; core tests 5/5 including `hermes_attach_timeout`.
- S1: Windows probe: writing `new` to `a`, `old` to `b`, `fs::rename(a, b)` returned `Ok` and `b` contained `new` — `std::fs::rename` replaces an existing destination on this toolchain.
- Builds after C5/C7: `cargo test` core 5/5, app 5/5; `pnpm build` green; `pnpm tauri build --debug --no-bundle` green.
- Owner amendment at 16:15 Phoenix on 2026-12-14 (D24): recorded in `C:/Work/LIBRARY/projects/agent-control/decisions/2026-12-14-agent-control-review-decisions-v1.md`; incorporated into this v1 revision. `2ca38d2` remains the published correction pass; C5 hardening and S18 are separate follow-up commits.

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
| `cpal` / `rodio` | Playback candidates (v0.2) | Apache-2.0 / MIT | Not selected; evaluate with device lifecycle |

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
| D9 | State lives in `%APPDATA%\agent-control\state.json` | 2026-12-13 | Implemented; load validation and quarantine (D15); Tauri resolver fail-closed pending code (D22) |
| D10 | STT is `transcribe-rs` + Parakeet 0.6B v3 | 2026-12-13 | Selected |
| D11 | TTS is KittenTTS Nano 0.8 int8 | 2026-12-13 | Selected |
| D12 | espeak-ng is an external prerequisite, never bundled | 2026-12-13 | Proposed; Q5 still open |
| D13 | MCP bridge is a stdio shim over a loopback token API | 2026-12-13 | Locked 2026-12-14 as D20 |
| D14 | Lifecycle and handoff follow the bridge | 2026-12-13 | Proposed; capability matrix in §14.1 |
| D15 | State loads through the same validation as writes; a readable-but-invalid file is quarantined as `state.json.bad` (or timestamped copy) and defaults are returned on successful quarantine. If quarantine fails, show the settings path and error, block settings writes, and offer explicit Retry. Q7 resolved | 2026-12-14; amended 16:15 | Quarantine success implemented (C5; app tests); failure-path hardening pending separate follow-up commit |
| D16 | `hermes gateway attach` is bounded by 30 s; the child is killed on timeout and the call returns `Error::Timeout` | 2026-12-14 | Implemented (C7; core test) |
| D17 | C1 option (b): the v0.2 Coordinator brief is an app-composed bounded, timestamped digest sent as one prompt with a `[ac-brief:<uuid>]` request id, 60 s timeout, busy/no-reply states; play a reply only when its request ID and selected Coordinator session both match the outstanding request; the v0.3 bridge replaces the digest | 2026-12-14; amended 16:15 | Locked |
| D18 | C3 (as amended 16:15): every free-text bridge send requires human confirmation; v0.3 ships with zero auto-send grants; named actions only where users need them, each grant fixing caller token id + exact target + named action + approved payload + expiry; deterministic Rust classes (shell, git mutations, file delete, install, credentials, publishing, oversize) are advisory, never the gate; confirmation token bound to caller + target(s) + tool + SHA-256(text) + 120 s expiry, single-use; `reason` required | 2026-12-14; amended 16:15 | Locked |
| D19 | C4 (as amended 16:15): `ac_list` only authorized rows; `ac_read` requires owner authorization for each session the Coordinator can read; Workers read own transcript + explicitly shared summaries and send only to their assigned destination; every `ac_send_many` destination checked against caller scope; revocable per-session tokens issued by the app; model-filled caller string ignored; Unknown deny | 2026-12-14; amended 16:15 | Locked |
| D20 | Q3: the bridge is a stdio shim (`ac-mcp`) → JSON-RPC to the running app over `127.0.0.1` + bearer token; if the app is closed, return a clear "open Agent Control" error; no auto-launch in v0.3; optional auto-launch later | 2026-12-14 | Locked |
| D21 | S8: user-facing bridge naming is `ac-mcp` and `ac_*`; `hc-core` remains the internal crate name | 2026-12-14 | Locked |
| D22 | S18: resolve the state directory via `app.path().data_dir()?.join("agent-control")` to preserve `%APPDATA%\agent-control\state.json` and fail closed with a visible error if resolution fails; no current-directory fallback | 2026-12-14; amended 16:15 | Locked; code still falls back to `.` (separate follow-up commit pending) |
| D23 | S1 accepted limitation: `state.json` replace is a single rename on Windows; no `fsync`; the failed-rename remove/rename window is documented; `fsync` + backup/restore planned before v0.2 | 2026-12-14 | Accepted limitation |
| D24 | 2026-12-14 16:15 governing amendment: C1 timestamped digest matched by request ID + selected Coordinator; C3 zero auto-send grants in v0.3 with named-action grants only; C4 owner-authorized reads, shared summaries, assigned destinations, per-destination `ac_send_many` scope, revocable tokens; C5 fail-visible quarantine retry blocking writes; D22 exact state path; keep `2ca38d2` as published correction pass and land C5/S18 as separate follow-up commits | 2026-12-14 16:15 | Locked; specification updated, code follow-ups pending |

## Appendix D — State schema v2 (planned)

v2 is the schema for aliases (v0.4), named-action grants (v0.3; v0.3 ships with zero grants), and squelch and standing-order rules (v1.0). It is defined now so the migration is testable before those stages land.

```json
{
  "version": 2,
  "prompts": [
    { "id": "slot-1", "text": "…", "label": null, "families": null }
  ],
  "coordinator": "hermes:<session-id>",
  "aliases": { "hermes:<session-id>": "Release prep", "codex:<thread-id>": "Reviewer" },
  "squelch": { "hermes:<session-id>": "digest" },
  "rules": [
    { "id": "b1f0c2d4-…", "on": "finish", "target": "codex:<thread-id>", "action": "pipe", "enabled": true }
  ],
  "bridgeGrants": [
    { "callerTokenId": "tok-…", "family": "codex", "targetId": "<thread-id>", "action": "named-action-id", "approvedPayloadSha256": "<hex>", "grantedAt": "2026-12-14T20:00:00Z", "expiresAt": "2026-12-15T20:00:00Z" }
  ]
}
```

Rules and limits:

- `version` is `2`. A v1 file loads and migrates: prompts and Coordinator are kept, `aliases`, `squelch`, `rules`, and `bridgeGrants` default to empty maps/arrays, and the file is written as v2 on the next save. No data is dropped.
- A file with `version` greater than 2 is invalid on load: it is quarantined as in §8.1 (`.bad`/timestamped) and defaults are returned; it is never silently overwritten before the quarantine copy is made.
- Unknown fields at any level are invalid (strict schema). No field is silently dropped.
- `prompts`: same rules and limits as v1 (ids 1–128 UTF-8 bytes, text ≤ 8 KiB, ≤ 64 slots).
- `coordinator`: `hermes:<id>`, `codex:<id>`, or `null`.
- `aliases`: ≤ 64 entries; key matches `^(hermes|codex):.+$`; value 1–40 characters after trim, no control characters, unique case-insensitively. On write a duplicate is rejected with a visible error; on load a duplicate entry is dropped with a warning without quarantining the file.
- `squelch`: ≤ 64 entries; keys `family:id`; values `mute`, `digest`, or `interrupt`; a missing entry defaults to `digest`.
- `rules`: ≤ 32 entries; `id` UUID and unique; `on` ∈ {`finish`, `failure_twice`, `blocked`}; `action` ∈ {`notify`, `pipe`, `pause`}; `target` is `family:id` and must resolve to a known session when evaluated (otherwise the rule is disabled and reported); `enabled` is boolean.
- `bridgeGrants`: ≤ 64 entries; `callerTokenId` 1–64 chars; `family` and `targetId` identify one session; `action` names the allowed action; `approvedPayloadSha256` is the SHA-256 of the approved payload; `grantedAt` and `expiresAt` are ISO-8601 UTC; only the UI writes grants. v0.3 ships with zero grants; free-text auto-send is prohibited. Each grant is revoked when the caller token rotates/is revoked, the target changes identity or is archived, or the expiry passes.
- Validation is shared by load and write. On load, any invalid schema other than the duplicate-alias case quarantines the file; defaults return only if quarantine succeeds. If quarantine fails, the app must show the settings path and error, block writes, and offer Retry (C5/D15/D24) — it must not silently return defaults and allow a later save to overwrite the original.
- Required tests before v0.4/v1.0 depend on this schema: v1→v2 migration preserves prompts and Coordinator; v2 round-trips; unknown version quarantines; duplicate alias rejected on write and dropped on load; invalid rule rejected; grant without a valid caller, target, action, payload digest, or expiry rejected; expired/revoked grant rejected; quarantine-failure UI retry test.

## Appendix E — Finding status (review 2026-12-14)

All 41 findings from `docs/2026-12-14-agent-control-specification-v1-review.md` (7 critical, 19 significant, 15 minor) are dispositioned here. Code fixes are committed with the correction pass `2ca38d2`; specification-only corrections describe the contract and, where noted, an open defect that is tracked in §22. The 2026-12-14 16:15 owner amendment (D24) is reflected in the C1, C3, C4, C5 and S18 rows below and in the body of this revision.

### Critical

| ID | Disposition | Resolution |
| --- | --- | --- |
| C1 | Spec fixed — D17/D24 | §5 stage-dependency table; §10.2 defines the v0.2 app-composed bounded, timestamped digest with request id, correlation, busy, timeout, and no-reply states; a reply is played only when its request ID and selected Coordinator session match the outstanding request; the v0.3 bridge replaces the digest |
| C2 | Spec fixed | §6.3 states the snapshot holds only the selected tail; §15.1 defines the per-family observation contract, watched sessions, `watch_tails`, 256-event ring buffer, dedupe, and first-read baseline; Q13 tracks the final watch policy |
| C3 | Spec fixed — D18/D24 | §13.2–13.3 and §16: every free-text bridge send requires human confirmation; v0.3 ships zero auto-send grants; named-action grants only where needed, each fixing caller + exact target + named action + approved payload + expiry; advisory classes; confirmation token bound to caller + target(s) + tool + text hash + expiry; reason required; Q9 resolved |
| C4 | Spec fixed — D19/D24 | §13.5: `ac_list` only authorized rows; `ac_read` requires owner authorization per session; Workers read own transcript + explicitly shared summaries and send only to assigned destination; every `ac_send_many` destination checked; revocable per-session tokens; caller string ignored; Unknown deny; Q4/Q12 resolved |
| C5 | Code fixed + tests; spec fixed; hardening pending follow-up | `parse_settings` validates on load; invalid file quarantined to `.bad`/timestamped copy; defaults returned on successful quarantine. Tests: three quarantine tests in `app/src-tauri/src/lib.rs` (app 5/5). §8.1/§8.2 and D15/D24 document the contract; 16:15 amendment adds fail-visible path/error, blocked settings writes, and explicit Retry when quarantine fails — separate follow-up commit pending |
| C6 | Spec fixed | §14.1 replaced with a capability matrix: no lifecycle Resume; Hermes stop unavailable; Codex `turn/interrupt` owned-thread only; compact/archive defined or unavailable; no "terminate the owning CLI process" |
| C7 | Code fixed + test; spec fixed | `attach_with_timeout` 30 s default, `kill_on_drop`, `Error::Timeout`; test `hermes_attach_timeout.rs` (core 5/5). §7.1/§7.5/§17 and D16 document the contract; Codex process watchdog tracked in §18/§22 |

### Significant

| ID | Disposition | Resolution |
| --- | --- | --- |
| S1 | Accepted limitation — D23 | §8.1/§17: single rename replace verified by probe; no `fsync`; failed-rename remove/rename window documented; `fsync` + backup/restore planned before v0.2 |
| S2 | Spec fixed | §3.1 G1 and §7.2 state the 30-thread limit, `sortDirection: desc`, ignored `nextCursor`, no pagination; §22 does not promise more; Q15 tracks runtime support |
| S3 | Spec fixed | §7.3 availability matrix (Codex `message_count` always `None`; Hermes `cwd` always `None`); §9.3 count and tooltip corrected; §22 corrected |
| S4 | Spec fixed claim; defect open | §7.2/§9.4 state the legacy fallback is oldest-first and not reversed; Q1 relabelled a current defect; normalization and test required before v0.2 |
| S5 | Spec fixed claim | §9.5/§11: `submission_id` is carried in `Receipt`/`SendOutcome` but not shown in the chip; tooltip removed from implemented claims |
| S6 | Spec fixed | §7.1 `prompt.submit` includes `submission_id` (fresh UUID per send) |
| S7 | Spec fixed | §7.2 documents `thread/queue/add` as experimental and not durable across app-server exit; not used by the board send path |
| S8 | Spec + README fixed — D21 | §6.1/§7.2/§13 use `ac-mcp` and `ac_*`; `hc-core` documented as the internal crate name; README roadmap updated |
| S9 | Spec fixed | Appendix D defines state schema v2 (aliases, squelch, rules, bridgeGrants), validation, migration, strict unknowns, duplicate rules; Q14 tracks acceptance tests |
| S10 | Spec fixed | §10.2 correlation contract: request id marker, baseline, 60 s timeout, busy/no-reply, no unmarked fallback; Q11 resolved |
| S11 | Spec fixed — D20 | §13.1 locks the stdio shim → loopback JSON-RPC + bearer token transport, health, token rotation, error schema, no auto-launch; Q3 resolved |
| S12 | Spec fixed | §17 targets are stated at current scale; virtualization trigger ~100 sessions; 10k-row 60 fps is a future target, not v0.1 |
| S13 | Spec fixed | §6.4/§7.5/§19/§20: fixed 5 s retry, stderr claim corrected, version pin removed (planned Q15), 403 recorded as live proof not a test |
| S14 | Spec fixed claim; defect open | §9.4/§22 state the indefinite "Loading…" behaviour; Q16 and v0.2 acceptance require a real empty state |
| S15 | Spec fixed claim; test open | §3.1 G2, §18, §22 state Hermes is asserted and the Codex method-log assertion is still required (v0.2) |
| S16 | Spec fixed | §7.4 documents the loaded `idle`/`active` mapping before the `updatedAt` fallback; `status_source` remains `inferred` |
| S17 | Spec fixed claim; defect open | §9.1/§22 document the silent `set_always_on_top` failure; return `Result` and flip only on success is a v0.2 acceptance item |
| S18 | Spec fixed — D22/D24; code pending | §8.1 specifies `app.path().data_dir()?.join("agent-control")` preserving `%APPDATA%\agent-control\state.json`, with a visible error if resolution fails and no cwd fallback; current code still falls back to `.`; separate follow-up commit pending |
| S19 | Spec fixed | §22 acceptance item now reads "message count where the runtime supplies it"; Codex shows none |

### Minor

| ID | Resolution |
| --- | --- |
| M1 | §9.2 palette ink corrected to `#23201a` |
| M2 | §9.8 notes the header pin lacks `aria-label` (has `title`/`aria-pressed`); add or soften |
| M3 | §6.1 invoke list includes `set_always_on_top` |
| M4 | §8.1 prompt id limit stated in UTF-8 **bytes** |
| M5 | §7.2 `thread/list` includes `sortDirection: "desc"` |
| M6 | §7.2 `commandExecution` normalized to `exec: <command>` |
| M7 | §9.6 and §7.2 state `latest_assistant` is bounded by the 40-row tail |
| M8 | Header records the independent Hermes review (2026-12-14) and pending Codex re-review; no stale pending field |
| M9 | §7.2/§7.5 state the exact fallback condition (`-32601` with message containing `not supported`) |
| M10 | §7.2 states empty rows of every role are dropped; empty reasoning is the common case |
| M11 | §8.2 documents the deliberate WebView profile retention via `appDirectoriesOverride.localData` |
| M12 | §19 lists runtime prerequisites (`hermes`/`codex` on PATH and authenticated; attach, App Server, queue CLI, espeak unless Q5 changes) |
| M13 | §18/§22 give exact suite counts: core 5/5 (2 + 2 + 1), app 5/5 |
| M14 | §3.1 G1 defines Codex rows as stored threads, 30 most recent; "active" is not used for Codex |
| M15 | §15.2 labels squelch as planned v1.0 only and names its state v2 `squelch` location |

### Summary

| Disposition | Count |
| --- | --- |
| Spec fixed (including owner decisions C1–C4 and C6, and claims corrected with open defects tracked in §22) | 37 |
| Spec fixed + code fixed with tests (C5, C7) | 2 |
| Spec fixed + decision recorded, code pending (S18) | 1 |
| Accepted limitation with owner decision (S1) | 1 |
| **Total** | **41** |

Every critical and significant finding is closed by one of: a specification section cited above, a code fix with a test (C5, C7), an accepted limitation with a named owner decision (S1, D23), or a recorded decision with a named pending implementation stage (C5 hardening/S18, D15/D22/D24). The next re-review should verify the cited sections against this revision and the committed tests.

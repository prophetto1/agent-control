# Agent Control developer notes

Integration scope is recorded in [Work Order 01](docs/2026-12-13-codex-work-order-01.md).
Transport evidence: `C:/Work/LIBRARY/projects/kai-chattr/evidence/2026-12-13-transport-probe/`.

## What this crate is

`hc-core` is the seam the companion app depends on: one adapter per agent family, one normalized row model, two send paths. It is a **view and remote control** — it never stores transcripts, never schedules turns, and never owns session state.

```
SessionRow { family, id, title, status, status_source, model, last_active, message_count, cwd? }
TranscriptRow { role, text, at_ms, key }
Receipt { family, target_id, submission_id, status, error? }
```

## Desktop shell (Tauri 2)

`app/` is the Windows companion. It opens a 420×640 resizable **Agent Control** window with a tray icon, the `Ctrl+Alt+H` global toggle, close-to-tray, always-on-top toggle, and a board fed by `hc-core`.

- `app/src-tauri/src/lib.rs` — two background pollers (Hermes every 2s, Codex every 3s) into one cached `Snapshot`. The shell exposes `snapshot`, `select_session`, `set_always_on_top`, `send_message`, `get_app_state`, and `set_app_state`.
- State loads through `get_app_state`; a readable-but-invalid `state.json` is preserved as `state.json.bad` (or a timestamped copy) and defaults are used, so a schema mismatch cannot disable the settings UI.
- `app/src/Board.tsx` — mixed-family list sorted by last activity, transcript tail, status dots, and `~` for inferred Codex status.
- Tray menu: Show / Hide / Quit. Left-click toggles. Closing hides; Quit is tray-only.
- A second launch signals the running instance and toggles the window instead of starting a second app.

Build and run from the repository on Windows.

```powershell
cargo test
Set-Location app
pnpm.cmd install
pnpm.cmd build
pnpm.cmd tauri build --debug --no-bundle
& .\src-tauri\target\debug\app.exe
```

Use `pnpm.cmd tauri dev` in `app/` for development. The [architecture map](docs/architecture.md) describes the Coordinator and prompt shelf settings interface.

Verified 2026-12-13: window opens at 420×640; 34 live rows from both families; selecting a legacy Codex thread hydrates its transcript through the `thread/read {includeTurns}` fallback; WM_CLOSE hides the window while the process stays alive; relaunching the exe restores it; pin toggles the accent state. `Ctrl+Alt+H` is registered at startup but was not key-injected in this proof.

### Composer and fan-out

- One selected session sends one turn; ticking checkboxes (up to 8) sends the same text to each target **separately**, one receipt per target.
- Hermes sends mint a fresh attach and use `prompt.submit`; Codex sends use `codex queue --thread <id> --message <text>` (the daemon path) and report the queued submission id.
- Chips show `queued` / `failed` per target; the composer keeps the text and targets when any send fails, so a retry targets only the failures.
- Live proof 2026-12-13: message sent from the composer to a disposable Hermes session and a disposable Codex thread → both chips `queued`; the Hermes transcript showed the user row and the `ACK-HC-UI-7b31` reply; `thread/queue/list` on the Codex thread contained the exact text.
- `codex queue` refuses an archived thread (`session … is archived`); the UI surfaces that as a failed chip. Unarchiving makes the retry succeed.

### Density pass (phone-width UI)

The window is treated as a 420px-wide surface, not a desktop page:

- 28px session rows; 10–11px type; status dot, family icon, title, age and message count on one line; model and cwd in the row tooltip.
- Segmented `All / H / C` filter tabs cut the list instead of adding rows.
- Icons from `lucide-react` replace text buttons (pin, send, mic placeholder; user/assistant/tool/reasoning glyphs in the transcript).
- Long tool and reasoning output is clamped to two lines with the full text in the tooltip.
- One-row composer with 26px icon buttons.

OSS components evaluated for the next swaps: `lucide-react` (adopted), `cmdk` (Ctrl+K session switcher), `react-virtuoso` (virtualized list once sessions exceed ~100), `vaul` (bottom sheet for voice/settings), `assistant-ui` (chat primitives if the tail becomes a full chat), Radix primitives for menus.

## Hermes adapter

- Attach: `hermes gateway attach --json` -> `{url, protocols, ticket, state}`. The command is bounded by a 30-second timeout; the child is killed on timeout, so a hung CLI becomes a family error instead of blocking the poller.
- Connect: WebSocket with both subprotocols; wait for `gateway.ready`.
- Read: `session.active_list` + `session.transcript {limit, order:"latest"}` on one connection. **Never** calls `session.resume`, so it never attaches a viewer.
- Send: separate short-lived connection -> `client.capabilities {server_requests:true}` -> `session.resume` -> `prompt.submit` -> close.
- The attach ticket authorizes **one** connection. Mint a fresh `attach` for the read socket and again for each send; `send_message_with_bin()` does that in one step. Reusing the read ticket for a send fails with `HTTP 403`.
- Status is authoritative (`working`/`idle`).
- Ticket is a credential and appears in the second subprotocol; it is never logged or stored in a row.

## Codex adapter

- Spawn `codex app-server`; newline-delimited JSON-RPC 2.0 over stdio.
- Read: `initialize` -> `thread/list {limit, sortDirection:"desc"}` -> `thread/items/list {threadId, limit, sortDirection}`.
- Send, one-shot: `turn/start {threadId, input:[{type:"text",text}]}` on a thread this client owns, then verify with `thread/items/list`.
- Send, live thread: `thread/queue/add {threadId, clientUserMessageId, input:[...]}` (requires `capabilities.experimentalApi`), or the `codex queue` CLI against the daemon. **Finding:** a queued submission did not survive the owning app-server exiting — `thread/items/list` stayed empty — so queue/add is for a thread that is loaded and running in that process, not a durable external inbox.
- A fresh app-server reports stored threads as `status:{type:"notLoaded"}`; loaded/idle/active states exist only inside the process that owns the thread. Status here is therefore `StatusSource::Inferred` from `updatedAt` recency (`ACTIVE_WINDOW_SECS`), and the UI must render it as inferred.
- Item mapping: `userMessage.content[].text`, `agentMessage.text`, `reasoning.summary[]` (empty dropped), `commandExecution.command`.

Do not build on `codex app-server proxy`: while Codex owns the daemon it closes the socket (`os error 10054`).

## Tests

```bash
cargo test
```

- `tests/hermes_fake_gateway.rs` — an in-process WebSocket server implements the documented seam and asserts the read path's method list is exactly `session.active_list`, `session.transcript` (no resume), the subprotocol header carries both protocols, and the send path is a separate connection doing `client.capabilities`, `session.resume`, `prompt.submit`.
- `tests/codex_client.rs` — spawns `src/bin/fake_app_server.rs` and asserts thread listing, status inference, item normalization (empty reasoning dropped), and a queue receipt.
- `tests/hermes_attach_timeout.rs` — spawns `src/bin/fake_slow_cli.rs` and asserts the attach timeout returns `Error::Timeout`; the command sets `kill_on_drop` so a hung child is terminated.

## Live read-only run

```bash
cargo run -p hc-core --example live_snapshot
```

Requires `hermes` and `codex` on PATH. Prints JSON: Hermes sessions with transcript tails, Codex threads with items. No sends.

## Live send proofs (2026-12-13)

Both paths were exercised end to end against disposable targets:

- Hermes: `send_message_with_bin("hermes", local-6249…, text)` -> receipt `queued`, user row `row:73897` arrived, assistant replied `ACK-HC-HERMES-7b31` in 4s. The disposable session was then exited and remains in history as "HC send proof".
- Codex: `thread_start` -> `turn_start` on a fresh thread -> user row arrived, assistant replied `ACK-HC-CODEX-7b31` in 6s -> thread archived.

Reproduce:

```bash
TITLE_SUBSTR='HC send proof' TEXT='...' EXPECT='...' cargo run -p hc-core --example hermes_send_proof
TEXT='...' EXPECT='...' cargo run -p hc-core --example codex_send_proof
```

## Not in this lane

- Voice (Handy trigger, TTS) and the spoken gate.
- Pair charter and cron.
- Codex send into a thread owned by a live Codex TUI is enabled through `codex queue`; delivery was proven by reading the queue back, not by watching a live TUI consume it.
- Composer polish: the selected row currently renders taller than its siblings (cosmetic).

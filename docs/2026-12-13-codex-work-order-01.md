# Agent Control — Codex work order 01 (integration)

**Date:** 2026-12-13 (America/Phoenix)
**Repo:** `C:\Work\agent-control` (public MIT, `prophetto1/agent-control`)
**Branch to use:** `codex/agent-control-integration`
**Status of code:** imported prototype, uncommitted at the time this order was written

## Mission

Make **Agent Control** the canonical app: carry the name through the repo and UI, and integrate the Coordinator and prompt-shelf design into the existing working prototype — without regressing the transports, the fan-out semantics, or the 420 px density.

You are not building the voice loop, the Rust state store, the MCP bridge, or session lifecycle. Those are being built in parallel; this order defines the seam you code against.

## Read first

1. `README.dev.md` in the repo — what the prototype does and the proofs behind it.
2. `C:\Work\LIBRARY\projects\agent-control\specifications\2026-12-13-agent-control-specification-v2.md`
3. `C:\Work\LIBRARY\projects\agent-control\specifications\2026-12-13-agent-control-prompts-and-coordinator-v1.md`
4. `C:\Work\LIBRARY\projects\agent-control\specifications\2026-12-13-agent-control-v3-candidates.md` (context only; most of it is out of scope here)
5. Evidence: `C:\Work\LIBRARY\projects\kai-chattr\evidence\2026-12-13-transport-probe\README.md`

If a spec conflicts with the code, implement the code's behaviour and note the deviation in your report. Do not silently change transport behaviour to match a document.

## Current code map

- `crates/hc-core/` — transport core.
  - `model.rs` — `Family`, `SessionStatus`, `StatusSource`, `SessionRow`, `TranscriptRow`, `Receipt`.
  - `hermes.rs` — gateway WebSocket client. Read: `gateway.ready` → `session.active_list` → `session.transcript` on one long-lived connection. Send: fresh `hermes gateway attach`, `client.capabilities` → `session.resume` → `prompt.submit`.
  - `codex.rs` — app-server client (`initialize`, `thread/list`, `thread/items/list`) plus `queue_message_cli` (`codex queue`).
  - tests and `fake_app_server` / fake gateway.
- `app/` — Tauri 2 shell + React 19 board (Vite 8, TypeScript 6).
  - `src/Board.tsx` — list, filter tabs, transcript, composer with per-target fan-out, receipts, prompt shelf, Coordinator mark.
  - `src-tauri/src/lib.rs` — cached board, two poller loops, commands `snapshot`, `select_session`, `set_always_on_top`, `send_message`.
- `README.dev.md` — developer notes; the public `README.md` is the repo front page.

Baseline that must stay green:

```
cargo test                                   # 4 tests, 5 ok suites
cd app && pnpm install && pnpm build         # tsc + vite
cd app && pnpm tauri build --debug --no-bundle
```

Toolchain on this machine: Node 24, pnpm 11, Rust stable, Tauri 2, React 19.

## Hard invariants — do not change

1. The Hermes attach ticket is **single-use**. The read connection's ticket must never be reused for a send. Sends mint a fresh attach (`send_message_with_bin`).
2. The read path must **never** call `session.resume`; it must not attach a viewer to a live session.
3. One long-lived read connection per family. Do not add per-row transcript polling; the board reads a cached snapshot command.
4. Codex status is **inferred** from `updatedAt` and must be rendered as inferred (`~`). Hermes status is authoritative. Never label a mixed list "live".
5. Fan-out is **N independent sends**, one receipt per target. Never a shared thread or group chat.
6. Never log, persist, or display a gateway attach ticket; never commit secrets.

## Phase 0 — baseline commit (do this first)

1. `git status` in `C:\Work\agent-control`; the imported files are untracked.
2. Commit them as the v0 import before changing anything:
   `git add -A && git commit -m "Import Agent Control v0 prototype"`
3. Run `cargo test` and `cd app && pnpm install && pnpm build`. If either fails, stop and report; fix nothing in this commit.

## Phase 1 — identity: the product is Agent Control

Change the name everywhere it is user-visible or persistent. Exact targets:

- `app/src-tauri/tauri.conf.json`:
  - `productName`: `Agent Control`
  - window `title`: `Agent Control`
  - `identifier`: `com.jonwc.agentcontrol`
- `app/src-tauri/Cargo.toml`: description → `Agent Control — desktop companion for Hermes and Codex sessions`
- `app/package.json`: `name` → `agent-control` (private package; no publish)
- `app/index.html`: `<title>` → `Agent Control`
- `app/src/Board.tsx`: header text `Hermes Control` → `Agent Control`
- Public `README.md`: title and one-paragraph description; keep the MIT LICENSE untouched.
- `README.dev.md`: retitle and fix paths/names; move it under `docs/` if you prefer, but keep one obvious entry point.

Optional, only if it stays clean: rename the Rust crate `hc-core` → `ac-core` (package, lib, all `use hc_core` imports, workspace member, app dependency). This is mechanical but touches many files; do it as its own commit and keep `cargo test` green.

Do **not** rename the on-disk backup `C:\Work\hermes-control`; it is frozen.

## Phase 2 — Coordinator and prompt shelf

### State seam (code against this, not localStorage)

Rust will own persistence at `%APPDATA%\agent-control\state.json`. The webview will call:

```ts
type PromptSlot = {
  id: string;            // stable id
  text: string;          // the prompt body
  label?: string;        // optional short name for the shelf
  families?: ("hermes" | "codex")[]; // optional targeting tag
};

type AppState = {
  version: 1;
  prompts: PromptSlot[];
  coordinator: string | null; // "hermes:<id>" or "codex:<id>"
};

invoke<AppState>("get_app_state");
invoke<void>("set_app_state", { state: AppState });
```

Until those commands exist, put the calls behind a single `useAppState` hook with a localStorage fallback (`hc.prompts`, `hc.gate`) and a TODO naming the command. Do not scatter localStorage reads through components.

### Coordinator

- Any session can be marked Coordinator: Hermes or Codex. One at a time; pressing the radio control again clears it.
- The mark must survive an app restart (through the state seam above) and be visible on the row and in the selected-session header.
- The Coordinator header shows the session title, family, status and model, plus a compact "briefing" preview: its latest assistant message from the existing transcript data. Read-only. **No automatic messages, no sweeps, no voice** in this phase.
- The existing radio control is the right affordance; keep it icon-only and compact.

### Prompt shelf

- Five visible slots, horizontally scrollable beyond five; do not add rows to the list.
- Save the current composer text to a slot (`+`), load a slot into the composer (click), delete a slot (`×`), edit by loading, changing, and saving back.
- `Alt+1..5` loads the corresponding slot into the composer while the app is focused.
- Family-aware display per the spec: slots tagged for one family appear when that family filter is active or when all ticked targets are that family; untagged slots always appear. If this becomes noisy at 420 px, default to showing all and note the deviation.
- Keep the composer behaviour intact: Enter sends, Shift+Enter newlines, ticked targets fan out, failed targets keep text and selection.

## Phase 3 — documentation

- Update `README.md` to describe what the app does **now**: dual-family board, transcript mirror, per-target fan-out, Coordinator mark, prompt shelf, 420 px density. No roadmap promises.
- In `docs/`, add a short `architecture.md` that maps the processes and seams: Tauri webview ↔ Rust commands ↔ hc-core ↔ Hermes gateway / Codex app-server, plus the state file path and the fact that the MCP bridge is not in this build.
- List any spec deviations in the report, not in the README.

## Out of scope — do not implement

- Rust `state.json` persistence (the commands will land underneath your UI seam).
- MCP bridge, session lifecycle (spawn/stop/compact/archive), delta bus, standing orders.
- Speech capture, STT, TTS, voice UI beyond keeping the existing disabled mic affordance.
- The docked "Wing" drawer; use the in-window shelf.
- Tray behaviour and window-state plugin changes, unless a rename forces it.

## Definition of done

1. `cargo test` green.
2. `cd app && pnpm build` green.
3. `cd app && pnpm tauri build --debug --no-bundle` produces `app/src-tauri/target/debug/app.exe`.
4. Window title and all user-visible strings say Agent Control; no `Hermes Control` remains in `app/`, `crates/`, or the public README.
5. Coordinator can be set to a Hermes session and to a Codex session, clears, and persists across restart via the state seam (localStorage fallback acceptable until the commands land).
6. Prompt shelf: save, load, delete, `Alt+1..5`, and fan-out all still work.
7. No transport invariant from the list above was weakened.

## Report back

Send back, in this order:

1. Commit hashes and one-line messages on `codex/agent-control-integration`.
2. Test/build results with the exact commands.
3. What changed in the UI, with one screenshot of the board at 420×640 if you can capture one.
4. Deviations from the spec and why.
5. Anything you could not verify on this machine (window rendering, tray, Codex archived-thread refusal).

# Agent Control v2 core — architecture reset (branch `ac-v2-core`)

Status: spike in progress. Branch only; `main` is untouched.

## Decision

Rebuild the supervision core as a small Windows-first Rust workspace using the
architecture proven by the permissive reference projects, instead of forking
agent-of-empires (MIT, ~319k lines of Rust, tmux/POSIX-only, Windows via WSL2).

Donor map, one donor per layer:

| Layer | Donor | What we take |
|---|---|---|
| Agent declarations | agent-of-empires ADR 0008 | Agents are declared in manifests/plugins; core has no per-agent branches. Launch specs per transport, aliases, resume args, ready/blocked patterns. |
| ACP client + adapters | agent-of-empires (`agent-client-protocol` v5) | ACP client/supervisor, adapter registry (`claude-agent-acp`, `codex-acp`, `pi-acp`), capability probe, leases, approvals. |
| Terminal / process layer | CCCC (`portable-pty`, `cccc-windows-console`, `cccc-windows-process`) | portable-pty + ConPTY, hidden console, Windows process tree; no tmux. |
| Delivery / receipts / ledger | CCCC | Send vs Send+Reply vs Mail, separate delivery/read/reply facts, idempotency keys, inbox cursor ≠ turn completion, Waiting-for-you queue. |
| History parsers | codeg `codeg-history` | One parser per harness's native session store (Hermes, Codex, OpenClaw, Grok, OpenCode, Pi, Claude, …). |
| Hermes hooks / PTY injection | hcom | Hermes plugin hook set (`inject_message` bridge), PTY message injection verified by cursor advance. |
| Product shell | Agent Control (existing) | Tauri + Quiet Cockpit v4 design, Hermes gateway and Codex app-server adapters (`hc-core`), inbox/AMS spec and confirm-by-default rules, JWC outbound API contract, amsd inbox daemon. |

Discipline: port donor code behind interfaces AC owns (`ac-pty`, `ac-acp`,
`ac-adapters`, `ac-inbox`, `ac-history`, `ac-daemon`); keep MIT/Apache-2.0
notices on ported code; do not inherit AOE's tmux daemon, CCCC's web/IM stack
or Codeg's app.

## Phase 1 (this branch, implemented)

- `crates/ac-core` — declarative agent manifests + registry.
  - `AgentManifest`: id, display_name, family, aliases, primary_transport,
    per-transport `[transports.<name>]` launch specs (command, args, env),
    resume_args with `{session_id}` substitution, ready/blocked patterns,
    optional session_id_pattern, notes. Unknown fields are rejected.
  - `Transport`: pty, acp, app_server, gateway, stream_json.
  - Builtin manifests embedded: `hermes` (gateway primary, acp alternate),
    `codex` (app_server primary, acp via `@agentclientprotocol/codex-acp`),
    `claude-code` (stream_json primary, acp via `claude-agent-acp`),
    `grok-build` (acp). Aliases resolve (`hermes-agent`, `codex-cli`,
    `claude`, `grok`); duplicates and missing primary launch specs fail validation.
  - 7 unit tests.

- `crates/ac-pty` — Windows-first PTY supervisor (portable-pty 0.9 + vt100 0.18).
  - Spawn under ConPTY, reader thread feeds a vt100 screen + 64 KiB raw tail,
    `screen_text()`, `write_raw()`, `send_line()`, `wait_for()`,
    `wait_for_any()`, `send_and_wait()`, `resize()`, `process_id()`,
    `try_wait()`, `wait_exit()`, `kill()`.
  - ConPTY quirk found and fixed: ConPTY asks its client for cursor position
    (`ESC[6n`) and waits for the reply; a headless supervisor must answer with
    CPR (`ESC[1;1R`) or `cmd.exe` / TUIs stall after the first frame.
  - 4 tests on Windows ConPTY: one-shot output capture, interactive
    input→output round trip, timeout/EOF reporting, kill/wait.
  - Verified manually through `cargo run -p ac-pty --example spike -- cmd.exe /C "codex --version"`
    and `... "hermes --version"` (codex-cli 0.177.4, Hermes Agent v1.0.3).

## Next phases

1. `ac-acp`: ACP client on `agent-client-protocol = 5` (registry 5.9.0 exists)
   with adapter launch specs, capability probe, and the AOE manifest hooks
   wired into the same registry.
2. `ac-daemon`: local transport = Windows named pipe + loopback REST/WS
   (axum), client/daemon split; no Unix sockets on Windows. JWC outbound runner
   lives here (REST presence/lease/receipt first; persistent WS later).
3. `ac-inbox`: port CCCC's delivery/receipt/idempotency semantics onto the
   existing amsd store + inbox pilot, keeping the four-record model and
   confirm-by-default rules.
4. `ac-adapters`: move the existing `hc-core` Hermes gateway + Codex app-server
   clients behind the `Transport` dispatch; add stream_json (Claude Code).
5. `ac-history`: port the codeg-history parsers for the harnesses AC lists.
6. Tauri shell: port Quiet Cockpit v4 design onto the v2 daemon API.

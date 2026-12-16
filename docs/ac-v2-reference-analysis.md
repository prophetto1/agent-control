# AC v2 — module-by-module architectural analysis of the five references

Date: 2026-12-16. Scope: read-only source analysis of `D:\oss-agent-canvas\{agent-of-empires, cccc, codeg, hcom, relay}` against Agent Control's required modules (v1 spec + local-inbox instruction + `docs/ac-v2-plan.md`). No code copied. LOC are raw line counts (tests included) unless noted.

## Sizes (Rust; tests included)

| Repo | License | Rust LOC | Files | Test-ish LOC | Main modules (LOC) |
|---|---|---:|---:|---:|---|
| AC (current) | MIT (repo) | 7,150 | 33 | 873 | hc-core 1,268 · amsd 3,142 · app/src-tauri/src 867 · ac-core 345 · ac-pty 415 (+ app/src TS 1,129) |
| agent-of-empires | MIT | 955,008 | 1,007 | 146k | server 203,676 · tui 181,163 · session 163,583 · acp 109,028 · plugin 42,795 · tmux 41,402 · cli 36,004 · migrations 29,401 · process 23,447 · containers 9,376 · git 8,554 · hooks 7,889 · events 1,250 · daemon 2,211 · aoe-plugin-api 6,044 · aoe-daemon-client 9,537 |
| cccc | Apache-2.0 | 556,322 | 1,551 | 190k | daemon 208,849 · web 107,561 · core 61,122 · cli 34,620 · runtime 24,109 · mcp 21,395 · session-node 5,348 · contracts 4,475 · client 1,203 · windows-console 39 · windows-process 354 |
| codeg | Apache-2.0 | 1,098,984 | 1,208 | 73k | acp 252,419 · history 105,226 · harness 103,814 · core 100,993 · personal-agent 121,021 · work 59,174 · extension 46,470 · protocol 23,124 · db-schema 14,676 · base 5,882 · src-tauri/src 218,610 (+ React frontend) |
| hcom | MIT | 175,908 | 198 | 14k | hooks 31,280 · commands 29,758 · tui 13,157 · pty 11,261 · relay 10,364 · db 9,977 · transcript 7,739 · terminal 4,844 · launcher 4,310 · delivery 3,683 · core 3,692 · hermes_plugin 1,532 (Python) |
| relay | Apache-2.0 | 369,312 | 690 | 106k | crates/relay-node/src (cli 4,048 · platform 1,634 · relay 337,446/636 — includes generated/large tree) + TypeScript monorepo (cli 75k, cloud 24k, sdk 17k, events-shim 12k …) |

Conclusion on scale: none is a "small sibling". AOE is ~130× AC's Rust size; CCCC ~78×; codeg ~154×; hcom ~25×. Taking is only sensible at module level.

## Module-by-module match

### 1. Agent declaration / manifest / registry
- AC need: declarative agents (transports, launch specs, aliases, resume args, ready/blocked patterns) — spike: `ac-core` 345 LOC.
- Donor: AOE `aoe-plugin-api` 6,044 LOC — `manifest.rs` 3,857 (PluginManifest, agent_integrations, commands, hooks, settings), `agent_integration.rs` 1,084, `session.rs` 288, `integrity.rs` 176, `id.rs` 130, `capability.rs` 88, `mcp.rs` 63; plus `src/acp/agent_registry.rs` 1,265, `agent_profiles.rs` 988, `resolved_agent.rs` 341.
- Match: strong. Pure serde/TOML types; no tmux or Unix coupling in plugin-api. Covers what our schema lacks: env templating over closed variables, hooks spec, trust files, detection modes (`native_or_pane`), reply fallback, session-id capture/resume, install hints.
- Secondary: codeg-harness 103,814 (catalog/install/plugins/skills — much larger, SpaceRing API; reference only); hcom `integration_spec.rs` 3,099 (hook install specs per harness — reference).
- Verdict: grow `ac-core` by porting `agent_integration.rs` + parts of `manifest.rs` (attach AOE MIT notice). Do not take the plugin worker RPC model wholesale.

### 2. PTY / terminal supervisor (Windows)
- AC need: spawn under ConPTY, render screen, input, ready/blocked detection, kill/resize/process tree — spike: `ac-pty` 415 LOC (portable-pty 0.9 + vt100; DSR/CPR fix).
- Donor: CCCC — `cccc-runtime` 24,109 (`group_terminal` 1,137/3, `command_session`, `process_tree` 7,200/9, `native_codex` 434, `deepseek_acp` 107, output readers), `cccc-windows-console` 39, `cccc-windows-process` 354; Cargo uses `portable-pty = 0.8.1`, `rustix` pty, `windows-sys`, xterm.js in web. The only donor whose daemon is Windows-native end to end.
- Secondary: hcom — `src/pty` 11,261/12 (conpty.rs, screen.rs, inject.rs, forward.rs, console_input.rs, vt_compat.rs), `delivery.rs` 3,683 (PTY message injection verified by cursor advance); codeg — `codeg-acp/src/terminal` 2,089 + Tauri `portable-pty 0.8`, xterm.js.
- AOE is not a donor here (`src/tmux` 41,402; tmux refs in 197 files; Windows via WSL2 only).
- Gap in our spike: process tree / job objects, hidden console, cursor-key input, paste, resize events, scrollback/transcript capture, injection verification.
- Verdict: port `cccc-windows-console`/`cccc-windows-process` + process-tree subset; adopt hcom's inject-and-verify pattern. Apache-2.0 attribution.

### 3. ACP client + adapter registry
- AC need: one ACP client covering Hermes `acp`, Grok Build, Cline, Goose, omp, OpenCode, Claude via adapter.
- Donor: AOE `src/acp` 109,028 — `acp_client` 33,593/44 (handshake, lifecycle, prompt, notifications, fs_handlers, config_options, subagents), `supervisor` 25,492/9 (launch, drain, publish, teardown, sink), `event_store` 8,775/13 (checkpoint, replay, search, turns, rate_limit, identity), `client` 6,123/7 (autostart, daemon_manager, discovery, http, ws), `state.rs` 4,254, `transcript.rs` 3,622, `runner_lifecycle.rs` 2,548, `aoe_meta` 2,081 (leases), `control_cache` 1,259, `mcp_config`/`mcp_rewrite`/`mcp_oauth_inject` 3,646, `elicitations.rs` 1,362, `sandbox.rs` 1,718, `approvals.rs` 299, `permissions.rs` 156, `capability_probe.rs` 154; `acp-worker` adapters (claude-agent-acp, codex-acp, pi-acp, aoe-agent) 2,522. Uses `agent-client-protocol` v5 (registry has 5.9.0).
- Secondary: codeg-acp 252,419 (acp 174,208/86 + commands 52,588 + usage_limits 12,530 — reference/second opinion; very large); CCCC tiny ACP example (`deepseek_acp` 107, `deepseek_supervisor` 467).
- Coupling: AOE's ACP layer imports Unix APIs in many files (process groups/signals/spawn), so the process-running parts need Windows adaptation; the protocol/session logic is portable.
- Verdict: port a subset (handshake/initialize, session new/load, prompt/cancel, permission/fs/terminal handlers, event store, supervisor core, lease metadata); skip the rest. `agent-client-protocol = 5` crate does the wire work.

### 4. Harness adapters (Hermes gateway, Codex app-server, Claude stream-json)
- AC owns: `hc-core` 1,268 (Hermes gateway WebSocket: attach ticket, active_list/transcript, short-lived send path; Codex app-server client) + amsd pilots. Keep them behind the v2 adapter interface.
- AOE: no Hermes gateway client; ACP path only. `src/hooks/hermes.rs` 371 + `hermes_yaml.rs` 428 = Hermes hook install for status (reference).
- hcom: Hermes plugin (`hermes_plugin/__init__.py` 1,532 + `plugin.yaml`) and `src/hooks/hermes.rs` 971 + `hermes_bridge.rs` 941 — hook-based injection + gateway chat bridge through Hermes `inject_message`; secondary integration path to evaluate against gateway attach.
- Claude stream-json: no donor implements it; all use the `claude-agent-acp` adapter. Only needed if we avoid Node adapters.
- Verdict: keep AC adapters; add ACP adapter; optionally port hcom's Hermes plugin hooks for status/receipts.

### 5. Session lifecycle / status / resume
- AC need: session instance state, ready/blocked/idle detection, resume args, transcript tail — currently partial in hc-core model.
- Donor: AOE `src/session` 163,583/118 (tmux-coupled) + `src/hooks` 7,889/14 (codex.rs 596, hermes.rs 371, hermes_yaml.rs 428, command.rs 1,202, json_settings.rs 657, status_file.rs 478, trust.rs 904, targets.rs 828, dir_guard.rs 1,059) + `status_hooks.rs` 771. Port: status-file/hook patterns and the ready/blocked manifest fields; reference the state machine.
- Secondary: hcom `instance_binding.rs` 2,442 + `instance_lifecycle.rs` 2,030 (launch-context capture, placeholder/canonical binding); CCCC `runtime/manager`, `native_codex`, `session_owner/receipt.rs`.
- Verdict: port hook/status patterns; no wholesale session module.

### 6. Daemon / local transport / auth
- AC need: local daemon with REST/WS, client library, auth/scopes, survives window closed; Windows-friendly transport (named pipe/loopback). Today: amsd has loopback HTTP + store (3,142 LOC) but no general session daemon.
- AOE: `src/daemon` 2,211/9 (websocket.rs, live.rs, runtime.rs, host_transport.rs) + `src/server` 203,676/121 (REST+WS API for sessions/panes) + `aoe-daemon-client` 9,537/13; ADR 0003: Unix-socket with peer credentials; Windows has no local daemon. Take API/client design, not transport.
- CCCC: `cccc-daemon` 208,849/526 (dispatch, server.rs, server_events_stream, server_terminal_attach, direct_channel+handshake/TLS, connect_transport, ops/) + `cccc-client` 1,203 + `cccc-contracts` 4,475; `cccc-session-node` 5,348 (cross-machine). Windows-supported. Take transport/auth patterns, not the 208k daemon.
- codeg: `codeg-protocol` 23,124/39 (wire types across desktop/server/CLI/MCP/computer helper), `codeg-db-schema` 14,676/139, loopback `/api` listener in app_state.rs. Good reference for protocol crate separation.
- Verdict: build AC's own small daemon; borrow AOE's client/daemon contract shape + CCCC/codeg Windows transport patterns.

### 7. Inbox / messages / delivery / receipts / ledger
- AC need: addresses, messages, four records, receipts, idempotency, inbox cursor, confirmation gates; currently amsd session-inbox pilot only.
- Donor: CCCC — core: `ledger.rs` + `ledger_index.rs` + `ledger_archive.rs`, `inbox.rs`, `mail_pending.rs`, `connect_delivery.rs`, `actors.rs`, `access_tokens.rs`, `capabilities`; contracts: `message.rs`, `message_args.rs`, `message_pins.rs`, `event.rs`; daemon ops: `messaging_inbox.rs`, `message_idempotency.rs`, `actor_delivery.rs` / `_render.rs` / `_worker.rs` / `_preamble.rs`, `session_owner/receipt.rs`, `dispatch.rs`, `mail_advisory.rs`. Docs: `docs/reference/architecture.md` (append-only `ledger.jsonl`, context/tasks/agents, cursor semantics, Send / Send+Reply / Mail, separate delivery/read/reply facts, idempotency namespace).
- Secondary: hcom `db` 9,977 (instances, sessions, events, subscriptions, notify), `messages.rs` 1,786, `delivery.rs` 3,683 + `delivery/` 2,342.
- Verdict: CCCC is the donor for semantics and selected modules (`message_idempotency`, inbox cursor, mail/inbox projections, receipt); map onto AC's four-record AMS spec. Apache-2.0.

### 8. MCP shim / agent-facing tools
- AC need: `ac-mcp` stdio shim exposing `ac_*` / `ams_*` tools (current amsd has `ams-mcp.rs` 196).
- Donor: CCCC `cccc-mcp` 21,395/41 — bootstrap, inbox_read, actions, backlog/context/history projection, local_sessions, file_read/file_send, code_mode, argument normalisation. Reference/port ideas (e.g. bootstrap returning session+recovery+inbox preview+next calls; explicit inbox read cursor).
- Verdict: reference; port patterns where small.

### 9. History / transcript parsers
- AC need: read/search/resume native sessions across harnesses.
- Donor: codeg-history 105,226/52 — one parser per harness: `codex.rs` 19,684 (+ code_mode 3,335, async_questions 485, desktop_attachments 494, file_citations 1,451, heartbeat 252), `claude.rs` 10,482, `opencode.rs` 8,682 (+1,416), `antigravity.rs` 6,304, `cursor.rs` 3,985, `codebuddy.rs` 3,783, `deepseek.rs` 3,719, `pi.rs` 3,636, `qoder.rs` 3,627, `grok.rs` 3,496, `kimi_code.rs` 2,843, `cline.rs` 2,704, `gemini.rs` 2,066, `kiro.rs` 1,558, `hermes.rs` 1,189, `openclaw.rs` 1,410, `acp_native.rs` 3,070, `mod.rs` 3,363, `summary_cache.rs` 467, `trae_usage.rs` 805, `agent_env.rs` 194.
- Match: strong, pure parsing (no tmux/session control). Direct port candidates; pick needed subset (hermes, codex, openclaw, grok, opencode, pi, claude ≈ 48k LOC raw, likely less if tests stripped).
- Secondary: hcom `transcript` 7,739/12; AOE `src/acp/transcript*` mostly ACP events.
- Verdict: port chosen parsers.

### 10. Hooks / status detection across harnesses
- AOE `src/hooks` 7,889 + `status_hooks.rs` 771; hcom `src/hooks` 31,280/26 — claude.rs 7,069, gemini.rs 3,039, codex.rs 2,278, opencode.rs 1,783, copilot.rs 1,640, antigravity.rs 1,248, runtime.rs 1,109, qoder.rs 1,036, cursor.rs 1,021, hermes.rs 971, hermes_bridge.rs 941, mod.rs 878, common.rs 3,118, claude_mod.rs 782, plugin_rpc.rs 434, pi.rs 375, family.rs 388, pi_family.rs 216, utils.rs 214 + plugins (opencode_plugin 1,221, omp_plugin 622, pi_plugin 577, hermes_plugin 1,532 Python).
- Verdict: hcom is the breadth donor for hook installers and hook-runner RPC; AOE for status-file/manifest-driven hooks. Port Hermes + Codex hooks first.

### 11. Process supervision, containers, worktrees, git
- AOE `process` 23,447/14, `containers` 9,376/12, `git` 8,554/12 (reference; Unix-flavoured); CCCC process_tree 7,200/9 + windows crates (port); AOE worktrees/containers are reference only (out of AC v2 core scope).

### 12. Web dashboard + HTTP/WS server (AOE) — corrected: major donor, not "reference only"

Earlier this analysis counted AOE `src/server` (203,676 LOC) and `web/` only as "different product / reference only". That was wrong: together they are the largest directly relevant asset in the set.

- `web/` — React + Vite + Tailwind v4 + react-router + @assistant-ui/react + react-markdown + shiki + @pierre/diffs + cmdk + lucide-react. 1,193 source files, ~209,700 LOC (717 files under `web/src/components`). Feature slices: `components/acp/` 156 files / 34,292 LOC (structured ACP session view: transcript cards, plans, approvals, composer, queue, conversation search, drafts, attachments, keep-context), `session-wizard/` 63 / 15,143, `diff/` 63 / 6,287, `live-terminal/` 17 / 2,049 plus `LiveTerminalView`, `MobileLiveTerminal`, `PairedTerminal`, `TerminalComposeSheet`, `MobileMainPane`, `MobileRightPanelPicker`, `MobileTerminalToolbar` (phone terminal + paired terminal), `plugin/` 16 / 4,775, `settings/`, `sidebar/`, `command-palette/` 6 / 514; auth pages (LoginPage, PasskeySettings, McpLogin, SandboxLoginDialog), push-health banner, projects, dashboard, files/diff panes. Playwright + Vitest suites included.
- Embedding: optional Cargo feature `web = ["rust-embed", "qrcode"]`; `build.rs` builds `web/dist` (needs Node/npm), served from `src/server/assets.rs`; without the feature the daemon still serves `/api/*`.
- `src/server/` — 203,676 LOC / 121 files. Full local daemon HTTP/WS API: sessions CRUD, `POST /api/sessions/{id}/send`, `/output`, `/surfaces`, ACP replay/approvals, queue, `live_ws.rs` (terminal streaming forwarder with single-writer live-send arbitration), `session_status_ws.rs`, `runtime_ws.rs`, `acp_ws.rs`, auth (`auth.rs`, `login.rs`, `passkeys.rs` WebAuthn, `token.rs`, `principal.rs`, `access.rs`, `access_requests.rs`, `session_credential.rs`, `secure_store.rs`, `rate_limit.rs`), `push.rs`/`push_send.rs`, `mcp_auth.rs`/`mcp_oauth_proxy.rs`/`plugin_mcp_socket.rs`, `peer.rs`, `sandbox_login.rs`. `docs/api.md` is a full HTTP API reference (auth: bearer/query/cookie; local Unix socket via peer credentials; `--read-only` mode; sessions, status values, surfaces, ACP replay, MCP, skills, plugins).
- ADR 0009 "The Daemon serves surfaces, Clients attach to them": runtime = `pane` | `worker`; surface = `terminal` | `structured`; `GET /api/sessions/{id}/surfaces` reports capabilities; clients attach/detach, one `live_send` writer, many readers; one approval broker (ACP `ServerCall` on worker, plugin snapshot/reply on pane); plugin-fed transcript for pane runtimes; web dashboard defaults to Structured, TUI to Terminal, laptop and phone alike.
- Implications for AC: AC's UI is React (app/src) inside Tauri and AOE's dashboard is React/Vite — same stack. AOE's web + server are the donor for AC's live terminal view, structured cards, approvals/confirmations, queue, session wizard, command palette, mobile terminal, auth/passkeys and the REST/WS contract. The tmux/pane dependency is the part to replace on Windows (CCCC ConPTY backend); the worker (ACP) runtime + structured view are the least tmux-coupled.
- Other donor UIs: CCCC web 107,561 TS (group chat + terminal; reference); codeg React frontend + Tauri 218k Rust (reference). AC's own Quiet Cockpit v4 design remains AC's visual identity; the v2 UI decision is now "port/adapt AOE web components onto AC's daemon + design tokens" vs "keep the small AC React app".

### 13. JWC outbound link — no donor. Only AC's decision record + v3 plan.
### 14. Voice dictation/TTS/brief/barge-in — no donor has AC's voice-first loop. (CCCC has voice-secretary/codex_voice contracts; not this.)
### 15. Mobile remote — CCCC web/phone, codeg mobile apps, AOE serve/phone: reference later.
### 16. Permissions/approvals/security — AOE `approvals.rs` 299, `permissions.rs` 156, `capability_probe.rs` 154, sandbox 1,718, trust.rs 904; CCCC capability allowlist + access tokens + pairing; reference for implementing AC's own confirm-by-default/scope rules (spec v1).

## Coverage verdict

Strong/portable: agent manifest (AOE), ACP client (AOE subset), Windows PTY/process (CCCC + hcom), inbox/receipt/ledger semantics (CCCC), history parsers (codeg), hooks (hcom/AOE), MCP tool patterns (CCCC), **AOE web dashboard + HTTP/WS server (React/Vite UI, live terminal, structured ACP view, approvals, queue, mobile terminal, auth/passkeys, REST/WS API)**.
Partial/adapt: session lifecycle, daemon transport (AOE Unix-only socket; CCCC/codeg Windows patterns), approvals, pane runtime → Windows ConPTY.
Gaps owned by AC: JWC outbound API link, voice, Quiet Cockpit UI, AMS four-record contract and confirm-by-default rules (CCCC closest).

Nothing from any donor should be merged wholesale: pick the modules listed above, port behind AC's own interfaces (`ac-core`, `ac-pty`, `ac-acp`, `ac-adapters`, `ac-daemon`, `ac-inbox`, `ac-history`), and keep MIT/Apache-2.0 notices.

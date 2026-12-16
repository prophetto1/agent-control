# Third-party source included in Agent Control

The following components are included as source. Their licenses and notices apply to the indicated portions. Keep this file and the license texts with distributions containing these components.

## CC-Panes

[wuxiran/cc-pane at 2efa4adf61fd5728e702f891bc8926ae5b908156](https://github.com/wuxiran/cc-pane/tree/2efa4adf61fd5728e702f891bc8926ae5b908156) · [MIT License](third-party/cc-pane/LICENSE) · Copyright (c) 2026 wuxiran and the CC-Panes contributors

- `crates/ac-pty/src/output.rs` adapts cursor recovery and rolling window tests from `cc-panes-core/src/services/terminal_output_cursor.rs`. AC works on original bytes and binds cursors to a single live terminal.

## CCCC

[ChesterRa/cccc at 1080769930c8d30a0f203293e3163b29e5c0198f](https://github.com/ChesterRa/cccc/tree/1080769930c8d30a0f203293e3163b29e5c0198f) · [Apache License 2.0](third-party/cccc/LICENSE)

- `crates/ac-pty/src/windows_job.rs` adapts Windows Job creation, handle assignment, kill-on-close and failure handling from `crates/cccc-runtime/src/process_tree/resource.rs` and `crates/cccc-runtime/src/process_tree.rs`. AC scopes the Job to a single terminal, creates it before launching the child, and bounds cleanup after a failed assignment.
- `crates/ac-pty/tests/windows_process_tree.rs` adapts the process lifetime checks from `crates/cccc-runtime/src/process_tree/windows_tests.rs`. AC observes actual process handles and exercises ConPTY, a detached descendant and a second terminal.
- `crates/ac-pty/src/input.rs` adapts the tracked input loop and bounded response writer from `crates/cccc-runtime/src/pty_input.rs` and `crates/cccc-runtime/src/terminal_response_writer.rs`. AC uses one dedicated writer per PTY, sends terminal replies and operator input in order, and blocks further input after an unconfirmed write.
- `configure_environment` in `crates/ac-pty/src/lib.rs` adapts environment selection from `crates/cccc-runtime/src/group_terminal.rs`. AC reconstructs the Windows child's environment from its launcher, applies explicit overrides and removes the two reserved inbox variables.
- `crates/ac-acp/src/process.rs` uses the same Windows Job setup from `crates/cccc-runtime/src/process_tree/resource.rs` for an ACP child launched over stdio. The AC version closes the pipes before bounded shutdown.
- `Writer` in `crates/ac-host/src/host.rs` adapts the single-controller rule from `crates/cccc-runtime/src/terminal_attachment_registry.rs`. AC uses an expiring credential tied to the live terminal. Viewers can read without holding control.

## Agent of Empires

[agent-of-empires/agent-of-empires at cabc21ce9c288e7f1300e0b77232ac004192e1d5](https://github.com/agent-of-empires/agent-of-empires/tree/cabc21ce9c288e7f1300e0b77232ac004192e1d5) · [MIT License](third-party/agent-of-empires/LICENSE) · Copyright (c) 2026 Nathan Brake

- The terminal profiles in `crates/ac-core/agents/` incorporate command and display metadata from `src/agents.rs` in AC's manifest format.
- `crates/ac-adapters/src/control/mod.rs` adapts the available session surfaces and resolved agent from `src/server/api/sessions/surfaces.rs` and `src/acp/resolved_agent.rs`. AC resolves each requested operation against its embedded profiles and holds a fixed profile, transport and session ID.
- `crates/ac-acp/src/list.rs` and the disposable discovery process in `crates/ac-adapters/src/acp.rs` adapt `src/acp/acp_client/list.rs` and `src/acp/session_listing.rs`. AC separates listing from loading, rejects conflicting IDs and cursor loops, enforces time and result limits, and retains the adapter's ordering.
- The ACP launch definitions in `crates/ac-core/agents/` adapt installed commands and arguments from `src/acp/agent_registry.rs`, with additional local profiles for Hermes and Grok Build. The opt-in probe in `crates/ac-adapters/src/acp.rs` adapts `src/acp/capability_probe.rs` to stop after initialization.
- `crates/ac-acp/src/` adapts the direct stdio connection, typed initialization, session selection, notifications, prompt and cancellation, close and test transport from `src/acp/acp_client/{spawn,handshake,session_identity,close}.rs` and `src/acp/acp_client/connection/{mod,establish,prompt,tests}.rs`. AC uses one local session per connection and refuses fallback on load errors.
- `crates/ac-acp/src/{lib,permissions}.rs` adapts deferred permission responses, per-request channels and exact option selection from `src/acp/acp_client/connection/mod.rs` and `src/acp/acp_client/{pending,permission_handlers}.rs`. AC accepts only one-time choices for an explicitly interactive turn. Ordinary prompts cancel permission requests.
- `crates/ac-host/src/tools.rs` adapts the tool call and tool update branches of `src/acp/acp_client/update_events.rs`. AC keeps bounded, controller-scoped status reports and the references of any still-pending permissions. It excludes the tool payloads.
- `crates/ac-adapters/src/detect/` adapts the screen matcher, recent-line regions, rule priorities and detector lookup from `src/tmux/detect/{manifest,region,mod}.rs`. AC evaluates its rendered terminal screen, compiles embedded rules on demand and reports unknown when no rule matches. Some test inputs come from `src/tmux/status_detection.rs`.
- The `antigravity`, `codex`, `copilot`, `cursor`, `droid`, `gemini`, `hermes`, `opencode`, `pi`, `qwen`, `vibe` and `shared` TOML files in `crates/ac-adapters/src/detect/manifests/` come from `src/tmux/detect/manifests/` at that revision. AC's `claude.toml` selects ten rules that can run on rendered text alone. AC omits rules that depend on hooks, window titles or input-box inspection.

The Cargo manifests and lockfiles list the separately resolved Rust packages. This notice covers the source ports above.

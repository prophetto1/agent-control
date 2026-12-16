# Windows terminal integration, revision 1

## Scope and review

Start from the fast-forward of AC's v2 prototype to local main at `68efccf`. The baseline Rust workspace passed 22 tests. Bring two existing implementations into the local Rust runtime. Both fit this first integration well. The desktop session list, native attachments, prompts, approvals and authentication keep their current behavior.

A caller chooses an explicit terminal transport for a new local session. AC resolves the built-in launch spec, opens a PTY, renders the agent's screen, and offers an advisory status with the matching rule. The caller can resize or stop that session. A local check can run a version query without starting a model turn. Existing sessions still use their native protocol.

## Code and licenses

| Source at fixed revision | Take | Adaptation and boundary |
| --- | --- | --- |
| [CCCC 1080769](https://github.com/ChesterRa/cccc/tree/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src) | `process_tree/resource.rs` Windows Job, `process_tree.rs` PTY ownership and wait, `process_tree/windows_tests.rs` descendant test | Store one Job per AC PTY. Use the child handle, close the Job on stop, observed root exit or drop, and clean up on setup failure. Exclude the global daemon registry, Unix groups, messaging and UI. Retain Apache 2.0 and identify modifications. |
| [Agent of Empires cabc21c](https://github.com/agent-of-empires/agent-of-empires/tree/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/tmux/detect) | `manifest.rs` compiler and priority matcher, `region.rs` recent rows and landmark logic, Codex, Hermes and shared TOML | Feed AC's rendered VT screen into the plain matcher. Compile bundled rules once. Exclude tmux, plugins, title and hook inputs, network, server and dashboard. Keep the MIT notice. |

### Integration contract

1. In `ac-pty`, retain portable-pty 0.9 and vt100. Add Windows-only win32job. Create the Job before launching. Registration failures fail the spawn and stop the child with bounded cleanup. Keep the reader draining during teardown. Answer each cursor query even across read boundaries. Preserve the direct-child behavior elsewhere.
2. In `ac-core`, declare optional PTY launches for Hermes and Codex. Preserve the primary gateway and app-server transports. Join the registry and terminal in `ac-adapters`. Refuse unknown and unsupported agents. Pass literal arguments without an intermediary shell.
3. Accept only bundled screen rules. Give the caller the matched rule and state, distinguish weak text hints, unknown screens and exited sessions. No match supplies no availability. A terminal PID, title, output or idle prompt cannot establish identity, delivery, authorization, readiness for an assignment or completion. No automatic sends, retries, scheduling, new listeners, persistent data, telemetry, HTTP endpoints, Tauri commands or UI changes. The diagnostic command only reports the selected agent and check result.

AC's local inbox keeps its existing binding, generation and turn checks. Sent, Received, Acted on and Decided stay separate. An eventual host may consume this module under its own authorized session binding.

### Verification and limits

Run the workspace tests, focused lint checks and native version checks. Exercise real Windows child and descendant lifetime across kill, drop and root exit, a separate live process, repeated stop, resize, split cursor requests and input. Verify running, waiting, idle, stale and unknown screen fixtures and a rendered PTY round trip. Use only disposable local processes. Check that the original inbox and native adapter tests still pass.

This is a first integration. [Windows Job inheritance](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) starts with assignment. Portable-pty exposes a running child, so a child spawned before assignment can escape. Proving pre-execution containment would require a launcher with atomic assignment. Screen word matches may be quoted in normal output. Keep findings advisory and use the runtime protocol for evidence. Defer the dashboard and real agent turns. Roll back by reverting the isolated imports, preserving the prototype merge.

Review scope for revision 1 covers the terminal and passive observation only. The plan skills are investigating-and-writing-plan-v2 and evaluating-plan-before-implementation. Execution and final checks use executing-approved-plans and evaluating-implemented-plan.

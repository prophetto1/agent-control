# Session control, revision 1

## Scope

AC resolves a harness name and the requested operation once. It holds the canonical profile, transport and exact session identifier together. The desktop continues to show Hermes and Codex. Its pollers and composer use the common adapter. Other Rust callers can create terminal or ACP sessions and explicitly load an ACP session. This removes duplicate desktop transport selection. It keeps ACP launch, terminal input and native session sends separate operations.

The [Empire session surfaces](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/server/api/sessions/surfaces.rs) and [resolved agent](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/resolved_agent.rs) are the source for capability resolution. Use AC's embedded registry and protocol clients. Retain MIT attribution. Runtime references include [Codex app-server](https://developers.openai.com/codex/app-server/), [ACP session setup](https://agentclientprotocol.com/protocol/v1/session-setup), [Tokio child ownership](https://docs.rs/tokio/latest/tokio/process/struct.Command.html#method.kill_on_drop) and [AC's transport specification](agent-control-specification-v1.md).

## Pre-implementation review

Inspection found two direct transport switches in the desktop and no shared session identity. A global default based solely on the profile's primary transport could start a different conversation for an existing target. Stream JSON is declared for Claude but has no working client here. A terminal PID cannot identify a conversation. Using the same success receipt for all writes would overstate what a process accepted. Handle each issue in the implementation below.

1. Add the common controller to `ac-adapters`. Map existing native targets only to their exact gateway or app-server. Use explicit structured and terminal requests for owned launches. Show effective capabilities per profile from implemented routes. No process or PATH scan on catalog reads. Reject unavailable operations, malformed identities and cross-transport sends. Bind each session to an immutable key. Use a separate ephemeral ID for owned terminals.
2. Reuse `hc-core` for native listing, transcript, fresh Hermes send and Codex CLI queuing. Preserve the normal and legacy transcript ordering, latest assistant, inferred status, timeouts and single-use attach semantics. Bound child lifetime on cancellation. Keep the gateway and app-server pollers independent with 2 and 3 second intervals and a 5 second retry. Guard against stale selections, including switching away and back.
3. Connect ACP creation, exact load, scoped updates and cancellable turns and PTY launch, input, resize, observation and stop. Expose transport-specific outcomes. Keep explicit operator sends separate from background reads. Never grant permissions, retry delivery, infer identity or promote an observation to a receipt. Keep project routines, inbox binding and decision history unchanged.
4. Update the Tauri dependency and use the shared entry point in the real pollers and send command. Keep existing wire data, tray behavior, settings, inbox mode and webview permissions. No new design, listening service, automatic send, remote push or changes to running user sessions.

## Acceptance

Exercise all catalog entries and aliases, operation mismatch, native read-only method logs and send routing, exact identity, cancellation, late selection and error isolation. Use disposable protocol peers for sends. Verify native read connections with counts only, ACP handshakes and terminal probes where available. Run the locked workspace, desktop, TypeScript, lint, formatting and dependency checks. Record limits with evidence. Revert this integration commit to restore the previous client boundaries.

Skills for this revision are investigating-and-writing-plan-v2, evaluating-plan-before-implementation, executing-approved-plans and evaluating-implemented-plan.

## Using the controller

Use [the CLI checks](../README.md#check-the-session-controller) to inspect the catalog and test native reads. The [Rust entry point](../crates/ac-adapters/src/control/mod.rs) exposes `Profile::resolve(name)`, `surfaces()`, `reader()` and `open(target)`. An alias resolves to the canonical profile. An explicit target chooses the operation. AC does not install another program or change transports after a failure.

| Target | Operator input | Success confirms |
| --- | --- | --- |
| `Existing(id)` | `Queue(text)` | The runtime issued an admission ID for the selected native target. Check the destination before retrying any unconfirmed submission. |
| `Structured { cwd, load }` | `Turn { text, cancel, budget }` | The matching ACP prompt returned its stop reason. Use `Some(id)` to load an exact session or `None` to create one. |
| `Terminal(cwd)` | `Keys(text)` | The PTY accepted literal input. Include a carriage return only when intended. Screen rules supply hints only. |

The host chooses a trusted absolute directory. Call `take_updates()` once and drain the receiver concurrently for ACP or drop the receiver explicitly if updates are unwanted. Use `close()` to release an owned process. Closing a native handle leaves the user's existing conversation alone. No operation marks an AMS delivery as received or transfers authority to an agent. Permission requests stay cancelled. The [Windows process limitations](windows-terminal-import.md#verification-and-limits) still apply.

## Revision 1 verification on Windows, December 15, 2026

The locked offline workspace passed 58 tests and a separate [multi-process test](../crates/ac-adapters/tests/session_control.rs). The latter placed only local fixtures on PATH. It verified the read-only method log, literal queue arguments, exact receipt, ACP load and turn, incompatible input refusal, and an actual ConPTY resize, input, output and shutdown. The fake gateway separately covered a mismatched resume, a misdirected transcript, and server requests sharing reply IDs. A missing, conflicting or ambiguous admission cannot create a successful receipt.

The desktop passed 6 tests, including late responses across selection changes, and built in debug mode. TypeScript, focused Clippy and formatting checks passed. The 100-file manifest, lockfile, crate, Tauri and frontend source inventory had SHA-256 `26701F117DD2B7781ED4BE2BD0990AD67EF57A4FD6361F02205AF0CE4AC932BE` before and after. Windows workspace metadata resolved only local AC crates and registry dependencies.

The installed app-server returned 30 Codex threads at the configured limit. The Gateway returned 4 Hermes sessions. The native reader rejected Oh My Pi. Grok Build, Oh My Pi and Hermes completed ACP initialization and shutdown. Codex, Hermes, Claude Code, Grok Build and Oh My Pi passed terminal version checks. The catalog has 17 terminal, 11 ACP and 2 native routes. The separate Codex and Claude ACP executables were absent. The independent tester also reported 18 focused checks passing and successful version probes through the three requested profiles and their aliases.

These checks left the live desktop and user conversations alone. No real model prompts, human approval dialogs, live transcript fetches or interactive harness behavior were verified here. The board remains Hermes and Codex only. The additional routes are available to Rust callers.

## Revision 2 plan and review, December 15

Extend `ef5a391` with read-only discovery through the same profile resolver. The [ACP list contract](https://agentclientprotocol.com/protocol/v1/session-list) treats listing and loading as independent capabilities. All three local ACP handshakes advertised both. The first revision could load an exact ID but had no way to find it. Follow Empire's [list-only client](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/acp_client/list.rs) and [isolated spawn](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/session_listing.rs) using the existing AC launch and shutdown code.

Use one disposable process per explicit request. Initialize and check list support, follow opaque cursors within time, page and item limits, and return the profile, transport, exact ID, reported directory and optional display metadata. Preserve the upstream order. Expose truncation and load support. Refuse conflicting IDs and cyclic cursors. A listed directory is untrusted metadata. Require the caller to select a trusted directory before any subsequent load. Never infer a native target from an ACP ID. Do not request a new session, authentication, transcript, load, prompt or permission during discovery. Keep the board and inbox unchanged.

The review ruled out polling every installed process from the desktop, assuming all listed IDs can be loaded, and printing metadata in diagnostics. Add a counts-only command. Check capability refusal, list-only operation logs, cursor handling, duplicates, time bounds, cross-transport identity and cleanup using disposable peers. Exercise safe listing against installed ACP adapters. Repeat the workspace and desktop checks. Revert this second change independently to remove discovery.

The plan, review, implementation and audit use investigating-and-writing-plan-v2, evaluating-plan-before-implementation, executing-approved-plans and evaluating-implemented-plan for revision 2.

## Revision 2 verification on Windows, December 15, 2026

Run [the counts-only checks](../README.md#check-the-session-controller) with `ac-session-check --acp <profile>`. In Rust, `Profile::list_structured().await` returns the private catalog and the `can_load` and `truncated` flags. An explicit `entry.load_in(trusted_directory)` requires the listed directory to match a separately selected directory. It reconnects to the same profile via ACP, checks load support again and requests the exact ID. The command line does not expose that operation.

AC follows up to 16 pages and retains at most 256 distinct entries. A page has 10 seconds and the list operation has 30 seconds after initialization. Repeated IDs for the same directory are deduplicated. Invalid identities, conflicting directories, repeated cursors and timeouts fail the request. The client reports the entries decoded by the ACP SDK. An upstream catalog may have its own filters or limits.

The three installed adapters returned 5 Grok Build sessions, 1 Oh My Pi session and 0 Hermes ACP sessions. No client limit was reached. The local Hermes reference in `acp_adapter/catalog.py` selects ACP-created conversations with messages. Its Gateway separately returned 4 active sessions. No live session was loaded. All temporary probe folders were released. Missing, unsupported and unknown profiles failed without a fallback.

The locked workspace passed 62 tests and the separate process test, including list-to-load using the original profile and exact ID. The desktop passed 6 tests and built again. TypeScript, focused lint and format checks passed. Both Windows dependency graphs used only AC paths and registry packages. The unchanged 101-file source inventory had SHA-256 `7A7FC9FE36E910FFC4984E2010684C53EBD08DA414A730B7F3627F9362435971`.

## Revision 3 plan and review, December 15

Harden the Windows terminal path from `c5bf260`. AC's terminal reader currently writes cursor replies synchronously. A blocked input pipe can stop the reader from draining output. The shared controller also writes on its async task. The reference material is [Microsoft's pseudoconsole guide](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session), [Tokio's blocking work guidance](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html) and CCCC's [response writer](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/terminal_response_writer.rs) and [tracked input](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/pty_input.rs).

Use one bounded input queue and dedicated writer thread per terminal. Serialize cursor replies with operator input. Keep screen parsing and process ownership separate. Reject overflow explicitly, bound the host's wait and confirm a write only after flush. Cancellation can stop queued requests and subsequent chunks. A synchronous OS write already in progress may finish later. Record confirmed progress on failure and prevent another submission on that handle after an uncertain write. Keep observation and explicit shutdown available. No automatic Enter, retry, grant, receipt or routing change.

The review excluded an unbounded queue and an independent blocking task for each keystroke. Test a blocked writer, cancellation, partial writes, queue saturation, raw input, CPR, parallel sessions and shutdown. Repeat the offline suite, desktop build and installed checks. Revert this change independently if needed. Revision 3 uses investigating-and-writing-plan-v2, evaluating-plan-before-implementation, executing-approved-plans and evaluating-implemented-plan.

## Revision 3 verification on Windows, December 15, 2026

The [writer](../crates/ac-pty/src/input.rs) accepts up to 64 queued frames per terminal. It writes input in chunks of at most 4096 bytes, checks cancellation between chunks and waits up to five seconds for flush confirmation. A failed or timed-out write reports how many bytes the underlying writer had confirmed. An abandoned or uncertain input leaves the handle unavailable for further typing. The operator can observe and close it. A confirmed byte count does not establish that a harness interpreted a command.

Four failure tests check a blocked writer, an abandoned input behind a cursor reply, response queue saturation and partial or failed flushes. A fifth test held back a real Windows shell's flush confirmation after input reached ConPTY. The shell returned the correct arithmetic answer. AC read it, refused a duplicate and confirmed exit while the writer was still paused. Three consecutive isolated runs passed.

The locked workspace passed 67 tests and the separate process test. The desktop passed 6 tests and built in debug mode. TypeScript and the Vite production bundle passed. The disposable bundle was recycled. Both native readers, all three ACP list and handshake checks, five terminal probes, strict focused Clippy and formatting passed. Both Windows dependency graphs used AC paths and registry libraries. The 102-file inventory stayed at SHA-256 `62B9D2808D927BD206A77F437EA110673EEA16FC579975EEC7371B7859DDDCBF`.

## Revision 4 plan and review, December 15

Apply the independent test feedback to `0cce9fe`. The restricted interactive run reported an access error for Grok, a SQLite open error for Oh My Pi and a DNS error for Claude. A later Windows run with disposable homes reached setup screens on all three and verified local navigation, resize and sibling isolation. The tester also found an inherited environment variable absent from the launcher but present in a PTY child. The independent receipt follow-up at `ef5a391` reproduced and then confirmed the correction of all four false admissions.

A presence-only reproduction with a deliberately cleared parent confirmed a registry-provided provider variable reappeared. A synthetic inbox ticket and port were also inherited. The [portable-pty 0.9.0 builder](https://docs.rs/crate/portable-pty/0.9.0/source/src/cmdbuilder.rs) imports registry values when constructed on Windows. [CCCC group terminals](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/group_terminal.rs) select an environment from the launcher process. Use that pattern together with explicit [child environment controls](https://doc.rust-lang.org/std/process/struct.Command.html#method.env_clear).

Rebuild the Windows PTY environment from the actual launcher and apply explicit launch overrides. Exclude both reserved inbox variables from ordinary AC terminal, ACP and native launches. Keep the explicit pilot's per-session credentials and existing provider configuration in the operator's environment intact. A provider-specific denylist would still allow unrelated registry variables to reappear. Retain the native executable resolver. Correct the reported Hermes readiness lint without changing its checks.

Verify a real PTY child using presence flags, test synthetic inbox exclusion across disposable processes, check the pilot regressions, and repeat local startup and resize in disposable homes with a restricted parent environment. Do not emit screen text, credentials or user configuration, authenticate, grant trust or submit model turns. Confirm exit, run strict lint including the native crate, and repeat the complete checks. Revert this change separately if required. Revision 4 uses investigating-and-writing-plan-v2, evaluating-plan-before-implementation, executing-approved-plans and evaluating-implemented-plan.

## Installed harness setup

Run `cargo test --locked -p ac-adapters --test windows_startup -- --ignored --nocapture` on Windows with all three executables installed. This opt-in test runs each harness under a fresh process with a small allowlist of Windows variables, an empty workspace and disposable home, profile, configuration and temporary directories. Oh My Pi uses its ordinary layout within the test home. The tester's earlier combination of two explicit Pi directory overrides caused a startup failure. The test checks known setup text privately and waits for screen changes after each resize. It reports only profile, setup result, redraw count and exit checks. It sends no keys.

The setup test may open login flows or contact the harness's services as part of the harness's own startup. Environment scoping does not sandbox an executable or isolate a Windows account. Installed programs can still use OS services, profile folders or credentials accessible to the account. Use a dedicated test account when that isolation is required.

Normal launches retain provider variables intentionally present in AC's process. The Windows PTY builder no longer forwards extra variables restored from the registry. Native commands, ACP and PTY launches exclude `AC_INBOX_TICKET` and `AC_INBOX_PORT`. The supervised inbox pilot still controls its own session-bound grants.

## Revision 4 Windows evidence, December 15, 2026

The isolated PTY presence check first reproduced the unexpected provider variable on `0cce9fe`. After the fix, both that variable and the synthetic inbox values stayed absent and the allowed parent marker was present. A Windows test also checks restoration of the launcher's PATH, explicit settings and case-insensitive removal of reserved names. The disposable Codex, ACP and terminal peers independently require that the marker survives and the pilot variables do not.

All three installed harnesses reached a setup screen in the opt-in test, rendered at 24 by 76 and 34 by 110 and stopped successfully. No input was sent by this test. The independent December 15 Windows terminal follow-up repeated the checks on the changed source with interactive keys using the async controller. Grok Build exited sign-in with Ctrl+Q. Oh My Pi changed the selected provider and accepted local search text. Claude Code changed theme selection and advanced to the login-method screen. Closing one terminal left the others running. The tester also confirmed environment isolation with a separate build. No account was connected and no model turn was run by either test.

The independent December 15 session-control follow-up also verified that valid queue confirmations worked while missing and wrong-thread Codex receipts, a Hermes no-op and an unknown Hermes admission all failed. The independent reports are external test records and remain separate from the public source tree.

### Transient Windows directory lock

One repeat of the Hermes listing check left an empty probe directory. The folder was removable shortly afterwards. A test holding a Windows directory handle for 125 milliseconds reproduced a failure with sharing violation 32. The original retry inspected `raw_os_error()` on the path-wrapped error from `TempDir::close` and missed it. The corrected code attempts a non-recursive removal of that same directory, checks the direct Windows result, and waits up to two seconds on transient errors. It never repeats the harness operation. The test failed before the fix and passed afterwards. The original failed run's empty directory was verified and removed.

### Final verification

The final Windows run passed 69 workspace tests and 6 desktop tests. The standalone multi-process test and the opt-in setup test for Grok Build, Oh My Pi and Claude Code also passed. Both native readers, five terminal version probes, three ACP handshakes and three ACP catalog checks passed. Three additional Hermes ACP list requests each used a private temporary root and left no probe folder behind. Disposable setup homes were removed and the temporary Vite bundle was recycled.

The Tauri debug build, TypeScript and production frontend bundle passed. Strict Clippy passed for `hc-core`, `ac-core`, `ac-acp`, `ac-pty` and `ac-adapters`, including their test targets. Focused formatting checks passed. Both locked offline Windows dependency graphs resolved local AC crates and registry packages only. The same 103-file inventory of workspace and desktop source, manifests and lockfiles had SHA-256 `439EA2E4DA13554339201D56AA1D633A43589B9E225053B0A40048A086EA579C` before and after the run.

This verifies the local Rust session control path, native desktop integration at build and test level, isolated sends, read-only discovery and live setup behavior. Signed desktop distribution, a live authenticated turn, live approval handling, ACP attachment to an operator's existing session and board controls for additional harnesses remain outside this verification.

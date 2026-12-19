# Agent Control desktop sessions · Five engineering gaps

**Technical assessment v1 · December 15, 2026 · Windows · AC `1b33858`**

**The first dependency is a host that keeps each session alive independently of the window.** The operator should be able to start work in one harness, answer a tool request from another, restart the desktop and return to the same running work. That journey is the acceptance test for these five gaps.

The findings below describe the checked-out source and the [recorded Windows verification](session-control.md#final-verification). The contracts and tests are proposals for review. The [product specification](agent-control-specification-v1.md) remains the governing document.

| Capability | Baseline | What a user must be able to do |
| --- | --- | --- |
| [Multi-harness desktop interface](#multi-harness-desktop-interface) | Incomplete | Pick a supported harness, directory and operation, then see the correct session and its live output. |
| [Persistent managed sessions](#persistent-managed-sessions) | Incomplete | Quit and reopen the desktop while the same local worker continues. |
| [Interactive tool approvals](#interactive-tool-approvals) | Missing | Inspect a pending action, approve or decline it once and see the outcome in the right session. |
| [Full embedded terminal interface](#full-embedded-terminal-interface) | Missing | Use an interactive terminal inside AC with live output, keyboard input, resize and faithful redraw. |
| [Session recovery and reconnection](#session-recovery-and-reconnection) | Missing | Distinguish a live reconnect, a saved conversation and interrupted work with an unknown outcome. |

**How the six proposed modules fit these five gaps.** The desktop combines session discovery with the structured conversation view. The supervisor supports both persistence and recovery. Tool approvals and the embedded terminal each need their own controls. Reliable inter-agent messaging is the sixth module and remains a separate extension of the existing inbox.

## What the evidence covers

The [Windows catalog](windows-terminal-catalog.md) has 17 terminal profiles. Eleven profiles also declare a command for the Agent Client Protocol (ACP), which carries structured turns and tool requests. A profile describes a route. Installation, authentication and successful use each require separate evidence.

| Harness | Verified in the recorded checks | Next desktop proof |
| --- | --- | --- |
| Hermes and Codex | Native readers, desktop integration and controlled send tests | Keep read-only selection, status accuracy and per-target receipts working beside managed sessions. |
| Grok Build and Oh My Pi | ACP initialization and catalog listing, plus terminal setup, input and redraw | Exercise a real structured turn and a separate interactive terminal. Verify exact resume only when supported. |
| Claude Code | Terminal setup, input and redraw. The optional ACP executable was absent. | Start with terminal operation. Enable structured controls only after checking the installed adapter. |

The [ACP checks](acp-integration.md#windows-verification-december-15-2026) and [startup checks](session-control.md#installed-harness-setup) did not establish authenticated model turns for these three additional harnesses. In the [catalog comparison](session-control.md#revision-2-verification-on-windows-december-15-2026), Hermes returned four live gateway sessions and zero ACP catalog entries. The board must preserve both sources and explain their different coverage.

## Shared design

```text
React board       Structured conversation       Terminal       Needs You
      \                    |                       |             /
       +-------------- Tauri desktop client --------------------+
                               |
                    Local per-user connection
                               |
             AC session host and live session registry
                 |                |                  |
           Native reader      ACP worker       ConPTY worker
           and queue          and responder    and byte stream
                 |                |                  |
          Existing runtime    Owned process     Owned process
```

Keep the existing [session controller](../crates/ac-adapters/src/control/mod.rs) as the only place that resolves routes. The host keeps its live handles. The desktop subscribes to state and requests actions. The optional [inbox daemon](../crates/amsd/src) continues to handle messaging and receipts separately. The harness owns conversation history.

| Identifier | Proposed use |
| --- | --- |
| `SessionKey` | Reuse the controller's canonical profile, transport and opaque session ID. Keep the fields separate across the desktop boundary. |
| `host_instance` and `generation` | Identify this host process and this specific activation of the session. Reject commands from an older lifetime even when the same conversation ID reappears. |
| `operation_id` | Correlate a single operator action with its result. A duplicate request on a live host returns the existing result or pending state. If the record is lost, show an unknown outcome and require reconciliation. |
| `cursor` | Track the last applied event or byte offset within one stream and generation. Never use a terminal byte offset to resume a conversation event stream. |

### Multi-harness desktop interface

**Current code.** The [Tauri board and send command](../app/src-tauri/src/lib.rs) poll Hermes and Codex and route sends through `Target::Existing`. The [React board](../app/src/Board.tsx) stores two lists and infers family from the row key. [Settings validation](../app/src/useAppState.ts) also knows only those families. Extending the dropdown alone would leave selection, routing and saved preferences inconsistent.

**Proposed behavior**

1. Build the launcher from `Profile::all()` and `surfaces()`. Distinguish configured, available, missing and unchecked routes. Run explicit capability checks without launching every agent on refresh. Show failures alongside the affected route.
2. Present **Open live session**, **Load saved conversation** and **Start new session** as separate actions. For a new session, choose the harness, route and working directory. For an ACP load, require advertised support and match the operator-selected directory to the listed one using `load_in`.
3. Use one row model with a stable key, title, directory, route, owner, status source, available actions and pending count. Preserve the existing filters, saved prompts and Coordinator restrictions. Revalidate the target in Rust before each action. Ignore stale responses after a selection change.
4. Render ACP updates as a structured conversation. Keep message fragments, tool calls and results associated with their turn. Offer a terminal view only for a live terminal connection. Choosing a different transport must never silently create another session.

| Route | Input | Success means |
| --- | --- | --- |
| Existing Hermes or Codex session | `Queue` | A matching admission receipt. Check the destination for evidence of receipt by the agent. |
| Managed ACP session | `Turn` | A final stop reason for the submitted turn. Render partial output while waiting. |
| Managed terminal | `Keys` | The input writer confirmed the bytes. The program's response is separate evidence. |

**Source candidates.** Adapt Empire's [shared session facts](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/session/projection.rs), [transcript model](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/transcript.rs) and [structured session views](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/web/src/components/StructuredSessionStack.tsx) to AC's existing interface.

**Acceptance check.** Give two different transports the same title and opaque ID. Switch A → B → A with delayed responses. Only the selected generation may update the detail pane. A missing adapter disables just that route. Refresh and selection produce no new turn, resume or terminal launch.

### Persistent managed sessions

**Current code.** A Rust caller holds a `Session`. Dropping a [PTY handle](../crates/ac-pty/src/lib.rs) initiates termination. Abandoning an [ACP prompt](../crates/ac-acp/src/session.rs) tears down its worker. The normal window close handler hides the window outside pilot mode. Hiding it leaves the desktop process running.

**Proposed behavior.** Give one per-user background process ownership of the managed sessions. A Windows named pipe restricted to the local user is a candidate for desktop communication. Keep the host independent of desktop shutdown, with one active host per user, a version handshake and explicit shutdown. The tradeoff is another process to install, update and diagnose.

- Let one worker own each active handle. Serialize writes per session and allow cancellation, output and permission responses to proceed while a prompt is running. Never hold the global registry lock across an adapter call.
- Take `Session::take_updates()` once. Drain it while the UI is absent. The [ACP receiver](../crates/ac-acp/src/lib.rs) has a 512-notification bound. If a subscriber falls behind, retain a bounded view and signal any gap. Surface transport overflow as a failure.
- **Detach** releases a view. **Cancel turn** asks the agent to stop its current turn and waits for the actual result. **Stop session** closes only the selected owned worker. Native sessions remain under their runtime's control.
- Keep **Quit desktop** separate from **Stop host and managed sessions**. Show which active workers would be affected before stopping the host. Do not auto-replay work after a crash.

**Source candidates.** Empire's [worker supervisor](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/supervisor/mod.rs) and [lifecycle tracking](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/runner_lifecycle.rs) cover ownership and stale workers. CCCC's [runtime manager](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/manager.rs) and [registry](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/registry.rs) provide reference points for tracking active handles.

**Acceptance check.** Start two disposable workers that emit increasing counters. Exit the entire desktop client, verify its process ended and reopen it. Both workers must retain their generation and show progress during the gap. Stop one and confirm its process tree exits while the other keeps counting.

### Interactive tool approvals

**Current code.** The [ACP request handler](../crates/ac-acp/src/lib.rs) answers every `session/request_permission` with `Cancelled`. The [existing protocol test](../crates/ac-acp/src/tests.rs) expects this result. The [inbox confirmation screen](../app/src/InboxPilot.tsx) authorizes agent-requested messages. A permission to use a tool has a different recipient, lifetime and effect.

**Proposed round trip**

1. When an interactive ACP worker receives a request, validate the session and active turn. Keep the responder in the host. Generate a single-use request reference bound to the host, generation, session, turn and tool call. Keep the current cancellation behavior for unattended probes.
2. Show one pending item in **Needs You** and the corresponding conversation. Include the harness, project, requested operation, relevant arguments, available one-time choices and expiry. Treat agent-supplied labels as plain text. Keep credentials and full argument bodies out of desktop notifications and logs.
3. Return the exact advertised `optionId` for a selected `allow_once` or `reject_once` option. An explicit rejection and cancellation are different outcomes. Omit persistent grants. If no usable one-time choice exists, explain the limitation and allow cancellation.
4. Resolve the request once in the host. A second click, a stale card or an option belonging to another tool cannot reach the worker. While the desktop is disconnected, retain pending requests only until their deadline or turn end. A turn cancellation settles outstanding requests as cancelled where the connection is alive.
5. Show **Awaiting tool result** after approval. Render the eventual tool result separately. A disconnected responder leaves the outcome unconfirmed. Terminal prompts remain interactive in the terminal. Screen rules can flag attention but cannot authorize a tool or type a reply.

**Source candidates.** Reuse the request mapping from Empire's [permissions bridge](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/permissions.rs), [approval records](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/approvals.rs) and [approval card](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/web/src/components/acp/ApprovalCard.tsx). Keep AC's one-time decision policy in the host.

**Acceptance check.** Send the same tool call ID from two disposable peers. Allow one operation and reject the other. Assert one correct response per peer. Repeat with a double click, a cancelled turn, a window restart, an expired request and a stale generation. Confirm that a terminal prompt and an inbox confirmation cannot resolve either ACP request.

### Full embedded terminal interface

**Current code.** The [ConPTY reader](../crates/ac-pty/src/lib.rs) already processes output, responds to terminal queries, maintains a rendered screen and retains a 64 KiB diagnostic tail. The [writer](../crates/ac-pty/src/input.rs) serializes input and blocks further typing after an uncertain write. Neither the plain screen text nor the lossy diagnostic tail can restore a full interactive terminal.

**Proposed data flow**

| Step | Host responsibility | Desktop responsibility |
| --- | --- | --- |
| Attach | Atomically capture a screen snapshot with size, cursor, modes and a stream offset. Subscribe from that offset without a race. | Mount a terminal emulator such as xterm.js. Apply the snapshot with input disabled, then consume live frames. |
| Stream | Publish bounded binary frames with start and end offsets. Keep draining the PTY if a viewer stalls. | Preserve split UTF-8 and escape sequences. Ignore duplicate ranges. Request a fresh snapshot if bytes are missing. |
| Control | Grant one writer at a time. Check the current lease and generation for each write and resize. Keep the host responsible for terminal query replies. | Let observers read only. Forward intentional keyboard and paste events. Suppress emulator-generated replies during replay and avoid double replies during live output. |
| Resize | Validate dimensions and apply the latest controller size in stream order. | Coalesce rapid size changes. An observer resizing its window cannot change the agent's terminal. |
| Disconnect | Revoke the writer lease. Retain the live worker and bounded output. | Reopen read-only until control is granted. Never replay keystrokes, paste or an uncertain write. |

A snapshot must preserve the active buffer and rendering state, including alternate-screen applications. If the mirror cannot represent a mode faithfully, mark the view incomplete and offer a safe redraw. Keep raw terminal output out of persistent logs. Disable automatic clipboard writes, link launching and other host actions triggered by untrusted terminal output.

**Source candidates.** Adapt CCCC's [viewer and control attachment](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/terminal_attach.rs), [screen mirror](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/terminal_snapshot.rs), [output controller](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/web/src/components/agentTerminal/terminalOutputController.ts) and [replay guard](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/web/src/components/agentTerminal/terminalReplayWriteGuard.ts). Preserve AC's Windows process and input handling.

**Acceptance check.** Use a disposable terminal fixture with color, wide characters, a split multibyte character, cursor motion, an alternate screen and a cursor-position query. Resize, stall one viewer, disconnect during output and reconnect. Check the screen, cursor and next input against a continuously connected reference. Count exactly one query response. A stale writer must produce zero bytes.

### Session recovery and reconnection

**Current code.** AC can list saved ACP sessions, request an exact load and reconnect native readers. A newly launched terminal receives an ephemeral UUID. AC lacks a shared registry that can establish which worker still owns a live session after the desktop disconnects.

**Proposed recovery rules**

| What AC can establish | Operator action | Required behavior |
| --- | --- | --- |
| Same host, same generation, continuous stream | Reconnect | Subscribe from the last acknowledged cursor. Preserve pending requests that remain live. |
| Same worker, cursor older than retained data | Refresh view | Replace the view with a consistent snapshot or show a visible history gap. Continue at a new cursor. |
| Native Hermes or Codex runtime still lists the exact session | Reopen | Refresh via the native reader. Preserve passive reads and verify the target again before sending. |
| Only saved ACP history remains | Load saved conversation | Require an explicit action, supported load, matching directory and exact returned ID. A failed load must never fall back to creating a new session. |
| Terminal host died, Windows restarted or an external console was never managed | Inspect status or start separately | Mark the former terminal unavailable. A new launch gets a new identity. A screen capture cannot reattach a running process. |
| Connection failed after a send, approval or launch | Review uncertain outcome | Inspect the original runtime or host record. Preserve uncertainty if no result exists. Never retry automatically. |

Keep minimal per-user recovery metadata separate from provider credentials, the inbox ledger and settings. Store the last session reference, generation, timestamps, last known state and safe operation references. Keep live handles, permission responders, tokens, prompt bodies and raw terminal bytes out of that record. Reconcile stored metadata against the live host on startup. A PID, window title or working directory alone cannot establish ownership.

**Source candidates.** Use CCCC's [recovery records](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/process_recovery.rs) for uncertain outcomes and [initial terminal output](https://github.com/ChesterRa/cccc/blob/1080769930c8d30a0f203293e3163b29e5c0198f/crates/cccc-runtime/src/terminal_initial_output.rs) for replay versus snapshot selection. Empire's [replay logic](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp/event_store/replay.rs) illustrates gap detection. AC needs bounded replay without maintaining a second permanent transcript.

**Acceptance check.** Interrupt the client before and after a submission acknowledgment. Then terminate the test host, restart it and reuse a conversation ID with a fresh generation. Old event cursors, control leases and approvals must fail. Confirm zero duplicate launches or sends. Verify an unavailable terminal stays unavailable until the operator explicitly starts new work.

## Proposed desktop and host contract

These names illustrate the required behavior. They are private local operations under consideration, with no public network endpoint.

| Operation | Input and return value | Failure rule |
| --- | --- | --- |
| `list_profiles`, `list_sessions` | Return route availability, live rows, stored entries and source-specific errors. | Preserve data from healthy providers and mark stale rows. |
| `open_session` | An operation ID, canonical profile and explicit target return a reference to a session generation. | Reject unsupported targets, untrusted paths and mismatched IDs before exposing controls. |
| `subscribe`, `detach` | A reference and optional cursor yield a snapshot or deltas. Detach releases the subscription. | A missing generation invalidates the view. A cursor gap requires resynchronization. |
| `submit`, `cancel_turn` | A reference and operation ID select one typed action. Return admission, stop reason or write confirmation as appropriate. | Reject the wrong input type. Report uncertainty if the result cannot be confirmed. |
| `list_pending`, `resolve_permission` | Return pending requests. Resolve one by exact reference and option ID or cancellation. | Reject expired, consumed and foreign responses. |
| `claim_control`, `resize`, `release_control` | A terminal controller holds a revocable lease. Include it on all keyboard writes and resizes. | A disconnected controller loses its lease. An observer cannot write. |
| `stop_session` | An explicit request stops one owned generation and returns the verified exit result. | A close timeout is unconfirmed. Never terminate an unrelated or externally owned process. |

## How to verify the complete journey

Use disposable peers for failure injection. Extend the [controller tests](../crates/ac-adapters/tests/session_control.rs), [ACP tests](../crates/ac-acp/src/tests.rs) and [Windows process tests](../crates/ac-pty/tests/windows_process_tree.rs). Keep real account checks separate from the [isolated setup test](../crates/ac-adapters/tests/windows_startup.rs).

1. Open the board with Hermes and Codex visible. Launch Grok Build over ACP and a separate Oh My Pi terminal. Add Claude Code via terminal. Verify that the rows show the actual routes and each action reaches only its intended target.
2. Send a harmless test prompt, switch to another session during output and answer a one-time tool request from **Needs You**. Verify the original session receives the right decision and displays the actual result. Use a protocol fixture for deterministic approval tests and record live coverage separately.
3. Exit the desktop process during output, reopen it and confirm the same host and worker generations. Check terminal redraw and the conversation's newest event. Verify no extra process, prompt or tool execution appeared.
4. Stop one owned worker. Simulate host loss, a stale approval and a disconnected write in disposable sessions. Check the recovery table above for each outcome. Verify the native sessions remain usable.
5. Record the build, harness version, route, observed outcome, process counts and redacted evidence for each check. Mark unsupported, untested and failed operations separately. A successful version probe or setup screen cannot close an interactive gap.

The highest-value first demonstration is **one live managed conversation and one live terminal surviving a full desktop restart**. The remaining tests establish which harnesses can make the same guarantee.

## Source and scope

The code references use the same pinned Empire and CCCC revisions as [AC's source notices](../THIRD_PARTY.md). They identify candidates for selective reuse. Record ported files and preserve applicable notices when source is incorporated. Neither reference application needs to run alongside AC.

The five gaps concern local session control. Message delivery history, scheduled coordination, remote access, voice features, installer work and changes to the governing specification remain separate.

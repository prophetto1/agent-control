# AC structured agent sessions, revision 1

## Scope and review

An AC caller selects a built-in profile and explicitly chooses ACP. AC starts a local process, negotiates capabilities and can open a new session or load an exact session ID. The caller can observe updates, submit a text turn, cancel and close. This path avoids parsing a terminal to find a session ID or decide whether a turn finished. The interactive PTY tests proceed separately.

Port the relevant [Agent of Empires client](https://github.com/agent-of-empires/agent-of-empires/tree/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/acp) source with its MIT notice. Use the [Rust SDK](https://docs.rs/agent-client-protocol/5.9.0/agent_client_protocol/) for wire behavior. The protocol contracts are [stdio](https://agentclientprotocol.com/protocol/v1/transports), [initialization](https://agentclientprotocol.com/protocol/v1/initialization), [session setup](https://agentclientprotocol.com/protocol/v1/session-setup) and [turns](https://agentclientprotocol.com/protocol/v1/prompt-turn).

The pre-implementation review found three corrections. A bare Grok invocation can enter the interactive CLI. The installed version offers `grok agent stdio`. Oh My Pi offers `omp acp`. The prototype's Codex and Claude ACP declarations use automatic package acquisition. Replace those declarations with installed adapter names. Preserve the existing desktop and primary protocols. A successful CLI version check alone gives no evidence that ACP works.

## Implementation contract

1. Add an AC-owned `ac-acp` crate for typed ACP v1 stdio using the ordinary Rust SDK. Port Empire's initialize, session setup, scoped updates, prompt, cancellation and close paths. Retain the Windows process lifetime policy, hide console windows and bound setup, cancellation and shutdown. Drop or failure releases the owned process. Suppress child stderr and raw protocol errors in diagnostics.
2. Expose explicit launch and an initialize-only capability probe in `ac-adapters`, backed by `ac-core` manifests and aliases. Add the compatible launch definitions from Empire and the local CLI checks. Use native executables, literal arguments and absolute working directories. Never silently download, change transport, create a replacement for a failed load or retry a prompt. Listing profiles must launch nothing.
3. Only accept updates from the selected session. A turn is exclusive and its outcome comes from the matching prompt reply. A dropped or indeterminate turn cannot leave a client available to send again. Cancel permission requests. Do not offer file, terminal or automatic approval capabilities. Do not expose raw protocol content in the diagnostic command.
4. Keep the existing Hermes pilot, Codex app-server, terminal and desktop controls, AMS receipts and project routines unchanged. ACP is opt-in. No new service, persistent store, automatic send, authentication, GUI or deployment. Live probes stop after initialize. They use disposable working directories. The caller remains responsible for selecting a trusted installed CLI and authorizing any real turn.

## Verification and rollback

Test with a local protocol peer, including foreign updates, early replay, failed load, unsupported version, errors, cancellation, denied permissions, close and process cleanup. Check the installed Hermes, Oh My Pi and Grok Build handshakes separately. Check the locked workspace, focused lint and formatting, and the Windows dependency graph. Record results and limits here. Revert this isolated commit to restore the terminal milestone.

The skills applied to this revision are investigating-and-writing-plan-v2, evaluating-plan-before-implementation, executing-approved-plans and evaluating-implemented-plan.

## Calling the adapter

Use the [diagnostic commands](../README.md#check-local-acp-support) for capability discovery. `--list` reads the compiled catalog. A named check or alias runs only the selected local program with its ACP arguments. A missing executable or unsupported profile returns an error. AC neither installs an adapter nor falls back to a terminal.

Rust callers on a Tokio runtime can use the [registry entry point](../crates/ac-adapters/src/acp.rs).

1. Call `ac_adapters::acp::launch(profile, &cwd).await` with an absolute, trusted directory. Inspect `capabilities()`. For discovery alone use `probe_agent(profile).await`.
2. Consume the client with `new_session().await` or `load_session(id).await`. Both return an `AcpSession` and `SessionUpdates`. An unsupported or failed load ends that connection without creating a session. Keep the returned session ID scoped to its profile. No registration with AMS occurs.
3. Drain `updates.next().await` concurrently for the selected session. The queue holds up to 512 notifications including load replay. An overflow fails the connection. Drop the receiver if the caller explicitly needs no stream. Treat session content as private.
4. For an authorized text turn, pass the text, a cloned `CancellationToken` and a time budget to `session.prompt(...).await`. Cancel from the other token handle. The reply carries the stop reason. If no reply arrives within ten seconds after cancellation, the client disconnects. An interrupted or failed send must be reconciled before any new attempt.
5. Call `session.close().await` to release the session and stop its process. AC sends `session/close` only when advertised. It never calls `session/delete`.

The launch inherits the operator's process environment. The adapter may use its own configuration. AC does not request authentication or provide host filesystem or terminal services. As with the [PTY host](windows-terminal-import.md#verification-and-limits), a child created before Windows Job assignment can escape that Job.

**December 16 extension.** Ordinary prompts and probes continue to cancel permission requests. For a turn supervised by a person, obtain `session.permission_inbox()?` before starting `session.prompt_interactive(...)`. Drain updates while another task inspects and answers requests. Keep the inbox handle private to the controller. The [Windows host API](windows-session-host.md#answer-a-tool-request) handles this for separate client processes.

## Windows verification, December 15, 2026

The catalog contains 11 explicit ACP launch profiles. Three native ACP executables were available on this machine. All three answered `initialize` and passed shutdown and temporary directory cleanup. These are the capabilities the agents reported. The checks did not exercise these operations against live sessions.

| Profile | Local command | Load | List | Close |
| --- | --- | --- | --- | --- |
| Grok Build | `grok agent --no-leader stdio` | Yes | Yes | Yes |
| Oh My Pi | `omp acp` | Yes | Yes | Yes |
| Hermes | `hermes acp` | Yes | Yes | No |

The first Hermes check reached shutdown and failed to remove its working directory. A bounded Windows retry for the empty directory resolved the issue in two subsequent runs. The negative checks for missing `codex-acp` and `claude-agent-acp`, an unsupported transport and an unknown profile all refused to start. The other configured ACP paths remain unverified on this machine.

The locked offline workspace suite passed 50 tests. Twelve [ACP tests](../crates/ac-acp/src/tests.rs) exercise a local protocol peer and Windows child cleanup. They cover replay, foreign session traffic, permission cancellation, failed loads, protocol mismatch, timeout, abandoned turns and closure. Nine adapter tests include registry and alias checks. The remaining 29 cover the core, terminal host, local inbox and native clients. Focused Clippy and formatting checks passed. All five [terminal version checks](windows-terminal-catalog.md) still passed.

The Windows dependency graph used registry crates and local AC paths only. The 96-file source inventory had the same SHA-256 before and after verification, `EEEEBF10669DB4538E4FDEF1DCE8ED20C1B5BADFA5B1E3437DD8E2599D5C49F4`. The inventory included workspace manifests and lockfile, crates, frontend source, and Tauri manifests, lockfile and source. No real prompts, authenticated session loads or workflow decisions were tested.

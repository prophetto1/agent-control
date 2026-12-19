# Windows session manager

The Windows host owns live terminals and managed chats. The desktop and CLI use the same local named pipe. You can quit the desktop and return to a running worker while the host stays alive.

## Use the Windows desktop

### Use Chats

1. Select **Chats → New chat** on the regular Windows board. Choose a harness and a trusted working folder, then select **Start chat**. The menu lists supported profiles. The host must be able to find the installed Agent Client Protocol (ACP) adapter on its PATH. The adapter runs with its configured account and access. Desktop prompts decline new ACP permission requests.
2. Type a message and press Enter to send or Shift+Enter for a new line. Each message can use up to 16 KiB of UTF-8 text. One reply can run at a time. **Cancel reply** requests a stop for that turn. Wait for the outcome before sending again.
3. To return later, open **Board** or quit from the tray. Reopen **Chats** and select the same short session ID. Hover over the row to see the full ID. Unsent drafts stay in memory during navigation and disappear on exit. Existing board threads stay separate.
4. If the connection drops, choose **Reconnect** and check the list or transcript before repeating an action. A slow launch or send may have succeeded. The desktop never resends automatically. A host restart ends recovery.
5. To end an idle chat, select **Close chat** in the header and confirm. This removes the host’s in-memory history. An interrupted chat stays read-only until you dismiss it the same way. An adapter may keep its own history.

Chats show recent public messages and turn outcomes. A notice appears if older events are missing. See [host retention and CLI commands](#manage-a-live-acp-conversation) for the limits. The inbox pilot has no desktop chat or terminal controls.

### Use Terminals

Open **Terminals** in the top bar. Opening either **Terminals** or **Chats** connects to a running host or starts a hidden copy of the application in host mode. The normal session board keeps its drafts and selection.

1. Choose an available harness, browse for a folder you trust or enter its absolute path, then select **Launch**. The host resolves a native executable from its own PATH and the built-in profile. Availability checks only executable resolution. Sign-in and setup happen inside the harness.
2. A new terminal requests control. Type in the terminal or use **Esc**, **Ctrl+C** and **Enter**. Paste accepts a single line of plain text up to 16 KiB. Press Enter separately to send it. The controlling view resizes the terminal to the window.
3. Choose **Release** to keep watching. **All terminals** and **Board** leave the worker running. Reopening an existing terminal starts in view-only mode. If the screen is wider than the panel, scroll across it or enlarge the window. Select **Take control** to type and fit it to this window.
4. To end a session, take control and select **Stop**, then **Stop terminal**. This ends the worker and its assigned child processes. Hiding or quitting the desktop preserves the worker while its host stays alive.

The desktop can attach to terminals launched by this host, including CLI launches. A conversation listed on the ordinary Hermes or Codex board does not automatically become a managed terminal. No terminal bytes, control tokens or folder choices are added to the saved board settings.

The standalone launcher has its own [profile list](../app/src-tauri/src/terminals.rs). Adding a manifest to the internal registry does not publish it to the menu. Pi (`pi`) and Oh My Pi (`omp`) are distinct. Oh My Pi remains available for internal CLI tests. The desktop excludes it from new launches and keeps existing workers accessible for supervision and shutdown.

### Control and reconnect

The host permits one controller per session. A second controller and CLI input, resize or stop requests receive `control_busy` while that control is active. A valid controller read or write renews the 15-second lease. Abandoned leases expire. A stale credential fails even after the original writer has left. If a connection breaks, inspect the session before sending anything again.

The first frame contains the visible screen, supported modes, dimensions and byte offset from one read boundary. Later frames use byte offsets. A viewer refreshes the screen after another client resizes it. A gap in retained output triggers a visible notice and a new snapshot. Earlier scrollback and unfinished escape sequences cannot be reconstructed from a visible screen. Only keyboard and explicit paste events send input. The host handles terminal cursor queries.

If an older host is still running, finish its work and shut down the empty host before using the new desktop controls. To refresh a changed PATH, restart the empty host from an environment that has the updated PATH.

## Run it from PowerShell

Run in the Agent Control checkout. Use a directory you trust and an installed [terminal profile](windows-terminal-catalog.md). This example launches Oh My Pi with the current user's environment. It sends no input.

```powershell
cargo build --locked -p ac-host
$ac = (Resolve-Path .\target\debug\ac-host.exe).Path
$server = & $ac start | ConvertFrom-Json
$serverId = $server.host
$work = (Get-Location).Path
$worker = & $ac launch $serverId omp $work | ConvertFrom-Json
$session = $worker.terminal.session
& $ac list
(& $ac screen $serverId $session | ConvertFrom-Json).text
```

Close PowerShell. In another window from the same checkout, list the workers and select the exact session ID you saved. Multiple sessions may use the same profile.

```powershell
$ac = (Resolve-Path .\target\debug\ac-host.exe).Path
$server = & $ac list | ConvertFrom-Json
$server.terminals | Format-Table
$serverId = $server.host
$session = Read-Host 'Session UUID to inspect'
(& $ac screen $serverId $session | ConvertFrom-Json).text
& $ac resize $serverId $session 34 110
```

Use `& $ac stop $serverId $session` to stop that worker and its assigned process tree. Use `& $ac shutdown $serverId` to close the host when empty. If a worker exits on its own, the host removes it from the list. To run the host in a dedicated console instead, use `serve` and keep that console open.

## Manage a live ACP conversation

The same Windows host can own a structured Agent Client Protocol (ACP) conversation beside a terminal. The following commands use the CLI built above. Opening a chat starts the installed adapter in a trusted directory. It can use that adapter's normal profile. Choose an account and directory appropriate for the work.

```powershell
$ac = (Resolve-Path .\target\debug\ac-host.exe).Path
$serverId = (& $ac start | ConvertFrom-Json).host
$chat = & $ac chat-new $serverId hermes (Get-Location).Path | ConvertFrom-Json
$conversation = $chat.conversation.session
& $ac chat-list $serverId
& $ac chat-read $serverId $conversation 0
```

- `chat-send HOST SESSION` reads one UTF-8 prompt from standard input, up to 16 KiB. The receipt carries the turn ID. It confirms admission. Check the subsequent events for the actual outcome. Each new CLI invocation represents a new submission.
- `chat-read HOST SESSION CURSOR` reads the prompt, public assistant text and stop events. Pass the exclusive `end` as the next cursor. A gap means earlier entries are missing. Read the returned window as a replacement. The host retains up to 1,024 entries and 128 KiB of text in memory per live conversation. This text may be sensitive. The host excludes thought chunks and tool payloads.
- `chat-list HOST` lists conversation activations. Use the local `session` UUID for follow-up actions. The adapter's opaque `remote_id` identifies the same running conversation across client restarts. A terminal UUID cannot address a conversation.
- `chat-cancel HOST SESSION TURN` requests cancellation of that exact active turn. Wait for its end event before sending another prompt. An interruption leaves the outcome uncertain. Inspect the worker before deciding whether to send a new turn. The host never replays a prompt.
- `chat-close HOST SESSION` closes an idle conversation and releases its in-memory log. An interrupted activation can be dismissed with the same command, which reports the interruption. A running turn must finish or be canceled first. The host refuses shutdown while any conversation or terminal is registered.

Ordinary `chat-send` prompts and probes automatically cancel ACP permission requests. The host cannot reload historical conversations after host loss. The [ACP prompt-turn protocol](https://agentclientprotocol.com/protocol/v1/prompt-turn) defines how turn results and cancellation work.

### Answer a tool request

Opt in one turn at a time. The controller creates a fresh random UUIDv4 key before submitting the prompt. Keep it in private process memory through the final tool status check. Never put it in the prompt, CLI arguments, notifications or logs. The key allows the controller to inspect and decide live requests for that turn across CLI exits. If the key is lost, cancel the turn or let its requests expire.

Use the live conversation above. This sends a real prompt to the selected adapter. The adapter decides whether to request permission. Only use a trusted adapter and working directory.

```powershell
$controllerKey = [guid]::NewGuid().ToString()
$body = @{ text = 'Inspect the project README'; controller_key = $controllerKey } | ConvertTo-Json -Compress
$receipt = $body | & $ac chat-send-interactive $serverId $conversation | ConvertFrom-Json
if ($receipt.status -ne 'turn_accepted') { throw 'Check the conversation before resubmitting' }
$turn = $receipt.turn
$items = (& $ac chat-permissions $serverId | ConvertFrom-Json).permissions
$items | Where-Object { $_.session -eq $conversation -and $_.turn -eq $turn }
```

The list is a snapshot. Refresh it as the turn progresses. Each entry contains only `session`, `turn`, `permission`, `profile` and `remaining_ms`. Inspect the specific entry you want to decide. Tool input may be sensitive. Treat labels, paths and arguments as untrusted data. Use the typed option kind to tell approval from rejection.

```powershell
$permission = Read-Host 'Permission number for this turn'
$card = $controllerKey | & $ac chat-permission $serverId $conversation $turn $permission | ConvertFrom-Json
if ($card.status -ne 'permission_details') { throw 'Refresh the request list' }
$card.details | ConvertTo-Json -Depth 12
```

After reviewing the operation and input, enter the exact `option_id` of one advertised `allow_once` or `reject_once` choice. Leave it empty to cancel the request. The [ACP permission protocol](https://agentclientprotocol.com/protocol/v1/tool-calls#requesting-permission) distinguishes explicit rejection from cancellation.

```powershell
$choice = Read-Host 'Option ID or Enter to cancel'
if ($choice) {
    $controllerKey | & $ac chat-decide $serverId $conversation $turn $permission select $choice
} else {
    $controllerKey | & $ac chat-decide $serverId $conversation $turn $permission cancel
}
& $ac chat-read $serverId $conversation 0
```

**What the receipt proves.** `permission_accepted` means the host accepted one answer for the waiting request. A cancellation or disconnect can still intervene. Read the [reported tool status](#check-a-tool-result) and check the transcript for subsequent public messages and the turn result. A tool's actual effect requires separate evidence. The host stores no raw tool arguments in transcript events.

**Lifetime and limits.** Each connection permits four outstanding requests, up to 16 advertised options per request and 16 KiB of displayed details. AC cancels requests outside an interactive turn, with a foreign ACP session, duplicate option IDs, no usable one-time choice, or excessive size. A request expires after 120 seconds. Canceling a turn clears all its pending requests. Permission choices never authorize a terminal keystroke, an inbox delivery or a standing rule.

**Pipe contract.** Use the existing version 1 envelope and the exact host generation. For mutations send `request: "apply"` with an operation UUID and a nested `change` tagged by `action`. Reads use `request` directly. The interactive submission's operation UUID becomes its turn UUID.

| Call | Additional fields | Reply |
| --- | --- | --- |
| Apply `prompt_interactive` | `session`, `text`, `controller_key` | `turn_accepted` with `turn` |
| Read `permissions` | None | `pending_permissions` with `permissions` |
| Read `permission` | `session`, `turn`, `permission`, `controller_key` | `permission_details` with `request` and `details` |
| Apply `resolve_permission` | Same target and key plus `decision` of `{"selection":"select","option_id":"…"}` or `{"selection":"cancel"}` | `permission_accepted` with `permission` |
| Read `tools` | `session`, `turn`, `controller_key` | `tool_activity` with `session`, `turn`, `active`, `interrupted`, `truncated`, `tools` and `waiting` |

Handle `stale_host`, `unknown_conversation`, `wrong_turn` and `unknown_permission` by discarding the stale view. An incorrect key returns `not_controller`. An unadvertised or persistent choice returns `invalid_permission_option` without consuming the request. Never transfer a decision to another request. A repeat of the identical operation UUID and body returns its original receipt or pending status. A different body with the same operation UUID returns `operation_conflict`.

### Check a tool result

Use the exact host, conversation, turn and controller key from the interactive submission. Each call returns a snapshot. The host keeps it in memory until the next prompt is accepted, the conversation closes or the host exits. Only the key's digest is retained for verification. A finished turn permits reading this snapshot. Permission decisions expire when the turn ends.

```powershell
$activity = $controllerKey | & $ac chat-tools $serverId $conversation $turn | ConvertFrom-Json
if ($activity.status -ne 'tool_activity') { throw 'Check the host, conversation and turn' }
$activity.waiting | Where-Object { $_.tool_call_id -ceq $card.details.tool_call_id }
$activity.tools | Where-Object { $_.tool_call_id -ceq $card.details.tool_call_id }
```

- `waiting` pairs each live `permission` with its `tool_call_id`. A matching entry requires a decision, even if the adapter reports `in_progress` or has provided no status yet. Only the separate permission detail call returns the input and choices.
- `tools` contains each reported `tool_call_id` and its latest [ACP status](https://agentclientprotocol.com/protocol/v1/tool-calls) in first-seen order. `pending` and `in_progress` are intermediate states. `completed` and `failed` are adapter reports. AC marks two contradictory final reports as `conflicting` and ignores duplicate updates or progress after a final report.
- If the turn ends without a reliable final report, treat that tool's outcome as unconfirmed. `active` identifies a running turn. `interrupted` flags a lost adapter. An empty waiting list alone proves no outcome.
- The host retains up to 128 reported IDs for the latest turn. An empty, invalid or oversized ID (over 256 UTF-8 bytes) or an extra tool sets `truncated`. Use `chat-permissions` for the complete live queue. The status read excludes arguments, output and paths. Treat adapter IDs as private.

## Connection and recovery

- `start` returns the running host or starts one without a console. It inherits the launcher's environment. Use your normal Windows account and a trusted PATH. Starting an existing host leaves its environment unchanged.
- `list` returns the host UUID and each live terminal's canonical profile, transport and session UUID. The pair of UUIDs identifies one activation. Never substitute a title or PID. A restarted host rejects an earlier host ID.
- `screen` returns the latest rendered text. `output HOST SESSION CURSOR` returns raw bytes as integers from a rolling 64 KiB window. Begin at zero and pass the exclusive end as the next cursor. When gap is true, discard stale parser state and refresh the screen. A text snapshot and a byte read are independent observations. Treat terminal bytes as untrusted.
- `keys HOST SESSION` reads literal UTF-8 from standard input through EOF, up to 16 KiB. It appends nothing. PowerShell pipelines can add a newline. Use the Rust API to control exact keystrokes. A confirmed write reports only that the terminal accepted bytes.
- `resize` accepts 1–300 rows and 1–500 columns. `stop` waits for confirmed root exit. The existing [Job assignment timing limitation](windows-terminal-import.md#verification-and-limits) applies.
- A host crash, sign-out or reboot ends live ownership. A saved harness conversation is a separate recovery path. Never replay a previous command or create a replacement to make a missing session appear live.

## Rust clients

Use [Endpoint::current](../crates/ac-host/src/pipe.rs) with the [request and reply types](../crates/ac-host/src/lib.rs). Version 1 uses a local named pipe for the Windows user. The server rejects remote clients and restricts the pipe to the user's SID. The client checks the pipe's owner. Every process with that user’s access is inside the trust boundary. The host grants no project-level authorization. [Windows pipe access checks](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)

Use a new operation UUID for each intended mutation. If a reply is interrupted, reconcile the worker first. On the same host, reusing the identical request and UUID returns the original result or pending status. Reuse with another body is rejected. The CLI creates a fresh operation ID on each invocation, so repeating a CLI command requests a new action. Never retry blindly.

The host caps active and opening terminals at 128, simultaneous clients at 32, queued jobs per terminal at 16 and ordinary operation records at 65,536 per lifetime. At capacity, drain the workers and restart the host. No screens or input history are persisted by AC’s host. Harnesses can keep their own records.

## Verification

`cargo test --locked -p ac-host` uses temporary workers and isolated pipes. It exercises independent CLI exits, continued progress, duplicate input, wrong versions, stale IDs, selective stop, descendant cleanup and startup with captured output. Two disposable ACP peers reuse tool IDs and receive opposite decisions. The [protocol tests](../crates/ac-acp/src/tests.rs) cover streaming, exact selection, cancellation and expiry. The [PTY tests](../crates/ac-pty/src/output.rs) cover missing bytes and split character boundaries. The [source notices](../THIRD_PARTY.md) identify the CC-Panes cursor port, CCCC process supervision and Empire routing.

For desktop chat coverage, run these commands from the repository root on Windows with WebView2 installed.

```powershell
pnpm --dir app build
node --test app/tests/chats.test.mjs
node app/tests/managed-chat-windows.mjs
```

The last command drives the rendered controls in three hidden WebView2 test processes. It uses a private pipe, temporary profile and deterministic ACP peer. The CLI samples the live turn before exit, after exit and on reopening. The test then verifies cancellation, a single follow-up reply and confirmed close. It does not exercise a signed-in provider or the system tray.

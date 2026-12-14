# Agent Control

A compact Windows desktop companion that mirrors local Hermes and Codex conversations and sends typed messages to the sessions you choose.

## Use the board

- Open a session to read its transcript. Hermes reports its own status. A `~` marks Codex status inferred from recent activity.
- Select a session and press the radio icon to make it the Coordinator. Press it again to clear it. One Hermes or Codex session can hold the role, and its conversation header previews its latest assistant reply.
- Open the bookmark shelf to save a draft in a slot. Click a saved slot or press `Alt+1` through `Alt+5` to load its text into the composer. Edit the loaded text and use **Update loaded prompt** to save it back. Use the cross to clear a slot. Scroll the shelf for more than five prompts.
- Send to the open session or tick several targets. Each target receives a separate message and receipt. After a partial failure, the draft and failed targets stay selected for retry.

The window opens at 420 × 640 pixels. Closing it hides it to the tray. Use the tray or `Ctrl+Alt+H` to show it again when the shortcut is available.

## Run on Windows

Install the local Hermes and Codex CLIs, Rust, Node.js, and pnpm. Run these commands from the repository in PowerShell.

```powershell
Set-Location app
pnpm.cmd install
pnpm.cmd tauri dev
```

See the [developer notes](README.dev.md) for build commands and the [architecture map](docs/architecture.md) for the transport and settings interfaces.

Licensed under the [MIT License](LICENSE).

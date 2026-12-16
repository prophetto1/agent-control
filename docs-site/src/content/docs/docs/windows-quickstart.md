---
title: Windows quickstart
description: Build the Agent Control desktop from source and open a local Codex or Hermes session.
sidebar:
  order: 2
---

Build the desktop app on Windows, then use it to open a session from a runtime you already have installed.

## Requirements

- Windows 10 or 11.
- Rust stable with the MSVC toolchain.
- Node.js 24 or later and pnpm 11 or later.
- Microsoft Visual Studio Build Tools with the C++ workload and the WebView2 runtime. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/#windows)
- The Codex CLI or Hermes Agent CLI installed, signed in, and available on your `PATH`.

## Build and run

In PowerShell, clone Agent Control and install the desktop app’s dependencies.

```powershell
git clone https://github.com/prophetto1/agent-control
cd agent-control/app
pnpm install
pnpm tauri dev
```

The build opens the desktop app. Its tray icon gives you a way to find the window again. [Repository quickstart](https://github.com/prophetto1/agent-control/blob/b6fc5145628057297c8bf3943b576ad43b9da063/README.md#quick-start)

## Open your first session

1. Start or resume a session in the Codex or Hermes CLI.
2. In Agent Control, use **C** to filter for Codex or **H** for Hermes, then select the session to open its transcript.
3. Type an instruction and press **Enter** to submit it. Check the receipt, then follow the reply in the conversation.

If the board is empty, confirm your chosen CLI runs from the same PowerShell environment and has a session available.

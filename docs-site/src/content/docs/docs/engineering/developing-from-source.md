---
title: Develop from source
description: Find the Windows desktop shell and runtime adapters, then run the checks for the code you are changing.
draft: true
sidebar:
  order: 3
---

Follow the [Windows quickstart](../../windows-quickstart/) to install the toolchain, clone the repository, and launch the desktop. Use the commands below from the repository root.

## Find the code

| Directory | What lives there |
| --- | --- |
| `crates/hc-core/` | Codex and Hermes adapters, shared session types and transport tests. |
| `app/src/` | The React board, transcript and composer. |
| `app/src-tauri/` | The Rust desktop shell, tray, settings and Tauri commands. |
| `crates/amsd/` | The optional local session inbox pilot. |

## Run the checks

Run the Rust workspace tests from the repository root.

```powershell
cargo test
```

Check the Rust desktop shell in its own package.

```powershell
Push-Location app/src-tauri
cargo test
Pop-Location
```

Install the frontend dependencies and type-check and build the desktop interface.

```powershell
Push-Location app
pnpm.cmd install --frozen-lockfile
pnpm.cmd build
Pop-Location
```

Use `pnpm.cmd tauri dev` from `app/` when you need to check the tray, WebView2 or live session interaction. The adapter tests use a fake Hermes Gateway and fake Codex App Server so you can test the transport code without using an active conversation. [Repository test and build commands](https://github.com/prophetto1/agent-control/blob/b6fc5145628057297c8bf3943b576ad43b9da063/README.md#tests-and-verification)

---
title: Architecture
description: Follow a conversation and an instruction through the Windows desktop app and its runtime adapters.
draft: true
sidebar:
  order: 1
---

Agent Control is a Windows desktop client for existing Codex and Hermes sessions. The desktop shows recent activity, reads a selected conversation and submits instructions through the runtime that owns the session.

## Desktop components

| Component | Responsibility |
| --- | --- |
| React interface in WebView2 | Renders the session list, transcript, composer and receipts. |
| Rust shell in Tauri | Polls both runtime families, maintains a cached view and exposes Tauri commands to the interface. |
| `hc-core` | Adapts each runtime’s session, transcript and receipt data to the app’s common types. |

![The Windows desktop reaches Codex through App Server and the queue CLI, and Hermes through the Gateway WebSocket.](../../../../assets/session-routing.png)

## Read a conversation

The interface reads the cached snapshot from Rust. Selecting a row tells the shell which transcript to fetch. The Hermes adapter reads through a long-lived Gateway connection. The Codex adapter reads through App Server and can fall back to full thread reads for legacy threads.

## Submit an instruction

Hermes sends use a short-lived Gateway connection. The adapter resumes the selected session on a fresh connection, submits the prompt and closes the connection. Codex sends to existing threads use the queue CLI. Each chosen recipient gets its own submission and receipt. Follow the target conversation to see when the runtime processes the instruction.

Continue with [sessions and receipts](../sessions-and-receipts/) for the status and retry behavior. [Repository architecture](https://github.com/prophetto1/agent-control/blob/b6fc5145628057297c8bf3943b576ad43b9da063/docs/architecture.md) · [Transport contracts](https://github.com/prophetto1/agent-control/blob/b6fc5145628057297c8bf3943b576ad43b9da063/README.md#transport-contracts)

---
title: Overview
description: A Windows desktop workspace for local Codex and Hermes sessions.
sidebar:
  order: 1
---

Agent Control brings your local Codex and Hermes sessions into one Windows desktop window. Open a session to read its latest conversation and send your next instruction.

:::note[Pre-alpha]
Agent Control currently runs on Windows and is built from source.
:::

## What it does

- Browse existing Codex CLI and Hermes Agent sessions.
- Read the selected conversation and send an instruction from the board.
- Send the same instruction to several sessions, with a separate submission receipt for each target.

A queued receipt means the runtime accepted the submission for processing. Open the target conversation to follow its reply.

## How it connects

![The Agent Control desktop connects to the Codex App Server and queue CLI and to the Hermes Gateway WebSocket.](../../../assets/session-routing.png)

Agent Control uses each runtime’s own local interface. Use your existing Codex or Hermes sign-in to work with those sessions. [Source architecture](https://github.com/prophetto1/agent-control/blob/b6fc5145628057297c8bf3943b576ad43b9da063/docs/architecture.md)

## Get started

Follow the [Windows quickstart](./windows-quickstart/) to build the desktop app and open your first session.

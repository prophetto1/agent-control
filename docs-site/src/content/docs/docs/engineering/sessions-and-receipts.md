---
title: Sessions and receipts
description: Understand session status, submit to the right runtime and confirm what happened after a send.
draft: true
sidebar:
  order: 2
---

Use the session list to pick an existing Codex or Hermes conversation. Agent Control mirrors recent transcript activity from that runtime. The transcript is where you can follow the instruction and the agent’s reply.

## Read the status

| Runtime | Source of the status |
| --- | --- |
| Hermes | The Gateway reports whether the session is working or idle. |
| Codex | When only the last update time is available, Agent Control uses a 90-second window to infer activity. The app marks the inferred status with `~`. |

## Send and follow an instruction

1. Select a session, or select up to eight targets to send the same text separately to each one.
2. Enter your instruction and submit it. Read the receipt next to each target.
3. A **queued** receipt confirms the runtime admitted the submission. Check the destination transcript to confirm delivery and follow the turn.
4. If the receipt says **failed**, inspect the error. When a multi-target submission partially fails, the draft and failed targets remain selected for retry.

The replies stay in their individual runtime conversations. You can switch between targets to check each outcome.

See the [Windows quickstart](../../windows-quickstart/) to open your first conversation and the [architecture](../architecture/) for the read and send paths. [Repository user guide](https://github.com/prophetto1/agent-control/blob/b6fc5145628057297c8bf3943b576ad43b9da063/README.md#using-agent-control)

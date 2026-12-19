---
title: PDO integration
description: The planned workflow for running a named PDO project agent through Agent Control on Windows.
draft: true
sidebar:
  order: 1
---

:::note[Integration design]
This page outlines the planned PDO integration. For standalone Agent Control, use the [Windows quickstart](../../windows-quickstart/).
:::

## Implementation status

As of December 16, 2026, the PDO repository includes the organization and project harness catalog. Hosted agent save, reopen and edit are in development. The Windows connection for running a PDO agent through Agent Control is at the design stage.

## Planned workflow

1. **Build in a hosted PDO project.** The intended workflow lets an authorized project member choose a harness and define an agent’s role, instructions and capabilities. PDO would store the agent’s build definition within the project.
2. **Connect an authorized Windows device for execution.** The planned connection would let Agent Control use the project’s saved definition to create a local instance of the same named agent.
3. **Run from the hosted project.** The integration is designed to run the installed harness under the connected account on the device and return the result to the same PDO project.

## Proposed responsibilities

| PDO | Agent Control |
| --- | --- |
| Project membership, agent identity and the saved definition. | The local execution session and its harness connection. |
| Routine schedules, assignments, and project run history. | Starting, supervising and reconnecting authorized local sessions. |

## What needs verification

First, verify that an authorized member can save, reopen and edit an agent in hosted PDO and that the saved definition belongs to the project. Then verify that Agent Control can run one real turn on an authorized Windows device and return the result to the same project. A separate reconnect test will check that the project keeps the same named-agent identity when the device changes.

See the [Agent Control architecture](../../engineering/architecture/) for the existing standalone runtime connections.

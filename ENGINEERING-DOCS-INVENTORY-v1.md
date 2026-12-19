# Agent Control — developer engineering documentation source inventory

December 16, 2026 (Phoenix) · Working inventory v1 · Prepared by the Hermes docs-gathering session for the Astro Starlight docs effort.

Status: internal working file at the repository root, untracked. It contains local machine paths and internal product names. Do not commit it to the public repository as-is. Public docs pages must be written from scrubbed sources and labelled with the release evidence they actually have.

## 1. Purpose and current state

- The docs site is one Astro project at `C:/Work/agent-control/docs-site` (Astro 7.5.1 + Starlight 0.43.3, pnpm 11, Node 24). The owner decision is one site: product homepage at `/`, Starlight developer docs at `/docs/`, one Cloudflare Pages project. Record: `C:/Work/LIBRARY/projects/agent-control/decisions/2026-12-16-one-astro-site-for-product-and-docs-v1.md`.
- Live temporary deployment: https://agent-control-preview.pages.dev/docs/ (Pages project `agent-control-preview`, currently `/` redirects to `/docs/`, noindex header). Record: `C:/Work/LIBRARY/projects/agent-control/operations/2026-12-16-developer-docs-pilot-v1.md`.
- What exists in the working tree today: two published pages only, `docs-site/src/content/docs/index.md` (Overview) and `docs-site/src/content/docs/windows-quickstart.md` (Windows quickstart), at the content root (no `docs/` subfolder, no `src/pages/index.astro`, no `base`/`srcDir` in `astro.config.mjs`). The one-site routing (product `/` + docs `/docs/...`) and the dark homepage mockup were verified only in a disposable build and as a screen proposal; they are NOT yet written into `docs-site/`.
- Source checkout: `C:/Work/agent-control`, local `main` at `d6e81db`, 14 commits ahead of `origin/main` (no remote push of the porting work). Untracked paths: `INSTRUCTION-AC-LOCAL-INBOX-v1.md`, `design/`, `docs-site/`, `docs/desktop-session-gaps.md`.

## 2. Source roots surveyed

| Key | Root | Role |
| --- | --- | --- |
| P | `C:/Work/PDO/PDO-Lia-Agent-Builder-Archive` | Confirmed handoff package (owner-confirmed location). Top-level: 00–10 guides, `Agent-Control/`, `Routines-and-AMS/`, `Project-History-and-Recovery/`, `Transcripts/`, `References/`. |
| R | `C:/Work/agent-control` | Live public repository checkout (MIT, `prophetto1/agent-control`). Authoritative code and current docs. |
| L | `C:/Work/LIBRARY/projects/agent-control` | Maintained internal project record: `README.md`, `specifications/`, `decisions/`, `operations/`, `evidence/`. Internal paths/links; not public as-is. |
| X | `C:/Users/jwchu/Documents/Codex/2026-12-15/read-this-and-help-continue-the/outputs` | Independent tester outputs and the AC archive guide. |

Related Codex sessions: Starlight docs `01a27e06-7511-7ca0-a36e-6463769e496c`; AC module porting `01a27bad-cb2e-7d50-aed0-0ff432fb5f0b`; AC builder continuation `01a27df4-cecc-79b2-af1e-9a39bbb54d1d` (on PDO Agent Builder since 02:05); independent tester `01a27cfd-2dd1-7903-a0d1-3ab4e2f9b49f`.

## 3. Itemized inventory

### 3.1 Repository docs (live public checkout `R`)

| Path | What it is | Local-path / internal-name hits | Doc section candidate |
| --- | --- | --- | --- |
| `README.md` (31.4 KB) | Public product README: mission, features, quick start, build, inbox pilot config, status. | 8 path-like hits are pilot example config paths (`C:/Pilot/...`, `C:/Runtimes/...`), not secrets. | `/` homepage copy, Overview, Quickstart |
| `README.dev.md` (8.7 KB) | Developer notes: workspace layout, crate roles, transport notes, build/test commands. | 1 Library path (`C:/Work/LIBRARY/projects/kai-chattr/...`), 1 internal name. | Developing / contributor guide |
| `THIRD_PARTY.md` (5.8 KB) | Source attribution: CC-Panes, Agent of Empires, CCCC (files, revisions, licenses). | Clean. | Attribution / licenses |
| `docs/architecture.md` (3.5 KB) | Current Tauri/React/Rust architecture with Mermaid diagram; state file notes. | 1 internal identifier `com.jonwc.hermescontrol` (product identifier, deliberate). | Architecture |
| `docs/ac-v2-plan.md` (5.4 KB) | v2 core integration plan: prototype commits, crate map, ported modules. | Mentions JWC/AMS in scope lines (scrub or keep internal). | Architecture / Developing |
| `docs/ac-v2-reference-analysis.md` (17.8 KB) | Module-by-module read-only analysis of 5 donor repos (LOC, fit, borrow list). | 1 `D:\oss-agent-canvas\...` local path; donor directory names. | Developing / design-donor reference (scrub local path) |
| `docs/acp-integration.md` (8.3 KB) | Structured agent sessions (ACP): scope, profiles, handshakes, failure tests, verification. | 1 JWC mention. | Harnesses & adapters / ACP |
| `docs/session-control.md` (22.2 KB) | Session control: controller model, routing, discovery, startup checks, receipts, isolation, final verification. | 1 JWC mention. | Session control |
| `docs/windows-session-host.md` (17.2 KB) | Windows session manager user + API guide: desktop use, CLI, host protocol, request/answer tool endpoints, tool-status check. | Clean. | Windows session manager + Approvals/tool outcomes |
| `docs/windows-terminal-catalog.md` (6.4 KB) | Windows terminal integration rev 2: harness profiles, screen rules, verification handoff. | Clean. | Harnesses & adapters |
| `docs/windows-terminal-import.md` (4.6 KB) | Windows terminal integration rev 1: PTY/JOB source import scope. | 1 internal name; PDO/JWC boundary sentence. | Architecture / donor notes |
| `docs/desktop-session-gaps.md` (24.0 KB) | Repo copy (untracked) of the Five Engineering Gaps technical document; portable relative links. | Clean of local paths; recommendations, not implementation. | Current status / gaps (roadmap) |
| `docs/agent-control-specification-v1.md` (92.6 KB) | Public v1 technical specification (revised in place; D1–D24; Appendices A–E). | 2 Library path refs in header/amendment lines. | Reference / specification |
| `docs/2026-12-14-agent-control-specification-v1-review.md` (50.6 KB) | Independent review record and correction request for the spec. | 1 internal name. | Reference (history) — optional |
| `docs/2026-12-13-codex-work-order-01.md` (9.4 KB) | Internal work order for the v0 import (branch, scope, acceptance). | 7 local paths, 5 internal names. | Internal — do not publish; contributor history only |
| `INSTRUCTION-AC-LOCAL-INBOX-v1.md` (12.1 KB, untracked) | Internal instruction for the local named-agent inbox layer (Tier 0.5/1, `amsd`). | Internal. | Inbox docs (rewrite from spec/Library) |
| `app/README.md` | 3-line pointer to developer notes. | Clean. | Developing |
| `third-party/{agent-of-empires,cc-pane,cccc}/LICENSE` | Donor license texts. | — | Attribution |
| `docs-site/README.md`, `docs-site/src/content/docs/index.md`, `docs-site/src/content/docs/windows-quickstart.md` | Starlight pilot source and the two live pages. | Links to public README/architecture commit `b6fc514`. | Already published |

### 3.2 Package — Agent Control handoff (`P/Agent-Control/`)

Top-level handoff docs:

| Path (under `P/Agent-Control/`) | What it is | Doc section candidate |
| --- | --- | --- |
| `00-Start-Here.md` | Entry point: read-first list, current checkpoints, boundaries with Routines/AMS, what is working locally. | Source map for all sections |
| `01-Documents-and-Source-Index.md` | Index of the implementation agent's docs, captured session answers, owner direction/evidence, source map of code entry points. | Source map; Developing |
| `02-Section-7-Scope-Assessment.md` | Ownership boundary: PDO vs enrolled PDO runtime vs connected AC desktop view. | Internal boundary note (or Integrations) |

`P/Agent-Control/Documents/` — snapshot copies (predate the newest Library additions; use the live originals in `L` for editing):

- `Documents/Library/README.md` — snapshot of AC project record (20.2 KB).
- `Documents/Library/specifications/2026-12-14-ac-session-inbox-stages-1-2-v2.md`
- `Documents/Library/specifications/2026-12-15-ac-desktop-session-gaps-v1.md`
- `Documents/Library/specifications/2026-12-15-ac-empire-cccc-assessment-v1.md`
- `Documents/Library/specifications/2026-12-16-harness-availability-review.md`
- `Documents/Library/decisions/2026-12-14-agent-control-review-decisions-v1.md`
- `Documents/Library/operations/2026-12-15-ac-resume-handoff-v1.md`
- `Documents/Library/evidence/2026-12-14-ac-session-inbox-implementation.md`
- `Documents/Repository/{README.md,README.dev.md,THIRD_PARTY.md}` and `Documents/Repository/docs/{acp-integration,ac-v2-plan,ac-v2-reference-analysis,agent-control-specification-v1,architecture,session-control,windows-terminal-catalog,windows-terminal-import}.md` — repository snapshot (no `windows-session-host.md`, no `desktop-session-gaps.md`; older than `R`).

`P/Agent-Control/Evidence/` — independent tester reports (internal, evidence for status pages):

- `AC_Interactive_Terminal_Test_Report_2026-12-15.md` + `AC_Interactive_Terminal_Test_Evidence_2026-12-15.txt`
- `AC_Session_Control_Follow_Up_2026-12-15.md`
- `AC_Windows_Terminal_Follow_Up_2026-12-15.md`
- `AC_Windows_Session_Host_Independent_Verification_2026-12-15.md`
- `AC_Desktop_Workflow_Tracking_2026-12-15.md`

`P/Agent-Control/Session-Notes/` — full captured owner/agent answers (internal context, not docs):

- `2026-12-15-AC-Standalone-and-PDO-Counterpart.md` (23.1 KB)
- `2026-12-15-AC-Shared-Windows-Manager-and-Agent-Continuity.md` (38.9 KB)
- `2026-12-15-AC-Section-8-Related-Review.md`
- `2026-12-15-CC-Panes-Empire-CCCC-Donor-Assessment.md`
- `2026-12-15-CC-Panes-Evaluation-and-AC-Port.md`

`P/Agent-Control/Design-Review-2026-12-16/` — design material (not engineering docs): `index.html`, `Prototype.html`, `prototype.css/js`, `Full-Window.html`, `full-window.css/js`, `Screen-Specification.md`, `Full-Window-Specification.md`, `Reference-Direction.md`, `Codex-Desktop-Source-Assessment.md`, `Builder-Mockups-Comparison.png`, `images/` (proposed-layout, full-window, mobile-concept, earlier-desktop, working-windows, builder-proposal), `references/Desktop-v4-Reference.html`.

`P/Agent-Control/Checkpoints/` — checkpoint packets (each has a `README.md`/`00-Start-Here.md` + receipts):

- `2026-12-16-d6e81db/` — latest AC backend packet: `README.md` (26 files catalog), `Library/{specifications,operations,evidence}/...`, `Repository/{docs/acp-integration.md,docs/windows-session-host.md,THIRD_PARTY.md,crates/ac-acp/src/permissions.rs,crates/ac-host/src/tools.rs}`, `Sessions/{ac-builder-milestone.md,developer-docs-discussion.md}`, `Verification/{independent-windows-test.json,independent-windows-test.log}`, `source-inventory.json`. Revision `d6e81dbe1ba41423e81b6ea8dd091c125a50c588`.
- `2026-12-16-developer-docs-pilot/` — captured Starlight pilot: `README.md`, `developer-docs-pilot-v1.md`, `docs-site/` (10 source files incl. lockfile), `local-build.log`, `local-build-receipt.json`, `live-browser-verification.json`, `source-inventory.json`.
- `2026-12-16-hosted-runtimes-catalog/` — PDO organization/project harness catalog (PDO work, not AC docs): `00-Start-Here.md`, `Builder-Evidence/` (implementation plan, pages.md, SQL, verification, screenshots), logs.
- `2026-12-16-openagents-ac-builder-review/` — PDO OpenAgents Add Agent review (PDO work): `00-Start-Here.md`, `builder-final-handoff.md`, `checks.md`, `source-map.md`, screenshots, `source-inventory.json`.
- `2026-12-16-pdo-cloud-first-agent-builder/` — PDO cloud-first builder prototype (PDO work): `cloud-builder.md`, `postgres-design.md`, `builder-preview.html`, `example-agent.json`, `preview-provisioning.py`, `check-postgres.mjs`, review evidence, screenshots.

### 3.3 Package — top-level AC-relevant and shared material (`P/`)

| Path (under `P/`) | What it is | Relevance |
| --- | --- | --- |
| `00-Start-Here.md`, `02-Documents-and-Source-Index.md` | Package entry and topic guide. | Navigation |
| `01-Owner-Walkthrough.md` | Original Agent Builder walkthrough (PDO/Lia). | PDO/AC integration background (internal) |
| `03-Architecture-and-Open-Questions.md`, `04-Marketing-and-Application-References.md` | Cross-product architecture/open questions and marketing source brief. | Architecture background / homepage copy (scrub internal product names if used publicly) |
| `06-PDO-AC-Harness-Connection-Design.md` | PDO ↔ AC harness connection design. | Integrations (PDO docs, if owner confirms a shared docs area) |
| `07-PDO-Cloud-First-Agent-Build.md` | Cloud-first agent definition in R2; AC reads it later. | Integrations |
| `08-PDO-Organization-and-Project-Design-Discussion.md` | Organization → Project ownership split. | Integrations |
| `10-PDO-Hosted-Named-Agent-Persistence-Preflight.md` | Create/reopen/edit hosted agent checks. | Integrations |
| `Routines-and-AMS/03-AC-Review-and-Delivery-Evidence.md` | How the old queue could say delivered early; what newer runtime proves; AC review/delivery evidence. | Inbox/evidence semantics (internal source for Inbox docs) |
| `Routines-and-AMS/Documents/JWC/agent-messaging-service-v1.md` (103.7 KB) | AMS draft spec v1.10. | Inbox/AMS reference (internal) |
| `Routines-and-AMS/Documents/Library/...` (agent-memory, routines v4.1, decisions, PDO reviews) | Routines/AMS architecture and decisions. | Inbox/AMS reference (internal) |
| `Routines-and-AMS/Documents/PDO/...` | PDO cloud inbox runtime protocol + plans/instructions. | Integrations (internal) |
| `Routines-and-AMS/Transcripts/` (5 transcripts), `References/Routines-Hub/` | Full conversations and Routines Hub mockup. | Evidence/design (internal) |
| `Project-History-and-Recovery/` | Project history/provenance/learning sources. | Future History docs (internal) |
| `Transcripts/` (7 exports incl. `2026-12-16-Codex-AC-and-PDO-Agent-Builder.md`, capture JSON, media dir) | Full source conversations. | Provenance only |
| `References/T3-Code-Source-Assessment.md`, `References/OpenTeams-Sidebar-Reference.md`, PNGs | Donor and sidebar references. | Internal design/source notes |

### 3.4 Library live project record (`L/`)

Maintained internal originals; edit here, not the package snapshot. Relevant to developer docs:

| Path (under `L/`) | What it is | Doc section candidate |
| --- | --- | --- |
| `README.md` (32.3 KB, project record v24) | Chronological decision/evidence record with session refs. | Master source of truth for status/claims |
| `specifications/2026-12-13-agent-control-specification-v2.md` | Earlier spec draft v2. | History (internal) |
| `specifications/2026-12-13-agent-control-prompts-and-coordinator-v1.md` | Saved prompts + voice coordinator layout proposal. | Feature proposal (internal) |
| `specifications/2026-12-13-agent-control-v3-candidates.md` | v3 candidate review. | Roadmap source (internal) |
| `specifications/2026-12-13-compact-chat-density-review-v1.md` | Compact layout review. | Design history (internal) |
| `specifications/2026-12-14-ac-operator-identity-host-v1.md` | Operator identity host spec draft (AC-OR-01…23, gates). | Roadmap/spec (internal) |
| `specifications/2026-12-14-ac-session-inbox-phase-0-v1.md`, `...stages-1-2-v1.md`, `...-v1-feedback.md`, `...-v2.md` | Inbox pilot plans + review. | Inbox docs source (internal) |
| `specifications/2026-12-15-ac-desktop-session-gaps-v1.md` | Five Engineering Gaps (Library version). | Status/gaps docs source |
| `specifications/2026-12-15-ac-empire-cccc-assessment-v1.md` | Donor assessment (Empire/CCCC). | Architecture/donor notes |
| `specifications/2026-12-15-windows-session-host-v1.md` | Windows session manager plan rev 1. | Windows session manager docs source |
| `specifications/2026-12-15-windows-desktop-v1.md` | Desktop terminals integration plan rev 1 (+ rev 2 launcher amendment). | Session manager / desktop docs source |
| `specifications/2026-12-16-hosted-conversations-v1.md` | Structured conversation host scope. | Session control docs source |
| `specifications/2026-12-16-standalone-workspace-handoff.md` | Standalone window design handoff (panes/data). | Design (internal) |
| `specifications/2026-12-16-codex-desktop-source-assessment-v1.md` | codexRS/Pixie/CodexMonitor assessment. | Donor notes (internal) |
| `specifications/2026-12-16-full-window-ac-study-v1.md` | Full-window study. | Design (internal) |
| `specifications/2026-12-16-harness-availability-review.md` | Harness eligibility/customer list review (Oh My Pi decision etc.). | Harnesses docs source (scrub internal product rules) |
| `specifications/2026-12-16-trek-backend-review.md` | Trek backend review + replay. | Approvals/backend docs source |
| `specifications/2026-12-16-t3-code-source-assessment-v1.md` | T3 Code assessment (provider instances, receipts). | Future integration notes |
| `specifications/2026-12-16-developer-docs-v1.md`, `...-v2.md` | Docs platform proposals (ReadMe/Starlight comparison). | Docs-site planning |
| `decisions/2026-12-14-agent-control-review-decisions-v1.md` | Owner decisions on spec review + 16:15 amendment. | Reference/spec context |
| `decisions/2026-12-14-operator-identity-host-inputs-v1.md` | Operator identity inputs. | Internal |
| `decisions/2026-12-16-one-astro-site-for-product-and-docs-v1.md` | One Astro site: `/` product, `/docs/` Starlight, shared Pages project. | Docs-site IA authority |
| `operations/2026-12-15-ac-resume-handoff-v1.md` | Earlier resume handoff (C5/S18 pending). | Status |
| `operations/2026-12-16-interactive-acp-permissions-plan.md` | One-time ACP permission plan. | Approvals docs source |
| `operations/2026-12-16-acp-tool-status-plan.md` | Tool outcome status plan. | Approvals/tool outcome docs source |
| `operations/2026-12-16-developer-docs-pilot-v1.md` | Starlight pilot implementation + Cloudflare Pages deployment record. | Docs-site ops |
| `evidence/2026-12-14-ac-session-inbox-{phase-0.md,implementation.md,stage-1-independent-review.md}` + `evidence/2026-12-14-ac-session-inbox-board-review/`, `evidence/2026-12-14-ac-session-inbox-stage-2/` | Inbox pilot evidence. | Inbox docs evidence |
| `evidence/2026-12-15-windows-session-host-v1.md` | Host verification. | Windows host docs evidence |
| `evidence/2026-12-15-windows-desktop-v1/README.md` (+ png) | Desktop verification. | Desktop docs evidence |
| `evidence/2026-12-16-live-conversations-v1/README.md` (+ png) | Conversation/terminal survival evidence. | Session control docs evidence |
| `evidence/2026-12-16-interactive-acp-permissions.md` | Permission/tool-state implementation evidence. | Approvals docs evidence |
| `evidence/2026-12-16-d6e81db-independent-checkpoint-v1.md` | Independent checkpoint verification (80 tests). | Status/gaps |
| `evidence/2026-12-16-trek-opencode-replay.py` | Replay script. | Approvals evidence |
| `evidence/2026-12-16-starlight-docs-pilot-v1/` | Desktop/phone pilot screenshots. | Docs-site evidence |
| `evidence/2026-12-16-ac-workspace-concept/` | Workspace concept HTML + screenshots. | Design (internal) |
| `evidence/2026-12-16-ac-one-site-proposal-v1.png`, `evidence/2026-12-16-developer-docs-screens-v1.png` | Homepage/docs screen proposals. | Design (internal) |
| `evidence/2026-12-13-codex-work-order-01/README.md` | Work order 01 evidence. | History (internal) |

### 3.5 Independent tester outputs (`X/`)

| Path (under `X/`) | What it is |
| --- | --- |
| `AC_Interactive_Terminal_Test_Report_2026-12-15.md`, `AC_Interactive_Terminal_Test_Evidence_2026-12-15.txt` | Interactive terminal test report + raw evidence. |
| `AC_Session_Control_Follow_Up_2026-12-15.md`, `AC_Windows_Terminal_Follow_Up_2026-12-15.md` | Follow-up verification notes (copies also in `P/Agent-Control/Evidence/`). |
| `AC-Builder-Checkpoint-2026-12-16.md` | Independent checkpoint at `d6e81db` + docs pilot follow-up. |
| `AC-and-Routines-Archive.md` | Package guide written for the builder handoff. |
| `AC-Screen-Review/` | Design review copy (Reference-Direction, Prototype, Full-Window, index.html, images). |
| `PDO-*.md`, `PDO-*.html`, `PDO-*.png`, `T3-Code-Source-Assessment.md` | PDO Agent Builder review outputs (PDO lane, not AC dev docs). |

### 3.6 Source-code entry points for docs writers (`R/`)

- Crates: `crates/ac-core` (agent manifests + registry, `agents/` profiles), `crates/ac-adapters` (shared session controller `src/control/mod.rs`, ACP adapter, screen detection), `crates/ac-acp` (ACP lifecycle, list, process, permissions), `crates/ac-pty` (ConPTY supervisor, input writer), `crates/ac-host` (Windows session host: terminals, conversations, tools), `crates/amsd` (local inbox daemon + `ams-mcp` + pilot adapters), `crates/hc-core` (Hermes gateway + Codex app-server native adapters).
- Desktop: `app/src-tauri/src/{lib.rs,terminals.rs,inbox.rs}`, `app/src/{Board.tsx,Terminals.tsx,terminalController.ts,InboxPilot.tsx,useAppState.ts}`.
- Verification entry points: `cargo test --workspace`, `cargo test` in `app/src-tauri`, `crates/ac-adapters/tests/session_control.rs`, `crates/ac-adapters/tests/windows_startup.rs`, `crates/ac-host/tests`, `pnpm build` in `app/`.

## 4. Proposed developer engineering documentation sections

Mapping for the Starlight site. "Live" = already in `docs-site`; "New" = needs pages. Every new page should state the commit/revision its claims come from.

| Section / route | Purpose | Status | Primary sources to adapt | Keep internal |
| --- | --- | --- | --- | --- |
| Overview `/docs/` | What Agent Control is, what it does, pre-alpha scope, how it connects. | Live (`src/content/docs/index.md`) | `R/README.md`, `L/specifications/2026-12-16-developer-docs-v2.md` | — |
| Windows quickstart `/docs/windows-quickstart/` | Build from source, open first Codex/Hermes session. | Live (`windows-quickstart.md`) | `R/README.md` quick start, `R/README.dev.md` (scrub) | Work order 01 |
| Architecture `/docs/architecture/` | Components, crates, transports, state file, data flow. | New | `R/docs/architecture.md`, `R/docs/ac-v2-plan.md`, `R/docs/ac-v2-reference-analysis.md` (scrub donor local path), spec §3–§5, `L/specs/2026-12-16-standalone-workspace-handoff.md` (rewrite) | Library README decisions, session notes |
| Harnesses and adapters `/docs/harnesses/` | Harness profiles, native vs ACP vs terminal routes, capability detection, screen rules. | New | `R/docs/windows-terminal-catalog.md`, `R/docs/acp-integration.md`, `R/docs/session-control.md`, `L/specs/2026-12-16-harness-availability-review.md` (rewrite public scope), `L/specs/2026-12-16-codex-desktop-source-assessment-v1.md` (optional donor note) | Customer eligibility rules, Oh My Pi decision internals |
| Windows session manager `/docs/windows-session-host/` | Host/CLI/desktop contract: launch, reconnect, control fencing, output replay, host API. | New | `R/docs/windows-session-host.md` (already public-clean), `R/docs/session-control.md`, `L/specs/2026-12-15-windows-session-host-v1.md` + `2026-12-15-windows-desktop-v1.md` | Evidence logs, internal plans |
| Approvals and tool outcomes `/docs/approvals/` | One-time ACP permission decisions and reported tool outcomes. | New | `L/operations/2026-12-16-interactive-acp-permissions-plan.md`, `L/operations/2026-12-16-acp-tool-status-plan.md`, `L/evidence/2026-12-16-interactive-acp-permissions.md`, `R/docs/windows-session-host.md` (answer a tool request / check a tool result), checkpoint `2026-12-16-d6e81db` | Trek review raw, replay, packet sources |
| Local inbox and named agents `/docs/inbox/` | Tier 0.5 session inbox + Tier 1 named agent inbox: records (sent/fetched/received/acted on/decided), `amsd`, `ams-mcp`, confirm-by-default. | New | `R/docs/agent-control-specification-v1.md` (§13?), `L/specifications/2026-12-14-ac-session-inbox-stages-1-2-v2.md`, `L/evidence/2026-12-14-ac-session-inbox-implementation.md`, `R/README.md` inbox section; `INSTRUCTION-AC-LOCAL-INBOX-v1.md` internal only | `P/Routines-and-AMS/*`, AMS draft, PDO runtime protocol |
| Reference / specification `/docs/reference/` | Versioned technical specification v1 + decision register pointer. | New | `R/docs/agent-control-specification-v1.md` (scrub 2 Library path refs), optional `R/docs/2026-12-14-...-review.md` | Operator-identity drafts, inbox amendments |
| Developing / contributor guide `/docs/developing/` | Workspace layout, build/test commands, donor map, attribution rules, docs-site authoring. | New | `R/README.dev.md` (scrub 1 path/name), `R/docs/ac-v2-plan.md`, `R/THIRD_PARTY.md`, `R/docs-site/README.md`, `L/evidence/2026-12-16-d6e81db-independent-checkpoint-v1.md` (test counts, scrub paths) | Work order 01, Library ops |
| Current status and gaps `/docs/status/` | What works (with commit + test evidence), what remains (recovery, desktop approvals UI, live provider approvals, packaging). | New | `R/docs/desktop-session-gaps.md` (untracked repo copy), `L/specs/2026-12-15-ac-desktop-session-gaps-v1.md`, `L/README.md` latest entries, `P/Agent-Control/Evidence/*` (summaries only) | Raw session notes, independent logs |
| Attribution and licenses `/docs/attribution/` | Donor sources, revisions, licenses (CC-Panes, Agent of Empires, CCCC, plus libraries). | New | `R/THIRD_PARTY.md`, `R/third-party/*/LICENSE` | — |
| Integrations `/docs/integrations/pdo/` | Proposed entry for PDO users (only if the owner confirms the shared-docs idea). | Proposed only | `P/06-PDO-AC-Harness-Connection-Design.md`, `P/07-PDO-Cloud-First-Agent-Build.md`, `P/Agent-Control/02-Section-7-Scope-Assessment.md` | All PDO/Lia builder internals |
| Product homepage `/` | Product/company landing page with link to docs, quickstart, GitHub. | Missing in tree (mockup only) | `L/decisions/2026-12-16-one-astro-site-for-product-and-docs-v1.md`, `L/evidence/2026-12-16-ac-one-site-proposal-v1.png`, `R/README.md` | Internal product names |

Not documentation (leave out of the docs site): `R/design/visual-references/`, `P/Agent-Control/Design-Review-2026-12-16/`, `P/Agent-Control/Session-Notes/`, `P/Transcripts/`, checkpoint raw logs/screenshots.

## 5. Copy / move plan

1. **Do not duplicate Library docs into the repo.** The Library (`L/`) stays the maintained internal source; public pages are written from scrubbed copies. Only `docs/desktop-session-gaps.md` has been copied so far (untracked).
2. **Already public-safe to adapt into `docs-site/src/content/docs/` (after a light scrub):** `architecture.md`, `session-control.md`, `acp-integration.md`, `windows-session-host.md`, `windows-terminal-catalog.md`, `windows-terminal-import.md`, `ac-v2-plan.md`, `ac-v2-reference-analysis.md` (remove `D:\oss-agent-canvas` path), `agent-control-specification-v1.md` (remove 2 Library path refs), `THIRD_PARTY.md`, `README.dev.md` (remove Library path), `desktop-session-gaps.md`.
3. **Rewrite from internal sources (never copy raw):** approvals/tool outcomes, inbox/named agents, harness availability/customer list, status/gaps summaries, any PDO/Lia integration page.
4. **Implement the one-site routing in `docs-site`:** move Starlight content under a `docs/` subfolder (or set `srcDir`/`base`) so pages serve at `/docs/...`, add `src/pages/index.astro` product homepage, keep `app`/root links consistent. This exists only as a verified disposable build and a proposed mockup today; see the decision record for the tested structure.
5. **Public-repo hygiene before any commit:** run `rg -n 'C:/|D:\\|LIBRARY|jwchu|jonwc' docs-site/src/content/docs docs` and strip owner-local paths/internal product names; decide whether internal docs (`INSTRUCTION-AC-LOCAL-INBOX-v1.md`, `docs/2026-12-13-codex-work-order-01.md`) stay untracked.

## 6. Open questions (owner / docs-session decisions)

- Official product name (working title Agent Control).
- Homepage design approval and implementation in `docs-site/src/pages/index.astro`.
- Whether PDO integration material belongs on this site (owner floated shared AC+PDO dev docs at 03:59 Phoenix on 2026-12-16; record this before building it — the only recorded decision so far is one AC site with a proposed `/docs/integrations/pdo/` entry).
- Which spec/decision material is public: `agent-control-specification-v1.md` is already public; operator-identity and inbox amendments are internal drafts.
- Approval/status pages must label unverified items (desktop approval UI, live provider approvals, host-crash recovery, authenticated interactive turns) as pending — see `docs/desktop-session-gaps.md` and `L/evidence/2026-12-16-d6e81db-independent-checkpoint-v1.md`.

## 7. Provenance

- Sessions read: Starlight docs `01a27e06-7511-7ca0-a36e-6463769e496c` (dialogue through 04:13), AC porting `01a27bad-cb2e-7d50-aed0-0ff432fb5f0b` (dialogue through 01:24), AC builder continuation `01a27df4-cecc-79b2-af1e-9a39bbb54d1d` (through 04:14), tester `01a27cfd-2dd1-7903-a0d1-3ab4e2f9b49f`.
- Checked 2026-12-16 ~04:15 Phoenix: `git log`/`git status` in `C:/Work/agent-control` (`d6e81db`, clean tracked tree, 4 untracked paths), directory listings for `P/`, `L/`, `X/`, and file headers of the repo docs.
- This inventory is a filesystem snapshot; live sessions may add files after the timestamp above.

# Agent Instruction — AC Local Named-Agent Inbox Layer

| Field | Value |
|---|---|
| To | Agent Control design/implementation session |
| From | Jon via Hermes Agent (acting PM, advisor session) |
| Date | 2026-12-15 |
| Status | **Owner-directed — start development** (spec alignment short, then Stage 1) |
| Authority | `C:/Work/jwc/agent-messaging-service-v1.md` v1.10 (§1.8/§1.9 tiers, §2.2 four records, §3.4 binding, §5 policy, §7 UI) read as AC-local scope; the project-plane/PDO/cloud sections of that draft are NOT AC scope. |

## 0. Read first (in order)

1. `C:/Work/jwc/agent-messaging-service-v1.md` — shared definitions and AC-local tiers. Note: this draft is being split into an AC-local spec and a PDO cloud spec; for AC implementation use §1.8 (standalone is the base), §1.9 (Tier 0 / Tier 0.5 / Tier 1 / Tier 2), §2.2 (four record meanings), §3.4 (local binding acquisition), §5 (policy/confirm-by-default), §6 (data model), §7 (AC UI), §12 (stages). Ignore PDO project-plane/cloud rows.
2. `C:/Work/agent-control/docs/agent-control-specification-v1.md`, `C:/Work/agent-control/docs/2026-12-14-agent-control-specification-v1-review.md`, `C:/Work/agent-control/README.md` (builds from source; no installer yet).
3. `C:/Work/LIBRARY/projects/agent-control/decisions/2026-12-14-agent-control-review-decisions-v1.md` — owner's 16:15 amendment: every free-text bridge send is human-confirmed; **zero auto-send grants in v0.3**; auto-send only for named actions with expiring grants; tightened C4 (Coordinator reads only owner-authorized sessions; per-destination fan-out checks). The in-repo AC spec at HEAD 2ca38d2 §13.3 still has superseded auto-send wording — apply the amendment.
4. `C:/Work/LIBRARY/projects/agent-control/specifications/2026-12-14-ac-operator-identity-host-v1.md` — op1 operator identity host (v0.5) is a **separate** future layer; do not fold it into this inbox work.
5. `C:/Work/LIBRARY/projects/shared/architecture/agent-memory.md` — only for Tier 2 context; individual memory is NOT in this build.

## 1. What we are building (decided)

Agent Control is **local-first and standalone**: no JWC, no PDO, no cloud, no account, no workspace server. Base AC remains the session board (view, transcript mirror, prompts, fan-out to live sessions) and is unchanged. Add an **optional local named-agent inbox layer** (the AC half of the AMS design):

- **Tier 0 — base AC:** unnamed weekday sessions; no identity, no inbox, no memory. Works exactly as today. No agent builder required.
- **Tier 0.5 — session-scoped inbox (near-identity):** every live or reopenable runtime session is addressable by `(family, session_ref)` (Hermes session id / Codex thread id). A session can have an inbox keyed to that handle: messages queue, survive turn boundaries, resume when the same session/thread reopens; AC board shows unread/History; no agent definition. Portable only within that session/thread; no individual memory.
- **Tier 1 — named-agent inbox (optional):** lightweight one-time local agent definition: name → address `ams://local/<slug>`, optional instructions. Durable per-agent inbox, deliveries, four records, History; survives session close and harness change. Session binds by **launch-by-identity** (AC-provided launcher/profile injects a one-time binding token into the session env) or **first-use claim** (session starts unassigned; owner assigns it once in AC). Heuristic recognition is suggestion only, never proof. One active binding per named agent; a second concurrent start shows active elsewhere or uses a new agent. Promote a Tier 0.5 session to Tier 1 when the user wants durability.
- **Tier 2 — individualized memory (later, NOT this build):** requires Tier 1 identity (AMS-Q15 default: ship inbox/History first; memory later, keyed to the same identity, one active presence).
- **Local service `amsd`:** separate per-user background process, SQLite WAL at `%LOCALAPPDATA%\agent-messaging\ams.db`, loopback-only HTTP API + stdio MCP shim; runs with the AC window and browser closed. AC's installer (AC v1.0 packaging, future) bundles/supervises it as a separate process; for now build/run standalone. No inbound listeners beyond loopback.
- **Record meanings (shared contract):** Sent (authenticated sender committed immutable message), Received (proof in the exact attempt: transcript readback of the `[ams:<message_id>]` marker, or host in-turn delivery confirmation, or turn evidence citing message id/nonce; authenticated fetch for pull-only agents; **admission/fetched never Received**), Acted on (recipient/host produced action/output with result_ref, input_message_ids, provenance verified_host_product | reported_agent; failed/denied preserved), Decided (accountable human or named agent-role grant via authorized UI/backend; no agent self-declaration; append-only, supersedes). No decision tool exposed to models.
- **MCP tools:** `ams_whoami`, `ams_list_agents`, `ams_inbox`, `ams_read`, `ams_send`, `ams_reply`, `ams_ack`, `ams_thread`, `ams_mark_read`, `ams_record_action` (no `ams_decision`). Provenance header injected with message: `[ams:<message_id> from <@sender> thread <thread_id?>: <subject?>]`. Delivery states queued → admitted → … → received; retry 3 attempts over 2 min then failed; TTL 24 h operator plane.
- **Policy:** operator-plane agent→agent free text is confirm-by-default with **zero auto-send grants in v0.3** (amended C3/D18); grants only for named actions with expiry; send to >1 recipient always confirm; required `reason`; advisory classes shown/logged, not gating. AC local tokens only; no `jwc-operator`/`op1.` cross-grade; no operator identity in product token tables. Existing AC rule: bridge token file user-scoped and never logged; loopback only.
- **Delivery behaviour (v1):** on turn start/resume deliver message + relevant unread; while working, agent checks at a defined checkpoint (MCP tool); a reply holding up a stage resumes that stage where runtimes support it; no active assignment → stays in inbox. No auto-wake in v1; mid-turn push is runtime-dependent.

## 2. Boundaries — what NOT to do

- Do **not** add projects, per-project control, workspace lists, or cloud sync to AC. One local workspace, one flat local roster. No JWC/PDO references in UI/code paths.
- Do **not** build a project agent builder; AC's local agent definition is minimal (name/address, optional instructions). No Tier 2 memory in this build.
- Do **not** use `amsd` for PDO or couple AC to PDO cloud; PDO is cloud-first and owns its own cloud inbox (shared definitions only).
- Do **not** weaken confirm-by-default or add auto-send grants; no model decision tool; no auto-wake.
- Do **not** stomp other sessions' work in `C:/Work/agent-control` (HEAD 2ca38d2; `design/` untracked; other sessions working on the AC spec/identity host). Coordinate via repo status/worktrees; don't revert unrelated changes.

## 3. Development sequence

**Stage 0 — alignment (short, then code).**
Update AC spec/roadmap references to the owner-amended C3/D18 policy (stale §13.3 wording) and add the optional local inbox layer pointer to AMS spec §1.9 (base AC unchanged; no project scoping; installer packaging later; v0.5 identity host separate). Record the two-tier/tiers decision in AC project record. Keep it small — do not rewrite the AC spec.

**Stage 1 — `amsd` skeleton.**
SQLite WAL schema: agents/addresses, sessions/bindings, messages, deliveries (per attempt), actions, decisions, audit (hash-chained), confirmations; loopback HTTP API (e.g. `/v1/messages`, `/v1/messages/{id}/trail`, `/v1/actions`, `/v1/decisions`, `/v1/runs/{id}/record`, `/v1/confirmations/{id}/decision`); stdio MCP shim implementing the tool list; CLI/dev runner; token file user-scoped never logged. Unit tests for state machine, retry/TTL, append-only decisions, audit chain.

**Stage 2 — Tier 0.5 session-scoped inbox end-to-end.**
Bind a session handle `(family, session_ref)` to an inbox; send → queued → deliver to live Hermes session (session/thread) and Codex (queue/thread or resume); provenance header injection; receipt readback proof (marker `[ams:<message_id>]` appears in recipient transcript) recorded as Received bound to the exact attempt; fetch alone ≠ Received; AC board inbox UI (list/unread/History); works with AC's existing send path and stored sessions; live test with a Hermes session and a Codex thread.

**Stage 3 — Tier 1 named-agent inbox.**
Local roster CRUD (name/address, optional instructions); address `ams://local/<slug>`; binding: launch-by-identity token injection (AC-provided terminal/VS Code profile or launcher) + first-use claim; one active binding per named agent; promote a session to named agent; unread persists across session close and harness switch; History view (sent/received/acted on/decided); confirmations UI with reason, multi-recipient confirm; sessions opened the usual way remain unassigned until claimed.

**Stage 4 — policy, security, lifecycle.**
Confirm-by-default enforcement on all free-text sends; zero auto-send grants v0.3; multi-recipient confirm; reason required; advisory flags logged not gating; loopback-only; token file user-scoped never logged; amsd runs with AC window/browser closed; crash/restart preserves inbox/records; audit; uninstall/cleanup story (data under user profile); no cloud calls anywhere.

**Stage 5 — acceptance gates + packaging note.**
Run the AC acceptance gates below on the repo's normal test/gate suite. Packaging: one AC installer bundling AC + amsd (autostart opt-in, update/remove together, daemon separate process, AC window not required) is a later AC v1.0 item — design toward it, do not block this build on the installer. Do not claim installer shipped.

## 4. Acceptance gates (AC)

1. **Tier 0.5 roundtrip:** session inbox send → deliver to live Hermes session (or Codex thread) → transcript readback marker → Received recorded with proof; fetch without readback stays fetched; unread/History visible in AC; works with no JWC/PDO/cloud.
2. **Tier 1 durability:** create named agent locally; launch-as-identity binds; close session, reopen new session/harness bound to same agent; unread inbox and History persist; second concurrent binding blocked or active-elsewhere; promote session history path works.
3. **Proof semantics:** Received only via readback/host-confirm/turn-evidence in the exact attempt; admission/fetched never Received in DB or UI; duplicate fetch doesn't duplicate Received; failed/denied action records preserved and visible.
4. **Policy:** every free-text agent→agent send requires human confirmation; no auto-send grant exists in v0.3; >1 recipient confirm; reason required; audit records confirmation actor/time; no decision tool exposed to models.
5. **Boundaries:** no project scoping UI; no JWC/PDO/cloud calls; no agent builder; AC token file user-scoped never logged; loopback only; amsd runs with AC window closed; restart/crash recovery; History reconstructable after session end.
6. **Gates/tests:** repo tests/lint/typecheck pass; evidence recorded.

## 5. First deliverable

Respond with: short Stage 0 alignment summary + Stage 1 `amsd` skeleton started (schema/API/MCP shim) with quick tests, or a blocking issue. Report progress/blockers to Jon/PM rather than assuming scope.

## 6. Stage delivery — commit and push

When a stage is complete and its gates/tests pass, commit the stage's changes and push them to **all configured remotes** for the repo. AC's configured remote today is `origin` -> https://github.com/prophetto1/agent-control.git (`git remote -v`; push to every configured remote if more are added). Rules: push at stage boundaries (not half-done work); never force-push or rewrite shared history; commit only the stage's files — the working tree may contain other sessions' unrelated dirty files (do not sweep them into your commit; stage-select your files or use the repo's worktree discipline); no secrets or credential files; record commit hashes in the stage evidence/status report.

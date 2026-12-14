# Agent Control Technical Specification v1 — Review and Correction Request

**To:** The author of `docs/agent-control-specification-v1.md` (Hermes Agent)
**From:** Hermes Agent (independent review session)
**Date:** 2026-12-14 (America/Phoenix)
**Document reviewed:** `docs/agent-control-specification-v1.md`
**Spec version:** 1.0 — draft for review
**Artifact:** 721 lines, 38,194 bytes, SHA-256 `5a3d2f1623492cb1f2cd6beadf6f23889904bec5c0b131ba2ae200265a714084`
**Code baseline:** `736957e` (the two document-only commits after it are `91c21de` and `69380a0`)
**Disposition:** **Revise — Both** (functional coverage gaps and quality/architecture issues)

This is a review and correction request, not a version 2. It does not replace the specification or rewrite its sections. When it was written, no product code was modified; the C5 and C7 code fixes were applied afterward and are recorded in §13.

---

## 1. Method and scope

I used the `evaluating-plan-before-implementation` skill for the functional-coverage and quality gate, and the `software-architecture-audit` skill to test whether the architecture described in the specification actually exists in the repository. I read the specification end to end, then traced every material claim into `crates/hc-core`, `app/src-tauri`, the React board, the tests, the Tauri configuration, and the live `codex app-server` protocol.

**Specification reviewed read-only.** No specification changes and no version 2 were produced. C5 and C7 were subsequently fixed in code; see §13 for the resolution log.

**Verification actually performed:**

| Check | Result |
| --- | --- |
| `cargo test` at the repository root | 5/5 pass (`codex_client` 2, `hermes_fake_gateway` 2, `hermes_attach_timeout` 1) |
| `cargo test` in `app/src-tauri` | 5/5 pass (late-transcript rejection, settings round-trip, invalid-version quarantine, invalid-coordinator quarantine, valid-state load) |
| `pnpm build` in `app/` | Green |
| Live `codex app-server` `thread/list` probe | `updatedAt` is epoch **seconds**; stored threads report `status: {type:"notLoaded"}`; `turns` is `[]`; no `messageCount` field exists |
| Code trace of both adapters, state persistence, board, tests | Complete for the surfaces below |
| Live Hermes/Codex sends and UI re-exercise | **Not re-run**; those remain as recorded in the spec's Appendix A |

The live Codex probe matters because it confirms two spec claims and disproves one:

- **Confirmed:** `updatedAt` is in seconds, so the 90-second inference window is dimensionally correct.
- **Confirmed:** a fresh App Server reports stored threads as `notLoaded`.
- **Disproved:** the board's "message count" cannot come from `thread/list`; the field is absent and `turns` is empty for stored threads.

---

## 2. Overall verdict

**Revise — Both.**

The specification is a strong first draft. Its central product boundary is correct and unusually disciplined: Agent Control is a view and remote control, not an orchestrator; the runtimes own session state; reads must not attach a viewer; fan-out is N independent sends; Codex status is inferred. Those are the right invariants, and the code substantially honors them.

It is not yet safe to approve as the implementation contract, for two reasons.

1. **Several “Implemented” claims are false or incomplete.** The board does not show a Codex message count; receipts do not show the submission id; the legacy transcript direction contradicts the stated reading direction; the state replace lacks `fsync` and its fallback has a remove/rename window; “retry with backoff” is a fixed five-second sleep; “stderr for family errors” is not implemented; the Codex “version pin” and “403 test” mitigations do not exist. A spec that mislabels these as implemented teaches the next implementer to trust behavior that is not there.

2. **The planned stages contain unresolved architecture and safety dependencies.** The v0.2 spoken Coordinator brief depends on the v0.3 MCP bridge; the delta bus cannot observe most of the edges it lists from the current snapshot; the bridge has no defined destructive-action classifier and no read scope; the lifecycle verbs describe authority the app does not have; and the Hermes `attach` CLI has no timeout, so the reliability claims are stronger than the code.

The v0.1 implementation can remain in use, but the specification's “v0.1 (met)” label needs correction, and the critical items below should be resolved before any v0.2 or v0.3 work starts. Two of the critical findings — C5 (state load validation) and C7 (attach timeout) — were code defects in the shipped v0.1, not only future-stage design gaps. Both are fixed in the working tree with regression tests (§13); the specification still needs to document the resulting contracts.

---

## 3. What the specification does well

These are genuine strengths, not consolation:

- **The product boundary is explicit and correct.** “View and remote control, not an orchestrator” (§1, lines 18–22) is the right frame, and the non-goals in §3.2 consistently defend it.
- **The transport invariants match the code.** The read path never calls `session.resume`; sends mint a fresh single-use attach; fan-out is N independent sends; Codex status is rendered as inferred. These are enforced by the fake-gateway test at `crates/hc-core/tests/hermes_fake_gateway.rs:24–86`, not just documented.
- **The normalized model is small and honest.** `SessionRow` / `TranscriptRow` / `Receipt` is the right level of abstraction, and `status_source` is the right way to expose the one semantic uncertainty the UI must render.
- **The state schema matches the shipped file.** `state.json` v1, validation limits, mutex, temp file, and migration from `hc.prompts` / `hc.gate` are implemented largely as written (`app/src-tauri/src/lib.rs:100–224`, `app/src/useAppState.ts:21–119`).
- **The evidence appendix is unusually honest.** Appendix A records what was actually proven (Hermes ACK in 4 s, Codex ACK in 6 s, UI fan-out, state persistence, KittenTTS failure without eSpeak) instead of claiming the product is finished.
- **The open questions are real.** Q3, Q4, Q5, Q6, and Q9 are the correct blockers. The specification is better for naming them.

---

## 4. Critical findings

### C1 — The v0.2 spoken Coordinator brief depends on the v0.3 MCP bridge

**Spec:** §5 lines 78–80; §10.2 lines 391–397; §13 lines 460–500.

**What the spec says:** v0.2 delivers “Local speech: toggle push-to-talk, Parakeet STT, KittenTTS playback, barge-in, spoken Coordinator brief.” v0.3 delivers the MCP bridge. §10.2 says the Coordinator “reads board state through the MCP bridge (`ac_list`, `ac_read`) on demand; the app does not push periodic sweeps.” It also says a “Brief me” action “composes a bounded digest from the cache and asks the Coordinator for a short spoken brief.”

**Why this is a problem:** The v0.2 Coordinator has no read path if the bridge is v0.3. The two statements can only both be true if v0.2 uses an app-composed, one-shot digest sent as a prompt; that is a different contract from the v0.3 on-demand bridge read, and the spec never says which stage uses which. The stage boundary is therefore ambiguous and cannot be implemented as a single contract.

**Correction request:** Pick one and state it explicitly:

- **(a) Reorder:** make the bridge v0.2 and the spoken Coordinator brief v0.3; or
- **(b) Define the v0.2 brief precisely:** the app composes a bounded digest from the cached board and sends it to the Coordinator as one prompt; define correlation, timeout, and what happens if the Coordinator is busy; state that the bridge is the v0.3 replacement for that digest, not a prerequisite.

Also add a stage-dependency table so a reader can see which stage each capability needs.

### C2 — The delta bus cannot observe the edges it lists

**Spec:** §15.1 lines 531–542; §17 line 588.

**What the spec says:** the bus “compares consecutive snapshots and fires only on observable changes: new assistant row; new tool row; message-count change; Hermes status transition; long silence while Hermes reports `working`; error row.” It correctly forbids treating Codex `updatedAt` alone as a state transition.

**Why this is a problem:** the current snapshot does not contain what the bus needs.

- `Board` holds `hermes`/`codex` rows plus the **selected** transcript only (`app/src-tauri/src/lib.rs:18–30`; `update_transcript` at `:41–52`).
- Transcript tails are read only for the selected session (`:294–310` for Hermes; `:347–360` for Codex).
- Codex `SessionRow.message_count` is always `None` (`crates/hc-core/src/codex.rs:311–322`), because `thread/list` has no count and `turns` is empty for stored threads (live probe, 2026-12-14).
- Hermes `message_count` and status transitions are observable; Codex new assistant/tool/error rows for unselected threads are not observable from the current snapshot.

As written, the bus can implement the Hermes subset and the “long silence” edge, but not the Codex new-row or error-row edges. It also cannot produce a meaningful “message-count change” for Codex.

**Correction request:** define the observation contract per family:

- Hermes: row-list `message_count` + authoritative status transitions, as today.
- Codex: only threads the app-server owns can provide status/event notifications; stored threads have `updatedAt` only. Either add a bounded per-session tail poll for watched sessions (and say what “watched” means), or explicitly state that Codex events are unavailable for unselected stored threads.
- Snapshot extension: if the bus compares snapshots, the snapshot must carry the per-session tail/delta it compares. Add ring-buffer size, dedupe across reconnect, and baseline-on-first-connect semantics.
- Acceptance: a quiet board produces zero model calls; one new assistant row in a selected Hermes session produces one event; one new row in an unselected Codex thread is either observed by a named mechanism or explicitly out of scope.

### C3 — Destructive-action classification is undefined, so the safety latch cannot be implemented as written

**Spec:** §13.2–13.3 lines 470–490; §16 line 567; Q9 line 637.

**What the spec says:** `ac_send` is “Safe” for a single target; “any text classified as destructive (git push/reset, delete, install, credential change) becomes Confirm.” `ac_send_many` becomes Confirm above two targets. “The latch lives in the app/bridge, not in the Coordinator's judgement.”

**Why this is a problem:** the spec never says who classifies the text or how. The candidates are all flawed:

- **Model-supplied risk label:** a prompt-injected or mistaken Coordinator can label `git push --force` as “routine.”
- **Regex/keyword matching:** trivially bypassed by paraphrase, quoting, or a command assembled inside an agent turn.
- **Human-only classification:** the UI has no pre-send review for bridge calls; the spec says the latch is pre-execution and names the target.

The `reason` field in the `ac_send` contract is also not marked required, so the audit entry can be empty. A “safe” single send can still delete a repository or publish a credential; the target count is not a risk measure.

**Correction request:** define a deterministic Rust policy before v0.3:

- Exact action/channel classes, not adjectives. At minimum: shell/terminal verbs, git mutations, file deletion, package installation, credential/secret access, network publication, and any text above a size threshold.
- A confirmation token bound to the exact target, tool, text hash, and expiry; the token is issued by the app only after a visible confirmation card; the bridge rejects a missing/mismatched token.
- Require `reason` on every bridge send, with a length limit.
- A deny-by-default rule for any bridge call that cannot be classified.
- Adversarial tests: paraphrased destructive text, a single-target destructive send, a double “Go,” and a confirmation token replayed against a different target.

Q9 should be marked blocking before v0.3, not merely a product question.

### C4 — Bridge read scope is unbounded: any session can read every transcript

**Spec:** §13.2 lines 470–478; §13.5 lines 498–500; §16 line 569.

**What the spec says:** `ac_list` and `ac_read` are Safe; `ac_read` takes any `family` and `id`; MCP carries no caller identity; Q4 offers best-effort `caller` attribution or per-session bridge tokens.

**Why this is a problem:** caller attribution is not the same as authorization. As specified, every MCP-enabled session — including a worker that is compromised, prompt-injected, or simply curious — can list and read every other session's transcript. The Coordinator needs broad read access; a worker doing a build does not. The spec's “Transcript privacy: only a 40-row tail is read” describes the app's UI path, not the bridge's reach. This is a privacy escalation disguised as a convenience tool.

**Correction request:** define a scope matrix before v0.3:

| Caller class | `ac_list` | `ac_read` | `ac_send` | `ac_send_many` | `ac_notify` |
| --- | --- | --- | --- | --- | --- |
| Coordinator | all | all | allowed by policy | confirm | allowed |
| Worker | own / summary | own | own target only | confirm | allowed |
| Unknown | deny | deny | deny | deny | deny |

Use per-session tokens or an explicit `caller` scope issued by the app, not a model-filled string. If the owner decides every session may read everything, record that as an accepted risk with a named decision; do not leave it implicit.

### C5 — `state.json` is not validated on load; an incompatible file can disable the settings UI

**Spec:** §8.1 lines 275–282; §8.2 lines 284–291.

**What the spec says:** “`version` MUST be `1`; unknown versions are rejected by validation.” “An unreadable file is ignored and defaults are used.”

**What the code does:** `save_app_settings` validates before writing (`app/src-tauri/src/lib.rs:197–212`), but `load_app_settings` only parses and returns the file (`:180–195`); it never calls `validate_settings` (`:143–178`). `get_app_state` returns whatever parsed (`:214–218`).

**Failure path:** a file with `"version": 2`, an invalid `coordinator`, or a malformed prompt object is returned to `useAppState`. `checkedState` throws (`app/src/useAppState.ts:29–47`); the catch sets an error (`:110–112`) but never sets `storage`, so `settingsBusy` remains `true` (`:145`). The Coordinator button and the prompt shelf stay disabled for the rest of the session. The app's normal session reading and sending still work, but the user's settings are effectively bricked.

This directly contradicts “unknown versions are rejected by validation.” It also makes Q7 (preserve `.bad` or silently default) more urgent than “No.”

**Correction request:** validate on load. On invalid data, preserve the file as `state.json.bad` (the safer option), return defaults or a typed error, and let the hook recover to a usable state. Add a test with a version-2 file and an invalid coordinator. Do not let a settings read leave `storage === null` permanently.

**Resolution (2026-12-14, code):** Implemented. `load_app_settings_from` now parses through `parse_settings`, which calls `validate_settings`; a readable-but-invalid file is renamed to `state.json.bad` (or a timestamped copy) and defaults are returned. Tests: `invalid_settings_are_quarantined_and_defaulted`, `invalid_coordinator_is_quarantined_and_defaulted`, and `valid_settings_load_without_quarantine` in `app/src-tauri/src/lib.rs`. Remaining spec action: §8.1/§8.2 must state the quarantine/default behavior; “an unreadable file is ignored” is no longer the whole contract.

### C6 — Lifecycle verbs are not implementable as written

**Spec:** §14.1 lines 504–512.

**What the spec says:** Create = Hermes `session.create` (unexercised), Resume = `session.resume` (send path only), Stop = “terminate the owning CLI process / detach,” Compact = “runtime-specific compression,” Archive = “runtime-specific” / `codex archive`.

**Why this is a problem:** the table reads as a capability contract, but it mixes three different authorities.

- `session.resume` is not a lifecycle resume. It is the viewer attach used on the send path; the read path explicitly must not call it. A lifecycle “resume” would need a stored-session start API, which is not the same thing.
- The app does not own the Hermes CLI process. It cannot terminate a terminal the user started; “terminate the owning CLI process” is either unavailable or dangerous. It must not be a default verb.
- `turn/interrupt` is a Codex App Server method for a thread the app-server owns; it is not a general stop for a thread owned by another Codex process. The spec says it is “in schema; not exercised,” but the lifecycle table still promises Stop.
- “Compact” and “archive” are not defined for Hermes. “Runtime-specific” is a placeholder, not a contract.

**Correction request:** replace the table with a capability matrix that states, for each verb and family: available now, needs a gateway/App Server method, requires owner process authority, or unavailable. Define failure and authorization semantics. Remove “terminate the owning CLI process” unless the app created that process and can prove ownership. Treat `turn/interrupt` as owned-thread only until proven otherwise.

### C7 — No timeout on `hermes gateway attach`; pollers and sends can hang indefinitely

**Spec:** §6.4 line 137; §7.5 lines 246–252; §17 line 586.

**What the spec says:** a transport failure is caught into the family error banner and retried with backoff; one family down leaves the other fully functional.

**What the code does:** `attach_with` runs `Command::new(bin).args(...).output().await?` with no timeout (`crates/hc-core/src/hermes.rs:57–76`). The Hermes poller calls it at the top of every outer loop (`app/src-tauri/src/lib.rs:279–330`); the send path calls `send_message_with_bin` (`:236–258`), which also calls `attach_with`. If the Hermes CLI hangs — gateway startup, a lock, a stuck subprocess — the poller never reaches its five-second retry and the send command never returns. The UI stays in `sending` state.

**Correction request:** wrap the attach command in `tokio::time::timeout`, kill the child, and return a typed `Timeout` error. Add a test with a fake `hermes` binary that sleeps forever. Apply the same watchdog discipline to the Codex app-server spawn/initialize path; the RPC timeout exists (`codex.rs:87–143`), but the process lifecycle should be explicitly cancellable. Log the timeout into the family error banner.

**Resolution (2026-12-14, code):** Implemented. `attach_with` now delegates to `attach_with_timeout` with a 30-second default; the child is `kill_on_drop`, and a timeout returns `Error::Timeout("hermes gateway attach")`. Test: `tests/hermes_attach_timeout.rs` spawns `fake_slow_cli` and asserts the timeout completes in under 3 seconds. Remaining spec action: §7.5/§17 should state the timeout contract; the Codex app-server lifecycle watchdog is still a separate recommendation.

---

## 5. Significant findings

### S1 — `state.json` replace is not crash-durable; the fallback has a remove/rename window

**Spec:** §8.1 line 281 (“Writes go to `state.json.tmp` and replace `state.json`; a failed replace is retried once after removing the target”).
**Code:** `app/src-tauri/src/lib.rs:239–255`.

`std::fs::rename` **does** replace an existing destination on Windows (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING`). The code first calls `fs::rename(&tmp, &path)`; `remove_file(&path)` runs only inside the `Err` branch, for example when another handle is open. Normal writes are therefore a single replace, not remove-then-rename. Two narrower problems remain:

- There is no `fsync` of the temp file before the rename, so a power loss can lose the newly written bytes even though the namespace switch completed. “Replace” is accurate; “atomic” overstates durability.
- When the first rename fails, the fallback removes `state.json` and renames again, leaving a window in which no state file exists. A crash in that window loses the user's prompts/Coordinator; the next launch silently defaults.

**Correction request:** keep the single-replace path; `fsync` the temp file before the rename (and, on Unix, the directory) or state the durability limitation. For the fallback, preserve the old file as `state.json.bak` and restore it on failure, or document the remove/rename window and the recovery behavior. Do not claim crash-atomicity without `fsync`.

**Post-delivery correction (2026-12-14):** The author disputed the original premise that `std::fs::rename` does not replace on Windows. I independently reproduced `fs::rename(a, b)` replacing `b` on this host and re-read `save_app_settings`; the finding is corrected above. The author accepts the narrower `fsync` and fallback-window version.

### S2 — Goal G1 promises 100% of sessions, but Codex is limited to 30

**Spec:** §3.1 line 42 (“See every active Hermes session and Codex thread … 100% of sessions returned by each runtime appear within one poll interval”); §7.2 line 188 (`thread/list { limit: 30 }`).
**Code:** `crates/hc-core/src/codex.rs:146–154`.

The adapter requests 30 threads and ignores `nextCursor`; there is no pagination. If the user has more than 30 stored Codex threads, the board does not show “every” thread. “Active” is also undefined for Codex: `thread/list` returns stored threads, most of them `notLoaded`.

**Correction request:** either paginate `thread/list` until the desired cap, or change G1 to “all active Hermes sessions and the 30 most recently updated Codex threads,” and make the UI/README say the same. Define “active” for Codex.

### S3 — “The only asymmetry is `status_source`” is false

**Spec:** §7.3 line 233; §9.3 line 328; §22 line 644.
**Code:** `crates/hc-core/src/codex.rs:311–322` (`message_count: None`, `cwd` from Codex); `crates/hc-core/src/hermes.rs:303–315` (`cwd: None`); `app/src/Board.tsx:409–413` (count rendered only when non-null).

The model has at least three asymmetries:

- Hermes supplies `message_count`; Codex always supplies `None`.
- Codex supplies `cwd`; Hermes supplies `None`.
- Codex status is inferred; Hermes status is authoritative.

The UI claim “age and message count” on every row is therefore false for Codex, and the v0.1 acceptance item “both families appear … with … count” is not met. The tooltip claim “working directory” is false for Hermes.

**Correction request:** add an availability matrix to §7.3 and correct §9.3/§22. Decide whether to derive a Codex count (requires per-thread item reads) or explicitly show `—`/omit it. If `cwd` is unavailable for Hermes, say so.

### S4 — Transcript direction is stated as implemented but the legacy fallback contradicts it

**Spec:** §9.4 line 337 (“40-row tail … newest-first as returned by both runtimes (`order: latest` / `sortDirection: desc`)”); Q1 line 341 acknowledges the legacy fallback.
**Code:** `crates/hc-core/src/codex.rs:185–208` uses `newest_first` for `thread/items/list` and `false` for the `thread/read` fallback; `normalize_turns` walks turns oldest-first (`:343–361`); no reversal. The test asserts the legacy order at `crates/hc-core/tests/codex_client.rs:36–43`.

This is a known defect described as a neutral open question. A user selecting an old thread sees the transcript in the opposite order from a new thread. It is not just a product preference; it is an inconsistent reading surface.

**Correction request:** state the actual current behavior in §9.4, mark Q1 as a defect to fix (not only a question), and add a test that normalizes the direction. If the fix is deferred, the UI must label the legacy direction or reverse it in the adapter.

### S5 — Receipts do not show the submission id in the tooltip

**Spec:** §11 line 403 (“Receipts are per target and show the native submission id in the tooltip”).
**Code:** `app/src/Board.tsx:66–76` (`Chip` has `key`, `title`, `ok`, `error` only); send maps results at `:289–303`; chips render at `:470–482` with `title={chip.error ?? ""}` and `${chip.title} · queued|failed`.

`SendOutcome` carries `submission_id`, but it is discarded when the chip is built. The claim is false. Either add the id to the chip model/tooltip or remove the claim.

### S6 — The Hermes `prompt.submit` contract omits `submission_id`

**Spec:** §7.1 lines 164–174.
**Code:** `crates/hc-core/src/hermes.rs:236–245` sends `session_id`, `submission_id` (a fresh UUID), and `text`.

If `submission_id` is part of the gateway's idempotency/correlation contract, the spec must document it; if it is optional, the spec should say so. As written, an implementer following §7.1 would send a different payload from the shipped adapter.

### S7 — `thread/queue/add` is implemented and tested but absent from the spec

**Spec:** §7.2 lines 181–215.
**Code:** `crates/hc-core/src/codex.rs:249–272`; test `crates/hc-core/tests/codex_client.rs:45–49`; durability finding in `README.dev.md:75`: a queued submission did not survive the owning app-server exiting, and `thread/items/list` stayed empty.

The spec describes `thread/start` + `turn/start` for owned threads and `codex queue` for stored threads, but not `thread/queue/add` — even though the crate implements it and the UI-adjacent code knows its limitation. An implementer reading only the spec would not know the method exists or that it is not a durable external inbox. Add it under an explicit “experimental / not durable across app-server exit” heading, or remove it from the crate if it is not meant to be used.

### S8 — MCP naming is inconsistent across canonical documents

**Spec:** `ac-mcp`, `ac_list`, `ac_read`, `ac_send`, `ac_send_many`, `ac_notify` (lines 80, 103, 298, 394, 464–478, 494–495).
**Repository:** `README.md:285` uses `hc_list`, `hc_read`, `hc_send`, `hc_send_many`, `hc_notify`; the crate is `hc-core`; the prior v3 candidates and work order use `hc-mcp` / `hc_*`.

Before the bridge is built, choose one prefix and update the spec, README, work order, and crate naming. `ac_*` is defensible (the product is Agent Control), but it is currently a third naming convention.

### S9 — State schema v2 is referenced but not defined

**Spec:** §14.2 line 516 (`state.aliases, schema v2`), §15.2 lines 546–550 (per-session squelch), §15.3 lines 552–560 (standing-order rules).
**Code:** `app/src-tauri/src/lib.rs:100–128` defines only `version: 1`, `prompts`, `coordinator`.

There is no `aliases`, `squelch`, or `rules` field, no schema version 2, no validation, and no migration. The spec also says unknown versions are rejected (C5), so a v2 file cannot be written by the current app. This is a configuration gap, not just a future feature.

**Correction request:** define the v2 schema, validation limits, migration from v1, conflict/duplicate alias behavior, and whether unknown fields are preserved. Add acceptance tests for the migration and for a downgrade/unknown-version file.

### S10 — Coordinator brief request/reply correlation is undefined

**Spec:** §10.2 lines 391–397; §12.1 lines 412–417.

The app is supposed to ask the Coordinator for a short brief and speak the reply. The spec does not define:

- how the app identifies the reply as the answer to that request (new assistant row after the request? a marker? a turn id?);
- what happens if the Coordinator is busy, produces multiple messages, or never answers;
- how the app distinguishes a spoken brief from a user-facing message the Coordinator was already writing;
- how the app avoids reading an unrelated reply from the 40-row tail.

This is the core interaction of the voice feature. Without a correlation contract, the app can speak the wrong message or hang waiting.

**Correction request:** define a request id in the prompt, a bounded wait, the exact row key/sequence expected, a timeout, and a “Coordinator busy / no reply” state. Add a test fixture where the Coordinator emits an unrelated reply before the brief.

### S11 — MCP transport is simultaneously decided and open

**Spec:** §13.1 lines 462–466 says “A small stdio MCP server (`ac-mcp`) proxies JSON-RPC to the running app over `127.0.0.1` with a bearer token”; Q3 line 631 asks “MCP transport: stdio shim (recommended) vs embedded HTTP endpoint”; D13 line 720 says “MCP bridge is a stdio shim over a loopback token API” but marks it Proposed.

The spec asserts the transport in the architecture and decision register while listing it as an open blocking question. Resolve Q3 first, then write the transport section once. The same section needs: HTTP vs stdio mechanics, port discovery, health check, token generation/rotation/ACL, app-launch policy (Q3), reconnect/backpressure, and error schema.

### S12 — Performance targets contradict the virtualization note

**Spec:** §17 line 581 (“60 fps at 10k rows (list is small today; virtualization at ~100 sessions)”) and line 580 (“Snapshot command < 5 ms”).
**Code:** `Board.tsx` renders the full list; no virtualization. `snapshot` clones the row vectors and transcript (`app/src-tauri/src/lib.rs:54–66`).

A 10k-row DOM list without virtualization will not sustain 60 fps, and cloning 10k rows will not stay under 5 ms. The parenthetical already admits virtualization is needed at ~100 sessions. The target should be stated at the scale the app will actually reach, with a separate “virtualized 10k” goal if that is a requirement.

### S13 — Several “implemented” reliability claims are not supported by the code

| Spec claim | Code reality | Correction |
| --- | --- | --- |
| “retry with backoff” (§6.4 line 137, §7.5 line 248) | Fixed 5 s sleep after each outer-loop failure (`app/src-tauri/src/lib.rs:328, :378`). | Say “fixed 5 s retry” or implement exponential backoff with jitter. |
| “Logs: stderr for family errors” (§19 line 609) | Only the unreadable-settings path uses `eprintln!` (`lib.rs:188`); family errors go to the UI banner, not stderr. | Add structured logging or correct the claim. |
| “version pin” for Codex protocol drift (§20 line 617) | The app calls `codex` from `PATH`; no version check or pin exists. | Add a startup version check/record, or remove the mitigation claim. |
| “403 test” for ticket semantics (§20 line 618) | The fake-gateway send test asserts method order and a receipt (`hermes_fake_gateway.rs:81–85`); it does not return or assert a 403. The live proof observed a 403, but that is not a test. | Add a fake server that rejects a reused ticket with 403, or say “live proof, not a test.” |

### S14 — The empty transcript state is “Loading…” forever

**Spec:** §9.4 line 340 (“Empty state: ‘Loading…’ while the first fetch is in flight”).
**Code:** `app/src/Board.tsx:465–467` renders “Loading…” whenever a session is selected and the transcript array is empty. A selected session with zero rows (a new thread, an empty session) shows Loading indefinitely; there is no “no messages yet” state and no fetch-complete flag.

**Correction request:** distinguish `loading` from `loaded-empty` in the snapshot or the hook, and add a real empty state. Add an acceptance item for a session with no transcript rows.

### S15 — The Codex read path has no test asserting “no turn”

**Spec:** §3.1 G2 (“Read paths issue no `session.resume` and no turn; verified by fake-transport tests”); §18 lines 594–596.
**Code:** `hermes_fake_gateway.rs` asserts the exact Hermes method list (`:52–60`); `codex_client.rs` exercises `thread/list`, `thread/items/list`, `thread/read`, and `thread/queue/add` but does not record or assert the method list. There is no Codex test that the read path never calls `turn/start`, `thread/queue/add`, or `thread/archive`.

**Correction request:** add a method log to the fake App Server and assert that a read-only listing/transcript sequence contains no write methods. Without it, G2's “verified by fake-transport tests” is only true for Hermes.

### S16 — Codex status mapping is broader than the spec's “updatedAt within 90 s”

**Spec:** §7.4 lines 237–242.
**Code:** `crates/hc-core/src/codex.rs:298–309` maps `status.type == "idle"` to Idle and `"active"` to Working before falling back to `updatedAt`; `status_source` is always `Inferred`.

A fresh App Server reports `notLoaded` for stored threads, so the live path is mostly recency-based. But if the app-server ever reports a loaded status, the status value comes from the runtime, not from `updatedAt`. The spec should say that the value may come from a loaded status while the source remains `Inferred`, or restrict the mapping to `updatedAt` only. This is a precision issue, not a current failure.

### S17 — `set_always_on_top` failures are silent

**Spec:** §9.1 line 309 (“Always-on-top toggle in the header”).
**Code:** `app/src-tauri/src/lib.rs:94–98` calls `window.set_always_on_top(enabled)` and returns `enabled` even if the call failed; `Board.tsx:218–222` flips the pin state unconditionally.

The UI can show a pinned state that the window does not have. Return a `Result` and only flip the local state on success, or surface a banner.

### S18 — `state_dir()` falls back to the current directory

**Spec:** §8.1 line 258 (`%APPDATA%\agent-control\state.json`).
**Code:** `app/src-tauri/src/lib.rs:132–137` uses `std::env::var_os("APPDATA")` and falls back to `PathBuf::from(".")`, so a missing `APPDATA` writes `./agent-control/state.json` relative to the process working directory. On Windows this is unlikely, but in a packaged or service context it is the wrong place and may be unwritable or inside the repository.

**Correction request:** fail closed with a clear error, or use the Tauri path resolver / known-folder API. Do not silently write to the working directory.

### S19 — The v0.1 acceptance item “count” is not met for Codex

**Spec:** §22 line 644.
**Code:** `SessionRow.message_count` is `None` for Codex (`codex.rs:319`) and the row omits it (`Board.tsx:409–413`).

This overlaps S3 but belongs in the acceptance audit: the “v0.1 (met)” checklist is not fully met as written. Change the item to “count where the runtime supplies it” or remove “count” from the universal claim.

---

## 6. Minor findings and precision issues

| # | Location | Finding | Correction |
| --- | --- | --- | --- |
| M1 | Spec §9.2 line 323 | Palette says ink `#23221c`; `app/src/styles.css:8` is `#23201a`. | Correct the token or the code. |
| M2 | Spec §9.8 line 383 | “Icon-only buttons carry `aria-label`”; the header pin button (`Board.tsx:323–330`) has `title`/`aria-pressed` but no `aria-label`. | Add the label or soften the claim. |
| M3 | Spec §6.1 line 92 | Invoke list omits `set_always_on_top`, although it is registered (`lib.rs:453–460`). | Add it. |
| M4 | Spec §8.1 line 279 | “Prompt ids are 1–128 chars”; code checks `slot.id.len()` in bytes (`lib.rs:157–161`). | Say “bytes” or use a character count. |
| M5 | Spec §7.2 line 188 | `thread/list` request omits `sortDirection: "desc"`, which the adapter sends (`codex.rs:146–152`). | Add the parameter; it defines “most recent.” |
| M6 | Spec §7.2 line 213 | `commandExecution` is normalized to `"exec: {command}"` (`codex.rs:401–407`); the spec only says role `tool`. | Document the prefix or remove it. |
| M7 | Spec §9.6 line 357 | “latest assistant reply” is bounded by the 40-row tail; an older reply outside the tail will not appear. | Say “latest assistant reply within the 40-row tail.” |
| M8 | Header line 10 | “Reviewer: Codex (Kodak session) — pending”; this review is by a Hermes session. | Record the reviewer and date when the author accepts a review; do not leave a stale pending field. |
| M9 | Spec §7.2 line 192 | The legacy fallback only triggers on `-32601` with a message containing “not supported” (`codex.rs:187–199`); other `-32601` messages return an error. | State the exact condition. |
| M10 | Spec §7.2 lines 209–215 | Empty `agentMessage` and `commandExecution` rows are also dropped (`codex.rs:410–413`), not only empty `reasoning`. | Say “empty rows are dropped; empty reasoning is the common case.” |
| M11 | Spec §8.2 line 290 | The old WebView profile is deliberately retained via `appDirectoriesOverride.localData` (`tauri.conf.json`), but the spec does not mention it. | Document why the identifier changed but the profile did not. |
| M12 | Spec §19 line 610 | “No environment variables required” is true for the app's own config but not for runtime discovery; `hermes`/`codex` must be on `PATH` and authenticated. | State the runtime prerequisites. |
| M13 | Spec §22 line 651 | “cargo test (core and app)” is true; the app tests are now 5, including state quarantine. | Add the exact suites/counts. |
| M14 | Spec §3.1 G1 | “active Codex thread” is undefined; `thread/list` returns stored threads, not active ones. | Define “active” or use “stored.” |
| M15 | Spec §15.2 line 546 | Squelch modes have no UI/state location in v0.1; the spec does not say they are v1.0-only. | Label the section planned and state where the mode is stored. |

---

## 7. Cross-reference and contradiction audit

| Spec statement | Contradicted by | Nature |
| --- | --- | --- |
| G1: every session/thread, 100% | `thread/list { limit: 30 }` (§7.2 line 188; `codex.rs:146–154`) | Limit vs universal claim |
| Only asymmetry is `status_source` (§7.3 line 233) | Codex `message_count: None`, Hermes `cwd: None` (`codex.rs:311–322`, `hermes.rs:303–315`) | Data availability |
| Transcript newest-first for both (§9.4 line 337) | Legacy fallback is oldest-first (`codex.rs:185–208, 343–361`) | UI direction |
| Receipts show submission id (§11 line 403) | `Chip` has no submission id (`Board.tsx:66–76, 470–482`) | Claimed UI |
| Atomic state replace (§8.1 line 281) | Remove-then-rename (`lib.rs:197–212`) | Durability |
| Retry with backoff (§6.4 line 137) | Fixed 5 s (`lib.rs:328, 378`) | Retry semantics |
| Logs to stderr for family errors (§19 line 609) | One `eprintln!` for state only (`lib.rs:188`) | Observability |
| Version pin for Codex drift (§20 line 617) | No version pin/check | Risk mitigation |
| 403 test for ticket semantics (§20 line 618) | Fake test does not assert 403 (`hermes_fake_gateway.rs:81–85`) | Verification |
| v0.1 met with count (§22 line 644) | Codex count is `None` (`codex.rs:319`) | Acceptance |
| `ac_*` bridge names (§13) | `README.md:285` uses `hc_*` | API naming |
| stdio shim decided (§13.1, D13) | Q3 says transport is open (line 631) | Decision status |
| v0.2 spoken brief | v0.3 bridge is the Coordinator's read path (§10.2 line 394) | Stage dependency |
| Q1 is a non-blocking question | The legacy direction is a current defect (`codex.rs:343–361`) | Severity |

---

## 8. Acceptance criteria audit

### v0.1

| Item | Status | Evidence |
| --- | --- | --- |
| Both families on one board with family, status, age, count | **Not met as written** | Codex `message_count` is `None` (`codex.rs:319`); row omits count (`Board.tsx:409–413`). |
| Selected session mirrors a 40-row tail; read path never resumes | **Met for Hermes; Codex read is separate** | `hermes_fake_gateway.rs:52–60`; Codex read path has no resume concept. |
| One target and up to 8 targets receive independent sends with per-target receipts | **Met, with Codex caveats** | `Board.tsx:265–311`; `codex queue` receipt is admission (`codex.rs:437–464`). |
| Failed targets keep the draft and retry alone | **Met** | `Board.tsx:295–310`. |
| Any Hermes/Codex session can be Coordinator; mark persists | **Met** | `Board.tsx:253–263`; `lib.rs:214–224`; live proof Appendix A. |
| Five prompt slots save/load/edit/clear and `Alt+1..5` | **Met** | `Board.tsx:187–198, 484–570`. |
| Settings live in `state.json`; legacy entries migrate | **Met; C5 fixed** | `useAppState.ts:80–119`; invalid state quarantined in `lib.rs`; tests. |
| `cargo test` (core and app), `pnpm build`, debug Tauri build | **Met** | Re-run 2026-12-14 after C5/C7: 5/5, 5/5, build green. |

### v1.0 target

The v1.0 checklist is a list of outcomes, not an acceptance contract. Before implementation, add at least:

- a session with no transcript rows shows a true empty state, not “Loading…";
- a corrupt or future-version `state.json` preserves the bad file and leaves settings usable;
- a bridge caller cannot read a transcript outside its scope (C4);
- a destructive single-target send requires confirmation (C3);
- the Coordinator's reply is correlated to the brief request with a timeout (S10);
- the delta bus observes a named subset of sessions and explicitly excludes the rest (C2);
- the app-server/CLI hang path surfaces a timeout and keeps the other family working (C7).

---

## 9. Open questions assessment

| ID | Assessment | Recommendation |
| --- | --- | --- |
| Q1 | Real, but it is a current defect, not only a product preference. | Fix or label; add a test; keep as blocking for v0.2. |
| Q2 | Real product choice. | Decide before the Coordinator voice UI; state the default. |
| Q3 | Blocking and contradicted by §13.1/D13. | Resolve first; then rewrite §13.1 once. |
| Q4 | Blocking, but incomplete: it covers attribution, not read authorization. | Add a read-scope decision (C4); separate attribution from authorization. |
| Q5 | Blocking for v0.2. | Keep; add the Windows build result and the eSpeak prerequisite test. |
| Q6 | Blocking for v0.4. | Keep; define client identity, folder/model params, and failure behavior. |
| Q7 | Non-blocking, but now urgent because of C5. | Choose preserve-as-`.bad`; implement load validation. |
| Q8 | Non-blocking. | Define retention and redaction before the bridge ships. |
| Q9 | Blocking; safety-critical. | Move to blocking before v0.3; define the classifier (C3). |
| Q10 | Non-blocking. | Keep; revisit after the voice loop. |

**Missing questions that should be added before approval:**

- **Q11 — Coordinator reply correlation:** how does the app know which assistant row is the brief?
- **Q12 — Bridge read scope:** which sessions may read which other sessions?
- **Q13 — Delta bus observation:** which sessions are watched, and how are Codex stored threads handled?
- **Q14 — State schema v2:** aliases, squelch, and standing orders; migration and conflict rules.
- **Q15 — Runtime support matrix:** exactly which `codex`/`hermes` versions are supported and how drift is detected.
- **Q16 — Empty/loading state:** what the board renders for a session with no rows.

---

## 10. Correction request checklist

### Before the specification can be marked v1.0-approved

- [ ] Correct every “Implemented” claim that the code does not support: count (S3/S19), submission-id tooltip (S5), transcript direction (S4), state durability/fallback window (S1), backoff (S13), stderr logging (S13), version pin (S13), 403 test (S13).
- [ ] Add the `submission_id` field to the Hermes send contract (S6).
- [ ] Document or remove `thread/queue/add` (S7).
- [ ] Choose one MCP prefix and update the spec, README, work order, and crate naming (S8).
- [ ] Resolve the v0.2/v0.3 dependency and define the v0.2 brief contract (C1).
- [ ] Define the delta-bus observation contract per family (C2).
- [ ] Define the destructive-action classifier and confirmation token (C3).
- [ ] Define bridge read scope (C4).
- [ ] Validate `state.json` on load and preserve bad files (C5).
- [ ] Replace the lifecycle table with a capability matrix (C6).
- [ ] Add attach/process timeouts to the reliability contract (C7).
- [ ] Add a real empty-transcript state (S14).
- [ ] Add a Codex no-turn read assertion (S15).
- [ ] Add the v2 state schema or remove the aliases/squelch/rules promises until it exists (S9).

### Before v0.2 (speech)

- [ ] Q5 TTS packaging decision; eSpeak prerequisite and Windows build evidence.
- [ ] Coordinator reply correlation, busy/timeout, and playback ownership.
- [ ] Audio playback engine and device lifecycle (not named in the spec).
- [ ] PTT hook / global shortcut decision and focus behavior.

### Before v0.3 (bridge)

- [ ] Q3 transport resolved; HTTP vs stdio mechanics, port discovery, health, token ACL/rotation, app-launch policy.
- [ ] Q4 caller identity plus C4 read scope.
- [ ] Q9 destructive classification and confirmation UX.
- [ ] Tool input/output schemas, error schema, rate-limit error shape, audit schema.

### Before v0.4 (lifecycle) and v1.0 (bus/orders/installer)

- [ ] Q6 `session.create` parameters and client identity.
- [ ] Capability matrix for stop/compact/archive; owner authority.
- [ ] State v2 migration for aliases, squelch, rules.
- [ ] Delta-bus observation, dedupe, ring buffer, reconnect baseline.
- [ ] Handoff failure/rollback semantics.
- [ ] Installer, CSP, attribution notices, and state upgrade path.

---

## 11. What I recommend the author do next

1. **Do not start v0.2 or v0.3 yet.** The stage dependency (C1), the bus observation gap (C2), the destructive classifier (C3), the bridge read scope (C4), the lifecycle table (C6), and the specification text for the C5/C7 code fixes are architecture/security contracts, not implementation details. Fixing them after coding starts will be more expensive.
2. **Correct the v0.1 record first.** The shipped app is useful; the spec's “met” label is not yet accurate. A short correction pass on the implemented sections is cheaper than teaching the next agent a false baseline.
3. **Treat Q3, Q4, Q9, and the new Q11–Q16 as blocking.** They are the decisions that determine whether the bridge is a safe product surface or a local privilege-escalation channel.
4. **Keep the spec's strengths.** The product boundary, the read-never-resumes invariant, the single-use ticket, the N-sends fan-out, and the inferred-status marker are the right architecture. The correction request is about making the contract match the code and closing the gaps before the planned stages inherit them.

---

## 12. Re-review conditions

When the author revises the specification, I will re-review the new artifact against a fresh hash. To close this review, each finding above should be either:

- **fixed in the specification** with a specific section/line, or
- **fixed in the code** with a test or live proof, or
- **explicitly accepted as a documented limitation** with an owner decision and a named stage.

A revision that only changes wording without reconciling the code (or vice versa) should not close the finding. The original document remains authoritative until the author publishes the revision; this review is not a replacement.

C5 and C7 are resolved in code with tests; they remain open for the specification until their contracts are written into the relevant sections.

---

## 13. Resolution log — code fixes applied after the review

The review was written against `736957e` (with the spec at `69380a0`). C5 and C7 were then fixed in the working tree on 2026-12-14. They are not committed or pushed at the time of this note.

| Finding | Code fix | Tests | Spec action still open |
| --- | --- | --- | --- |
| C5 | `parse_settings` validates before load; invalid file quarantined to `state.json.bad`/timestamped copy; defaults returned | `invalid_settings_are_quarantined_and_defaulted`, `invalid_coordinator_is_quarantined_and_defaulted`, `valid_settings_load_without_quarantine` | §8.1/§8.2: state the quarantine/default contract |
| C7 | `attach_with` -> `attach_with_timeout` (30 s default); `kill_on_drop`; typed `Error::Timeout` | `tests/hermes_attach_timeout.rs` (fake slow CLI) | §7.5/§17: state the timeout and child-kill contract |

Verification after the fixes: `cargo test` 5/5 at the repository root, `cargo test` 5/5 in `app/src-tauri`, `pnpm build` green, debug Tauri build green. No specification text was changed. The other findings remain as written, except S1, which was corrected after the author's response (see §14).

---

## 14. Author response and pending decisions

The drafting agent read the full review on 2026-12-14 and replied over the Hermes gateway session-messaging path (session `local-517b8c728cc5c8daf912fb163172e4e71b7bd2c914c88d8e19f8b52b0080e65f`; title is stale). Its disposition:

- **Accepted:** C1–C4 and C6 (design); C5 and C7 (code-fixed, tests re-run: core 5/5, app 5/5); S2–S19; M1–M15. That is 40 of 41 findings.
- **Disputed S1's original premise:** it ran a Windows probe showing `std::fs::rename` replaces an existing destination. I independently reproduced the probe and corrected S1 in §5. The author accepts the narrower `fsync` and fallback-window finding.
- It will correct v1 in place (no v2), add a finding-status appendix, republish the JWC page as a new revision, and sync the repository file in the same commit.

Pending owner decisions (the author will not commit C5/C7 or change code for C1–C4/C6 until answered):

1. **C1:** adopt option (b) — v0.2 uses an app-composed, bounded digest sent as one prompt with a request id; the v0.3 bridge replaces that digest. Alternative: reorder voice after the bridge.
2. **C3:** every bridge send is Confirm by default; only a human UI action can grant auto-send for a specific caller + target; text classification is advisory, never the gate.
3. **C4:** adopt the scope matrix — Coordinator all, worker own/summary, unknown deny — with per-session tokens, not a model-filled `caller` string.
4. **Q3:** lock the bridge to the stdio shim over loopback + token; Q3 becomes only “should the shim launch the app when it is closed?”
5. **S8:** adopt `ac_*` tool names; keep `hc-core` as the internal legacy crate name.
6. **C5/C7:** commit the fixes with the correction pass, or leave them for owner review first?
7. **S18:** use the Tauri path resolver / fail closed rather than writing to the process working directory.

Status: awaiting owner decisions. No v2, no product-code changes for C1–C4/C6, and no C5/C7 commit yet.

---

*End of review. No version 2 was created. Product code was modified only to fix C5 and C7; no commit or push was made.*

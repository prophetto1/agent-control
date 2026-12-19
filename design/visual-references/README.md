# Agent Control visual references

Master reference: open `current.html` — only the current screens (v4 revamp, 10 frames):

- Default window — Split rail 720×900 (Quiet Cockpit dark + Chalk & Cobalt light): unified 44 px titlebar (brand · session context · window controls), filter chips at the top of the rail, layered surfaces with hairline dividers, tinted YOU turns, grouped tool calls (`▸ 3 tool calls · edited useAppState.ts +18 −4`), one-row command-bar composer (mic icon left, input middle, muted Send right)
- Rail collapsed — 48 px status strip (Ctrl+\ or titlebar ◧): H/C badges + status dots keep pinned-first order; transcript grows to ~670 px
- Voice input — command-bar composer with mic dictation: at rest one 42 px bar; expands upward only while listening or holding a draft; brief strip docked above; never auto-sends
- Local inbox layer — Tier 1 named-agent inbox, Tier 0.5 session inbox with promote-to-agent form; clean status pills (Verified ✓, Failed, Owner, Admission, Unread) with raw receipt/attempt metadata revealed on click/hover (one expanded row shown)
- History — four record meanings (SENT / RECEIVED / ACTED ON / DECIDED) with filter chips, pills, an expanded metadata row, a failed attempt, and explicit gaps
- Compact state — master/detail 420×640 (list + detail): single filter row replaces statusline + tabs; same command-bar composer

v4 revamp applied from the 2026-12-15 feedback:
1. Cut stacked chrome — merged window bar + session context into one 44 px titlebar; removed the permanent 100% zoom chip (zoom lives in Settings); moved working / needs-input filters into the top of the rail where they filter.
2. Collapsible rail — 248 px expanded ↔ 48 px status strip via Ctrl+\ or titlebar button, keeping badges + status dots.
3. Surfaces by luminance — recessed chrome, canvas, elevated composer, ~9% hairlines instead of box outlines.
4. Composer as command bar — one 40–44 px bar at rest (mic, input, muted Send), expanding only for listening / drafts / brief playback.
5. Glanceable vs auditable — tinted YOU turns, collapsible tool-call blocks, status pills on Inbox/History rows with raw metadata on click/hover.

`index.html` remains the full exploratory archive (tabs A–F plus the v3 layout study):
A / Quiet Cockpit compact state, B / Chalk & Cobalt compact, C / Mobile remote, D / Voice loop (v0.2), E / v0.1 states (receipts, banner, confirm card), F / Inbox layer (original 420×640 frames), ★ v3 / Readable layouts (split rail vs master/detail, scale demo).

Static HTML references for the Agent Control desktop widget and its mobile companion.

Open `index.html` in a browser. The seven tabs show:

- ★ v3 / Layout study (default tab): readable type scale (13.5 px body, 11.5–12 px metadata), zoom chip + scale demo, and the two standard desktop shapes — split rail 580×760 as default window, master/detail 420×640 as compact state.
- A / Quiet Cockpit: compact stacked 420×640 state, dark-first (glance / always-on-top mode).
- B / Chalk & Cobalt: the same compact layout in a light workspace.
- C / Mobile remote: Coordinator-first remote (brief, folded attention, Talk toggle, editable draft with Send/Discard) with the attention feed as fallback, plus the owner-approval sheet (operator identity-host v0.5 layer, labelled in notes).
- D / Voice loop (v0.2, proposed): push-to-talk listening state, docked Coordinator brief strip (incl. muted paused state), editable STT draft and draft meta; not part of v0.1.
- E / v0.1 states: per-target receipts, one family offline banner, and the shared send-confirmation card at 420 × 640.
- F / Inbox layer (Tier 0.5 / Tier 1, planned per AMS v1.10 + AC local-inbox instruction): named-agent board with inbox trail (SENT / RECEIVED / ACTED ON / QUEUED, provenance, waiting-for-session), session-scoped inbox with promote-to-named-agent form, and a four-verb History view with explicit gaps.

v3 supersedes the old stacked 420×640 layout as the default-size recommendation: 10–12 px type failed legibility on 1080p/4K monitors, so the default window is the split rail (580×760) with 13.5 px body text and rem-based zoom (Ctrl+= / Ctrl+- / Ctrl+0, WebView2 zoom factor), and the 420×640 width becomes the master/detail compact state. A-frame stacked layout stays as the glance / always-on-top mode at 125% default zoom.

Tiering follows AMS v1.10 / the AC local-inbox instruction: Tier 0 = unnamed session board (A/B/E); Tier 0.5 = session-scoped inbox; Tier 1 = optional local named-agent inbox (flat local roster, no account/JWC/cloud); Tier 2 individual memory is not drawn. PDO's cloud-first project-agent inbox is a separate product and not in this study.

Second pass applied from review feedback: 4-row rail cap with scroll and collapse toggle, attention pinned first and emphasised in the statusline, minimum 10 px metadata / 11.5–12 px body, AA contrast for faint and muted tokens, brief strip moved out of the transcript, duplicate Ctrl+K removed, Windows shortcuts (Ctrl+Enter; Talk on Ctrl+Alt+Space with Right Alt opt-in), mobile touch targets at 44 px.

All data is sample data. No external fonts, scripts or images are loaded.

## Reference apps to study

Desktop / widget:
- Linear - dense information kept calm; typography, rows, dark palette discipline, keyboard-first flow.
- Raycast - floating HUD / command palette; compact actions without dashboard chrome.
- Zed - quiet native developer tool that sits beside the editor.
- Warp - terminal blocks and agent/status surfaces.
- iStat Menus / Stats (macOS) and Windows 11 Widgets / PowerToys Command Palette - ambient tray instrumentation and native quick-launch patterns.
- Teenage Engineering / Nothing OS / Playdate - hardware-instrument character and signal-color restraint.

Agent category:
- OpenAI Codex app, Claude Code, Cursor background agents, Devin - session list, status language, approval and receipt patterns. Use for information architecture, not chat-bubble styling.

Mobile:
- Linear mobile - compact triage and inbox patterns.
- Home Assistant companion / Tesla app - glanceable status plus remote controls with confirmation.
- iOS Live Activities / Dynamic Island - persistent session status and approval prompts.

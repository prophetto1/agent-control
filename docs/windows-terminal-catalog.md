# Windows terminal integration, revision 2

The [first import](windows-terminal-import.md) verifies the terminal lifecycle and two initial harnesses. Extend it to support more harnesses through data, preserving all other boundaries. The desktop board and its two native protocols stay unchanged in this integration.

## Review of revision 1

The Windows process tests and the two initial version checks passed. The four hard-coded registry filenames, detector switch and two-name CLI restriction would require Rust changes for each harness. A generic executable named `agent` can point to a different harness on the same machine. Treating an unrecognized screen as idle could send work to a busy agent. Those issues determine this revision.

## Implementation and acceptance

1. Discover the repository's trusted, built-in TOML manifests at build time. Validate aliases, launch specs and optional PTY metadata. Preserve the existing primary transports. Keep commands literal. On Windows resolve native executables from absolute PATH entries, including a manifest-declared relative fallback for the Claude Code npm distribution. Avoid ambiguous executable names and shell interpolation. No downloads, runtime plugin scans or user-supplied executables.
2. Extend the catalog using [Empire's agent definitions](https://github.com/agent-of-empires/agent-of-empires/blob/cabc21ce9c288e7f1300e0b77232ac004192e1d5/src/agents.rs) and compatible screen rules. Select embedded rule sets by manifest value. A missing declared rule set is an error. An omitted detector means the terminal is usable with unknown screen state. Exclude rules requiring unsupported inputs. Keep the attribution with the source.
3. List configured capabilities without launching a process. Run a version probe only for an explicitly selected harness that declares a banner pattern. Verify native Codex, Hermes, Claude Code, Grok Build and Oh My Pi version output through the same code path. Reject unknown names and unsupported probes. Exercise a new manifest without adding a Rust dispatch case and test representative screen signals and unknowns.
4. Repeat the offline workspace suite, lint, source comparison and desktop regressions. Record configured entries, tested tools and gaps separately. An installed CLI version check establishes launch and output only. Attachment, in-turn delivery, trust prompts, live tool calls, authenticated model turns and workflow decisions remain separate qualifications.

Source ownership stays within AC. The baseline from revision 1 passed 35 workspace and 5 desktop tests. Review and execution use the same skills as revision 1. Restore the prototype by reverting this integration commit if required.

## Verification on Windows, December 15, 2026

The [check command](../README.md#check-the-windows-terminal-host) lists 17 profiles. Twelve have embedded screen rules. The five probes below each started the installed executable under AC's ConPTY host, matched its banner and observed a successful exit. The reported versions are from separate direct checks. The adapter checks the banner format without pinning the installed version.

| Profile | Alias | Observed version | AC probe | Screen rules |
| --- | --- | --- | --- | --- |
| `grok-build` | `grok` | 1.0.106 | Passed | None |
| `omp` | `oh-my-pi` | 19.4.9 | Passed | None |
| `claude-code` | `claude` | 2.1.337 | Passed | Ten screen-only rules |
| `codex` | `codex-cli` | 0.177.4 | Passed | Codex |
| `hermes` | `hermes-agent` | 1.0.3 | Passed | Hermes |

The separate tester also confirmed the first three aliases. The other twelve profiles have no version probe. Their presence in the catalog says nothing about installation.

The locked offline workspace run passed 37 tests. That total includes the 18 adapter and PTY tests, including three Windows process-tree tests for stop, drop and observed root exit. Eight registry tests, six inbox tests and five native-client tests also passed. Five separate Tauri tests, TypeScript checking, focused Clippy and formatting checks passed. The Windows Cargo dependency graph contained only local AC code and registry crates. The [source notices](../THIRD_PARTY.md) identify the imported files and licenses.

## Interactive session handoff

Use a disposable working directory and a test profile. Each case gets a fresh [`AgentTerminal::launch(id, &cwd)`](../crates/ac-adapters/src/lib.rs) call. The version probe intentionally replaces interactive launch arguments with `--version`.

1. For `grok-build`, `omp` and `claude-code`, record whether the terminal reaches a prompt, requests access, or exits. Leave any account, trust and approval prompts for the operator. Keep private screen contents out of the report.
2. Check `terminal().resize(rows, cols)` and screen redraw. Exercise `terminal().send_line(...)` only with an approved local input in that disposable session. Record input handling and an actual model turn separately.
3. Check `observe()` before and after. Grok Build and Oh My Pi return `Unknown` while running. Claude Code can also return `Unknown` on an unmatched screen. A matched rule is a hint. It never confirms identity, delivery, readiness for new work or completion.
4. End the session with `terminal().kill()` and verify exit with `terminal().wait_exit(timeout)`. Record the observed result and whether another terminal stayed running. See the [Windows Job assignment limitation](windows-terminal-import.md#verification-and-limits).

Interactive behavior for these three installed CLIs remains unverified here. The desktop board still uses its existing Codex and Hermes clients.

## Add a terminal profile

Add one trusted `crates/ac-core/agents/<id>.toml` with an ID, display name, family, primary transport and literal `[transports.pty]` command. Declare any aliases and preserve other native transports. The optional `[terminal]` table accepts `version_pattern`, `screen_rules` and `windows_exe_fallback`. See [Claude Code](../crates/ac-core/agents/claude-code.toml) and [Oh My Pi](../crates/ac-core/agents/omp.toml).

For a detector, embed a matching TOML file in `crates/ac-adapters/src/detect/manifests/` and add representative screen fixtures. An omitted rule set allows a launch with unknown status. A broken or missing declared set fails the launch. Rebuild, run `cargo test --locked -p ac-core -p ac-adapters -p ac-pty` and inspect `ac-terminal-check --list`.

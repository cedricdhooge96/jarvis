# Where the `tauri-v2` facts come from

Checked on 2026-10-30 against the pinned crates. Re-check at the end of phase 1a and on every bump of `tauri`. `$R` is `~/.cargo/registry/src/*/`.

| Fact | How it was checked |
| --- | --- |
| single-instance first | the "must be the first one to be registered" note on the plugin page |
| `show_menu_on_left_click`, `Click` fields | `$R/tauri-2.12.5/src/tray/mod.rs` lines 71-96, 300-320 |
| quit paths | `$R/tauri-2.12.5/src/app.rs` (`RunEvent`, `exit`, `ExitRequestApi`); `$R/tauri-runtime-wry-2.12.3/src/lib.rs` (`Message::RequestExit` sends `ExitRequested { code: Some }`) |
| `Reopen` | `app.rs` lines 275-282, behind `target_os = "macos"` |
| missing sidecar | moved `shell/binaries` away and ran `cargo build -p jarvis-shell`: the build script fails with the `resource path ... doesn't exist` message. Name clash: `$R/tauri-build-2.7.4/src/lib.rs:156` |
| resources, platform files | the two docs pages; `BundleResources::{List, Map}` in `$R/tauri-utils-2.10.2/src/config.rs:1529` |
| frontend commands' folder | `cargo tauri dev` first ran `npm --prefix ../ui` and failed in the repo root's parent; `$R/tauri-cli-2.12.4/src/dev.rs:150-160` and `helpers/app_paths.rs:137-170` |
| capabilities and app commands | the capabilities page ("all commands registered with `invoke_handler` are allowed") |
| CSP origin | `$R/tauri-2.12.5/src/manager/mod.rs:362-374`, `protocol/tauri.rs:182` (header on `tauri://` assets only). Production run: a temporary `on_page_load` probe and `log:default`, `cargo tauri build --debug --no-bundle`, run the binary: log lines `loaded tauri://localhost`, `root children=1`, a stylesheet applied, no `securitypolicyviolation`. The probe was removed |
| log defaults | `$R/tauri-plugin-log-2.10.1/src/lib.rs` lines 53-59, 215-265 (`KeepSome(n)` keeps `n` archives plus the active file), 765-830 (file name); the observed file path |
| notification `tap` | `$R/tauri-plugin-notification-2.8.0/src/desktop.rs` lines 98-112, 236-252, 682 |
| `CREATE_NO_WINDOW` | `$R/tokio-1.54.1/src/process/mod.rs:675`; `windows-sys` constant 134217728; the Microsoft page |
| `WSL_UTF8=1` | the WSL 0.64.0 release notes via the GitHub API |
| prerequisites | the prerequisites page against `dpkg -l` on Ubuntu 26.04 |

## Skill test (superpowers:writing-skills)

Scenario: a fresh agent, no skill, no web, writes `run()` with the single-instance plugin, a two-item tray, hide on close, quit with `stop_engine`, macOS dock and Cmd+Q.

- **Baseline (no skill).** It already used `show_menu_on_left_click(false)` and `Reopen` behind `cfg(target_os = "macos")`. Its gap: it called `stop_engine` in `RunEvent::Exit`, ignored `ExitRequested`, and said it was unsure whether Cmd+Q reaches `Exit`. The skill's quit line closes that gap.
- **With the skill.** It kept both of those, matched `Left` and `Up` on the click, and handled every quit in one `ExitRequested` arm: `prevent_exit`, `stop_engine`, then `app.exit` again behind a flag. Gaps it named: the `tray-icon` feature, and that `stop_engine` blocks the main thread inside the handler. Both are now lines in `SKILL.md`. Not re-tested after that edit: they add facts, not rules.
- **Reading of the result.** The two items the brief named were already known to the baseline, so they do not show the skill working. The quit sequence does.

# Native app 1a, Plan B: acceptance (Task 18)

**Result (2026-11-01): Plan B is accepted on the Mac.** The user reported every manual line fine ("Besides that all the rest looks fine"), apart from the findings listed under each line. Those findings are improvements over the old page, moved to phase 3c (`2026-11-01-native-app-improvements.md`); none of them blocks use.

Outcomes of Task 18 in `2026-10-31-native-app-1a-plan-b.md`. Automated lines cite their tests and are not checked by hand again.

## Automated (Linux CI: Chromium for `ui/e2e` and `ui/parity`, WebKitGTK for `e2e-app`)

- **Done-when 2, parity with the old page:** `npm --prefix ui run parity` compares the old page and the app for every fixture and scene. It checks the whole `page` region plus every named region, on the DOM and the pixels, at two viewports in light and dark. `ui/parity/check-names.mjs` passes: every old test name is ported or dropped with a reason, and `pending.json` is gone (Task 14).
- **Done-when 5, workflow profiles:**
  - `ui/e2e/profiles.spec.ts`: removing and then importing globex changes the start screen's prediction.
  - `e2e-app/specs/profiles.e2e.mjs`: import on the start screen, kill and restart the engine, see the profile still listed, predict with it, remove it; `default` has no Remove.
  - The `serve::profile_*` tests in `engine/tests/serve.rs`: a put survives a restart; an invalid put lists every reason verbatim; a put of an existing name replaces it; remove of `default` is invalid; remove of an unknown name is not found.
- **Links:** `ui/e2e/links.spec.ts`.
- **CI run on the bundled commit:** `c91e99e`, green in the per-push run and in both bundle runs.

## macOS (Apple silicon), by hand

Bundles: `workflow_dispatch` on `c91e99e`, triggered by the controller at the user's request: debug run 41327465150 and release run 41327467203, each with a draft release holding `Jarvis_0.1.0_aarch64.dmg`. To show a fixture state on the installed debug build, seed its data folder once, as in Plan A Task 17 Step 1 (`--seed fixtures/<name>.json`, stdin closed).

Each line's outcome: pass, fail (with what you saw), or not checked.

- **Webview (§3 Parity 5):** in the WKWebView window, each of the six fixture states, and the add, attach and settings dialogs, look as they do in Chromium: pass, with these findings (2026-11-01), all moved to `2026-11-01-native-app-improvements.md` as improvements over the old page:
  - the QA card's row is misaligned (item 2);
  - the permission card's fact labels sit above their values (item 3);
  - QA should be its own cell type and colour, not QUESTION (item 1);
  - image attachments should show as thumbnails (item 5).
- **Motion by eye:** a cell flip, a card entering, a row folding, the core step on a new wake, and the gate draw and crawl all animate. With Reduce Motion on, all of them are still: partly checked. 2026-11-01: the working animation can't be checked, because a seeded store doesn't change. A debug sequence that plays changes is item 6 of the improvements.
- **Notification click (Plan A carry):** clicking a notification shows the window. The user wants it to open the Item it is for: item 4 of the improvements.
- **Audio without a gesture:** store Engage on, quit and relaunch, then Simulate a question before any click. Write down whether the voice plays. If it does, the first-gesture unlock can be removed in a follow-up: pass (the user: "Voices work"). Whether the voice played before the first click was not stated, so the first-gesture unlock stays until that is confirmed
- **File picker:** Import profile… and the paperclip both open the macOS open panel. Dropping a file from Finder on an answer field attaches it. Cmd+V of a screenshot attaches it: pass (reported by the user)
- **Stray drop (Task 10 carry):** dropping a file outside any field leaves the HUD where it is: pass (reported by the user)
- **Downloads (Task 10 carry):** clicking an attachment link saves the file to Downloads, with " (n)" added when the name is already taken: pass (reported by the user)
- **Profiles:** import `scripts/fixtures/profiles/globex.json`, then quit and relaunch; globex is still listed. The start screen predicts with it. Remove removes it. `default` has no Remove. An edited file with `"chase": {"via": "fax"}` shows the engine's reasons: pass (reported by the user)
- **CSP, debug build:** the Web Inspector console shows no CSP violation while opening each dialog, showing an image attachment (`blob:`) and showing the start screen: pass (reported by the user)
- **CSP, release build:** the release build has no Web Inspector, so check by eye: the dialogs, an image attachment and the start screen render with their styles, as they do in the debug build: pass (reported by the user)
- **Links:** a PR badge opens in the default browser, not in the window: pass (reported by the user)
- **Tray icon:** the menu-bar icon is the one-colour reactor ring, and it follows the light and the dark menu bar when you switch the macOS appearance: pass (reported by the user)

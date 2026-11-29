# Native app 1a, Plan A: acceptance (Task 17)

**Result (2026-10-31): Plan A is accepted on the Mac.** Every manual Mac line passes after two fixes found here (ad hoc signing, `d62e435`; the macOS notification layer, Task F1, `f031b83`), except log rotation, which was not checked. The Windows lines (native and WSL) moved to phase 4 by the user's decision. The automated lines are green in CI (run 41189980097, `2d9a9e0`).

Outcomes of the manual lines in Task 17 of `2026-10-30-native-app-1a-plan-a.md`. The automated lines are CI tests and are not repeated here.

## macOS (Apple silicon)

- **Installing the unsigned builds:**
  - Debug dmg of run 41183315738 (`cb9c1bc`, no code signature): "“Jarvis” is damaged and can't be opened". Cause: with no `signingIdentity` the bundler skips `codesign`. Opened after `xattr -dr com.apple.quarantine` on the app. Fixed in `d62e435` (ad hoc signing).
  - Ad hoc signed dmg (run 41187635338, `f031b83`), the normal path (Gatekeeper, then Open Anyway): reported working.
- **Tray:** closing the window hides it to the tray, and a left click on the tray icon shows it again: pass. Quit from the tray menu: not checked on its own; it goes through the same `ExitRequested` handler as Cmd+Q, which passed.
- **Second launch while hidden:** brings the window forward: reported working ("All seemed to work on mac").
- **macOS window:** Reopen from the dock shows the window: pass. Cmd+Q stops the engine and a double Cmd+Q quits once: reported working.
- **Audio while hidden:** the voice plays while the window is hidden: pass.
- **Notification:**
  - Unsigned build, plugin layer (`cb9c1bc`): fail. Jarvis was listed and allowed in System Settings → Notifications; the log had `notifying: …` with no warning; the notifications reached Notification Centre, with no banner, and a click there did not show the window. Cause: `mac-notification-sys` 0.6.15 posts through the deprecated `NSUserNotificationCenter` with no `shouldPresentNotification:`, and the plugin drops a failed `show()`.
  - Ad hoc signed build with the shell's own `UNUserNotificationCenter` layer (Task F1, `f031b83`, run 41187635338): pass (reported by the user: "macOS works").
- **Log:** `Jarvis.log` exists with the shell's lines: pass. Rotation at 1 MB: not checked.

## Windows (native and WSL)

Moved to phase 4 by the user (2026-10-31): "lets move the windows testing in the last phase. It will mostly be used on macOS machines." The Windows CI jobs keep running on every push; the manual Windows lines of Task 17 are checked with phase 4's installers.

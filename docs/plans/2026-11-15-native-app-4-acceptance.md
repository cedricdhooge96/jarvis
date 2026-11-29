# Native app phase 4: acceptance

Plan `2026-11-15-native-app-4-plan.md`, design `docs/design/2026-11-15-native-app-4-design.md`.

## Done before the user's pass (2026-11-15/16)

- **Windows CI (Task 1):** the `windows` job is green on every push since a0eaf0d (clippy,
  `cargo test --workspace --all-features`, the UI checks, `npm test` without the e2e harness tests,
  which are Linux-only by the user's ruling). It runs after `ubuntu` and `e2e-app`, never beside
  them: the three runners share one 12-CPU PC, and beside them the gateway tests missed their 5 s
  first frame (runs 43777530107, 43780058298, 43790928759; alone, green).
- **Trigger (Task 7 step 5):** kept on every push. Alone it takes 11-20 min against ubuntu's
  ~22 min; serialised, a push's CI takes ~42 min wall time.
- **Releases (Tasks 6-7):** v0.2.0 (run 43804850057) and v0.2.1 (run 43838507857) published on
  the first try each, with `latest.json` for `darwin-aarch64`, `linux-x86_64`, `windows-x86_64`.
- **The update (Task 7, the user, 2026-11-16):** v0.2.0 installed on the Mac, the WSL desktop
  (`~/Applications/Jarvis.AppImage`, no `libfuse2` needed) and the Windows PC; with a token each
  read "Up to date (v0.2.0)"; v0.2.1 was offered, installed on a click and restarted on all
  three "without issue", the Mac's notification included (design call 8: no self-signed
  identity needed).

## Windows checklist (the user, on the installed v0.2.x)

Mark each line pass or fail with a note. Superseded lines are listed once, with what replaced them.

### The window, tray and engine (1a done-when 3 and 4)

- [x] The HUD shows the store's state (seed a fixture only on a throwaway data folder).
- [x] Banners: starting, restarting, stopped and out of date (kill `jarvis-engine.exe` in Task
      Manager: restarting, then back; 4 kills within the backoff window: "engine stopped", and
      Restart brings it back).
- [x] Closing the window hides it to the tray; a left click on the tray icon shows it.
- [x] A second launch while hidden brings the first window forward (no second engine).
- [x] Quit from the tray stops the engine: no `jarvis-engine.exe` in Task Manager after.
- [x] Ending the shell in Task Manager leaves no `jarvis-engine.exe` within 5 s.
- [x] "Simulate a question" with the window hidden: a toast under "Jarvis"; clicking the toast
      (not the Action Center entry) shows the window on that Question.
- [x] Audio while hidden: the voice plays while the window is hidden.
- [x] Audio without a gesture (WebView2): with sound on, quit and relaunch, then simulate a
      question before any click. Note whether the voice plays.
- [x] No console window flashes at engine start or at a `wsl` host's start.
- [x] The store and logs are in `%APPDATA%\dev.jarvis.hud`, no second folder.
- [x] Log rotation: the log file holds the engine's stderr lines and rotates at 1 MB.

### The `wsl` host kind (replaces 1a's WSL mode, phase 1b)

- [x] Settings → Hosts offers the WSL distros (Ubuntu, not docker-desktop) and adds one.
- [x] The host connects (its helper installed) and shows its logins.
- [x] A Worker runs end to end on that host (the user's own Run).
- [x] `wsl --terminate Ubuntu` while connected: the host shows down, then reconnects.
- [x] After Quit, `wsl.exe -d Ubuntu --exec pgrep jarvis-engine` prints nothing.

### Superseded

- 1a's Setup view, "not configured" and "starting WSL" banners, and the native/WSL mode switch
  in Settings: deleted in phase 1b (`2026-11-01-native-app-1b-plan-a.md` Task 6); hosts replace
  them, checked above.

## Results

**Accepted (the user, 2026-11-16):** every line of the Windows checklist passes on the installed v0.2.1 ("All works"). Phase 4 is done.

# Remote HUD (Part B): acceptance record

Plan: `2026-11-09-native-app-remote-plan-b.md`, Task 10 (the user's test) and Task 1 (the facts on a real tailnet). Date: 2026-11-10.

## The chain tested

The release build of the Linux app in WSL under WSLg (`tauri build --no-bundle`, run from `target/release`), Settings → Gateway on, port 18765, `tailscale serve` on the Windows side, a phone and a laptop on the tailnet.

## The user's results

| Check | Result |
| --- | --- |
| Pair the phone with a code, see the HUD | pass |
| Pair the laptop, see the HUD | pass |
| A remote Allow, marked with the device in the history | pass |
| Revoke a device at the desktop | pass |
| Upgrades through `tailscale serve` accepted by the Origin rule (Ruling RB-10) | pass: both devices connect, and the app's log holds no "an upgrade is refused" line |

## Found by the test, fixed on the branch

- An Item blocked for no local clone was never read again, `retry` answered "nothing to retry", and the HUD showed nothing for the press (the clone's `origin` named the repository's earlier owner). Ruling RB-27.
- A press showed no feedback on a touch screen: the primitives had hover and focus looks only. Ruling RB-28.

## The controller's own checks (2026-11-10)

- The release app under xvfb with the gateway on: `GET /` 200 with the CSP, `nosniff` and `no-cache`; a WebSocket upgrade with a loopback Origin 101; a foreign Origin 403, logged with the Origin, Host and forwarded host it saw; the listener on `127.0.0.1` only.
- The final review (no Critical finding), one fix wave, its re-review; CI green on each push.

## Not proven

- The exact `Host` and `X-Forwarded-Host` values `tailscale serve` sends: not recorded; the rule accepts them.
- Whether WSLg shows a tray icon; that Close minimises and Settings → Quit quits in the real window; the Startup shortcut after a Windows sign-in.
- The pressed look under a real finger on iOS Safari (the automated check presses with a mouse in a touch context), and the no-clone fix on the user's own Run: both fixes came after the user's test.
- iOS Safari with `connect-src 'self'` over `wss`, many sleep and wake cycles, and ten or more attachments over mobile data: the user's devices connected and worked; these cases were not run one by one.
- A request from a LAN machine off the tailnet to port 18765.

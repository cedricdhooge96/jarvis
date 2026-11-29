# Remote HUD: pairing that works out of the box: design

Reviewed by a second model on 2026-11-12: build as amended; the amendments are in this text.

Date: 2026-11-12. Issue #46. The build comes after the rater, planner and plan reviewer plan (`docs/plans/2026-11-12-native-app-rater-planner-plan.md`) has merged with PR #40, as its own phase, under its own plan and ledger. That plan takes protocol 5 and store schema 5, so this one takes 6 and 6. Status: waits for the user's approval.

## Why

The user, 2026-11-12: "Currently the pairing process for the remote HUD is tedious. First you enable it (OK), then you need to fill in a name yourselves for the new device to get a code, then you go to the address on the device that wants the remote HUD + fill in the code -> It works! This needs to be simpler and more out of the box + configurable." And: "my testing happened with Tailscale, a private network only I can access -> in this case I dont even want the pairing code -> it should just auto pair." And: "when the remote device wants to connect -> automatically open the window on the running device with the code, like you would expect with other integrations that use pairing (E.g. apple) + name should either be automatic or stated on the connecting device." And: "Ideally and eventually … the code could be sent via a different medium, because if the device is running at home and I want to connect from another country or something I'll never be able to pair."

Today's flow, from the code:
1. Settings, Remote HUD, Pair a device asks the user for the name. This is the "Device name" field (`ui/src/components/GatewaySection.tsx:469`).
2. That sends `gateway.pair {name}` (`ui/src/hooks/usePairing.ts:132`). The actor makes the one pending `Pairing` in memory and answers `{code, expiresAt}` (`engine/src/stdio/actor.rs:705`, `:855-873`).
3. The desktop shows the code in Settings (`GatewaySection.tsx:494`, `OneTimeCode`).
4. The device's pair screen asks only for the code (`ui/src/components/PairScreen.tsx:74-104`). It sends the code as the socket's first message, `{pair, protocol}` (`ui/src/transport/web.ts:458`, `engine/src/gateway/ws.rs:275`).

The desktop starts each pairing, and the user must go to the desktop before every new device.

## What the user decided (2026-11-12)

| # | Decision |
| --- | --- |
| U1 | Auto pair is "a plain switch": one setting. When it is on, every new device that reaches the gateway pairs without a code. The user knows that this includes any program that can reach the gateway, a program on the desktop too. The user chose it over trusting a Tailscale login header and over a one-tap approval. |
| U2 | With the switch off, the connecting device starts the pairing. The desktop app's window comes forward with a pairing dialog that shows the device's name, the code and a Deny button. The user reads the code and types it on the device. |
| U3 | The device's name is automatic, made from the browser and system (e.g. "Safari on iPhone"). It can be changed later in Settings. |
| U4 | In the away case, the code reaches the user by a message: "Make this system abstract so that we can add other mediums, but start with Slack." |
| U5 | The message is designed now and built as step two, after auto pair and the new code flow. |
| U6 | The design is settled now. The build comes after PR #40. |

## Goals

1. A new device pairs from the device itself, with one tap. Three modes: with a code (`code`), without one (`auto`), or not at all (`closed`).
2. The code reaches the user where the user is: the desktop's window at home, and in step two a Slack message.
3. A code is useless to anyone but the device that asked for it.
4. A device that paired by itself is never invisible.

## Non-goals

- Trusting Tailscale identity headers (`Tailscale-User-Login`). The user chose the plain switch. These headers are a possible later hardening of auto mode. (A header may only refuse, never admit: §1.)
- A second medium. The seam is ready for one.
- Pairing over the public internet without the user's own front (`tailscale serve` or another).
- Any listener beyond loopback.
- An address setting.

## Anti-goals (a failure even if it works)

- A pairing code in a snapshot, or in any frame a remote socket can get.
- A remote tab that sets the pairing mode, the medium or its secret, renames a device, answers an ask, or reads a code.
- An ask that moves the keyboard focus out of a field the user is typing in, or a key the user is typing that reaches Deny. An ask that closes a dialog behind it.
- An unauthenticated client that can make the desktop window come forward without a bound.
- Text an unauthenticated client chose, shown in the pairing card, an OS notification or a Slack message.
- A rename that signs the renamed device out.
- A Slack secret shown as text in the HUD, sent in a snapshot or a reply, or written in a log or in `store.json`.
- A pause that an unauthenticated client can make permanent.

## Facts checked (in the code, 2026-11-12)

- **The engine sees every remote request from loopback.** The gateway binds `127.0.0.1` only. The user's front forwards to it (`docs/dev-env.md:81-105`). So no limit per source address is possible.
- **The Origin rule stops other web pages, not programs.** `upgrade_allowed` (`engine/src/gateway/http.rs:157-187`) refuses a browser page from another site, and DNS rebinding. Any program that can reach the gateway can set any `Origin` and `Host`.
- **A snapshot reaches every socket. Only a reply is routed to one.** `Connections::route` hands every non-reply event to stdout only (`engine/src/stdio/writer.rs:184-187`). So a new event never reaches a remote tab. But each value in the snapshot does.
- **The shell keeps only the last snapshot for a late subscriber.** `shell/src/engine/supervisor.rs:271-278`. An event is delivered once.
- **A change of the gateway's settings closes every socket.** `republish_gateway` treats any change of `GatewaySettings` as a new `GatewayStart` (`actor.rs:991-1008`).
- **No device cap exists.** `pair_device` adds the device (`engine/src/store/mod.rs:354-356`). `MAX_SOCKETS` counts sockets (`engine/src/gateway/mod.rs:48-50`).
- **The store holds no plain secret today.** `GatewayView` has no token hash (`engine/src/protocol/event.rs:69`). A test holds this (`protocol/mod.rs:621-644`).
- **The store's atomic write creates a temp file and renames it.** `File::create(tmp)` with the default file mode, then `rename_over` (`engine/src/store/file.rs:49`, `:53`). A file mode must be set on the temp file at each write.
- **The engine has an HTTP client already.** `reqwest` with rustls (`engine/Cargo.toml:39`). `build_http_with(policy)` builds a client with a redirect policy of its own (`engine/src/github/client.rs:510`, `:976-980`). A reqwest error's text holds the request's URL, so the GitHub client drops it with `without_url()` (`client.rs:527`). A Slack call adds no dependency.
- **A remote tab cannot set the gateway now.** `remote_refusal` refuses `gateway.set`, `gateway.pair` and `gateway.revoke` (`engine/src/protocol/request.rs:231-239`).
- **A `{pair}` or a first message with neither a token nor a code falls through to `4401`** (`ws.rs:278`), which makes a tab forget its token.
- **"Show the window" exists.** `show_main_window` calls `show()` and `set_focus()` (`shell/src/window.rs:95-103`). Under WSL, Close minimises the window (`window.rs:126-131`, Ruling RB-9). No `unminimize` call exists.
- **The shell's notifications are Questions only.** `Notice` is `{question, title}` (`shell/src/notify.rs:35-40`), and a click sends that Question's id to the HUD (`notify.rs:125-126`). `should_notify` drops a notice while the window is visible and focused, or with notifications off (`notify.rs:141-142`).
- **A device's name is part of its standing today, so a rename would sign it out.**
  - `DeviceAuth` holds the name beside the id and the token hash, and its equality compares all three (`engine/src/domain/gateway.rs:329-337`).
  - Each open socket checks that the device list still holds its whole `DeviceAuth` (`Stop::present`, `engine/src/gateway/ws.rs:378-380`). A socket whose `DeviceAuth` is gone closes `4401` "revoked" (`ws.rs:362-363`).
  - On `4401` the tab forgets its token (`ui/src/transport/web.ts:627-629`, `#unpair` → `#forgetToken` at `:671-672`).
  - The gateway gets names only through `DeviceAuth` (`Gateway::auths`, `gateway.rs:351-360`). The socket hands its `device.name` to `GatewayPort::request` (`ws.rs:488`), which stamps an approval's `via` with it (`engine/src/stdio/mod.rs:222-244`, Ruling RB-16).
  - The only readers that compare `DeviceAuth` are `Stop::present` and `republish_gateway` (`actor.rs:1009-1016`). The actor's `remote` already reads the store's devices when it takes a remote request (`actor.rs:733-746`).
- **The versions today.** `PROTOCOL_VERSION` is 4 (`engine/src/protocol/mod.rs:35`) and the store's `SCHEMA` is 4 (`engine/src/store/mod.rs:39`). The rater, planner and plan reviewer plan takes 5 for both.

Not yet checked (the controller checks each before the briefs):
- That `show()` and `set_focus()` bring a minimised WSLg window back. If they do not, the shell needs `unminimize()` first.
- That the webview knows truly, under WSLg, whether the window has the focus (`document.hasFocus()` and the window's focus events), which §3's card reads.
- That the Slack app's webhook channel picker offers a direct message to oneself.
- That a Slack Incoming Webhook can post to a direct message with oneself (one search summary says so; no Slack page read says it).
- Whether Tailscale marks a funnelled (public) request with a header. If it does, an auto pairing on such a request is refused (§1).

## The design

### 1. The pairing mode

- **The setting.** `Gateway.pairing: "code" | "auto" | "closed"`, `code` by default. It is stored beside `GatewaySettings`, not in it. So a change of mode alone starts no new listener and closes no socket.
- **The three modes, as Settings names them:**
  - `code`: "A new device asks, and you type the code shown here."
  - `auto`: "A new device pairs without a code."
  - `closed`: "No new device can pair. Paired devices go on."
- **`closed`** is how the user stops asks without turning the gateway off, which would close every paired socket. An ask gets `4403 closed` and raises nothing.
- **How it is set.** It goes in the same frame as the toggle and port: `gateway.set {req, enabled, port, pairing}`. It waits for Apply, as the toggle and port do.
- **A remote tab cannot set it.** `remote_refusal` already refuses `gateway.set` (`request.rs:231`).
- **The sentence beside `auto`:** "Anything that can reach this gateway pairs without a code: every device on your network, any program on this computer, and another user of this computer too. A paired device can answer Jarvis and allow commands on this computer. Never use it with a public address."
- **A funnelled request.** If Tailscale marks a public (funnelled) request with a header (not yet checked), an auto pairing on such a request is refused. This uses the header to refuse only, never to admit.
- **Switching from `auto` to another mode** revokes nothing.

### 2. The ask: one first message for both modes

- **What the device sends.** A device with no token shows one button, Pair this browser. A tap opens the socket with a new first message, `{"ask": {"browser": <word>, "system": <word>}, "protocol": 6}`. Each word is one of a closed list (§5). The ask carries no name string. The message stays on the WebSocket. It passes through `upgrade_allowed`, the 4 unauthenticated slots and the 4 KiB parse limit as today. An HTTP POST would need its own Origin rule.
- **The device does not know the mode.** The actor answers by the stored mode:
  - In `auto` mode: `{"type": "paired", "token", "name"}`. The socket goes on as that device's, as a code pairing does today. `name` is new, so the device can say "This browser is Safari on iPhone 2".
  - In `code` mode: `{"type": "asked", "ask": <32 hex>, "expiresInMs", "message": true | false}`, then the gateway closes the socket with `1000`. `message` says whether a medium is set (step two). It never names the medium's kind.
- **The ask secret.** The `ask` field is the ask secret: 128 random bits. Like a token, it never serializes and its `Debug` hides it.
- **The time is a duration.** The device counts `expiresInMs` from when it got the answer. A phone, or a WSL2 desktop after sleep, can be minutes off. The engine stays the judge of expiry.
- **The device keeps its ask secret until the ask ends.** It keeps the ask secret and its end time in `localStorage` until it pairs, is refused, or the ask expires. A reload, or a phone that left the browser to read Slack, shows the code form again and never asks again.
- **The code.** The code form sends `{"pair": <code>, "ask": <ask secret>, "protocol": 6}` on a new socket. A code pairs only with its own ask secret.
  - A wrong code with the pending ask's secret is `wrong` and counts a try.
  - An ask secret that is not the pending one counts no try. It gets the outcome of the last ended ask if it is that ask's (§3: `denied`, `expired`, `too many tries`), else `expired`. So nobody can use up the asker's 5 tries.
  - On `denied`, `expired` or `too many tries`, the device drops its stored ask secret and shows Pair again. The code form also has "Ask again".
  - At protocol 6, a `{pair}` without `ask` closes `4400` "reload", never today's fall-through `4401` (`ws.rs:278`), which would make a tab forget its token.
- **The pair screen's text.** "Type the code shown on your desktop", with "or in the message Jarvis sent you" when `message` is true.
- **The rest stays.** `Pairing` keeps its 8 letters, 5 minutes and 5 tries. A new refusal joins `PairRefusal`: `denied`. An ask can be refused `busy`, `paused`, `full` or `closed` (§3, §4).

### 3. The desktop's pairing card (the user's "pairing dialog")

- **The ask in the snapshot, without its code.** In `code` mode the actor makes the one pending `Pairing` itself. It commits nothing to the store. It publishes `gateway.ask: {n, device, expiresAt}` in the snapshot. `n` is a public counter, one higher for each ask. The desktop shares the engine's clock, so `expiresAt` is a time there.
- **What a paired remote tab shows.** One line, "<device> asks to pair", with no code and no action.
- **The code goes to the desktop only.** The desktop HUD gets it with a new request, `gateway.code {req}` → `{n, code}`, which `remote_refusal` refuses. The card shows a code only under the title of the ask with the same `n`. So a late reply never shows a code under another ask's title.
- **One timer per pending ask.** The actor starts a timer for each pending ask. At expiry the timer sends the actor a message, and the actor ends the ask. So the snapshot never keeps a dead ask, and the failed-ask count and the pause are settled and announced on time.
- **What ends a pending ask uncounted:** a change of mode, the gateway turned off, a change of port, and an engine restart. None of these counts as a failed ask.
- **Why a request and not an event.** A HUD that reloads during an ask fetches the code again from the snapshot's ask. The shell needs no new replay state, and the end of the ask is the snapshot's ask going away.
- **The notice and the window.** A new engine→shell event, `pairingNotice {kind: "ask" | "autoPaired" | "paused", device?, until?}`, carries no secret.
  - The shell gets a second kind of notice whose click only shows the window, beside the Question notice (`notify.rs:35-40`).
  - The shell decides the OS notification first, under `should_notify` (`notify.rs:141-142`). Then, on `ask`, when the window is hidden, minimised or behind another window, it brings the window forward (`show_main_window`, plus `unminimize` if the check above says so). When the window has the focus, the shell does nothing to it and raises no notification. The card's live region tells the user.
- **The pairing card** (`PairingAskCard`, from the shared primitives and `OneTimeCode`):
  - Its title: "Safari on iPhone asks to pair". Then: "Did you just press Pair on a device? If not, press Deny." Then the code in two groups of four, a countdown, Deny and Hide.
  - The name identifies nothing. An attacker can pick the same browser and system. The question in the card is the check.
  - It is never modal. It opens over the HUD and closes nothing behind it. Add keeps its text and Settings keeps its staged values (the rule of Review Focus 6 in the improvements plan).
  - When the ask comes and the window has the focus, the card does not take the focus. A live region announces it, and Tab and the pointer reach it. A key the user is typing stays in the field it was typed in.
  - When the window did not have the focus (the shell brought it forward), the card's title takes the focus, never Deny.
  - Escape on the card is Hide: the ask stays pending, and Settings, Remote HUD shows "Safari on iPhone asks to pair: Show code".
  - It closes when the snapshot's ask goes.
- **Deny.** `gateway.deny {req, n}` (desktop only) ends the ask with that `n`, and is `not_found` when `n` is not the pending ask's. So a Deny pressed as ask A expires never denies ask B. A Deny is a failed ask and nothing more.
- **The last ended ask.** The engine keeps only the last ended ask's secret, as a hash, and its outcome (`denied`, `expired`, `too many tries`). So the device's next try learns `denied`. Anything older is `expired`.
- **Limits** (global, since every request comes from loopback). They bound a total, not only a rate:
  - **Only a pending ask counts.** An ask refused `busy`, `paused`, `full` or `closed` counts for nothing and raises nothing: no window, no notification, no message.
  - **One slot.** At most one pending ask. It holds the slot until it pairs, is denied, expires, or its 5 tries are used. A second ask meanwhile is `4403 busy` ("another device is pairing; try again in a few minutes"). It does not replace the first one, so an attacker cannot swap the code under the user.
  - **The rate.** At most 6 pending asks in any 10 minutes, in `code` mode. In `auto` mode the same rate bounds pairings: at most 6 in any 10 minutes. Past it, asks are `4403 paused` until the window frees.
  - **A pause that grows and opens again by itself** (`code` mode only: `auto` mode has no failed ask). An ask that ends without a pairing (denied, expired, tries used) is a failed ask. After 3 failed asks in a row, asks pause for 15 minutes. After the next run of 3 failed asks, for 1 hour. After each later run, for 6 hours, the cap.
  - **What resets it.** A pairing that succeeds resets the count and the step. So does Open again in Settings, which sends `gateway.asks.open {req}`, desktop only.
  - **Stored.** The pause's end, its step and the count of failed asks in a row are stored, so a restart neither ends a pause nor resets the step.
  - **Announced once.** Each pause raises one OS notification (`pairingNotice paused`) and, in step two, one message on the medium: "Jarvis: pairing asks are paused until <time> after 3 asks nobody answered."
  - **Settings.** "New pairing asks are paused until 14:30 after 3 asks nobody answered: Open again", or, for the rate, "New pairing asks are paused until 14:05".
  - **What no limit can stop.** A continuous attacker who can reach the gateway can always hold pairing busy or paused. The denial ends when the attacker stops: the pause opens again by itself, at most 6 hours after the last failed ask.
- **Settings' Pair a device step goes.** Its name field, its code, New code and Cancel go. The section shows how to pair instead: "Open this gateway's address on the device and press Pair."

### 4. Auto pair: kept visible, and bounded

- **Visible.** A device that paired by itself is stored with `pairedBy: "auto"`. Its row says "paired by itself <time>", and `pairingNotice autoPaired` raises one OS notification when `should_notify` allows it.
- **Never silent.** Settings marks Remote HUD NEEDS YOU while a device that paired by itself is not acknowledged. Opening that section on the desktop acknowledges.
  - Where "acknowledged" lives: the desktop webview's local storage keeps the newest `pairedAt` of an auto-paired device the user saw. It is a per-viewer mark, and no frame is needed.
  - Lost storage shows the mark again, so it fails toward showing. A remote tab shows no mark.
- **The device cap.** At most 32 devices, in all modes. An ask at the cap is `4403 full`, and Settings says "32 devices are paired: revoke one to pair another".
- **Undo.** Switch the mode to `code` or `closed` and Apply. Then press "Revoke every device that paired by itself". Settings shows it only once the applied mode is not `auto`, because a revoked device would pair again by itself at once. It sends a new frame, `gateway.revoke.auto {req}` (desktop only), which answers `{revoked: <n>}`. A new frame, not a flag on `gateway.revoke`, keeps that frame's one shape (`{device}`) and its `not_found`. With the cap of 32, this undoes a flood in one press.

### 5. The automatic name

- **Read on the device, as two words from closed lists.** From `navigator.userAgentData` where the browser has it (Chromium), else a small parser of `navigator.userAgent`.
  - Browsers: `safari`, `chrome`, `edge`, `firefox`, `samsung`, else `other`.
  - Systems: `iphone`, `ipad`, `android`, `mac`, `windows`, `linux`, `chromeos`, else `other`. An iPad that reports a Mac is told apart by `maxTouchPoints > 1`.
- **Built by the engine from its own words.** The engine maps each word to its own text: "Safari on iPhone". An unknown browser is "A browser", and an unknown system adds no "on …". So the card's title, the OS notification and the Slack message never hold text an unauthenticated client chose. The name tells the user what kind of device asks, never which device.
- **Made unique by the engine.** The engine knows the list: "Safari on iPhone 2".
- **Rename.** `gateway.rename {req, device, name}`, desktop only: `invalid` for a name `DeviceName`'s rule refuses, `exists` for a name another device has, `not_found` for an unknown device. The device's row gets a Rename action. The renamed text is the desktop user's own, so it is trusted.
- **A rename signs nobody out.**
  - A socket's standing becomes its device id and token hash alone. `DeviceAuth` loses its name, so `Stop::present` and `republish_gateway` compare the id and the hash.
  - The actor stamps `via` from the store when it takes the remote request, as `remote` already reads the store's devices (`actor.rs:733-746`). `GatewayPort::request` loses its `name` argument. This changes Ruling RB-16's wording: the gateway admits and renames; the actor stamps `via`.
  - So a rename closes no socket, and the device keeps its token.

### 6. The away medium (step two)

- **The seam.** `domain::pairing_medium`: `enum PairingMedium { Slack }`, an enum with one variant, as `ai_reviewer::AiReviewer` is.
  - Its pure methods build the request from a `PairingNotice` (an ask's device, code and end time, or a pause's end time). They read Slack's answer as a closed outcome (below).
  - The send runs in `engine/src/gateway/medium.rs`, in a task of its own. The actor never awaits it, so a Slack outage delays no pairing. Its result comes back to the actor as a live fact.
  - The client is built with `build_http_with` (`client.rs:510`): no redirect followed, and a 10 s timeout.
- **Slack by an Incoming Webhook URL, not a bot token.**
  - A webhook is one secret URL tied to the one channel the user picks when it is made. It needs no scope, no user id and no `conversations.open`.
  - `chat.postMessage` to a direct message needs a bot token with `chat:write` and the user's id, and it can meet `messages_tab_disabled`.
  - The engine checks the URL by parsing it: scheme `https`, host exactly `hooks.slack.com`, no user info, no port. It refuses anything else.
- **What the user sets up once:**
  1. In Slack, make a private channel only you are in, for example `#jarvis-pairing`. A direct message to yourself also works if the picker in step 4 offers it (not checked).
  2. Open api.slack.com/apps, press Create New App, choose From scratch, name it "Jarvis" and pick your workspace.
  3. Open Incoming Webhooks and turn on Activate Incoming Webhooks.
  4. Press Add New Webhook to Workspace, choose the channel, then press Allow.
  5. Copy the URL that starts with `https://hooks.slack.com/services/`. Paste it in Jarvis under Settings, Remote HUD, Slack, and press Test: it tests the URL you typed before you apply it. Then press Apply.
- **Settings and storage.**
  - The URL is stored in `secrets.json` beside `store.json`, never in `store.json` and never in the view. So `store.json` stays safe to attach to a bug report.
  - `secrets.json` uses the store's atomic write. Mode `0600` is set on the temp file at each write, before the rename, and `store.json` is written the same way. Rejected: the OS keychain (a new dependency, and WSLg often has no Secret Service).
  - The view carries `medium: {kind: "slack", lastError, lastErrorAt} | null`, and the field shows "set", never the text.
  - Frames, shaped by the medium and not by Slack: `gateway.medium {req, medium: {kind: "slack", webhookUrl} | null}`, which waits for Apply, and `gateway.medium.test {req, medium?}`. With a `medium`, the test sends to the value typed and not yet applied, as `host.test {kind, settings}` does. Without one, it sends to the stored value. It sends "Jarvis pairing test". A remote tab may send neither.
- **A reason never holds the URL.** `lastError` travels in the snapshot to every paired tab, and the test's reply goes to the desktop. Each reason is one of a closed list of the engine's own words:
  - `refused by Slack: <word>`, with Slack's error word from a closed list (`invalid_token`, `channel_not_found`, `no_service`, `no_active_hooks`, `channel_is_archived`, `action_prohibited`, `team_disabled`, `invalid_payload`), else `refused by Slack`;
  - `Slack answered <status>`;
  - `no answer in 10 s`;
  - `could not connect`.
  - A log line carries the reason built with the URL removed, as `without_url()` does (`client.rs:527`).
  - A test, like the no-token-hash one (`protocol/mod.rs:621-644`), holds that no view, reply or log line holds the URL.
- **The message:** "Jarvis: <device> asks to pair. Code ABCD 2345, good until 14:05 (your desktop's time). Did you just press Pair on a device? If not, do nothing, or press Deny at the desktop." It does not include the gateway's address. It needs no escaping: a new device's name is the engine's own words (§5), never text the device sent. The name identifies nothing: an attacker can pick the same browser and system.
- **When it is sent.** On every pending ask while the medium is set, so within the limits of §3. Rejected: "only when the HUD is not visible" (in the away case the window at home is often visible, with nobody there), and "after N seconds unanswered" (it delays the away case).
- **When the send fails.** The pairing card shows the ask as always, and Settings shows "The last Slack message failed: <reason> (<time>)". The ask is not sent again.
- **The threat model, plainly.** A code pairs only the device that asked for it (§2). So someone who reads the channel gains nothing unless they can also reach the gateway. If they can do both, they can ask, read their own code in Slack and pair within 5 minutes. The user accepts this. Two things limit it: the desktop shows each ask, and the device list shows each pairing.

## What changes for the frames and the store

- **The order.** Today `PROTOCOL_VERSION` and the store's `SCHEMA` are both 4 (`engine/src/protocol/mod.rs:35`, `engine/src/store/mod.rs:39`). The rater, planner and plan reviewer plan (`docs/plans/2026-11-12-native-app-rater-planner-plan.md`) takes 5 and merges with PR #40 first. This phase takes 6, and its migration starts from 5.
- **Step two bumps nothing.** Step two's store field, view field and frame types land in store 6 and protocol 6 with the first task. Until step two's tasks, the engine answers both medium frames `invalid` "no medium yet", and the view's `medium` is null.
- **Protocol 5 → 6.**
  - New: the first message `{ask: {browser, system}}`, the `asked` answer (`ask`, `expiresInMs`, `message`), `name` on `paired`, and `{pair}` that requires `ask` (else `4400`).
  - New close reasons for `4403`: `denied`, `busy`, `paused`, `full`, `closed`.
  - Changed: `gateway.set` gains `pairing` (`code`, `auto`, `closed`).
  - New requests: `gateway.code`, `gateway.deny {n}`, `gateway.asks.open`, `gateway.rename`, `gateway.revoke.auto`, `gateway.medium` and `gateway.medium.test`. Each is added to `remote_refusal`.
  - The new event `pairingNotice` (`ask`, `autoPaired`, `paused`).
  - New in `GatewayView`: `pairing`, `ask {n, device, expiresAt}`, `asksPausedUntil` with its reason (`rate` or `failed`), `medium`, and `pairedBy` on each device.
  - Removed: `gateway.pair` and `GatewayPairResult`.
- **What a protocol-5 tab meets.** Its first message gets `4400` "reload" (`ws.rs:269-271`). After the reload, its stored token still signs it in, so no device pairs again.
- **Store schema 5 → 6.** It adds `gateway.pairing` (`"code"`; also `"auto"` or `"closed"`), `gateway.asksPause` (the pause's end, its step and the count of failed asks in a row; none at first), `gateway.medium` (only the medium's kind, null at first), and `pairedBy` (`"code"`) on each stored device. The webhook URL goes in the new `secrets.json`, never in `store.json`.
- **The helper does not change.** `HELPER_PROTOCOL` stays.
- **What changes in the gateway and the shell:**
  - `DeviceAuth` loses `name` (`engine/src/domain/gateway.rs:329-337`), so `Stop::present` (`ws.rs:378-380`) and `republish_gateway` (`actor.rs:1009-1016`) compare the id and the hash.
  - `GatewayPort::request` loses `name` (`stdio/mod.rs:231-237`, called at `ws.rs:488`). The actor stamps `via` from the store (§5), which rewords Ruling RB-16.
  - The shell's `Notice` gains a second kind whose click only shows the window (`notify.rs:35-40`).
  - The store's atomic write sets mode `0600` on its temp file (`file.rs:49`).
- **What is deleted:**
  - Engine: `Request::GatewayPair` (`request.rs:136`, `:234`) and the actor's `ask_pairing` (`actor.rs:705`, `:855-873`).
  - UI: `usePairing`'s send (`usePairing.ts:132`), `PairStep` (`GatewaySection.tsx:435` on), and the pair screen's note (`PairScreen.tsx:99`).
  - Tests: `pairAs` in `ui/e2e-gateway/gateway.spec.ts:52-53`. It now presses Pair and reads the code with `gateway.code` on the engine's stdin.
  - Docs: `docs/dev-env.md:101-104`, the contract's `gateway.pair` paragraph, and the skill's frames row.
  - Removing Settings' Pair a device step loses no path: every device that pairs loads the pair page anyway.

## Review Focus candidates

1. **An ask storm.** 50 asks in a minute raise at most one card: the others are `busy` and raise nothing. Take a continuous attacker who fails each ask at once, by its 5 wrong codes.
   - Runs of 3 failed asks come at 0:00 and 0:15, then pauses of 15 minutes and 1 hour. So the first hour holds at most 6 asks.
   - The next run comes at 1:15. After that, a run of 3 can come only every 6 hours.
   - So: at most 6 windows and 6 ask messages in any hour, and at most 3 in any 6 hours once the pause reaches its cap. Each pause adds one notification and one message.
   - The pause opens again by itself; nothing makes it permanent.
2. **An attacker who asks once every 5 minutes.** Each ask expires unanswered and counts as failed. The third one, 15 minutes in, starts the pause, and the steps above bound the rest.
3. **`auto` turned on by mistake.** The risk sentence shows before Apply. Each auto pairing raises a notification when allowed, says "paired by itself", and marks Remote HUD NEEDS YOU until the desktop opens it. Switching to `code` or `closed` and pressing "Revoke every device that paired by itself" undoes it.
4. **A code read off Slack by someone else.** Without its ask secret, the try is `expired` and uses none of the asker's tries.
5. **The card while Add holds text, or Settings holds staged values, with the window in focus.** The card opens over them and closes nothing. The focus stays in the field, the keys the user types stay there, and none reaches Deny.
6. **Two tabs of the same new device ask at once.** The first one is `asked`. The second is `busy` and shows "another device is pairing". The first tab's code pairs.
7. **The desktop hidden to the tray, or minimised under WSL (RB-9), when an ask comes.** The notification is decided first, then the window comes back, the card shows and its title has the focus. Tested on a real window.
8. **A paired remote tab while another device asks.** The tab shows one line with no code and no action. It never gets a code, in a snapshot, an event or a reply. `gateway.code` from the tab is refused by its kind.
9. **The phone leaves the browser to read Slack and reloads.** The tab shows its pending code form and does not ask again. A tab whose ask ended shows Pair again.
10. **A rename of a connected device.** Its sockets stay open, its tab keeps its token, and its next approval's `via` carries the new name.
11. **A Deny pressed as ask A expires and ask B arrives.** The Deny names A's `n` and is `not_found`; B stays pending. A late `gateway.code` reply for A never shows under B's title.
12. **The Slack URL.** No view, reply or log line holds it, a failed send included (a test, as for the token hash). `store.json` holds none of it.
13. **An engine restart during an ask.** The ask ends uncounted. The device's next try is `expired`, and it shows Pair again.

## The controller's calls (not the user's words; say so if one is wrong)

1. **The ask is a WebSocket first message, answered and then closed.** Cost if wrong: a Deny reaches the device only at its next code try.
2. **The code is bound to the ask secret.** Cost if wrong: one more value on the device. Without it, a code read off Slack would pair anyone who can reach the gateway.
3. **A second ask is refused (`busy`), not queued or put in place of the first.** Cost: someone who can reach the gateway can hold pairing busy for as long as they keep asking, within the pause of call 4.
4. **The limits: one pending ask; 6 pending asks (or auto pairings) in any 10 minutes; after each run of 3 failed asks a stored pause of 15 minutes, 1 hour, then 6 hours, which opens again by itself; 32 devices.** A Deny is a failed ask with no pause of its own. Cost: a user who is away and fails three times waits 15 minutes, or longer after later runs, unless someone at the desktop presses Open again. A later medium could carry an "open again"; not in this design. Rejected: a close that only the desktop opens again, which 3 asks and 15 wrong codes could set in a second for good.
5. **The code travels only in the reply to `gateway.code`. A notice event carries no secret.**
6. **The device starts with one tap, Pair this browser, not on page load.** Cost: one tap, also in `auto` mode.
7. **`gateway.pair` and Settings' Pair a device step are deleted.**
8. **One OS notification, a "paired by itself" row and a NEEDS YOU mark for auto pairings, and one action that revokes them all (`gateway.revoke.auto`, a new frame, not a flag on `gateway.revoke`), shown only outside `auto` mode.**
9. **The engine makes names unique at pairing. A rename to a name another device has is refused.**
10. **Slack by a webhook URL, kept in `secrets.json` (mode `0600`), sent on every pending ask, never awaited by the actor.**
11. **The pairing mode is not a listener setting.** Changing it closes no socket; it ends a pending ask uncounted.
12. **The window takes the focus for an ask only when it did not have it.** With the window in focus, the card opens without taking the focus (not modal, a live region, reachable by Tab). With the window hidden, minimised or behind another window, the shell decides the notification, brings the window forward, and the card's title takes the focus. The fallback, if that surprises or WSLg cannot do it, is a notification only. Cost if wrong: an ask from a device the user does not know pulls the desktop's window forward, at most 6 times in an hour and 3 times in 6 hours once the pause is at its cap (call 4).
13. **A third mode, `closed`.** Cost: one more value to explain in Settings. Without it, the user could stop asks only by turning the gateway off, which closes every paired socket.
14. **A new device sends two words from closed lists, never a name.** Cost if wrong: a device the lists do not know is "A browser" until the desktop user renames it.
15. **A socket's standing is its device id and token hash; the actor stamps `via` from the store.** Cost: `DeviceAuth`, `Stop::present`, `GatewayPort::request` and Ruling RB-16's wording change. Without it, a rename would sign the device out.
16. **"Acknowledged" for the NEEDS YOU mark lives in the desktop webview's local storage.** Cost if wrong: lost storage shows the mark once more; no frame and no store field are spent on it.
17. **The medium's frames are shaped by the medium, and `asked` says only whether a message was sent.** Cost: none for Slack; a second medium adds a `kind`, not a frame.
18. **An ask's time travels as a duration (`expiresInMs`), and the engine judges expiry.**

## The three calls most worth the user's eye

1. **Answer the ask, then close the socket (call 1).** The device learns of a Deny only at its next code try.
   A held socket would show a Deny at once, but it fails when a phone leaves the browser and holds an unauthenticated slot for up to 5 minutes.
2. **The limits and the growing pause (calls 3 and 4).** After 3 failed asks, asks pause for 15 minutes, then 1 hour, then 6 hours, and open again by themselves. So an attacker raises at most 6 windows in an hour, and 3 in 6 hours at the cap.
   The price: a user who is away and fails three times waits at least 15 minutes, and an attacker who never stops can keep pairing busy or paused.
3. **The window and the focus under WSLg (call 12).** The card takes the focus only when the window did not have it; with the window in focus it opens without the focus.
   It is not checked that `show()` and `set_focus()` restore a minimised WSLg window, or that the webview reports the window's focus truly there; the fallback is a notification only.

## Left to the builder

The words of the pairing card, the pair screen and Settings. The user-agent parser's table and its tests. The names of tests and modules. The order of tasks, with step two (§6) as the last tasks and its own acceptance. A fake Slack endpoint for the tests: a route in `testkit` or a small HTTP server in the engine's tests.

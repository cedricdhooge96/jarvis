# Settings, rebuilt

Status: approved by the user, 2026-11-10 (design F of the canvas "Jarvis Settings"). Follows the remote HUD (Part B), which added the Gateway section and the remote role.

## 1. Why

Settings grew one section at a time: a stepper, two caps, Profiles, Hosts, Gateway, Repositories, Quit, in one long sheet. It has no order a user can learn, no view of what is true now, and two rules for when a change takes effect: the stepper and the caps wait for Save, every section applies at once, and Cancel undoes neither. On a phone it is six screens with the buttons at the end.

## 2. Goals, non-goals, anti-goals

**Goals**

1. A fixed place for every setting, now and later: a new feature is one more row.
2. Settings says what is true now, per section, before the user opens anything.
3. One rule for when a change takes effect, shown on the page.
4. The same structure on a desktop, a laptop browser and a phone.
5. A setting can be found by its name, and everything changed from its default can be listed.

**Non-goals**

- Staging host edits. `hosts.set` keeps applying at once (the user, S2).
- A pending-settings state in the engine that every device sees. The draft is the tab's own.
- New settings. The four extras of §9 are views and actions over what exists.

**Anti-goals: a failure even if it works**

- A setting that takes effect without Apply, or an action that waits for it.
- A remote client that can send what `remote_refusal` refuses, through any new path.
- A second copy of a section's rule in a component: rules live in `ui/src/model/`.
- Horizontal page scroll on a phone, or a touch target under 44 px.

## 3. Decisions

| # | Decision | By |
| --- | --- | --- |
| S1 | Design F: a rail of five groups, a state line on every row, staged changes with an Apply bar, a search field and a Changed entry | the user |
| S2 | Hosts stay immediate in this version | the user |
| S3 | In: "What holds work now", Undo after Apply, "Forget this device's token", Profile Replace and Save a copy | the user |
| S4 | The draft lives in the HUD, per tab; Apply sends the requests that exist today | my call. Rejected: an engine draft, which changes frames for no gain a single user needs |
| S5 | Closing Settings with staged changes asks first (Discard or Keep editing) | my call. Rejected: a draft that survives every close, which would apply stale edits days later; it survives only a close the browser does not let the page refuse (Ruling SP-11) |
| S6 | About shows the engine's version, `SnapshotFrame.engineVersion`, and a device says when it is connected, `DeviceView.connected`; both in one bump of `PROTOCOL_VERSION` to 4 | my call. Rejected: an About with no version; a "connected now" guessed from `lastSeenAt`, which an idle tab does not move |
| S7 | The data folder and the log path come from the shell (`ShellApi.about()`, from Tauri's own `app_data_dir` and `app_log_dir`), desktop only | my call: they are the shell's facts; a remote tab does not need them |
| S8 | A control that still exists keeps its `data-part` and `data-action`; the plan lists what is retired and what is new | my call: `e2e-app`, `ui/e2e` and `ui/e2e-gateway` find controls by these, but Save and Cancel go and some fields move behind a second step |
| S10 | A row of Changed or Search is a link to its setting, not a second copy of its control | my call (the plan's review). Rejected: a generic control per setting, which would restate three different number widgets and put each `data-part` in the page twice. The canvas shows controls there; this is the one place the build differs from it |
| S9 | Changed lists what has a default: a repository's six rules, agents at once, the Remote HUD's toggle and port. Not the caps (a Run's own values), not hosts or profiles (lists) | my call |

## 4. Structure

Settings is one dialog (`data-part="settings-dialog"`), opened as today. It fills the window on every width (the user's look, 2026-11-12: it was a boxed panel on a desktop).

- **At the wide breakpoint (1200 px and up):** a rail on the left, the current section on the right, the Apply bar under the section.
- **Below it:** the rail is the first screen, as a list; a row opens its section as a second screen with a Back control; the Apply bar is the sheet's foot on both.

**The rail**, top to bottom: a search field; "Changed from default" with its count; then the groups.

| Group | Section | State line | Needs you when |
| --- | --- | --- | --- |
| RUN | Limits | "2 agents · 8 ratings · 6 starts" (the caps only while a Run is live) | never |
| WORK | Repositories | "3 repositories · 2 set here", or "no repository yet" | never |
| WORK | Profiles | the profiles' names | never |
| MACHINES | Hosts | "2 connected · Ubuntu unreachable" | a host is unreachable or out of date |
| ACCESS | Remote HUD | "on · 127.0.0.1:18765 · 2 devices", "off · no listener", or the gateway's error | the gateway has an error |
| APP | About | "engine v0.4.0 · GitHub ok" | GitHub is limited or unreachable |
| APP | Quit (remote: Sign out) | "running · closing does not quit" (remote: "signed in on this browser") | never |

A row shows one mark: STAGED (gold, with the count) when the draft holds a change of it; else NEEDS YOU, its edge in the row's tone (red for a host or the gateway, and for GitHub unreachable; gold for GitHub limited); else READ ONLY on a remote client, for Profiles, Hosts and Remote HUD (`model/role.ts`'s `isReadOnly`). The section a user opens first is the one that needs them, else Limits.

A section registry in `ui/src/model/settings/` is the one list: id, group, label, state line, mark, and whether the role may change it. The rail, the phone list and Search read it.

## 5. Staged changes

**Settings** wait for Apply:

- Limits: agents at once, Max ratings, Max starts (a `settings` doc).
- Repositories: each of the six rules per repository, and Use default (a `repoSettings` doc per repository).
- Remote HUD: the toggle and the port (`gateway.set`).

**Actions** act at once: Rescan, Test, Add, Remove and every host edit; Import, Replace, Remove and Save a copy of a profile; Pair and Revoke; Restart the engine, Quit, Forget this device's token. A section's own action row sits under "ACTIONS · ACT AT ONCE, NOT STAGED", the Remote HUD's devices under "PAIRED DEVICES · PAIR AND REVOKE ACT AT ONCE"; a card's own buttons (Replace, Remove, Save a copy; a host's edits) sit in the card.

**The draft** (pure, `model/settings/draft.ts`) maps a setting's key to its staged value. A staged value equal to the live one is no change. Derived: the changes, each "label: old → new" with a consequence where one exists ("starts a listener on 127.0.0.1:18765", "stops the listener and closes 2 devices' sockets", "a new port closes 2 devices' sockets"; the count is of connected devices, and with none the socket clause goes: "stops the listener", "a new port: the listener moves").

**The Apply bar** shows while the draft holds a change: the count, the changes, Discard, Apply. Apply sends one step per target, in a fixed order: the `settings` doc, each `repoSettings` doc by repository name, `gateway.set` last.

The engine answers `ok` to a doc it takes and to a `gateway.set`, even when it then refuses a cap (the doc's `note`) or cannot bind (`gateway.error`). So a step settles on the snapshot, not on the reply: after an ok reply, each key of the step leaves the draft when its live value now equals the staged one. A key that did not move stays staged and stops the run, with the taken doc's note as the reason ("Max ratings cannot go below the 9 the Run used"). A reply that is not ok, or a send that throws, stops the run with its message. The bar then turns red, names the change and the reason, keeps it and the unsent ones staged, and Apply reads "Try again". A `gateway.set` that binds late or fails is no refusal: the Remote HUD section shows the gateway's error.

While an Apply waits, Close and Discard stay live; Discard drops what was not yet accepted and ignores a late reply. A close the browser forces lets it run to its end instead (below). A send that the store repeats after an engine restart is sent once more by the store, never by the bar. A draft does not outlive a `4401`: the pair screen replaces the HUD.

**After Apply** the bar reads "N changes applied" with Undo, until the next staged edit, the dialog's close, or Dismiss (the user's look, 2026-11-12: an icon button that hides the bar and its Undo and leaves the change applied; an Undo's result has it too; a staged or failed bar has none, as only Apply or Discard end those). Undo sends the values the applied changes replaced, as they were at the Apply, through the same run; a value another device had set, or set since, it names ("Agents at once went back to 3, which another device had set."). It leaves out what cannot be sent back, and says so: a cap first set by the Apply ("Max ratings stays 6: a cap, once set, cannot be removed"). Its result reads "N changes undone · M kept" and is not itself undoable. A stopped Apply's bar reads "The engine refused 1 of 2", then what applied and what did not; a partly accepted Apply offers no Undo: what landed is named, not undoable.

**A staged value can be "none":** Use default for a rule, which differs from a value set here that happens to equal the default. **A staged key can lose its setting** (the Run stopped, so the caps are gone; a repository left): its change reads "no longer applies" and is never sent.

**When the live value moves under a staged one** (another device applied, or the engine refused a cap), the row says "changed elsewhere: now X" and keeps the staged value; Apply sends the staged one.

**Closing with staged changes** asks: "Discard 2 changes?" with Discard and Keep editing (S5). A close the browser does not let the page refuse (Android's second system Back with no tap between) asks nothing and discards nothing: the draft stays, the next open shows it with its bar on the first section that holds a change, and its rows say "changed elsewhere" where the live value moved (Ruling SP-11).

## 6. Sections

- **Limits.** The stepper (1 to 4) and, while a Run is live, the two caps with their used counts and `capField`'s refusal below the used count. Under them "What holds work now": `capHolds`'s Items per cap, and the Items the dispatch holds for an agent slot; nothing when nothing is held.
- **Repositories.** A tab per repository that `repoRowsOf` lists (the Run's, and one only a `repoSettings` doc names); six rows, each the rule's name, its mark (DEFAULT, SET HERE with the default named, or STAGED with the old value), its choices, and Use default on a row set here. "No repository yet" as today.
- **Profiles.** A card per profile: its name, BUILT IN or IMPORTED, the repositories it matches, its summary. Actions: Import a profile file; on an imported profile Replace and Remove; on any profile Save a copy. A profile's name is its file's name, so Replace on the card of `acme` takes only `acme.json`, and refuses another with "this file is the profile <x>, not <y>: its name is its file's name"; the press is the ask, so no second confirm. Save a copy downloads the snapshot's fields as `<name>.json`; a copy holds no comments, and a copy of `default` imports only under another file name, which its card says.
- **Hosts.** A card per host in order: its place, name, kind, state, and when open its clone folders, tools and logins, and QA address, with every control it has today. Cards are shut by default; a host that needs you opens. Rescan all, Add WSL distro, Add SSH host above the list, and under them "2 hosts need you: …" with a link that shows the first. Add SSH host is the section's own second step (alias, Test, the steps, Add).
- **Remote HUD.** The toggle and the port as staged rows. Paired devices with "connected now" (`DeviceView.connected`) or last seen, and Revoke. Pair a device opens the code as the section's second step, with its countdown. Off shows the three set-up steps. With no web root or a bind failure the section shows the gateway's error.
- **About.** Engine version, protocol, GitHub's state, the agent's two usage windows when a Run has them; on a desktop the data folder and the log path. Read only: no action.
- **Quit** (the user's look, 2026-11-12: About and Quit were one section). Actions on a desktop: Restart the engine, Quit. A remote client cannot quit the desktop: in Quit's place its section is **Sign out**, with Forget this device's token, which closes the socket, drops the token and shows the pair screen's code form with no error text; the desktop still lists the device until it is revoked.
- **Changed from default.** One row per setting of S9 that differs from its default or is staged: its crumb ("REPOSITORIES › acme/demo"), its label, its value ("old → staged" when staged), and Use default. A press opens the setting's section with that row focused (S10).
- **Search.** Typing in the rail's field replaces the section with the matching settings as the same link rows, and the sections whose label or keywords match. A setting matches when each word of the query starts a word of its label, crumb or registry keywords. An empty field returns to the section.

A remote client sees Profiles, Hosts and Remote HUD read-only, as today: values as text, under each section's heading the tag READ ONLY · CHANGED AT THE DESKTOP over that section's own reason, no add or remove control; Rescan stays.

## 7. Primitives

New in `ui/src/components/ui/`, each with a README line: `SectionNav` (the rail and the phone list, from one list of rows), `SettingRow` (label, mark, a control slot, Use default; stacked below the wide breakpoint), `ApplyBar` (staged, applied, undone, failed). `Tabs` (a tablist for any number of entries, which `Segmented`'s two or three cannot carry). `HostCard` and `CardHead` (a host's card and a card's head), `ActionsRow` and `ActionsList` (a section's actions under their label), `TextLink.SaveText` (text saved as a file: Save a copy). `Dialog` gains the size `page` (parts `Head`, `Nav`, `Main`, `Foot`, and `Back`, a second screen's Back and name in the head: the rail layout at the wide breakpoint, one column the window's height below it; `Main` is the one scroller; it opens with its title focused), `onCancel`, which may refuse Escape, and a reason on `onClose` (asked or forced); the older `sheet` size goes. On the phone a row press moves the focus to the section's heading, Back returns it to the row, and Escape on a section goes back to the list first. A hook `useWide()` serves Settings.

## 8. Engine and shell

- `SnapshotFrame.engineVersion` from `CARGO_PKG_VERSION`, and `DeviceView.connected`, a live fact the gateway reports when a device's first socket opens and its last one closes; `PROTOCOL_VERSION` 4 (the bindings' hash follows).
- `ShellApi.about(): {dataDir, logPath}` over a Tauri command.
- `WebTransport.forget()`: public; `App` gets it as `onForget`.
- `fixtures/hud-lines.json` gains the dispatch's two "waits for a free slot" lines, pinned to the engine's constants by a test, for "What holds work now".

Nothing else changes in the engine: the draft sends today's requests.

## 9. Tests and acceptance

- Pure: the registry (state lines, marks, role), the draft (changes, order, refusal, undo, moved live values), Changed, Search.
- Components: each primitive; each section in the desktop and remote role; the Apply bar's four modes; the close-with-staged ask.
- The sweep, `ui/e2e/settings.spec.ts`: every state of the canvas at 1440 × 900 and 390 × 844, with the sweep's checks (`ui/e2e/sweep.ts`); a Fable agent judges the screenshots against the canvas.
- `ui/e2e` (hosts, profiles, resize, render), `ui/e2e-gateway` and `e2e-app` (repo-settings, ssh-host, profiles, board, the acceptance specs and their helpers) open a section, and a host's card, before they use it; a kept control keeps its selector (S8). `repo-settings` presses Apply.
- The user looks at the real app on the desktop and the phone before the merge.

## 10. Known limits in the first version

- The draft is the tab's own: a second device does not see it, and a reload drops it.
- Hosts apply at once, the one exception to §5, and the section says so.
- Undo covers the last Apply only, and not a cap that Apply first set.
- A saved copy of a profile holds no comments.
- From Changed or Search a change takes one more press: the row opens the setting (S10).
- Search matches labels and keywords, not values.
- A Discard or a close during an Apply leaves what was already sent.
- The tray's Quit does not ask about staged changes: the shell does not know the draft. Settings' Quit asks ("Quit and lose 2 changes?").
- An unreachable host's card shows no time of the next try.
- Undo puts back the value from before the Apply, also over another device's later change, and says so.

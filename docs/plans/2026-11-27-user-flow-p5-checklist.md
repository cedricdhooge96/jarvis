# User-flow P5: the checklist for clean machines

This is Task 20 of `2026-11-27-user-flow-p5-plan.md`. It is the list you run on clean machines, and on your own
machines after the move to the public repository. Each line is one action and the result to expect.

How to report:

- Do the lines in order. Tick the box when you did the action.
- Under each line, after "Saw:", paste what you see: the terminal text, the words on the screen, or a screenshot.
  Paste it as it is, also when it matches. Write "same" only when the text is exactly the expected text.
- When a result is not the expected one, write what you saw and continue when you can.
- You do not decide PASS or FAIL. The controller records each line as PASS, FAIL or NOT PROVEN from what you paste.
- Text in quotes or in `code` is the app's exact words. Text in angle brackets, like `<version>`, changes at run time.

About how long: the Mac takes about 45 minutes, the Windows PC with WSL about 60 minutes, each of your own
machines about 10 minutes. Most of the time is the installs of Claude Code and the GitHub CLI.

You need: the test account for Claude and for GitHub, and the test repository (its name is in your private notes).
The version is v0.3.0, or the newest release of cedricdhooge96/jarvis when there is a newer one.

The install page is <https://cedricdhooge96.github.io/jarvis>. The commands are:

- Mac and Linux: `curl -fsSL https://cedricdhooge96.github.io/jarvis/install.sh | sh`
- Windows (PowerShell): `irm https://cedricdhooge96.github.io/jarvis/install.ps1 | iex`

---

## 1. The clean Mac

Prepare a new standard user account (not an administrator). The account has no Homebrew, no `claude`, no `gh`
and no Xcode command line tools. Log in to that account for every line below.

- [ ] **M1.** Run `which brew claude gh; xcode-select -p` in Terminal.
  Expect: no path for `brew`, `claude` or `gh`, and `xcode-select -p` says no developer folder is set.
  Saw:
- [ ] **M2.** Open the install page in Safari.
  Expect: the Mac tab is selected. Under it: "Needs a Mac with Apple silicon (M1 or later) and macOS 11.3 or later."
  The box shows the Mac command, with Copy.
  Saw:
- [ ] **M3.** Press Copy, then paste the command into Terminal and run it.
  Expect, line by line (board 2.2):
  `Jarvis v<version> for macOS (Apple silicon)`,
  `Downloading… done`,
  `Checking the download… ok`,
  `Installing to /Users/<you>/Applications/Jarvis.app`,
  `Starting Jarvis…`,
  `Done. Jarvis updates itself from now on.`
  A standard user cannot write `/Applications`, so the script uses `Applications` in your home folder. The page's
  sample shows `/Applications/Jarvis.app`; that is the line for an administrator.
  Saw:
- [ ] **M4.** Look at the screen while Jarvis starts.
  Expect: no Gatekeeper dialog ("cannot be opened", "unidentified developer" or "damaged"). Jarvis opens by itself.
  Saw:
- [ ] **M5.** Read the first screen.
  Expect: the steps "1 Machines · 2 Repositories", the heading "Where do agents run?", and under it "Jarvis runs on
  this Mac. Agents run only on the machines you tick."
  Saw:
- [ ] **M6.** Read the line about the plan.
  Expect: "Jarvis works with Claude Code. It needs a Claude plan." with the link claude.ai.
  Saw:
- [ ] **M7.** Look at the card of this Mac. Tick "agents may run here" if it is not ticked.
  Expect: three rows: "Claude Code" with "not installed" and Install; "GitHub" with "not installed" and Install;
  "git" (see M8). Each row with Install also has "Copy the command".
  Saw:
- [ ] **M8.** Read the "git" row.
  Expect: "not installed", with the command `xcode-select --install` and "Copy the command". The macOS dialog to
  install the command line developer tools opens. Write down if it opened by itself or only after you ran the
  command in Terminal.
  Saw:
- [ ] **M9.** In the macOS dialog, install the command line developer tools. Wait until it is done.
  Expect: the "git" row changes to "git <version>" with no button. If it does not change, write how long you waited.
  Saw:
- [ ] **M10.** Press Install on the "Claude Code" row.
  Expect: the row says "installing…" with Cancel and the last lines of the output. Then it shows
  "Claude Code <version>" and "not signed in" with Sign in.
  Saw:
- [ ] **M11.** Press Install on the "GitHub" row.
  Expect: the same steps as M10: "installing…", then "GitHub <version>" and "not signed in" with Sign in.
  Saw:
- [ ] **M12.** Press Sign in on the "Claude Code" row.
  Expect: the row says "waits for the code" and the line "Open the sign-in page and sign in. Then paste the code
  the page shows." with the button "Open the sign-in page" and the field "The code your browser shows". No
  browser tab opens before you press the button.
  Saw:
- [ ] **M13.** Press "Open the sign-in page". Sign in with the test account. Paste the code from the page into the
  field and send it.
  Expect: the row says "signed in as <account>" (or "signed in").
  Saw:
- [ ] **M14.** Press Sign in on the "GitHub" row.
  Expect: the row shows "One-time code" with the code, Copy, and "Open GitHub".
  Saw:
- [ ] **M15.** Press "Open GitHub". Enter the code on the GitHub page and approve with the test account.
  Expect: the page is `https://github.com/login/device`. Then the row says "signed in as @<login>".
  Saw:
- [ ] **M16.** Press Continue.
  Expect: the Repositories screen, with "Found on your machines" (empty on a clean account), "Pick from GitHub"
  with "the repositories you can push to", and "Not on a machine yet? Jarvis clones it into `~/Repositories`." with
  Change. Skip and Continue are at the end.
  Saw:
- [ ] **M17.** Press "Pick from GitHub". Choose the test repository.
  Expect: the dialog lists your repositories. After the choice, the test repository is a ticked row on the screen.
  Saw:
- [ ] **M18.** Press Continue.
  Expect: the first launch ends and the HUD opens. Jarvis clones the test repository into `~/Repositories`.
  Saw:
- [ ] **M19.** Run `ls ~/Repositories` in Terminal (this read is the only terminal use after the install command).
  Expect: a folder with the test repository's name.
  Saw:
- [ ] **M20.** Read the setup card of the test repository in the HUD. Press "Looks right".
  Expect: the card says "Agents may run this repository's own hooks and tools." and has "Looks right" and Edit.
  After the press, the card closes.
  Saw:
- [ ] **M21.** Open Settings › About.
  Expect: "Engine" reads `v<version>`. "Updates" reads "Up to date (v<version>)". There is no token field.
  Saw:
- [ ] **M22.** Think back over M4 to M20.
  Expect: you did not need a terminal for any step after the install command (M8 and M19 excepted, as written
  there). Write down every step that needed one.
  Saw:

## 2. The clean Windows PC with WSL

Prepare a new local user account on the PC. Log in to that account for every line below.

Careful: on some Windows 11 builds, you cannot turn Smart App Control on again after you turn it off, unless you
reset Windows. Decide before W4.

- [ ] **W1.** Open Windows Security › App & browser control › Smart App Control. Write down the state.
  Expect: On, Evaluation or Off. (Windows 10 has no Smart App Control: write "none".)
  Saw:
- [ ] **W2.** Open the install page in Edge.
  Expect: the Windows tab is selected. Under it: "Needs Windows 10 or 11 on x64, in PowerShell." The page also
  says: "Windows with Smart App Control on: the script stops, because Smart App Control blocks apps without a
  certificate. Turn it off in Windows Security, or install Jarvis in WSL."
  Saw:
- [ ] **W3.** Only when Smart App Control is On or Evaluation: run the Windows command in PowerShell.
  Expect, for On: `Stopped: Smart App Control blocks apps without a certificate. Turn it off in Windows Security,
  or install Jarvis in WSL.` and then `Nothing was changed.` For Evaluation, the first line starts with
  `Stopped: Smart App Control is in evaluation mode, and it can turn on at any time.` and ends with the same two
  sentences. No Jarvis is in the Start menu after it.
  Saw:
- [ ] **W4.** Turn Smart App Control off (when it is not off already). Run the Windows command in PowerShell.
  Expect, line by line:
  `Jarvis v<version> for Windows (x64)`,
  `Downloading… done`,
  `Checking the download… ok`,
  `Installing for this user… done`,
  `Starting Jarvis…`,
  `Done. Jarvis updates itself from now on.`
  No administrator prompt opens.
  Saw:
- [ ] **W5.** Look at the screen while Jarvis starts.
  Expect: Jarvis opens on "Where do agents run?", with "Jarvis runs on this PC. Agents run only on the machines you
  tick." No SmartScreen dialog blocks it. If one opens, write its words.
  Saw:
- [ ] **W6.** Read the card of this PC. Do not tick it.
  Expect: "Not ticked: nothing is installed here." Its tool rows are muted and say "not found".
  Saw:
- [ ] **W7.** Close Jarvis (Quit from the tray). In PowerShell, run `wsl --install -d Ubuntu-24.04`. Make the
  Linux user when it asks. Do not install `claude` or `gh` and do not set a git name or email there.
  Expect: the distro starts and gives you a shell.
  Saw:
- [ ] **W8.** In the Ubuntu-24.04 shell, run `which claude gh; git config --global --list`.
  Expect: no path for `claude` or `gh`, and no git config.
  Saw:
- [ ] **W9.** Start Jarvis from the Start menu.
  Expect: a card for Ubuntu-24.04. Before its tick, it says "Jarvis puts its helper in <distro> (one file in your
  home folder there). It installs nothing else." When Jarvis ticked it by itself, it shows "Found by Jarvis".
  Saw:
- [ ] **W10.** Tick "agents may run here" on the Ubuntu-24.04 card, if it is not ticked.
  Expect: three rows: "Claude Code" with "not installed" and Install; "GitHub" with "not installed" and Install;
  "git" with its version, or with "not installed" and the command `sudo apt install git` to copy.
  Saw:
- [ ] **W11.** Press Install on the "Claude Code" row, then on the "GitHub" row.
  Expect: each row says "installing…", then "<tool> <version>" and "not signed in" with Sign in.
  Saw:
- [ ] **W12.** Sign in to Claude Code on that card: press Sign in, then "Open the sign-in page", sign in with the
  test account, and paste the code into "The code your browser shows".
  Expect: the browser opens on Windows. The row then says "signed in as <account>" (or "signed in").
  Saw:
- [ ] **W13.** Sign in to GitHub on that card: press Sign in, then "Open GitHub", and enter the "One-time code".
  Expect: the page is `https://github.com/login/device`. The row then says "signed in as @<login>".
  Saw:
- [ ] **W14.** Press Continue.
  Expect: the Repositories screen, with "Not on a machine yet? Jarvis clones it into `~/Repositories`." The clone
  folder is in the distro's home folder.
  Saw:
- [ ] **W15.** Press "Pick from GitHub", choose the test repository, and press Continue.
  Expect: the HUD opens. Jarvis clones the test repository into `~/Repositories` inside Ubuntu-24.04, not on the PC.
  Saw:
- [ ] **W16.** Open Settings › Repositories › the test repository › Machines.
  Expect: the repository is tied to the Ubuntu-24.04 machine, and its clone is there.
  Saw:
- [ ] **W17.** Read the setup card of the test repository. Press "Looks right".
  Expect: the card says "Agents may run this repository's own hooks and tools." After the press, it closes.
  Saw:
- [ ] **W18.** Open Settings › About.
  Expect: "Engine" reads `v<version>`. "Updates" reads "Up to date (v<version>)". There is no token field.
  Saw:
- [ ] **W19.** Think back over W5 to W18.
  Expect: you did not need a terminal after the install command (W7 and W8 prepare the test, they are not part of
  it). Write down every step that needed one.
  Saw:
- [ ] **W20.** Quit Jarvis on Windows. In the Ubuntu-24.04 shell, run the Mac and Linux command.
  Expect, line by line:
  `Jarvis v<version> for WSL (x86_64)`,
  `Downloading… done`,
  `Checking the download… ok`,
  `Installing to /home/<you>/.local/bin/Jarvis.AppImage`,
  `Starting Jarvis…`,
  `Done. Jarvis updates itself from now on.`
  Then the Linux Jarvis opens in a window on the Windows desktop. If it does not open, paste the terminal text and
  any error.
  Saw:

## 3. Linux

- [ ] **L1.** Read the clean-container record: section (a) of `2026-11-27-user-flow-p5-acceptance.md`, and its run
  from the public page (Task 19 Step 5).
  Expect: each check there is PASS, or says why it is NOT PROVEN.
  Saw:

Optional, when you have a real Ubuntu desktop with no extra packages:

- [ ] **L2.** Open the install page in its browser.
  Expect: the "Linux · WSL" tab is selected, with "Needs Linux or WSL on x86_64."
  Saw:
- [ ] **L3.** Run the Mac and Linux command in a terminal.
  Expect, line by line: `Jarvis v<version> for Linux (x86_64)`, `Downloading… done`, `Checking the download… ok`,
  `Installing to /home/<you>/.local/bin/Jarvis.AppImage`, `Starting Jarvis…`,
  `Done. Jarvis updates itself from now on.` Jarvis opens on "Where do agents run?".
  Saw:
- [ ] **L4.** Open the app menu of the desktop.
  Expect: Jarvis is there, with its icon. It starts from there.
  Saw:
- [ ] **L5.** Do the Mac lines M7 to M21 on this machine. The "git" row's command, when git is missing, is
  `sudo apt install git`.
  Expect: the same results as on the Mac.
  Saw:

## 4. Your own machines (Task 19 Step 6)

Ruling P5-R54 (2026-11-30): the old private repository makes no last release. So each of your own machines that
has the old private build (v0.2.x) moves by the install command. Do these lines on each such machine. Copy the
block once for each machine and write the machine's kind (Mac, Windows, Linux, WSL) at the top.

Machine: ______

- [ ] **O1.** Open Settings › About in the old Jarvis. Write down the version and the "Data folder" path. Then quit
  Jarvis.
  Expect: a version v0.2.x.
  Saw:
- [ ] **O2.** Run the install command of this machine (the Mac and Linux command, or the Windows command).
  Expect: the lines of M3, W4, W20 or L3 for this system. A running Jarvis gets `Quitting the running Jarvis…` first.
  Saw:
- [ ] **O3.** Open Jarvis (the script starts it). Open Settings › About.
  Expect: "Engine" reads `v0.3.0` (or newer). "Updates" reads "Up to date (v0.3.0)". There is no token field.
  Saw:
- [ ] **O4.** Look at the HUD and at Settings › Repositories.
  Expect: the HUD does not show the first launch again. Your repositories and your settings are all there. The
  "Data folder" path in About is the same as in O1.
  Saw:
- [ ] **O5.** Look in the "Data folder" of O1.
  Expect: no file `update-token` and no file `.update-token.tmp`. A file `.update-token-forgotten` is there (the
  new build deleted the old token once and wrote this file).
  Saw:
- [ ] **O6.** Look for the old token in the system's credential store.
  Expect, on each system:
  - Mac: Keychain Access has no item "jarvis" with the account "update-token". In Terminal,
    `security find-generic-password -s jarvis -a update-token` says the item could not be found.
  - Windows: Credential Manager › Windows Credentials has no generic credential `update-token.jarvis`.
    `cmdkey /list:update-token.jarvis` says "* NONE *".
  - Linux or WSL: `secret-tool search service jarvis username update-token` prints nothing. On a WSL with no
    Secret Service, that command fails to connect: then O5 is the only check.
  Saw:
- [ ] **O7.** Mac and Windows only: look for an old install beside the new one.
  Expect: one Jarvis only. On a Mac, check `/Applications/Jarvis.app` and `~/Applications/Jarvis.app`: the script
  installs into the first one for an administrator, and into the second one for a standard user. On Windows, check
  Settings › Apps › Installed apps and the Start menu. When there are two, remove the old one by hand, and write
  down which one it was.
  Saw:
- [ ] **O8.** Linux and WSL only: look for an old AppImage or launcher in another place than
  `~/.local/bin/Jarvis.AppImage` and `~/.local/share/applications/jarvis.desktop`.
  Expect: none. When there is one, remove it by hand, and write down where it was.
  Saw:

Only after O1 to O8 are done on every machine:

- [ ] **O9.** On GitHub, open Settings › Developer settings › Personal access tokens. Revoke the token that the old
  Jarvis used to read the private releases.
  Expect: the token is gone from the list.
  Saw:
- [ ] **O10.** Delete that token from your password manager.
  Expect: no copy of the token is left.
  Saw:

## 5. Cleanup

- [ ] **C1.** On the clean Mac account, delete the clone of the test repository in `~/Repositories`.
  Saw:
- [ ] **C2.** In Ubuntu-24.04 on the clean Windows account, delete the clone of the test repository in
  `~/Repositories`.
  Saw:
- [ ] **C3.** Stop and remove the agent sessions that the test made on the clean accounts, if any are left in
  the HUD.
  Saw:
- [ ] **C4.** Sign out of Claude Code (`claude auth logout`) and of the GitHub CLI (`gh auth logout`) on each clean
  account: the Mac account, and Ubuntu-24.04 on the Windows account.
  Saw:
- [ ] **C5.** Optional: remove the test accounts (the Mac user, the Windows user) and the Ubuntu-24.04 distro
  (`wsl --unregister Ubuntu-24.04`, which deletes all its files).
  Saw:

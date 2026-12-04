import { useSyncExternalStore, type ReactNode, type Ref } from "react";
import { questionLine, type AudioPlayer, type SoundState } from "../audio/player";
import { isWritable, type ViewModel } from "../model/hud";
import { spokenLine } from "../model/spoken";
import { lineRepos } from "../model/setups";
import { connectedRepos, isPaused } from "../model/workspace";
import type { HudState } from "../protocol/generated/HudState";
import type { StoreView } from "../store/store";
import type { PauseControl } from "../hooks/usePause";
import { useNotificationsChoice, type NotificationsChoice } from "../hooks/useNotifications";
import type { ShellApi } from "../transport/shell";
import { Button } from "./ui/Button";
import { IconButton } from "./ui/IconButton";
import { Ink } from "./ui/Ink";
import { BellIcon, SoundIcon } from "./ui/LineIcon";
import { MonoChip } from "./ui/MonoChip";
import { StateWord, type StateWordProps } from "./ui/StateWord";
import { Wordmark } from "./ui/Wordmark";

export type HeaderProps = {
  view: StoreView;
  model: ViewModel;
  player: AudioPlayer;
  /** The desktop's shell, whose notifications choice the bell shows; null in a remote tab, which has no bell. */
  shell: ShellApi | null;
  /** Shows a failed write in the banner, or clears it with null. */
  onNotice(text: string | null): void;
  /** Opens the settings dialog. */
  onOpenSettings(): void;
  /** The Settings button, which takes the focus back when the settings dialog closes. */
  settingsRef?: Ref<HTMLButtonElement>;
  /** Opens Add work (today's add dialog until user-flow P3 Task 13). */
  onAddWork(): void;
  /** The + Add work button, which takes the focus back when the dialog it opened closes. */
  addWorkRef?: Ref<HTMLButtonElement>;
  /** Opens New batch. */
  onNewBatch(): void;
  /** The + New batch button, which takes the focus back when its dialog closes. */
  newBatchRef?: Ref<HTMLButtonElement>;
  /** Pause ⇄ Resume, shared with the paused banner's Resume. */
  pause: PauseControl;
};

/**
 * The state word and its tone: OFFLINE, then PAUSED (D6: the pause holds the work), then PAUSED · USAGE LIMIT until <time>
 * (issue #132: the limit holds starts, no one acts: slate; board 0.1 has no word for it), then WAITING in gold on an open
 * card, then WORKING in cyan, else the state's own word.
 */
function stateWordOf(model: ViewModel): { word: string; tone: StateWordProps["tone"] } {
  if (model.reactorState === "offline") {
    return { word: "OFFLINE", tone: "muted" };
  }
  if (model.reactorState === "paused") {
    return { word: "PAUSED", tone: "held" };
  }
  // Issue #132: the usage limit holds starts until the window resets; the user did not pause, so it is no PAUSED
  // reactor state and no Resume. Held slate, as HELD · USAGE (board 0.1: colour says who acts, here no one).
  if (model.usageLimit !== null) {
    return { word: model.usageLimit.word, tone: "held" };
  }
  if (model.questionCards.length > 0) {
    return { word: "WAITING", tone: "attention" };
  }
  // Board 5.1 (`.st.cy`): WORKING is cyan, as Jarvis acts; WAITING and BOOTING keep the text colour.
  return { word: model.reactorState.toUpperCase(), tone: model.reactorState === "working" ? "working" : "plain" };
}

/**
 * The header's cells of the HUD's grid (board 5.1): the `<header>` (mark, state word, the line of connected
 * repositories), the `actions` cell (+ Add work, + New batch, Pause ⇄ Resume) and the `settings` cell (sound,
 * notifications, Settings). The cells of this row carry their own space on the right rather than a column gap.
 *
 * On the phone the actions are the row under the title (board 5.1's phone column, 7.6): Pause stays in reach
 * without a scroll. Add work and New batch share the row's width; Pause keeps its own.
 */
export function Header({ view, model, player, shell, onNotice, onOpenSettings, settingsRef, onAddWork, addWorkRef, onNewBatch, newBatchRef, pause }: HeaderProps) {
  const state = view.snapshot?.state;
  const writable = isWritable(view.engine);
  const paused = isPaused(state?.workspace);
  const notifications = useNotificationsChoice(shell, onNotice);
  const { word, tone } = stateWordOf(model);

  return (
    <>
      <header className="flex min-h-11 min-w-0 items-center gap-4 pr-4 [grid-area:head] max-wide:pr-3">
        <Wordmark />
        <StateWord tone={tone} data-part="state">
          {word}
        </StateWord>
        <span className="min-w-0 truncate font-mono text-sm/[inherit] text-fg-muted max-wide:hidden" data-part="repos">
          <WorkspaceLine entries={state?.repos} />
        </span>
      </header>
      <div className="flex gap-4 pr-4 [grid-area:actions] max-wide:gap-3 max-wide:pr-0 max-wide:*:not-last:flex-1" data-part="actions">
        <Button ref={addWorkRef} data-testid="add-work" data-action="add-work" aria-haspopup="dialog" disabled={!writable} onClick={onAddWork}>
          + Add work
        </Button>
        <Button ref={newBatchRef} data-testid="new-batch" data-action="new-batch" aria-haspopup="dialog" disabled={!writable} onClick={onNewBatch}>
          + New batch
        </Button>
        {/* D6: the header toggles, Pause ⇄ Resume; Resume is gold, as the user acts to let the work go on. */}
        <Button
          variant={paused ? "attention-secondary" : "dim"}
          data-testid="pause"
          data-action={paused ? "resume" : "pause"}
          disabled={!writable || pause.sending}
          onClick={() => pause.send(paused ? "resume" : "pause")}
        >
          {paused ? "Resume" : "Pause"}
        </Button>
      </div>
      {/*
        The grid's `settings` cell: a row of icon buttons, sound, notifications (the desktop's only) and Settings.
        Sound and notifications stay live with the engine down: neither writes to it.
      */}
      <IconButton.Group place="settings" data-part="settings">
        <SoundButton player={player} openCount={model.questionCards.length} />
        {notifications ? <NotificationsButton choice={notifications} /> : null}
        <IconButton
          ref={settingsRef}
          data-testid="settings"
          data-action="open-settings"
          aria-label="Settings"
          aria-haspopup="dialog"
          disabled={!writable}
          onClick={onOpenSettings}
          icon={SETTINGS_ICON}
        />
      </IconButton.Group>
    </>
  );
}

/**
 * The header's line (board 5.1): the connected repositories by name, in the order they were connected
 * (`lineRepos`: a Setup not confirmed yet in the tone of who acts, gold where the user does, with a gold `SETUP?`
 * chip beside the name, D4; past three, how many), on one line.
 */
function WorkspaceLine({ entries }: { entries: HudState["repos"] }) {
  const listed = lineRepos(connectedRepos(entries), entries);
  if (listed.length === 0) {
    return "No repository connected";
  }
  // Adjacent text is one node.
  const nodes: ReactNode[] = [];
  let text = "";
  listed.forEach(({ repo, tone, chip }, index) => {
    text += index > 0 ? " · " : "";
    if (tone === null) {
      text += repo;
      return;
    }
    nodes.push(
      text,
      <Ink key={repo} tone={tone}>
        {repo}
      </Ink>,
    );
    text = "";
    if (chip !== null) {
      nodes.push(" ", <MonoChip.Waits key={`${repo}-waits`}>{chip}</MonoChip.Waits>);
    }
  });
  nodes.push(text);
  return nodes.filter((node) => node !== "");
}

/** What the sound button says in each state: its name and its tooltip (spec items 9 and 11). */
const SOUND_LABEL: Record<SoundState, string> = {
  on: "Sound on: press to mute",
  off: "Sound off: press to turn on",
  // A browser blocks audio until the page's first gesture: sound is on, but nothing plays yet (Review Focus 3).
  waiting: "Sound on: press anywhere to start",
};

/**
 * The sound toggle (items 8 and 9): a speaker, a muted speaker, or, in a browser before the first
 * gesture, the speaker waiting. A press mutes a playing sound; on a muted or a waiting one it is the
 * gesture that starts it, and Jarvis says "Audio engaged" and the open Questions, as Engage did.
 * The press reads the state this render showed: the App's first-gesture unlock may settle meanwhile.
 */
function SoundButton({ player, openCount }: { player: AudioPlayer; openCount: number }) {
  const state = useSyncExternalStore(player.subscribe, player.state);

  async function press() {
    if (state === "on") {
      await player.setEngaged(false);
      return;
    }
    await player.setEngaged(true);
    await player.unlock();
    await player.chimeAndPlay(spokenLine("engaged"), questionLine(openCount));
  }

  return (
    <IconButton
      data-testid="sound"
      data-action="sound"
      data-state={state}
      aria-pressed={state !== "off"}
      aria-label={SOUND_LABEL[state]}
      icon={<SoundIcon state={state} />}
      onClick={() => void press()}
    />
  );
}

/** The notifications toggle (item 10): a bell, struck through when the user turned them off. */
function NotificationsButton({ choice }: { choice: NotificationsChoice }) {
  return (
    <IconButton
      data-testid="notifications"
      data-action="notifications"
      data-state={choice.on ? "on" : "off"}
      aria-pressed={choice.on}
      aria-label={choice.on ? "Notifications on: press to turn off" : "Notifications off: press to turn on"}
      icon={<BellIcon state={choice.on ? "on" : "off"} />}
      onClick={choice.toggle}
    />
  );
}

const SETTINGS_ICON = (
  <svg
    viewBox="0 0 24 24"
    width="22"
    height="22"
    aria-hidden="true"
    className="motion-safe:transition-transform motion-safe:duration-200 motion-safe:ease-out motion-safe:[button:focus-visible>&]:rotate-45 motion-safe:[@media(hover:hover)]:[button:hover>&]:rotate-45"
  >
    <polygon
      points="10.19,4.62 10.51,2.11 13.49,2.11 13.81,4.62 15.94,5.50 17.93,3.95 20.05,6.07 18.50,8.06 19.38,10.19 21.89,10.51 21.89,13.49 19.38,13.81 18.50,15.94 20.05,17.93 17.93,20.05 15.94,18.50 13.81,19.38 13.49,21.89 10.51,21.89 10.19,19.38 8.06,18.50 6.07,20.05 3.95,17.93 5.50,15.94 4.62,13.81 2.11,13.49 2.11,10.51 4.62,10.19 5.50,8.06 3.95,6.07 6.07,3.95 8.06,5.50"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinejoin="round"
    />
    <circle cx="12" cy="12" r="3.2" fill="none" stroke="currentColor" strokeWidth="1.6" />
  </svg>
);

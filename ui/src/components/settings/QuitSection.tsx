import { useRef, useState } from "react";
import type { EngineRestart } from "../../hooks/useEngineRestart";
import { useSendLock } from "../../hooks/useSendLock";
import type { Role } from "../../model/role";
import { counted } from "../../model/settings/apply";
import { quitHead } from "../../model/settings/sections";
import { refusalText, type ShellApi } from "../../transport/shell";
import { ActionsList } from "../ui/ActionsRow";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { Dialog } from "../ui/Dialog";

export type QuitSectionProps = {
  /** The HUD's role: the heading and lead are Quit's on a desktop, Sign out's on a remote tab (`quitHead`). */
  role: Role;
  /** The desktop's shell: its Restart and Quit. Null in a remote tab, which cannot quit the desktop (Ruling RB-11). */
  shell: ShellApi | null;
  /** Restart the engine, held by the HUD (`useEngineRestart`): it waits until a new engine is ready, past a switch of section. */
  restart: EngineRestart;
  /** How many staged changes wait for Apply: Quit asks before it loses them. */
  staged: number;
  /** A remote tab's sign-out (`WebTransport.forget`); null on the desktop. */
  onForget: (() => void) | null;
  /** Shows a failed Quit in the banner (a Restart's goes through `restart`). */
  onNotice(text: string | null): void;
};

/**
 * Settings' Quit (spec §6, split from About at the user's look): the ways out, which act at once.
 * A desktop restarts the engine or quits; a remote tab, which cannot quit the desktop, signs itself
 * out, its section named Sign out (Review Focus 5: it has no Restart and no Quit). About holds the facts.
 */
export function QuitSection({ role, shell, restart, staged, onForget, onNotice }: QuitSectionProps) {
  const { title, lead, help } = quitHead(role);
  return (
    <Dialog.Section look="page" title={title} lead={lead} help={help} data-part="quit-section">
      {shell !== null ? <DesktopActions shell={shell} restart={restart} staged={staged} onNotice={onNotice} /> : onForget !== null ? <RemoteActions onForget={onForget} /> : null}
    </Dialog.Section>
  );
}

/** A desktop's actions: Restart the engine and Quit, each saying it waits from the press on. Quit asks first while changes are staged: it would lose them. */
function DesktopActions({ shell, restart, staged, onNotice }: Pick<QuitSectionProps, "restart" | "staged" | "onNotice"> & { shell: ShellApi }) {
  const sending = useSendLock();
  const [asking, setAsking] = useState(false);
  // An Apply that settles under the question leaves nothing to lose: the question goes, as Discard's does.
  if (asking && staged === 0) {
    setAsking(false);
  }
  const quitRef = useRef<HTMLButtonElement>(null);

  async function quit() {
    if (!sending.start("quit")) {
      return;
    }
    try {
      await shell.quit();
    } catch (error) {
      onNotice(`Jarvis could not quit: ${refusalText(error)}`);
    } finally {
      sending.finish("quit");
    }
  }

  const quitting = sending.has("quit");
  return (
    <>
      <ActionsList>
        <ActionsList.Item title="Restart the engine" detail="Workers keep running; the workspace is picked up again. Remote tabs reconnect.">
          <Button
            data-action="restart-engine"
            aria-disabled={restart.restarting || undefined}
            onClick={() => {
              if (!restart.restarting) {
                restart.restart();
              }
            }}
          >
            {restart.restarting ? "Restarting…" : "Restart engine"}
          </Button>
        </ActionsList.Item>
        <ActionsList.Item title="Quit Jarvis" detail="Stops the engine and the Remote HUD. Closing the window does not quit." data-part="quit">
          <Button ref={quitRef} variant="danger" data-action="quit" aria-disabled={quitting || undefined} onClick={() => {
              // Quitting… is aria-disabled, so a press still lands: it neither asks again nor quits twice.
              if (quitting) {
                return;
              }
              if (staged > 0) {
                setAsking(true);
              } else {
                void quit();
              }
            }}
          >
            {quitting ? "Quitting…" : "Quit"}
          </Button>
        </ActionsList.Item>
      </ActionsList>
      <ConfirmDialog
        open={asking}
        title={`Quit and lose ${counted(staged)}?`}
        confirmLabel="Quit"
        tone="danger"
        onConfirm={() => {
          setAsking(false);
          void quit();
        }}
        onCancel={() => setAsking(false)}
        returnFocus={quitRef}
        data-part="quit-staged-dialog"
      />
    </>
  );
}

/** A remote tab's one action: forget its token, asked first; the HUD then shows the pair screen. */
function RemoteActions({ onForget }: { onForget: () => void }) {
  const [asking, setAsking] = useState(false);
  const forgetRef = useRef<HTMLButtonElement>(null);
  return (
    <>
      <ActionsList>
        <ActionsList.Item title="Forget this device's token" detail="Signs this browser out. The desktop still lists this device until it is revoked there.">
          <Button ref={forgetRef} variant="danger" data-action="forget-device" onClick={() => setAsking(true)}>
            Forget
          </Button>
        </ActionsList.Item>
      </ActionsList>
      <ConfirmDialog
        open={asking}
        title="Forget this device's token?"
        confirmLabel="Forget"
        tone="danger"
        onConfirm={() => {
          // The question closes first: the pair screen replaces the HUD.
          setAsking(false);
          onForget();
        }}
        onCancel={() => setAsking(false)}
        returnFocus={forgetRef}
        data-part="forget-device-dialog"
      />
    </>
  );
}

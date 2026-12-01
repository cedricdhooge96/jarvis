import { useEffect, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import { useUpdater, type Updater } from "../../hooks/useUpdater";
import { hasLiveAgent } from "../../model/workspace";
import { agentWindowsText, githubFact, NOT_READ_YET } from "../../model/settings/about";
import { sectionHelp, sectionLead } from "../../model/settings/sections";
import { INSTALL_DETAIL, installable, installQuestion, readLine, type UpdateLine } from "../../model/settings/update";
import type { SettingsView } from "../../model/settings/view";
import { PROTOCOL_VERSION } from "../../protocol/version";
import type { Clock } from "../../store/clock";
import { refusalText, type AboutPaths, type ShellApi } from "../../transport/shell";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { Dialog } from "../ui/Dialog";
import { FactList } from "../ui/FactList";
import { Ink } from "../ui/Ink";

export type AboutSectionProps = {
  view: SettingsView;
  /** The HUD's clock: a usage window whose reset passed reads empty. */
  clock: Clock;
  /** The desktop's shell: its updater, data folder and log. Null in a remote tab, which has none of them (Ruling RB-11). */
  shell: ShellApi | null;
};

/**
 * Settings' About (spec §6; its actions went to `QuitSection` at the user's look): what is running,
 * as facts: the engine's version, the protocol, GitHub's state, the agent's two usage windows while
 * the workspace has them, and on a desktop its Updates (phase 4: the one fact with actions, which act at
 * once) and the shell's data folder and log. A remote tab has neither (Review Focus 5): no shell,
 * no updater.
 */
export function AboutSection({ view, clock, shell }: AboutSectionProps) {
  return (
    <Dialog.Section look="page" title="About" lead={sectionLead("about")} help={sectionHelp("about")} data-part="about">
      {shell === null ? (
        <FactList look="panel" data-part="about-facts">
          <RunningFacts view={view} clock={clock} />
        </FactList>
      ) : (
        <DesktopFacts view={view} clock={clock} shell={shell} />
      )}
    </Dialog.Section>
  );
}

/** What runs, on a desktop and a remote tab alike: the engine, the protocol, GitHub and the agent's windows. */
function RunningFacts({ view, clock }: Pick<AboutSectionProps, "view" | "clock">) {
  const github = githubFact(view.github);
  return (
    <>
      <FactList.Item term="Engine" kind="code">
        {view.engineVersion === null ? NOT_READ_YET : `v${view.engineVersion}`}
      </FactList.Item>
      <FactList.Item term="Protocol" kind="code">
        {String(PROTOCOL_VERSION)}
      </FactList.Item>
      <FactList.Item term="GitHub" kind="code">
        <Ink tone={github.tone} data-tone={github.tone}>
          {github.text}
        </Ink>
      </FactList.Item>
      <AgentWindows view={view} clock={clock} />
    </>
  );
}

/**
 * A desktop's facts: what runs, its Updates and its shell's paths. Install's question sits beside the
 * list, never in a fact's value, and only while a release is installable.
 */
function DesktopFacts({ view, clock, shell }: Pick<AboutSectionProps, "view" | "clock"> & { shell: ShellApi }) {
  const updater = useUpdater(shell);
  const [asking, setAsking] = useState(false);
  const installRef = useRef<HTMLButtonElement>(null);
  const version = installable(updater.read);
  return (
    <>
      <FactList look="panel" data-part="about-facts">
        <RunningFacts view={view} clock={clock} />
        <FactList.Item term="Updates">
          <Updates
            updater={updater}
            line={readLine(updater.read, updater.installRefusal, new Date(clock.now()))}
            installRef={installRef}
            // Read at the press: an agent that lives then is asked about, nothing is sent before Yes.
            onInstall={() => (hasLiveAgent(view.items) ? setAsking(true) : updater.install())}
          />
        </FactList.Item>
        <ShellPaths shell={shell} />
      </FactList>
      {version === null ? null : (
        <ConfirmDialog
          open={asking}
          title={installQuestion(version)}
          detail={INSTALL_DETAIL}
          confirmLabel="Install"
          onConfirm={() => {
            setAsking(false);
            updater.install();
          }}
          onCancel={() => setAsking(false)}
          returnFocus={installRef}
          data-part="update-install-dialog"
        />
      )}
    </>
  );
}

type UpdatesProps = {
  updater: Updater;
  line: UpdateLine;
  installRef: RefObject<HTMLButtonElement | null>;
  onInstall(): void;
};

/** The Updates fact's value (board 7.3): its line and its one action. The release repository is public, so no token row. */
function Updates({ updater, line, installRef, onInstall }: UpdatesProps) {
  return (
    <div className="flex min-w-0 flex-col items-start gap-2">
      <Ink tone={line.tone} data-tone={line.tone} data-part="update-line">
        {line.text}
      </Ink>
      {line.action === "install" ? (
        <Button
          ref={installRef}
          variant="primary"
          data-action="update-install"
          aria-disabled={updater.installing || undefined}
          onClick={() => {
            // Installing… is aria-disabled, so a press still lands: it neither asks again nor installs twice.
            if (!updater.installing) {
              onInstall();
            }
          }}
        >
          {updater.installing ? "Installing…" : "Install"}
        </Button>
      ) : line.action === "retry" ? (
        <Button data-action="update-retry" onClick={updater.retry}>
          Retry
        </Button>
      ) : null}
    </div>
  );
}

/** The usage windows, left out while the workspace has none; the only fact that reads the clock. */
function AgentWindows({ view, clock }: Pick<AboutSectionProps, "view" | "clock">) {
  const now = useSyncExternalStore(clock.subscribe, clock.now);
  const windows = agentWindowsText(view.usage, now);
  return windows === null ? null : (
    <FactList.Item term="Agent windows" kind="code">
      {windows}
    </FactList.Item>
  );
}

type PathsRead = { state: "reading" } | { state: "read"; paths: AboutPaths } | { state: "failed"; reason: string };

/** The desktop's data folder and log, asked of the shell once the section shows: "…" until it answers. */
function ShellPaths({ shell }: { shell: ShellApi }) {
  const [read, setRead] = useState<PathsRead>({ state: "reading" });
  useEffect(() => {
    let shown = true;
    shell.about().then(
      (paths) => shown && setRead({ state: "read", paths }),
      (error: unknown) => shown && setRead({ state: "failed", reason: refusalText(error) }),
    );
    return () => {
      shown = false;
    };
  }, [shell]);
  const text = (pick: (paths: AboutPaths) => string) =>
    read.state === "reading" ? "…" : read.state === "failed" ? `could not read: ${read.reason}` : pick(read.paths);
  return (
    <>
      {/* P5-R30: the two paths take the whole row, so a name never breaks while the row has room. */}
      <FactList.Item term="Data folder" kind="path" width="row">
        {text((paths) => paths.dataDir)}
      </FactList.Item>
      <FactList.Item term="Log" kind="path" width="row">
        {text((paths) => paths.logPath)}
      </FactList.Item>
    </>
  );
}

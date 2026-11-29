import { useId, useRef, useState } from "react";
import { chipsOf, cloneFolderOf, cloneFolderWords, cloneMachines, connectRows, fromHomePath, foundRepos, NO_REPO_PICKS, picked, repoOfLink, tiedOn, withRow, type ConnectRow, type RepoPicks } from "../model/connectRepos";
import { configsOf, withSettings } from "../model/machines";
import { TRUST_SENTENCE } from "../model/setupCard";
import { repoView } from "../model/setups";
import { EMPTY_SETUP, inboxRepoSetup } from "../model/settings/setupRows";
import { READ_ONLY_LINE, tieOfTicks } from "../model/ties";
import type { HostView } from "../protocol/generated/HostView";
import type { RepoView } from "../protocol/generated/RepoView";
import { PickFromGithub } from "./PickFromGithub";
import { RepoClones } from "./RepoClones";
import { errorText, replyError, sendCommand, trySend, writeDoc, type Send } from "./send";
import { AddField } from "./ui/AddField";
import { Button } from "./ui/Button";
import { Ink } from "./ui/Ink";
import { Label } from "./ui/Label";
import { Mark } from "./ui/Mark";
import { Pane } from "./ui/Pane";
import { ReasonList } from "./ui/ReasonList";
import { ScreenHeading } from "./ui/ScreenHeading";
import { Cluster } from "./ui/Stack";
import { TextField } from "./ui/TextField";
import { TickCard } from "./ui/TickCard";
import { TickChips } from "./ui/TickChips";

/** Board 3.4's line under the found repositories. */
const TIE_LINE = "A repository can run on one machine, several, or all. With several, Jarvis takes the first free machine in your order.";

export type RepositoriesScreenProps = {
  /** The snapshot's machines: their clones (the scans'), their ticks and their clone folders. */
  hosts: readonly HostView[];
  /** The connected repositories as the engine shows them: their push right and clones (D11, D13). */
  repos: readonly RepoView[];
  /** The machine the Tie All clones a repository on that no machine holds (the engine's `firstLaunch.clonesOn`, P5-R33). */
  clonesOn: string | null;
  send: Send;
  /** The docs' time. */
  now(): number;
  onNotice(text: string | null): void;
};

/**
 * The first launch's Repositories screen (user-flow P5, board 3.4, D1, D11 to D13, P5-R11, P5-R14): "Found on your
 * machines", a row per repository the scans found (`data-repo`), each with a chip per ticked machine (`data-machine`,
 * `tie-machine`, on a ticked row only: an unticked one is "Not connected.", board 3.4); "Add another", a pasted link
 * (`repo-link`, `add-link`) or Pick from GitHub, each a ticked row; the clone folder of each machine Continue will clone
 * on (`cloneMachines`: a tied machine without the clone, or the engine's `clonesOn` for a row with no chip and no clone,
 * P5-R32, P5-R33) with Change (a `hosts.set`, at once); Skip and Continue. Nothing starts ticked (P5-R11).
 * Continue sends one `repoSetup` doc per ticked row, its Tie the machines ticked in the order ticked (none: All), then
 * `setupPassed`; a refused doc keeps the screen with the engine's reason. With no row ticked it is Skip. A repository
 * already connected shows its clones (Try again) and its push right.
 */
export function RepositoriesScreen({ hosts, repos, clonesOn, send, now, onNotice }: RepositoriesScreenProps) {
  const reqPrefix = useId();
  const sends = useRef(0);
  const [picks, setPicks] = useState<RepoPicks>(NO_REPO_PICKS);
  const [link, setLink] = useState("");
  const [linkError, setLinkError] = useState<string | null>(null);
  const [reasons, setReasons] = useState<string[]>([]);
  const [sending, setSending] = useState(false);
  const [picking, setPicking] = useState(false);
  const pickRef = useRef<HTMLButtonElement>(null);
  const rows = connectRows(foundRepos(hosts, repos), picks, repos);
  // P5-R32: a clone-folder line only for a machine Continue will clone on; it names the machine once several are ticked.
  const cloning = cloneMachines(rows, clonesOn);
  const cloneHosts = hosts.filter((host) => cloning.includes(host.name));
  const named = hosts.filter((host) => host.settings.agents).length > 1;
  const next = () => `${reqPrefix}-${(sends.current += 1)}`;

  function addLink() {
    const read = repoOfLink(link);
    if ("why" in read) {
      setLinkError(read.why);
      return;
    }
    const connected = repoView(repos, read.repo);
    if (connected !== null) {
      setLinkError(`${connected.repo} is connected already.`);
      return;
    }
    setLinkError(null);
    setLink("");
    setPicks((was) => withRow(was, rows.find((row) => row.repo.toLowerCase() === read.repo.toLowerCase())?.repo ?? read.repo));
  }

  async function finish(connect: boolean) {
    if (sending) {
      return;
    }
    setSending(true);
    const refused: string[] = [];
    for (const row of connect ? rows.filter((each) => each.ticked) : []) {
      const tie = tieOfTicks(row.machines);
      const outcome = await writeDoc(send, inboxRepoSetup(row.repo, { ...EMPTY_SETUP, ...(tie === null ? {} : { machines: tie }) }, now()));
      if (!outcome.ok) {
        refused.push(`${row.repo} not connected: ${outcome.why}`);
      }
    }
    setReasons(refused);
    // setupPassed ends the screen: it goes only once every connect went through, so no refusal is lost.
    if (refused.length === 0) {
      await sendCommand(send, "setupPassed", null, now(), onNotice);
    }
    setSending(false);
  }

  async function cloneAgain(repo: string, host: string) {
    const outcome = await trySend(send, { type: "repo.clone", req: next(), repo, host });
    onNotice(outcome.ok ? null : `Try again not sent: ${outcome.why}`);
  }

  return (
    <>
      <ScreenHeading>Which repositories should Jarvis work in?</ScreenHeading>
      <Pane aria-label="Found on your machines" data-part="found-repositories">
        <Pane.Label>Found on your machines</Pane.Label>
        {rows.length === 0 ? (
          <Pane.Note tone="muted">No clone found on your machines. Paste a link, or pick from GitHub.</Pane.Note>
        ) : (
          <ul className="m-0 list-none p-0">
            {rows.map((row) => (
              <RepoRow key={row.repo} row={row} hosts={hosts} clonesOn={clonesOn} onTick={(on) => setPicks((was) => picked(was, row.repo, on))} onTie={(machine, on) => setPicks((was) => tiedOn(was, row.repo, machine, on))} />
            ))}
          </ul>
        )}
      </Pane>
      <Pane.Note tone="muted">{TIE_LINE}</Pane.Note>
      {repos.length === 0 ? null : (
        <Pane aria-label="Connected" data-part="connected-repositories">
          <Pane.Label>Connected</Pane.Label>
          <ul className="m-0 list-none p-0">
            {repos.map((view) => (
              <ConnectedRow key={view.repo} view={view} onCloneAgain={(host) => void cloneAgain(view.repo, host)} />
            ))}
          </ul>
        </Pane>
      )}
      <Pane aria-label="Add another" data-part="add-repository">
        <Pane.Label>Add another</Pane.Label>
        <AddField
          label="Repository, issue or board link"
          placeholder="Paste a repository, issue or board link"
          value={link}
          onValueChange={setLink}
          error={linkError}
          button="Add"
          action="add-link"
          field="repo-link"
          onAdd={addLink}
        />
        <Cluster>
          <Button ref={pickRef} data-action="pick-from-github" onClick={() => setPicking(true)}>
            Pick from GitHub
          </Button>
          <Pane.Note tone="muted">the repositories you can push to</Pane.Note>
        </Cluster>
        {cloneHosts.map((host) => (
          <CloneFolder key={host.name} host={host} named={named} onSave={(folder) => saveFolder(host.name, folder)} />
        ))}
      </Pane>
      <ReasonList reasons={reasons} data-part="repositories-reasons" />
      <Pane.Actions look="step" data-part="repositories-actions">
        <Button variant="dim" data-action="skip" aria-disabled={sending || undefined} onClick={() => void finish(false)}>
          Skip
        </Button>
        <Button variant="primary" data-action="continue" aria-disabled={sending || undefined} onClick={() => void finish(true)}>
          Continue
        </Button>
      </Pane.Actions>
      <PickFromGithub
        open={picking}
        send={send}
        onPick={(chosen) => setPicks((was) => chosen.reduce((all, repo) => withRow(all, rows.find((row) => row.repo.toLowerCase() === repo.toLowerCase())?.repo ?? repo), was))}
        onClose={() => setPicking(false)}
        returnFocus={pickRef}
      />
    </>
  );

  /** A machine's clone folder, set at once (a machine's setting, spec S2): it becomes the first of its folders. */
  async function saveFolder(name: string, folder: string): Promise<boolean> {
    const host = hosts.find((each) => each.name === name);
    if (host === undefined) {
      return false;
    }
    // P5-R36: the line writes the home as `~`; a typed `~/…` is the home's (the helper takes a folder from the root only).
    const typed = fromHomePath(folder, host.probe?.home ?? null);
    const roots = [typed, ...host.settings.cloneRoots.filter((each) => each !== typed)];
    try {
      const reply = await send({ type: "hosts.set", req: next(), hosts: withSettings(configsOf(hosts), name, { cloneRoots: roots }) });
      setReasons(reply.ok ? [] : replyError(reply).split("\n"));
      return reply.ok;
    } catch (error) {
      setReasons([errorText(error)]);
      return false;
    }
  }
}

type RepoRowProps = {
  row: ConnectRow;
  hosts: readonly HostView[];
  clonesOn: string | null;
  onTick(on: boolean): void;
  onTie(machine: string, on: boolean): void;
};

/**
 * One repository of the screen: its tick, where the scans found it; once ticked a chip per ticked machine, the order and
 * the trust line; unticked, board 3.4's "Not connected." (M3: no offers for a repository the user did not pick).
 */
function RepoRow({ row, hosts, clonesOn, onTick, onTie }: RepoRowProps) {
  const tie = row.ticked ? row.machines : [];
  const paths = [...new Set(row.holders.map((holder) => holder.path))];
  const facts = paths.length === 1 ? paths[0] : row.holders.map(({ machine, path }) => `${machine}: ${path}`).join(" · ");
  const order = tie.length < 2 ? null : tie;
  return (
    <TickCard ticked={row.ticked} frame="row" data-repo={row.repo}>
      <TickCard.Head label={`Connect ${row.repo}`} checked={row.ticked} onChange={onTick} name={row.repo} {...(facts ? { facts } : {})} data-action="tick-repository" />
      {row.ticked ? (
        <TickChips
          label={`Machines for ${row.repo}`}
          action="tie-machine"
          chips={chipsOf(row.holders, hosts, tie, clonesOn).map((chip) => ({ value: chip.machine, label: chip.machine, ticked: chip.ticked, note: chip.note }))}
          onToggle={onTie}
          // Board 3.4: the order at the line's end, its names in the accent.
          end={
            order === null ? undefined : (
              <span data-part="tie-order">
                <Label>{"order: "}</Label>
                <Label tone="accent">{order.join(", ")}</Label>
              </span>
            )
          }
        />
      ) : (
        <TickCard.Note data-part="not-connected">Not connected.</TickCard.Note>
      )}
      {/* D12's sentence on each row the user ticked: the tick is the consent, Continue sends it (P5-R14). */}
      {row.ticked ? <TickCard.Note data-part="trust-line">{TRUST_SENTENCE}</TickCard.Note> : null}
    </TickCard>
  );
}

/**
 * A connected repository: a ✓ and its name, never a check box (on this screen a ticked box would read as Jarvis's own
 * tick), its push right and each clone (D11, D13). One rule per row, the row's own (M7): the pane's label says
 * CONNECTED, so the row does not say it again.
 */
function ConnectedRow({ view, onCloneAgain }: { view: RepoView; onCloneAgain(host: string): void }) {
  return (
    <TickCard ticked frame="row" data-repo={view.repo}>
      <Cluster data-part="connected-name">
        <Mark mark="ok" word="connected" />
        <span>{view.repo}</span>
      </Cluster>
      {view.access === "read" ? <Pane.Note tone="attention">{READ_ONLY_LINE}</Pane.Note> : null}
      <RepoClones clones={view.clones} onCloneAgain={onCloneAgain} />
    </TickCard>
  );
}

type CloneFolderProps = {
  host: HostView;
  /** Several machines are ticked: the line names this one. */
  named: boolean;
  onSave(folder: string): Promise<boolean>;
};

/** Board 3.4's "Not on a machine yet? Jarvis clones it into ~/Repositories." with Change, which edits that machine's first clone folder. */
function CloneFolder({ host, named, onSave }: CloneFolderProps) {
  const folder = cloneFolderWords(host);
  const [editing, setEditing] = useState<string | null>(null);
  return (
    <Cluster look="ruled" data-part="clone-folder" data-machine={host.name}>
      {editing === null ? (
        <>
          {/* P5-R36: the folder in the board's cyan mono, `~/…` inside the machine's home. */}
          <Pane.Note tone="plain">
            {"Not on a machine yet? Jarvis clones it into "}
            <Ink tone="progress" face="mono" data-part="clone-folder-path">
              {folder}
            </Ink>
            {`${named ? ` on ${host.name}` : ""}.`}
          </Pane.Note>
          <Button variant="dim" data-action="change-clone-folder" onClick={() => setEditing(cloneFolderOf(host) ?? "")}>
            Change
          </Button>
        </>
      ) : (
        <>
          <TextField look="command" label={`Clone folder on ${host.name}`} labelLook="hidden" value={editing} onChange={(event) => setEditing(event.target.value)} />
          <Button
            variant="primary"
            data-action="save-clone-folder"
            disabled={editing.trim() === ""}
            onClick={() => void onSave(editing.trim()).then((saved) => saved && setEditing(null))}
          >
            Save
          </Button>
          <Button variant="dim" onClick={() => setEditing(null)}>
            Cancel
          </Button>
        </>
      )}
    </Cluster>
  );
}

import { useId, useState } from "react";
import { routingNotes, type RepoSettingKey } from "../model/repoSettings";
import { boundsLine, type ShownSetting } from "../model/settings/rows";
import { repoKeyOf, ruleOptions, type SettingKey, type SettingValue } from "../model/settings/settings";
import { PROPOSED_LINE, REPO_PAGES, setupKeyOf, type RepoPage } from "../model/settings/setupRows";
import { repoView, type FoundClone } from "../model/setups";
import { TRUST_SENTENCE } from "../model/setupCard";
import { engineBaseline } from "../model/allowList";
import { READ_ONLY_REPO_NOTE } from "../model/role";
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import type { RepoView } from "../protocol/generated/RepoView";
import { flowScopeOf, scopeFile, scopeFlows, whatRunsLocked } from "../model/settings/flows";
import { reviewerTools } from "../model/reviewRows";
import { tierWords } from "../model/tiers";
import type { StepKey } from "../protocol/generated/StepKey";
import type { FlowId } from "../protocol/generated/FlowId";
import type { FlowView } from "../protocol/generated/FlowView";
import type { SettingsView } from "../model/settings/view";
import { FlowsTab, type FlowsTabProps } from "./settings/FlowsTab";
import type { FlowReads } from "./settings/flowReads";
import { MachinesTab } from "./settings/MachinesTab";
import { PermissionsTab } from "./settings/PermissionsTab";
import { SetupTab } from "./settings/SetupTab";
import { ShownSettingRow } from "./settings/ShownSettingRow";
import { ActionsList } from "./ui/ActionsRow";
import { Button } from "./ui/Button";
import { sectionHelp, sectionLead } from "../model/settings/sections";
import { Dialog } from "./ui/Dialog";
import { Pane } from "./ui/Pane";
import { ReasonList } from "./ui/ReasonList";
import { Segmented } from "./ui/Segmented";
import { Tabs } from "./ui/Tabs";

/** One repository's rows: its Setup rows in the tab's order, and its rules by rule. */
type RepoRows = { repo: string; setup: ShownSetting[]; rows: { rule: RepoSettingKey; shown: ShownSetting }[] };

/** The settings grouped by repository, in their order (`repoRowsOf`'s). */
function byRepository(settings: readonly ShownSetting[]): RepoRows[] {
  const repos: RepoRows[] = [];
  const of = (repo: string) => {
    const found = repos.find((each) => each.repo === repo);
    if (found) {
      return found;
    }
    const added: RepoRows = { repo, setup: [], rows: [] };
    repos.push(added);
    return added;
  };
  for (const shown of settings) {
    const named = repoKeyOf(shown.setting.key);
    const setup = setupKeyOf(shown.setting.key);
    if (named !== null) {
      of(named.repo).rows.push({ rule: named.rule, shown });
    } else if (setup !== null) {
      of(setup.repo).setup.push(shown);
    }
  }
  return repos;
}

/** A repository's tab: its name, and how many of its settings wait for Apply. */
function tabLabel({ repo, setup, rows }: RepoRows): string {
  const staged = [...setup, ...rows.map(({ shown }) => shown)].filter((shown) => shown.tone === "staged").length;
  return staged === 0 ? repo : `${repo} · ${staged} staged`;
}

export type RepositoriesSectionProps = {
  /** The Setup rows and the two model bounds of each repository of an open batch, connected or named by a doc, as their rows show them. */
  settings: readonly ShownSetting[];
  /** The provider's name for each model class (the snapshot's); null before the first snapshot. */
  classes: ClassLabels | null;
  /** The connected repositories as the engine shows them: Ask mode's baseline of each (`engineBaseline`). */
  repos: readonly RepoView[];
  /** Stages a setting's value, or none (Use default, Reset); the Apply bar sends the repository's docs. */
  onStage(key: SettingKey, value: SettingValue): void;
  /** The repository whose tab shows: the dialog's (a tab picked, or a Changed or Search link to one of its settings); the first when null or gone. */
  chosen: string | null;
  /** A tab picked. */
  onChoose(repo: string): void;
  /** The repository's page that shows (Setup or Models): the dialog's, so a link or a setup card's Edit opens it. */
  page: RepoPage;
  onPage(page: RepoPage): void;
  /** The repositories whose Setup waits for the user's word (a proposal): their Setup tab says what Apply does. */
  proposed: ReadonlySet<string>;
  /** The clones of repositories not connected yet, which "+ Connect a repository" lists. */
  clones: readonly FoundClone[];
  /** Set up: connects a found clone's repository at once (an empty `repoSetup` doc). */
  onConnect(repo: string): void;
  /** Try again of a repository's failed clone on a machine (`repo.clone`, an action: at once, desktop only). */
  onCloneAgain(repo: string, host: string): void;
  /** What the Flows tab reads: each repository's flows, My defaults, the hosts (the reviewer CLIs they found). */
  view: Pick<SettingsView, "flows" | "myDefaults" | "hosts" | "role" | "inbox" | "gateway">;
  /** The Flows tab's flow and step: the dialog's, so the Models tab's "Set in Rate and ask" opens step 2. */
  flow: FlowId | null;
  onFlow(flow: FlowId): void;
  step: StepKey | null;
  onStep(step: StepKey | null): void;
  /** + New flow: a copy of `from` named `name` in `repo`, sent at once (D24). */
  onNewFlow(repo: string, from: FlowView, name: string): void;
  /** Delete flow: the user flow out of `repo`, sent at once (Ruling R5). */
  onDeleteFlow(repo: string, flow: FlowView): void;
  /** Reads a full prompt for its editor (`prompt.get`). */
  readPrompt: FlowsTabProps["readPrompt"];
  /** A repository's flow reads (`flow.preview`, `flows.compare`, `flows.history`, `flows.export`), for its tools row. */
  readFlows(repo: string): FlowReads;
};

/**
 * Settings' Repositories section (U14, spec §6 and §7; boards 3.11 and P1-T-B, Decision D2): a tab per repository
 * (`data-repo-tab`) and "+ Connect a repository", which lists the found clones that are not connected, each with
 * Set up (an action: it acts at once). The chosen repository's page has board 3.11's five tabs. Machines holds the Tie
 * (`MachinesTab`, user-flow P5 Task 9: All, or an order, waiting for Apply) and the repository's clones. Setup holds a row per Setup row but two (`SetupTab`), and a link to Flows; Flows the flow builder of board
 * 3.6 (`FlowsTab`, user-flow P4 Task 13: the step-shaped rows, the five rules and the rater's model and access live
 * there now); Permissions the mode and the allow list (`PermissionsTab`, an entry My defaults' list holds reading MY
 * DEFAULT, D16); Models the Workers' floor and ceiling, each a model and an effort in the provider's words, MY DEFAULT
 * where My defaults sets one, and the rater's model read only with "Set in Rate and ask" (D20). A floor above the ceiling
 * is named under them. The pages stay mounted, the ones not shown hidden, so a switch of tab keeps what each page holds
 * (a list's added field). A change is staged: the Apply bar sends one `repoSettings`, one `repoSetup` and one `flows`
 * doc per repository, each its whole layer. A remote tab sees the command rows read only, and the bounds only at or below
 * what holds (`Setting.offer`).
 */
export function RepositoriesSection({ settings, classes, repos: views, onStage, chosen, onChoose, page, onPage, proposed, clones, onConnect, onCloneAgain, view, flow, onFlow, step, onStep, onNewFlow, onDeleteFlow, readPrompt, readFlows }: RepositoriesSectionProps) {
  const repos = byRepository(settings);
  const current = repos.find((each) => each.repo === chosen) ?? repos[0];
  const reasons = repos.flatMap(({ setup, rows }) => [...setup, ...rows.map(({ shown }) => shown)].flatMap((shown) => (shown.refusal === null ? [] : [shown.refusal])));
  const bounds = current === undefined ? null : boundsLine(settings, current.repo, classes);
  const [connecting, setConnecting] = useState(false);
  const listId = useId();

  return (
    <Dialog.Section look="page" title="Repositories" lead={sectionLead("repositories")} help={sectionHelp("repositories")} data-part="repositories">
      {/* The repositories' tabs, and "+ Connect a repository" at the line's end (board 3.11), under them on a short line. */}
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
        {current === undefined ? null : (
          <Tabs
            label="Repositories"
            value={current.repo}
            options={repos.map((each) => ({ value: each.repo, label: tabLabel(each), "data-repo-tab": each.repo }))}
            onValueChange={onChoose}
          />
        )}
        <Button data-action="connect-repository" aria-expanded={connecting} aria-controls={listId} onClick={() => setConnecting((open) => !open)}>
          + Connect a repository
        </Button>
      </div>
      {connecting ? <ConnectList id={listId} clones={clones} onConnect={onConnect} /> : null}
      {current === undefined ? (
        <Dialog.Note>No repository yet: a batch's repositories and the ones you connect show here.</Dialog.Note>
      ) : (
        <div role="tabpanel" aria-label={current.repo} data-repo={current.repo} className="flex min-w-0 flex-col gap-4">
          <Tabs
            label={`${current.repo}'s pages`}
            value={page}
            options={REPO_PAGES.map(({ page: each, label, later }) => ({ value: each, label, later, "data-repo-page-tab": each }))}
            flow="wrap"
            data-part="repo-page-tabs"
            onValueChange={onPage}
          />
          <div role="tabpanel" aria-label="Setup" data-repo-page="setup" hidden={page !== "setup"} className="min-w-0">
            <SetupTab rows={current.setup} onStage={onStage} note={proposed.has(current.repo) ? PROPOSED_LINE : null} onOpenFlows={() => onPage("flows")} />
          </div>
          <div role="tabpanel" aria-label="Machines" data-repo-page="machines" hidden={page !== "machines"} className="min-w-0">
            <MachinesTab
              repo={current.repo}
              shown={current.setup.find((shown) => setupKeyOf(shown.setting.key)?.row === "machines")}
              hosts={view.hosts}
              view={repoView(views, current.repo)}
              onStage={onStage}
              // Try again changes a machine (D11): the desktop's only.
              onCloneAgain={view.role === "remote" ? null : (host) => onCloneAgain(current.repo, host)}
            />
          </div>
          <div role="tabpanel" aria-label="Flows" data-repo-page="flows" hidden={page !== "flows"} className="min-w-0">
            <FlowsTab
              // A tool's page and its answer are its repository's (a Save's above all): another repository opens afresh.
              key={current.repo}
              scope={current.repo}
              flows={scopeFlows(view, current.repo)}
              settings={settings.filter((shown) => flowScopeOf(shown.setting.key) === current.repo)}
              flow={flow}
              onFlow={onFlow}
              step={step}
              onStep={onStep}
              classes={classes}
              tools={reviewerTools(view.hosts)}
              workspace={workspaceOf(views, current.repo)}
              onOpenSetup={() => onPage("setup")}
              onStage={onStage}
              // A new flow changes what runs (D17): the desktop's only.
              onNewFlow={view.role === "remote" ? null : (from, name) => onNewFlow(current.repo, from, name)}
              // Deleting a flow changes what runs (D17): the desktop's only.
              onDeleteFlow={view.role === "remote" ? null : (gone) => onDeleteFlow(current.repo, gone)}
              remote={view.role === "remote"}
              whatRunsLocked={whatRunsLocked(view, current.repo)}
              readPrompt={readPrompt}
              flowTools={{ reads: readFlows(current.repo), inbox: view.inbox, file: scopeFile(view, current.repo) }}
            />
          </div>
          <div role="tabpanel" aria-label="Permissions" data-repo-page="permissions" hidden={page !== "permissions"} className="min-w-0">
            <PermissionsTab repo={current.repo} rows={current.setup} baseline={engineBaseline(repoView(views, current.repo))} mine={view.myDefaults?.allowList.value ?? []} onStage={onStage} />
          </div>
          <div role="tabpanel" aria-label="Models" data-repo-page="models" hidden={page !== "models"} className="min-w-0">
            {current.rows.map(({ rule, shown }) => (
              <RuleRow key={rule} rule={rule} shown={shown} classes={classes} onStage={onStage} />
            ))}
            <RaterLine
              flows={scopeFlows(view, current.repo)}
              classes={classes}
              onOpen={() => {
                onFlow("feature");
                onStep("rate");
                onPage("flows");
              }}
            />
            {bounds === null ? null : (
              // Staged, it is the refusal that holds the Apply back (spec §8.5); held in the store, the engine starts at the ceiling.
              <Pane.Note tone={bounds.refused ? "danger" : "attention"} role="status" data-part="bounds" data-refused={bounds.refused}>
                {bounds.text}
              </Pane.Note>
            )}
          </div>
        </div>
      )}
      <ReasonList reasons={reasons} data-part="repo-reasons" />
      {current === undefined ? null : <Dialog.Note>A change applies at the next poll.</Dialog.Note>}
    </Dialog.Section>
  );
}

/** Step 6's facts: the Setup's install and files to copy (D2); none for a repository the engine does not show. */
function workspaceOf(views: readonly RepoView[], repo: string): { install: string | null; filesToCopy: readonly string[] } | null {
  const setup = repoView(views, repo)?.setup;
  return setup === undefined ? { install: null, filesToCopy: [] } : { install: setup.install.value, filesToCopy: setup.filesToCopy.value };
}

/**
 * The Models tab's rater line (D20, board 3.12): the model a rating runs on, read only, from step 2, which owns it, and
 * "Set in Rate and ask", which opens step 2's panel.
 */
function RaterLine({ flows, classes, onOpen }: { flows: readonly FlowView[]; classes: ClassLabels | null; onOpen(): void }) {
  const options = flows.find((each) => each.id === "feature")?.steps.find((step) => step.key === "rate")?.settings.options;
  if (options?.kind !== "rate") {
    return null;
  }
  return (
    <Pane.Note tone="plain" data-part="rater-model">
      {`Model for rating: ${tierWords(`${options.model.class}/${options.model.effort}`, classes)}. `}
      <Button variant="link" data-action="open-rate" onClick={onOpen}>
        Set in Rate and ask
      </Button>
    </Pane.Note>
  );
}

/**
 * The found clones that are not connected, each with Set up, which acts at once: an empty `repoSetup` doc connects
 * its repository, and Jarvis reads its Setup (Ruling R15). Connecting is the consent to run agents in that folder.
 */
function ConnectList({ id, clones, onConnect }: { id: string; clones: readonly FoundClone[]; onConnect(repo: string): void }) {
  return (
    <div id={id} data-part="connect-list">
      {clones.length === 0 ? (
        <Dialog.Note>No clone of a repository that is not connected. The hosts' clone folders are in Settings › Machines.</Dialog.Note>
      ) : (
        <ActionsList>
          {clones.map((clone) => (
            <ActionsList.Item key={clone.repo} title={clone.repo} detail={`${clone.where}: ${clone.path}. ${TRUST_SENTENCE}`} data-clone={clone.repo}>
              <Button aria-label={`Set up ${clone.repo}`} data-action="set-up-repository" onClick={() => onConnect(clone.repo)}>
                Set up
              </Button>
            </ActionsList.Item>
          ))}
        </ActionsList>
      )}
    </div>
  );
}

type RuleRowProps = {
  rule: RepoSettingKey;
  shown: ShownSetting;
  classes: ClassLabels | null;
  onStage: RepositoriesSectionProps["onStage"];
};

/**
 * One setting: its options (what the role may stage, `Setting.offer`), its source, Use default
 * where it does not follow the default and the role may, and its notes. A setting the role may not
 * change at all shows its value as words, read only.
 */
function RuleRow({ rule, shown, classes, onStage }: RuleRowProps) {
  const { setting } = shown;
  const offered = setting.offer?.values;
  const readOnly = offered !== undefined && offered.length === 0;
  const notes = routingNotes(rule, shown.value, classes);
  const mayUseDefault = !shown.followsDefault && !readOnly && (setting.offer?.useDefault ?? true);
  const hint =
    notes.length === 0 ? undefined : (
      <>
        {notes.map((note) => (
          <p key={note}>{note}</p>
        ))}
      </>
    );
  return (
    <ShownSettingRow
      shown={shown}
      sourceOf={rule}
      place="under"
      hint={hint}
      {...(readOnly ? { note: READ_ONLY_REPO_NOTE } : {})}
      {...(mayUseDefault ? { onUseDefault: () => onStage(setting.key, null) } : {})}
    >
      {readOnly ? (
        <span data-part="read-only-value">{setting.show(shown.value)}</span>
      ) : (
        <Segmented
          label={setting.label}
          labelLook="hidden"
          tone={shown.tone === "staged" ? "staged" : "live"}
          value={String(shown.value)}
          options={ruleOptions(rule, classes, offered)}
          data-setting={rule}
          onValueChange={(value) => onStage(setting.key, value)}
        />
      )}
    </ShownSettingRow>
  );
}

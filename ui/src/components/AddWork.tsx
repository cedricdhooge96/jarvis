import { useEffect, useId, useRef, useState, type FormEvent, type RefObject } from "react";
import { useAttach } from "../hooks/useAttach";
import { useSendLock } from "../hooks/useSendLock";
import { AFTER_RATING_KEY, afterRatingOf, linesNotSent, refsToAdd, understoodRows, type AfterRating, type UnderstoodFacts } from "../model/addWork";
import { FEATURE, flowChoices, type FlowChoice } from "../model/flowChoice";
import { inboxAddWork, inboxRequest } from "../model/inboxDocs";
import { EMPTY_SETUP, inboxRepoSetup } from "../model/settings/setupRows";
import type { Attachment } from "../protocol/generated/Attachment";
import type { FlowId } from "../protocol/generated/FlowId";
import type { IssueRow } from "../protocol/generated/IssueRow";
import { readStored, writeStored } from "../store/stored";
import { issueListOf } from "../transport/transport";
import { Attach } from "./Attach";
import { errorText, replyError, sendDoc, type Send } from "./send";
import { Button } from "./ui/Button";
import { ChipSelect } from "./ui/ChipSelect";
import { Dialog } from "./ui/Dialog";
import { Label } from "./ui/Label";
import { Segmented } from "./ui/Segmented";
import { Select } from "./ui/Select";
import { Cluster, Stack } from "./ui/Stack";
import { Tabs, type TabOption } from "./ui/Tabs";
import { TextArea } from "./ui/TextArea";
import { TextField } from "./ui/TextField";
import { TickList } from "./ui/TickList";
import { ToggleChips } from "./ui/ToggleChips";
import { WorkRow } from "./ui/WorkRow";

/** The dialog's one send: a second submit in the same tick, before the locked render, writes nothing. */
const ADDING = "add";

type Tab = "links" | "pick" | "describe";

const TABS: readonly TabOption<Tab>[] = [
  { value: "links", label: "Paste links" },
  { value: "pick", label: "Pick issues" },
  { value: "describe", label: "Describe" },
];

const AFTER_RATING_OPTIONS = [
  { value: "start", label: "Start after rating" },
  { value: "hold", label: "Hold for my Yes" },
] as const;

/** Board 4.1's line under the rows: what happens after the Add. */
const RATED_NEXT = "Each Item is rated next. Nothing starts without your Yes.";

const MINE = "mine";

export type AddWorkProps = {
  open: boolean;
  onClose(): void;
  /** The control that opened it (the header's + Add work or the hive's + ADD), which takes the focus back on close. */
  returnFocus: RefObject<HTMLElement | null>;
  send: Send;
  /** The clock the docs are stamped by. */
  now(): number;
  /** Describe's words typed so far, held above the dialog so they outlive a close and an engine restart. */
  draft: string;
  onDraft(text: string): void;
  /** The connected repositories and the board's Items: what the pasted links are read against. */
  facts: UnderstoodFacts;
  /** Shows a failed write in the banner, or clears it with null. */
  onNotice(text: string | null): void;
  /** The work went through: the HUD says so. */
  onSent(): void;
};

/**
 * Add work (board 4.1, spec §5.4): three ways in. Paste links reads each line as an issue (`understoodRows`) and
 * offers Connect for a repository that is not connected; Pick issues lists a connected repository's open issues
 * (`issues.list`, D13) to tick; both send one `addWork` doc. Each pasted row has its flow chip with ▾ (the repository's
 * flows, `flowChoice.ts`); only a chip the user changed goes in the doc's `flows`, so the others keep the engine's proposal. Describe sends a `request` doc of the words for one
 * repository, with the paperclip's files; Jarvis drafts an issue from it (board 4.2, D12). After an Add of links, the
 * lines it did not send stay in the field and the dialog stays open. A tick in Pick issues goes with a Find, a filter,
 * another repository or tab, or a close, and only a ticked row that shows is sent. The switch "Start after
 * rating" / "Hold for my Yes" goes with each doc and is remembered (`AFTER_RATING_KEY`). A failed write says why in the
 * dialog and the banner and keeps what was typed; a sent one clears it and closes the dialog.
 */
export function AddWork({ open, onClose, returnFocus, send, now, draft, onDraft, facts, onNotice, onSent }: AddWorkProps) {
  const [tab, setTab] = useState<Tab>("links");
  const [links, setLinks] = useState("");
  // The field's newest text, for the end of an Add that was on its way while the user typed.
  const linksNow = useRef("");
  const changeLinks = (text: string) => {
    linksNow.current = text;
    setLinks(text);
  };
  const [afterRating, setAfterRating] = useState<AfterRating>(() => afterRatingOf(readStored(AFTER_RATING_KEY)));
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set());
  // The issues Pick issues' last answer lists: a tick counts and goes only while its row shows.
  const [listed, setListed] = useState<ReadonlySet<string>>(() => new Set());
  const [pickRepo, setPickRepo] = useState<string | null>(null);
  const [describeRepo, setDescribeRepo] = useState<string | null>(null);
  // The flow chips the user touched, by ref (Paste links), and Describe's flow once touched: each goes on the wire, Feature
  // too (M-3); an untouched one keeps the engine's proposal and the label rules.
  const [flowPicks, setFlowPicks] = useState<ReadonlyMap<string, FlowId>>(() => new Map());
  const [describeFlow, setDescribeFlow] = useState<FlowId | null>(null);
  // The dialog's one error line shows the last failure: a pick of files, an upload or a write.
  const attach = useAttach("add");
  const lock = useSendLock();
  const rows = understoodRows(links, facts);
  const { repos } = facts;
  const pickOn = pickRepo !== null && repos.includes(pickRepo) ? pickRepo : (repos[0] ?? null);
  const describeOn = describeRepo !== null && repos.includes(describeRepo) ? describeRepo : (repos[0] ?? null);
  const refs = tab === "links" ? refsToAdd(rows) : tab === "pick" ? [...picked].filter((ref) => listed.has(ref)) : [];
  const flows = facts.flows ?? {};
  // What a row's chip shows unpicked: its Item's flow when the board holds it, else Feature (proposed).
  const proposedFlow = (ref: string) => {
    const row = rows.find((each) => each.kind === "issue" && each.ref === ref);
    return (row?.kind === "issue" ? row.flow : undefined) ?? FEATURE;
  };
  const hold = afterRating === "hold";

  function chooseAfterRating(next: AfterRating) {
    setAfterRating(next);
    writeStored(AFTER_RATING_KEY, next);
  }

  /** Writes `doc`; a refusal shows in the dialog's error line and the banner. Resolves whether it went through. */
  function write(doc: Parameters<typeof sendDoc>[1], what: string): Promise<boolean> {
    return sendDoc(send, doc, what, (notice) => (notice === null ? onNotice(null) : attach.showError(notice)));
  }

  async function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    // Enter in Pick issues' fields finds; only the Add button adds there.
    const submitter = (event.nativeEvent as SubmitEvent).submitter;
    if (tab === "pick" && submitter?.dataset["action"] === "find-issues") {
      return;
    }
    if (tab === "describe") {
      await addWords();
      return;
    }
    if (refs.length === 0 || !lock.start(ADDING)) {
      return;
    }
    const sent = await write(inboxAddWork({ refs, hold, flows: tab === "links" ? Object.fromEntries(flowPicks) : {}, now: now() }), "Add work");
    lock.finish(ADDING);
    if (!sent) {
      return;
    }
    onSent();
    if (tab === "links") {
      // The lines Add did not send stay, and the dialog with them: a repository to connect, a line to correct.
      // The field as it is now, not as it was at the press: text typed while the Add was on its way stays.
      const rest = linesNotSent(linksNow.current, refs, facts);
      changeLinks(rest);
      if (rest !== "") {
        return;
      }
    }
    close();
  }

  /** Closes the dialog; a tick never waits for the next open, whose list is read again. */
  function close() {
    setPicked(new Set());
    setFlowPicks(new Map());
    onClose();
  }

  /** Another tab: Pick issues' ticks go, as its list does. */
  function chooseTab(next: Tab) {
    setPicked(new Set());
    setTab(next);
  }

  async function addWords() {
    const text = draft.trim();
    if (!text || !lock.start(ADDING)) {
      return;
    }
    // The files go up first; a failed upload writes nothing.
    const attachments: Attachment[] | null = await attach.upload();
    const flow = describeFlow ?? undefined;
    const sent = attachments !== null && (await write(inboxRequest({ text, attachments, repo: describeOn, hold, ...(flow === undefined ? {} : { flow }), now: now() }), "Request"));
    lock.finish(ADDING);
    if (sent) {
      onDraft("");
      setDescribeFlow(null);
      attach.clear();
      close();
      onSent();
    }
  }

  /** Connect: an empty `repoSetup` doc connects the repository, as Settings' Set up does; Jarvis reads its Setup. */
  async function connect(repo: string) {
    const key = `connect-${repo}`;
    if (!lock.start(key)) {
      return;
    }
    await write(inboxRepoSetup(repo, EMPTY_SETUP, now()), "Connect");
    lock.finish(key);
  }

  const counted = tab === "describe" ? null : refs.length;
  return (
    <Dialog open={open} onClose={close} returnFocus={returnFocus} size="wide" data-part="add-dialog">
      <Dialog.Form data-action="add-work" onSubmit={(event) => void add(event)}>
        <Dialog.Title tone="accent" onClose={close}>
          Add work
        </Dialog.Title>
        <Tabs<Tab> label="Ways to add work" look="line" value={tab} options={TABS} onValueChange={chooseTab} data-part="add-tabs" />
        <Stack gap="loose" role="tabpanel" aria-label={TABS.find((each) => each.value === tab)?.label}>
          {tab === "links" ? (
            <>
              <TextArea
                label="Links or references, one per line"
                look="lines"
                name="links"
                data-part="add-links"
                rows={3}
                value={links}
                onChange={(event) => changeLinks(event.target.value)}
              />
              {rows.length > 0 ? (
                <WorkRow.List label="Jarvis understood" data-part="add-understood">
                  {rows.map((row) =>
                    row.kind === "issue" ? (
                      <WorkRow key={row.ref} mark="ok" data-ref={row.ref}>
                        <WorkRow.Name>#{row.number}</WorkRow.Name>
                        <WorkRow.Text>{row.title}</WorkRow.Text>
                        <WorkRow.Tag>{row.repo}</WorkRow.Tag>
                        <WorkRow.Caption>flow</WorkRow.Caption>
                        <FlowChip
                          label={`Flow for #${row.number}`}
                          choices={flowChoices(flows, row.repo)}
                          value={flowPicks.get(row.ref) ?? proposedFlow(row.ref)}
                          onPick={(flow) => setFlowPicks((before) => new Map(before).set(row.ref, flow))}
                        />
                        {/* Why it has its flow, in one word (Ruling R48): a pick in this dialog is the user's. */}
                        <WorkRow.Note>{(flowPicks.get(row.ref) ?? proposedFlow(row.ref)) === proposedFlow(row.ref) ? row.why : "your pick"}</WorkRow.Note>
                      </WorkRow>
                    ) : row.kind === "connect" ? (
                      <WorkRow key={row.ref} mark="ask" data-ref={row.ref}>
                        <WorkRow.Text>Connect {row.repo}?</WorkRow.Text>
                        <Button aria-label={`Connect ${row.repo}`} data-action="connect-repository" disabled={lock.has(`connect-${row.repo}`)} onClick={() => void connect(row.repo)}>
                          Connect
                        </Button>
                      </WorkRow>
                    ) : (
                      <WorkRow key={`unread:${row.text}`} mark="bad">
                        <WorkRow.Text>Not an issue link: {row.text}</WorkRow.Text>
                      </WorkRow>
                    ),
                  )}
                </WorkRow.List>
              ) : null}
              <Dialog.Note>{RATED_NEXT}</Dialog.Note>
            </>
          ) : tab === "pick" ? (
            // Mounted only while open: each open reads the issues again, so one just added does not show as open.
            open && <PickIssues
              send={send}
              repos={repos}
              repo={pickOn}
              onRepo={(repo) => {
                setPickRepo(repo);
                setPicked(new Set());
              }}
              picked={picked}
              onPicked={setPicked}
              onListed={setListed}
            />
          ) : (
            <Describe
              draft={draft}
              onDraft={onDraft}
              attach={attach}
              repos={repos}
              repo={describeOn}
              onRepo={setDescribeRepo}
              flows={flowChoices(flows, describeOn)}
              flow={describeFlow ?? FEATURE}
              onFlow={setDescribeFlow}
            />
          )}
        </Stack>
        <Dialog.Error data-part="add-error">{attach.error}</Dialog.Error>
        <Dialog.Actions
          lead={<Segmented label="After rating" labelLook="hidden" look="joined" value={afterRating} options={AFTER_RATING_OPTIONS} onValueChange={chooseAfterRating} data-part="after-rating" />}
        >
          <Button variant="dim" data-action="close-dialog" data-dialog="add-dialog" onClick={close}>
            Cancel
          </Button>
          <Button
            variant="primary"
            type="submit"
            data-part="add-submit"
            disabled={lock.has(ADDING) || counted === 0}
          >
            {counted === null || counted === 0 ? "Add" : `Add ${counted}`}
          </Button>
        </Dialog.Actions>
      </Dialog.Form>
    </Dialog>
  );
}

type IssuesShown = { state: "reading" } | { state: "listed"; issues: IssueRow[]; more: boolean } | { state: "refused"; why: string };

type Filters = { search: string; label: string; milestone: string };

type PickIssuesProps = {
  send: Send;
  repos: readonly string[];
  /** The repository listed; null when none is connected. */
  repo: string | null;
  onRepo(repo: string): void;
  /** The ticked issues, by ref. */
  picked: ReadonlySet<string>;
  onPicked(picked: ReadonlySet<string>): void;
  /** Each answer: the refs its list shows (none when refused). */
  onListed(refs: ReadonlySet<string>): void;
};

/** A field's text, or null when it holds only blanks: `issues.list` reads null as "any". */
function filterOf(text: string): string | null {
  return text.trim() === "" ? null : text.trim();
}

/**
 * Pick issues (board 4.1, D13): a connected repository's open issues to tick, the user's own first ("Assigned to me"
 * on). The repository and Assigned to me list at once; the search, the label and the milestone on Find (Enter in a
 * field), so typing reads GitHub only once. A reply that is not the newest request's is dropped.
 */
function PickIssues({ send, repos, repo, onRepo, picked, onPicked, onListed }: PickIssuesProps) {
  const [mine, setMine] = useState(true);
  const [typed, setTyped] = useState<Filters>({ search: "", label: "", milestone: "" });
  const [applied, setApplied] = useState<Filters & { round: number }>({ search: "", label: "", milestone: "", round: 0 });
  // The last answer, with the request it answers (`asking`): while the newest request has none, the list is being read.
  const asking = `${repo ?? ""}\n${String(mine)}\n${applied.round}`;
  const [answered, setAnswered] = useState<{ asking: string; shown: IssuesShown } | null>(null);
  const asked = useRef(0);
  const statusId = useId();

  useEffect(() => {
    if (repo === null) {
      return;
    }
    asked.current += 1;
    const round = asked.current;
    const show = (shown: IssuesShown) => {
      if (round === asked.current) {
        setAnswered({ asking, shown });
        onListed(new Set(shown.state === "listed" ? shown.issues.map((issue) => issue.ref) : []));
      }
    };
    send({
      type: "issues.list",
      req: `issues-${round}`,
      repo,
      search: filterOf(applied.search),
      assignedToMe: mine,
      label: filterOf(applied.label),
      milestone: filterOf(applied.milestone),
    }).then(
      (reply) => {
        if (!reply.ok) {
          show({ state: "refused", why: replyError(reply) });
          return;
        }
        try {
          show({ state: "listed", ...issueListOf(reply.result) });
        } catch (error) {
          show({ state: "refused", why: errorText(error) });
        }
      },
      (error: unknown) => show({ state: "refused", why: errorText(error) }),
    );
  }, [send, repo, mine, applied, asking, onListed]);
  const shown: IssuesShown = answered?.asking === asking ? answered.shown : { state: "reading" };

  if (repo === null) {
    return <Dialog.Note>No repository is connected yet. Paste an issue link to connect its repository.</Dialog.Note>;
  }
  const field = (key: keyof Filters, label: string) => (
    <Stack gap="tight">
      {/* A label and a milestone are names GitHub matches as typed (issue #11); the search is prose. */}
      <TextField label={label} name={key} typing={key === "search" ? "prose" : "verbatim"} value={typed[key]} onChange={(event) => setTyped({ ...typed, [key]: event.target.value })} />
    </Stack>
  );
  return (
    <>
      <Select label="Repository" value={repo} options={repos.map((each) => ({ value: each, label: each }))} onValueChange={onRepo} data-part="pick-repo" />
      {field("search", "Search")}
      <ToggleChips label="Show" options={[{ value: MINE, label: "Assigned to me" }]} values={mine ? [MINE] : []} onToggle={(_, on) => {
          onPicked(new Set());
          setMine(on);
        }}
      />
      <Cluster>
        {field("label", "Label")}
        {field("milestone", "Milestone")}
      </Cluster>
      <Cluster>
        <Button type="submit" data-action="find-issues" onClick={() => {
            onPicked(new Set());
            setApplied({ ...typed, round: applied.round + 1 });
          }}
        >
          Find
        </Button>
      </Cluster>
      <Label as="p" id={statusId}>
        Open issues
      </Label>
      {shown.state === "reading" ? (
        <Dialog.Note>Jarvis reads the open issues…</Dialog.Note>
      ) : shown.state === "refused" ? (
        <Dialog.Note>Issues not listed: {shown.why}</Dialog.Note>
      ) : shown.issues.length === 0 ? (
        <Dialog.Note>No open issue matches.</Dialog.Note>
      ) : null}
      {shown.state === "listed" && shown.issues.length > 0 ? (
        <TickList
          label="Open issues"
          data-part="pick-issues"
          items={shown.issues.map((issue) => ({ value: issue.ref, label: `#${issue.ref.split("#")[1] ?? ""} ${issue.title}` }))}
          values={picked}
          onToggle={(ref, ticked) => {
            const next = new Set(picked);
            if (ticked) {
              next.add(ref);
            } else {
              next.delete(ref);
            }
            onPicked(next);
          }}
        />
      ) : null}
      {shown.state === "listed" && shown.more ? <Dialog.Note>More issues match than the 50 shown. Narrow the search.</Dialog.Note> : null}
      <Dialog.Note>{RATED_NEXT}</Dialog.Note>
    </>
  );
}

type DescribeProps = {
  draft: string;
  onDraft(text: string): void;
  attach: ReturnType<typeof useAttach>;
  repos: readonly string[];
  /** The repository the words are for; null when none is connected (Jarvis then asks which). */
  repo: string | null;
  onRepo(repo: string): void;
  /** The repository's flows: Feature, Quick fix, Quick task, Research, Brainstorm and its own. */
  flows: readonly FlowChoice[];
  flow: FlowId;
  onFlow(flow: FlowId): void;
};

/**
 * One row's flow chip with ▾ (boards 4.1 and 4.4, P3's D11 lifted): the repository's flows, the row's own picked.
 */
function FlowChip({ label, choices, value, onPick }: { label: string; choices: readonly FlowChoice[]; value: FlowId; onPick(flow: FlowId): void }) {
  // A flow the repository no longer lists (a deleted user flow) stays shown, by its id, until the user picks another.
  const options = choices.some((choice) => choice.value === value) ? choices : [{ value, label: value }, ...choices];
  return <ChipSelect aria-label={label} tone="accent" data-part="flow-chip" value={value} options={options} onValueChange={onPick} />;
}

/**
 * Describe (board 4.1): the words, the paperclip's files, the repository, and the flow: a row of the repository's flows,
 * Feature first; left untouched it sends none (the engine proposes one), a pick sends it, Feature too.
 */
function Describe({ draft, onDraft, attach, repos, repo, onRepo, flows, flow, onFlow }: DescribeProps) {
  const helpId = useId();
  const attachHelpId = useId();
  return (
    <>
      <TextArea
        label="Describe the work"
        labelLook="hidden"
        look="field"
        typing="prose"
        name="text"
        data-part="add-text"
        rows={4}
        placeholder="Describe the work: which repository, what to change, and why"
        aria-describedby={helpId}
        value={draft}
        onChange={(event) => onDraft(event.target.value)}
        box={{ "data-attach-scope": attach.scope, ...attach.dropProps, ...attach.pasteProps }}
      >
        <TextArea.Adornment>
          <Attach.Clip attach={attach} helpId={attachHelpId} data-part="add-attach" inputPart="file-input-add" />
        </TextArea.Adornment>
      </TextArea>
      <Attach.Help id={attachHelpId} />
      {attach.pending.length > 0 ? (
        <div data-part="add-chips">
          <Attach.Chips attach={attach} />
        </div>
      ) : null}
      {repo !== null ? <Select label="Repository" value={repo} options={repos.map((each) => ({ value: each, label: each }))} onValueChange={onRepo} data-part="describe-repo" /> : null}
      <Segmented label="Flow" look="joined" value={flows.some((each) => each.value === flow) ? flow : FEATURE} options={flows} onValueChange={onFlow} data-part="describe-flow" />
      <Dialog.Note id={helpId}>Jarvis drafts an issue from your words. You check the draft before Jarvis creates it.</Dialog.Note>
    </>
  );
}

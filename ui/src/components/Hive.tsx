import { Fragment, memo, useEffect, useId, useRef, useState, type CSSProperties, type Ref, type RefObject } from "react";
import type { ItemId } from "../protocol/generated/ItemId";
import { wordLines } from "../model/cell";
import {
  customProperties,
  hiveColumnsWithin,
  hiveLayout,
  type CustomProperties,
  type EpicKey,
  type FoldedWord,
  type GeometryView,
  type Slot,
} from "../model/geometry";
import { cellName, showsPrRing, type Hex } from "../model/hex";
import type { ViewModel } from "../model/hud";
import { requestCell } from "../model/request";
import { groupHive, territoryWords } from "../model/territory";
import type { StoredRequest } from "../model/types";
import { GateRing } from "./GateRing";
import { UsageLine } from "./UsageLine";
import { HeadToggle } from "./ui/HeadToggle";
import { HexCell } from "./ui/HexCell";
import { Label } from "./ui/Label";
import { Pressable } from "./ui/Pressable";
import { ScrollArea } from "./ui/ScrollArea";
import { Territory } from "./ui/Territory";
import { readStored, writeStored } from "../store/stored";
import { NARROW_ONLY, WIDE_ONLY, WIDE_QUERY } from "./ui/shown";

/** A fold's ring while it is open: on the fold's own cell only, so the cells it shows keep their state's ring (board 0.1). */
const FOLD_GROUPS = { TODO: "todo-fold", MERGED: "merged-fold" } as const satisfies Record<FoldedWord, string>;

/** No phone fold open: the hive's first state. */
const ALL_SHUT: ReadonlySet<FoldedWord> = new Set();

/** No territory fold opened or shut by the viewer: each follows its children (open while one needs the user). */
const NO_TOGGLES: ReadonlyMap<EpicKey, boolean> = new Map();

/** Whether a hive entry is a territory's (`epic:<id>`), not a fold's word. */
function isEpicKey(entry: FoldedWord | EpicKey): entry is EpicKey {
  return entry.startsWith("epic:");
}

/** Where a phone keeps its viewer's fold of the hive (board 7.6): `"true"` while open; folded by default. */
export const HIVE_OPEN_KEY = "jarvisHud.hiveOpen";

/** How many cells a phone's folded hive peeks at (board 7.6): the most urgent, in the view model's order. */
const PEEK = 6;

/** The big-screen query. */
const BIG_QUERY = "(min-width: 2200px)";
const BIG_SCALE = 1.2;

/** A hive part's placement, as custom properties for React's `style`. */
function placement(view: GeometryView): CSSProperties {
  return customProperties(view) as CustomProperties as CSSProperties;
}

/** A cell's placement: its desktop position (none for a phone fold) and its phone slot, if shown on a phone. */
function cellPlacement(slots: { position?: Slot | null; phoneSlot: Slot | null } | undefined): CustomProperties {
  return customProperties({ kind: "cell", position: slots?.position ?? null, phoneSlot: slots?.phoneSlot ?? null });
}

export type HiveProps = {
  /** The cells the batch chip shows (`underChip`), in the view model's order. */
  hexes: readonly Hex[];
  /** The account's usage, which a phone shows in the hive's head (board 7.6, D10); null with none read. */
  usage: ViewModel["usage"];
  requests: readonly StoredRequest[];
  selectedId: string | null;
  flipping: ReadonlySet<ItemId>;
  /** The cells that just arrived at BLOCKED or MERGED (`Motion.arriving`): their flash or check plays once. */
  arriving: ReadonlySet<ItemId>;
  onSelect(id: string): void;
  /** The add tile opens the add dialog. */
  onAdd(): void;
  /** The add tile, which takes the focus back after a request leaves the panel or the add dialog closes. */
  addRef?: Ref<HTMLButtonElement>;
};

/**
 * The hive column: the add tile, the pending and rejected requests, one hex per Item in the
 * view model's order, and on a phone the TODO and MERGED folds, each a toggle that shows its cells
 * after it. An umbrella with children in view is a territory (issue #45, design U1, `territory.ts`): its children
 * together on one ground under a tab that opens the epic (on a phone, a fold of its own, its epic cell first), its
 * counts under the hive, and no cell of its own. Cells are keyed by id, so a cell keeps its DOM node across snapshots and its
 * flip runs only when its word changes. On a phone the hive is folded under its head (board 7.6:
 * "Hive · <n> items · 5h <p>% · 7d <p>%", Open ▾) until the viewer opens it; the page keeps the choice
 * (`HIVE_OPEN_KEY`). A desktop always shows the field.
 */
export const Hive = memo(function Hive({ hexes, usage, requests, selectedId, flipping, arriving, onSelect, onAdd, addRef }: HiveProps) {
  const columnRef = useRef<HTMLElement>(null);
  const fieldId = useId();
  const [phoneOpen, setPhoneOpen] = useState(() => readStored(HIVE_OPEN_KEY) === "true");
  const togglePhone = () => {
    const next = !phoneOpen;
    setPhoneOpen(next);
    writeStored(HIVE_OPEN_KEY, String(next));
  };
  const columns = useHiveColumns(columnRef);
  const [openFolds, setOpenFolds] = useState(ALL_SHUT);
  // Issue #45: the umbrellas' territories; a phone's territory fold is open by default while a child needs the user,
  // until the viewer opens or shuts it.
  const { cells, territories } = groupHive(hexes);
  const words = new Map(territories.map((territory) => [territory.key, territoryWords(territory)]));
  const [epicToggles, setEpicToggles] = useState<ReadonlyMap<EpicKey, boolean>>(NO_TOGGLES);
  const isEpicOpen = (key: EpicKey) => epicToggles.get(key) ?? words.get(key)?.needsYou ?? false;
  const toggleEpic = (key: EpicKey) => setEpicToggles((toggles) => new Map(toggles).set(key, !isEpicOpen(key)));
  const layout = hiveLayout(
    cells.map((hex) => hex.label),
    requests.length,
    columns ?? undefined,
    new Set([...openFolds, ...territories.flatMap(({ key }) => (isEpicOpen(key) ? [key] : []))]),
    territories.map(({ key, first, children }) => ({ key, first, count: children.length })),
  );
  const toggleFold = (word: FoldedWord) =>
    setOpenFolds((open) => {
      const next = new Set(open);
      if (!next.delete(word)) {
        next.add(word);
      }
      return next;
    });
  const requestCells = requests.map(requestCell);
  const pendingCount = requests.filter((request) => request.status === "pending").length;
  const count = [`${cells.length} item${cells.length === 1 ? "" : "s"}`];
  if (territories.length > 0) {
    count.push(`${territories.length} epic${territories.length === 1 ? "" : "s"}`);
  }
  if (pendingCount > 0) {
    count.push(`${pendingCount} request${pendingCount === 1 ? "" : "s"}`);
  }
  const hiveStyle = customProperties({ kind: "hive", columns });
  // A phone's page follows its screen (`phoneOrder`: an open fold's cells right after it), so the
  // tab order is what it shows; the cells a shut fold keeps come last, hidden. A desktop's follows
  // the view model's order, each territory's tab before its children, and has no folds.
  const isNarrow = columns === null;
  const foldOf = new Map(layout.folds.map((fold) => [fold.word, fold]));
  const territoryOf = new Map(territories.map((territory, at) => [territory.key, { territory, place: layout.territories[at] }]));
  const startsAt = new Map(territories.map((territory) => [territory.first, territory.key]));
  const onGround = new Set(territories.flatMap(({ first, children }) => children.map((_, at) => first + at)));
  const onPhone = new Set(layout.phoneOrder);
  const narrowOrder = [...layout.phoneOrder, ...cells.flatMap((_, index) => (onPhone.has(index) ? [] : [index]))];
  const wideOrder = [
    ...cells.flatMap((_, index): (number | EpicKey)[] => {
      const key = startsAt.get(index);
      return key === undefined ? [index] : [key, index];
    }),
    ...layout.folds.map(({ word }) => word),
  ];

  function itemCell(index: number) {
    const hex = cells[index];
    if (!hex) {
      return null;
    }
    const slots = layout.cells[index];
    const isSelected = hex.id === selectedId;
    const { sub, badge } = hex.state;
    return (
      <HexCell
        key={hex.id}
        state={hex.state}
        selected={isSelected}
        arriving={arriving.has(hex.id)}
        shown={slots?.phoneSlot ? "always" : "wide"}
        flipping={flipping.has(hex.id)}
        ground={onGround.has(index) ? "territory" : "none"}
        style={cellPlacement(slots)}
      >
        <Pressable
          variant="hex"
          selected={isSelected}
          data-testid={`hex-${hex.id}`}
          data-action="select"
          data-item={hex.id}
          aria-label={cellName(hex)}
          onClick={() => onSelect(hex.id)}
        >
          <HexCell.Word struck={hex.label === "SKIPPED"}>
            <span className={WIDE_ONLY}>
              {wordLines(hex.label).map((line) => (
                <span key={line} className="block">
                  {line}
                </span>
              ))}
            </span>
            <span className={NARROW_ONLY}>{hex.phoneLabel}</span>
          </HexCell.Word>
          {sub === null ? null : <HexCell.Sub tone={sub === "?" ? "ink" : "muted"}>{sub}</HexCell.Sub>}
          {hex.label === "MERGED" ? <HexCell.Check /> : null}
          <span className={WIDE_ONLY}>{hex.line2}</span>
          <span className={NARROW_ONLY}>{hex.n}</span>
          {hex.mark === null ? null : <HexCell.Mark>{hex.mark}</HexCell.Mark>}
          {/* A PR · CI cell keeps its mini ring while selected: its shape says its state, the outline the selection (2-R13). */}
          {showsPrRing(hex) ? (
            <span className="cell-move">
              <GateRing words={hex.gates} kind="mini" />
            </span>
          ) : isSelected ? (
            <span className="word">selected</span>
          ) : null}
          {badge === null ? null : <HexCell.Badge>{badge}</HexCell.Badge>}
        </Pressable>
      </HexCell>
    );
  }

  function foldCell(word: FoldedWord) {
    const fold = foldOf.get(word);
    if (!fold) {
      return null;
    }
    const isOpen = openFolds.has(word);
    return (
      <HexCell
        key={word}
        state={{ word, sub: null, badge: null }}
        shown="narrow"
        fold={isOpen ? FOLD_GROUPS[word] : "none"}
        style={cellPlacement(fold)}
      >
        <Pressable
          variant="hex"
          data-testid={`hex-fold-${word.toLowerCase()}`}
          data-action="toggle-fold"
          aria-label={`${word}, ${fold.count} item${fold.count === 1 ? "" : "s"}`}
          aria-expanded={isOpen}
          onClick={() => toggleFold(word)}
        >
          <span className="word font-mono">{word}</span>
          <span>{`×${fold.count}`}</span>
          <span className="word font-mono" aria-hidden="true">
            {isOpen ? "hide" : "show"}
          </span>
        </Pressable>
      </HexCell>
    );
  }

  /**
   * A territory's head (issue #45, design U1): on a desktop its tab, which opens the epic's panel; on a phone its epic
   * cell, a fold like `TODO ×n` (`<name> ×<n>`, show or hide), on the ground with its children.
   */
  function territoryHead(key: EpicKey) {
    const entry = territoryOf.get(key);
    const said = words.get(key);
    if (!entry?.place || !said) {
      return null;
    }
    const { territory, place } = entry;
    const isOpen = isEpicOpen(key);
    const children = territory.children.length;
    const epicPlacement = cellPlacement({ phoneSlot: place.phoneSlot });
    return (
      <Fragment key={key}>
        <Territory.Tab
          box={place.tab}
          name={said.name}
          title={said.title}
          progress={said.progress}
          aria-label={said.label}
          data-testid={`tab-${territory.umbrella.id}`}
          data-action="select"
          data-item={territory.umbrella.id}
          selected={territory.umbrella.id === selectedId}
          onOpen={() => onSelect(territory.umbrella.id)}
        />
        <HexCell
          state={{ word: "UMBRELLA", sub: null, badge: null }}
          shown="narrow"
          fold={isOpen ? "epic-fold" : "none"}
          ground="territory"
          style={epicPlacement}
        >
          <Pressable
            variant="hex"
            data-testid={`hex-epic-${territory.umbrella.id}`}
            data-action="toggle-epic"
            aria-label={`${said.label}, ${children} item${children === 1 ? "" : "s"}`}
            aria-expanded={isOpen}
            onClick={() => toggleEpic(key)}
          >
            <span className="word font-mono">EPIC</span>
            <span>{`${said.name} ×${children}`}</span>
            <span className="word font-mono" aria-hidden="true">
              {isOpen ? "hide" : "show"}
            </span>
          </Pressable>
        </HexCell>
      </Fragment>
    );
  }

  const fieldStyle = placement({ kind: "field", layout });

  return (
    <section
      ref={columnRef}
      className="flex min-w-0 flex-col gap-3 wide:min-h-0 max-wide:contents max-wide:*:data-[part=hive-label]:order-4 max-wide:*:data-[part=hive-peek]:order-4"
      data-part="hive-col"
      aria-label="Hive"
    >
      {/* Board 7.6: on a phone the head is one line, the usage after the counts, then OPEN ▾ in the caption's look. */}
      <div className="flex items-center gap-3 max-wide:border-t max-wide:border-edge max-wide:pt-2" data-part="hive-label">
        {/*
          It shrinks before the toggle does: a long head (a pending request's count) breaks between its groups, each
          group whole with its "·" (board 7.6), so no word runs under the toggle. The space before each "·" is outside
          the groups: it is where the line may break.
        */}
        <div className="min-w-0 flex-1">
          <Label as="p" size="small">
            <span className="whitespace-nowrap">Hive · {count[0]}</span>
            {count.slice(1).map((group) => (
              <Fragment key={group}>
                {" "}
                <span className="whitespace-nowrap">· {group}</span>
              </Fragment>
            ))}
            {usage ? (
              <span className={NARROW_ONLY}>
                {" "}
                <span className="whitespace-nowrap">
                  · <UsageLine usage={usage} />
                </span>
              </span>
            ) : null}
          </Label>
        </div>
        <span className="flex-none wide:hidden">
          <HeadToggle look="caption" expanded={phoneOpen} onToggle={togglePhone} controls={fieldId} aria-label={phoneOpen ? "Fold the hive" : "Open the hive"} data-action="toggle-hive">
            {phoneOpen ? "Fold ▴" : "Open ▾"}
          </HeadToggle>
        </span>
      </div>
      {/* Board 7.6: the folded hive peeks at its most urgent cells, each its number only; a press selects its Item. */}
      {phoneOpen ? null : (
        <div className="flex flex-wrap gap-0.5 wide:hidden" data-part="hive-peek">
          {hexes.slice(0, PEEK).map((hex) => (
            <HexCell key={hex.id} state={hex.state} size="peek" selected={hex.id === selectedId}>
              <Pressable variant="hex" selected={hex.id === selectedId} data-testid={`peek-${hex.id}`} data-action="select" data-item={hex.id} aria-label={cellName(hex)} onClick={() => onSelect(hex.id)}>
                <HexCell.Word>{`#${hex.n}`}</HexCell.Word>
              </Pressable>
            </HexCell>
          ))}
        </div>
      )}
      {/*
        The scroller runs to the window's left and bottom edges and into the gap beside it (App's
        `px-8`, `py-5` and `gap-7`, as negative margins) and carries them inside as padding, so the
        cells sit where they did, scroll under the window's edge, and an edge cell's glow has room;
        no scrollbar, a fade at its bottom while more cells lie below.
      */}
      {/* A phone's folded hive hides its field; a desktop always shows it. */}
      <div className={phoneOpen ? "contents" : "contents max-wide:hidden"} data-part="hive-fold" data-open={phoneOpen ? "" : undefined}>
      <ScrollArea place="hive" id={fieldId} data-testid="hive" style={hiveStyle}>
        <div className="hive-field" style={fieldStyle}>
          {/* Each territory's ground first, under every cell (issue #45). */}
          {layout.territories.map((place) => (
            <Territory.Ground key={place.key} ground={place.ground} phoneGround={place.phoneGround} />
          ))}
          <HexCell kind="add" style={cellPlacement(layout.add)}>
            <Pressable
              ref={addRef}
              variant="hex"
              data-testid="hex-add"
              data-action="open-add"
              aria-haspopup="dialog"
              aria-label="Add a request for Jarvis"
              onClick={onAdd}
            >
              <svg className="size-8 max-wide:size-6" viewBox="0 0 24 24" aria-hidden="true">
                <path
                  d="M12 3v18M3 12h18"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.5"
                  vectorEffect="non-scaling-stroke"
                  strokeLinecap="round"
                />
              </svg>
              <span className="word font-mono">ADD</span>
            </Pressable>
            <svg className="add-outline" viewBox="0 0 150 130" preserveAspectRatio="none" aria-hidden="true">
              <polygon
                points="38.1,1 111.9,1 148.8,65 111.9,129 38.1,129 1.2,65"
                fill="none"
                strokeWidth="2"
                strokeDasharray="6 4"
                vectorEffect="non-scaling-stroke"
              />
            </svg>
          </HexCell>
          {requestCells.map((cell, index) => {
            const slots = layout.requests[index];
            const isSelected = cell.id === selectedId;
            return (
              <HexCell
                key={cell.id}
                kind="request"
                rejected={cell.rejected}
                selected={isSelected}
                shown={slots?.phoneSlot ? "always" : "wide"}
                style={cellPlacement(slots)}
              >
                <Pressable
                  variant="hex"
                  selected={isSelected}
                  data-testid={`hex-${cell.id}`}
                  data-action="select"
                  data-item={cell.id}
                  aria-label={`${cell.label}, ${cell.line2}`}
                  onClick={() => onSelect(cell.id)}
                >
                  <span className="word font-mono">
                    <span className={WIDE_ONLY}>{cell.label}</span>
                    <span className={NARROW_ONLY}>{cell.phoneLabel}</span>
                  </span>
                  <span>{cell.line2}</span>
                  {isSelected ? <span className="word">selected</span> : null}
                </Pressable>
              </HexCell>
            );
          })}
          {(isNarrow ? narrowOrder : wideOrder).map((entry) =>
            typeof entry === "number" ? itemCell(entry) : isEpicKey(entry) ? territoryHead(entry) : foldCell(entry),
          )}
        </div>
      </ScrollArea>
      {/* Each territory's counts under the hive (design U1): a word per count, a coloured one after its dot. */}
      {territories.length > 0 ? (
        <div className="flex flex-col max-wide:order-5" data-part="territory-counts">
          {territories.map((territory) => {
            const said = words.get(territory.key);
            return said ? <Territory.Counts key={territory.key} name={said.name} counts={said.counts} label={said.label} onOpen={() => onSelect(territory.umbrella.id)} /> : null;
          })}
        </div>
      ) : null}
      </div>
    </section>
  );
});

/**
 * How many desktop columns the hive column holds: measured in the
 * field's own pixels (a big screen zooms the field), null on a narrow screen, where the hive
 * takes the phone layout and no width.
 */
function useHiveColumns(columnRef: RefObject<HTMLElement | null>): number | null {
  const [columns, setColumns] = useState<number | null>(null);
  useEffect(() => {
    const column = columnRef.current;
    if (!column) {
      return;
    }
    const desktop = window.matchMedia(WIDE_QUERY);
    const big = window.matchMedia(BIG_QUERY);
    const measure = () => {
      const scale = big.matches ? BIG_SCALE : 1;
      // The column (the `<section>`, no padding of its own) is as wide as the scroller's content
      // box: `ScrollArea`'s negative margins (`-ml-8`, `-mr-7`) and its padding (`pl-8`, `pr-7`)
      // cancel. The section is read, not the scroller, so the fit never reads a scroller's own
      // width (it draws no scrollbar now, which once came and went with the fit's own height).
      setColumns(desktop.matches ? hiveColumnsWithin(column.clientWidth / scale) : null);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(column);
    desktop.addEventListener("change", measure);
    big.addEventListener("change", measure);
    return () => {
      observer.disconnect();
      desktop.removeEventListener("change", measure);
      big.removeEventListener("change", measure);
    };
  }, [columnRef]);
  return columns;
}

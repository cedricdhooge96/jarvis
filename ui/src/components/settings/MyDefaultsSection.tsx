import { useState } from "react";
import { flowScopeOf, MY_DEFAULTS, scopeFlows, whatRunsLocked } from "../../model/settings/flows";
import { mineKeyOf, type MineField } from "../../model/settings/myDefaults";
import { REPO_SETTING_VALUES, routingNotes } from "../../model/repoSettings";
import { reviewerTools } from "../../model/reviewRows";
import { READ_ONLY_REPO_NOTE } from "../../model/role";
import type { ShownSetting } from "../../model/settings/rows";
import { sectionHelp, sectionLead } from "../../model/settings/sections";
import type { SettingKey, SettingValue } from "../../model/settings/settings";
import { setupValueOf, stagedSetup } from "../../model/settings/setupRows";
import type { SettingsView } from "../../model/settings/view";
import { tierWords } from "../../model/tiers";
import type { StepKey } from "../../protocol/generated/StepKey";
import type { FlowId } from "../../protocol/generated/FlowId";
import { Dialog } from "../ui/Dialog";
import { ReadOnlyValue } from "../ui/ReadOnlyValue";
import { Segmented } from "../ui/Segmented";
import { Stack } from "../ui/Stack";
import { Tabs } from "../ui/Tabs";
import { FlowsTab, type FlowsTabProps } from "./FlowsTab";
import { PermissionsTab } from "./PermissionsTab";
import { ShownSettingRow } from "./ShownSettingRow";

/** My defaults' three tabs (D23: board 3.11's repository page holds the same Flows, Permissions and Models). */
type MinePage = "flows" | "permissions" | "models";

const PAGES: readonly { value: MinePage; label: string }[] = [
  { value: "flows", label: "Flows" },
  { value: "permissions", label: "Permissions" },
  { value: "models", label: "Models" },
];

export type MyDefaultsSectionProps = {
  view: SettingsView;
  /** My defaults' settings as their rows show them (its flows' `flow:@mine:…` and its `mine:…` keys). */
  settings: readonly ShownSetting[];
  onStage(key: SettingKey, value: SettingValue): void;
  /** Reads a full prompt for its editor (`prompt.get`). */
  readPrompt: FlowsTabProps["readPrompt"];
};

/**
 * Settings › My defaults (user-flow P4 Task 13; spec §7; board 3.11's repository page with three tabs, board 3.6 for
 * Flows, board 3.12's Models; D16, D23): the layer under every repository. Flows is the flow builder (`FlowsTab`, the
 * scope `@mine`); Permissions the mode and the allow list (`PermissionsTab`); Models the Workers' lowest and highest
 * model. Each value says MY DEFAULT when this layer sets it, else DEFAULT, with Reset back to the built-in value. A
 * change waits for Apply, which sends one `myDefaults` doc. A remote tab reads the mode and the list, and may lower the
 * highest model, never raise it (D17), unless the desktop's switch "Paired devices can change commands and instructions"
 * is on (issue #10 follow-up): then it changes them, and the flows, as the desktop does.
 */
export function MyDefaultsSection({ view, settings, onStage, readPrompt }: MyDefaultsSectionProps) {
  const [page, setPage] = useState<MinePage>("flows");
  const [flow, setFlow] = useState<FlowId | null>(null);
  const [step, setStep] = useState<StepKey | null>(null);
  const own = settings.filter((shown) => mineKeyOf(shown.setting.key) !== null);
  const row = (field: MineField) => own.find((shown) => mineKeyOf(shown.setting.key) === field);
  return (
    <Dialog.Section look="page" title="My defaults" lead={sectionLead("myDefaults")} help={sectionHelp("myDefaults")} data-part="my-defaults">
      {view.myDefaults === null ? (
        <Dialog.Note>The engine has not said yet.</Dialog.Note>
      ) : (
        <Stack gap="loose">
          <Tabs label="My defaults' pages" value={page} options={PAGES.map((each) => ({ ...each, "data-mine-page-tab": each.value }))} flow="wrap" onValueChange={(next) => setPage(next as MinePage)} />
          <div role="tabpanel" aria-label="Flows" data-mine-page="flows" hidden={page !== "flows"} className="min-w-0">
            <FlowsTab
              scope={MY_DEFAULTS}
              flows={scopeFlows(view, MY_DEFAULTS)}
              settings={settings.filter((shown) => flowScopeOf(shown.setting.key) === MY_DEFAULTS)}
              flow={flow}
              onFlow={setFlow}
              step={step}
              onStep={setStep}
              classes={view.classes}
              tools={reviewerTools(view.hosts)}
              workspace={null}
              onOpenSetup={null}
              onStage={onStage}
              onNewFlow={null}
              onDeleteFlow={null}
              remote={view.role === "remote"}
              whatRunsLocked={whatRunsLocked(view)}
              readPrompt={readPrompt}
              flowTools={null}
            />
          </div>
          <div role="tabpanel" aria-label="Permissions" data-mine-page="permissions" hidden={page !== "permissions"} className="min-w-0">
            <PermissionsTab repo="every repository" rows={own} baseline={[]} mine={view.myDefaults.allowList.value} onStage={onStage} />
          </div>
          <div role="tabpanel" aria-label="Models" data-mine-page="models" hidden={page !== "models"} className="min-w-0">
            {(["workerFloor", "workerCeiling"] as const).map((field) => {
              const shown = row(field);
              return shown === undefined ? null : <BoundRow key={field} field={field} shown={shown} classes={view.classes} onStage={onStage} />;
            })}
          </div>
        </Stack>
      )}
    </Dialog.Section>
  );
}

/** A Worker's lowest or highest model: a ladder step in the provider's words, its chip, Reset to the built-in value. */
function BoundRow({ field, shown, classes, onStage }: { field: "workerFloor" | "workerCeiling"; shown: ShownSetting; classes: SettingsView["classes"]; onStage(key: SettingKey, value: SettingValue): void }) {
  const { setting } = shown;
  const offered = setting.offer?.values;
  const readOnly = offered !== undefined && offered.length === 0;
  const value = String(setupValueOf(shown.value));
  const steps = (REPO_SETTING_VALUES[field] as readonly string[]).filter((step) => offered === undefined || offered.includes(stagedSetup(step)));
  const notes = routingNotes(field, value, classes);
  return (
    <ShownSettingRow
      shown={shown}
      place="under"
      hint={notes.length === 0 ? undefined : notes.map((note) => <p key={note}>{note}</p>)}
      {...(readOnly ? { note: READ_ONLY_REPO_NOTE } : {})}
      {...(shown.followsDefault || readOnly || setting.offer?.useDefault === false ? {} : { onUseDefault: () => onStage(setting.key, null) })}
    >
      {readOnly ? (
        <ReadOnlyValue>{tierWords(value, classes)}</ReadOnlyValue>
      ) : (
        <Segmented
          label={setting.label}
          labelLook="hidden"
          tone={shown.tone === "staged" ? "staged" : "live"}
          value={value}
          options={steps.map((step) => ({ value: step, label: tierWords(step, classes) }))}
          data-setting={field}
          onValueChange={(next) => onStage(setting.key, stagedSetup(next))}
        />
      )}
    </ShownSettingRow>
  );
}

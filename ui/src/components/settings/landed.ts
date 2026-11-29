import { createContext } from "react";
import type { SettingKey } from "../../model/settings/settings";

/**
 * The setting whose row a Changed or Search link just opened, which its row marks as landed (a
 * mouse press shows no focus ring there); none by default. Settings provides it; `ShownSettingRow`
 * reads it, so no section passes it on.
 */
export const LandedSetting = createContext<SettingKey | null>(null);

/** How long a landed row keeps its mark, unless a press or a key ends it first. */
export const LANDED_MS = 2000;

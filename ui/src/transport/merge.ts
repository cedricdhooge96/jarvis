import { isObject } from "../model/json";

const DELETE_KEY = "__delete__";

function isDeleteMarker(value: unknown): boolean {
  return isObject(value) && Object.keys(value).length === 1 && value[DELETE_KEY] === true;
}

/**
 * The engine's merge (`engine/src/domain/merge.rs`): objects merge key by key, arrays and
 * scalars (and `null`) replace, and `{"__delete__": true}` as a value removes the key.
 */
export function mergePatch(target: unknown, patch: unknown): unknown {
  if (!isObject(patch)) {
    return structuredClone(patch);
  }
  const merged: Record<string, unknown> = isObject(target) ? { ...target } : {};
  for (const [key, value] of Object.entries(patch)) {
    if (isDeleteMarker(value)) {
      delete merged[key];
    } else {
      merged[key] = mergePatch(Object.hasOwn(merged, key) ? merged[key] : null, value);
    }
  }
  return merged;
}

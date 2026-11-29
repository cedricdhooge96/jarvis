/** A JSON object: not null, not an array. The one guard the HUD's readers and the fake engine share. */
export function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

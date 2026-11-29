/** A primitive's closed variants: each axis names its values, and each value one complete class string. */
export type Variants = Record<string, Record<string, string>>;

/** The value a caller picks on each axis; an axis left out takes its default. */
export type Picks<V extends Variants> = { [K in keyof V]?: keyof V[K] };

/**
 * A primitive's look as one recipe: `base` plus, per axis, the one complete static string of
 * the picked (or default) value. Nothing is concatenated from fragments and nothing is merged,
 * because callers pass no classes (the library's rule, `README.md`), so every class Tailwind
 * must emit is written whole in the library's source (a shared whole string, such as the focus
 * ring in `focusRing.ts`, included; Ruling F2).
 */
export function recipe<V extends Variants>(spec: {
  base: string;
  variants: V;
  defaults: { [K in keyof V]: keyof V[K] };
}): (props?: Picks<V>) => string {
  const axes = Object.keys(spec.variants) as (keyof V)[];
  return (props = {}) =>
    [spec.base, ...axes.map((axis) => spec.variants[axis]?.[(props[axis] ?? spec.defaults[axis]) as string])]
      .filter((part) => part !== undefined && part !== "")
      .join(" ");
}

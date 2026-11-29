import { Banner } from "./Banner";

export type ReasonListProps = {
  /** The engine's reasons, one per line of its refusal, in its order; nothing renders while empty. */
  reasons: readonly string[];
  "data-part"?: string;
};

/**
 * Why a write was refused, one reason per line, as an alert in the danger frame: a Settings
 * section's refusal list (a Hosts `hosts.set`).
 */
export function ReasonList({ reasons, ...rest }: ReasonListProps) {
  if (reasons.length === 0) {
    return null;
  }
  return (
    <Banner tone="danger" as="div" role="alert" {...rest}>
      <ul>
        {reasons.map((reason, index) => (
          // Reasons may repeat; their order is the engine's and fixed for one refusal.
          <li key={`${index}-${reason}`}>{reason}</li>
        ))}
      </ul>
    </Banner>
  );
}

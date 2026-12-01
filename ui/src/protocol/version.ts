/**
 * The protocol the HUD speaks: the engine's `PROTOCOL_VERSION`, which an engine test holds equal
 * to this one. Any change to a UI–engine frame bumps it (plan Ruling RB-8): a remote tab can be
 * older than its engine, and the gateway closes a tab of another protocol with "reload". The
 * generated bindings' hash per number is pinned in that test (`BINDINGS_BY_PROTOCOL`).
 */
export const PROTOCOL_VERSION = 14;

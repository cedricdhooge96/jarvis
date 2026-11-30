# Tailscale samples

The shapes of `tailscale status --json` and `tailscale serve status --json` (Tailscale 1.104),
recorded from a real install and filled with invented values (`.invalid`). The desktop's own
login is `User[<Self.UserID>].LoginName`; `Self.DNSName` ends with a dot; `Self.Tags` is there
only on a tagged node. `fake-tailscale` answers with these shapes, and the engine's rules read
them (`engine/src/domain/tailnet.rs`).

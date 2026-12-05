//! The gateway's domain: what a remote client (a paired device's browser) is to the engine.
//!
//! Remote Part B, Task 5 made [`DeviceName`] alone, for the remote mark on an `approval`
//! (Ruling RB-1, RB-2). Task 3 adds the gateway's stored settings and devices ([`Gateway`]),
//! the tokens a device holds ([`Token`], stored only as its [`TokenHash`]) and the pairing
//! ([`Pairing`]): one code at a time, held in the actor's memory, never in the store. Every
//! rule here is pure: the randomness a code, a token or a device id needs is handed in.
//!
//! User-flow P6 (Task 6, the wire): each device says how it paired ([`PairedBy`]: with a code,
//! or by itself on the Tailscale-only channel), the store keeps the switch "pair by itself"
//! beside the settings ([`Gateway::pair_by_itself`], so a change of it closes no socket, D7),
//! a code lives 10 minutes (D5), a device that waits for PAIR is a [`PairingAsk`] (memory
//! only, D15), and a device's name comes from [`device_name_of`] (D6). Task 10: the fixed lists
//! (browsers, systems, a number for a name taken), the asks' bound ([`may_ask`], at most
//! [`MAX_ASKS`]), the pair address ([`pair_url`]) and which device a join by itself replaces
//! ([`Gateway::replaced_by_a_join`], D18).
//!
//! Issue #10: the desktop's switch "Paired devices can change commands and instructions"
//! ([`Gateway::devices_change_what_runs`], off by default) and the changes of what runs paired
//! devices made while it was on ([`Gateway::changes`], `remote_edit::RemoteChange`), each with an
//! open notice until the desktop keeps it ([`Gateway::keep_change`]) or revokes the device
//! ([`Gateway::revoke`]).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest as _, Sha256};
use ts_rs::TS;

use super::Timestamp;
use super::ids::InboxId;
use super::remote_edit::{MAX_REMOTE_CHANGES, RemoteChange, Undo};

/// The longest device name, in characters.
pub(crate) const MAX_DEVICE_NAME: usize = 64;

/// The gateway's port when the user never set one: below Linux's ephemeral range
/// (Ruling RB-13).
pub const DEFAULT_GATEWAY_PORT: u16 = 18765;

/// The lowest port the gateway may take: the ones below are the system's.
pub(crate) const LOWEST_GATEWAY_PORT: u16 = 1024;

/// The pairing code's letters: digits and capitals without `I`, `L`, `O` and `U`, 32 of them,
/// so each one is exactly 5 random bits.
pub(crate) const PAIRING_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// How many letters a pairing code has.
pub(crate) const PAIRING_CODE_LEN: usize = 8;

/// How long a pairing code, and a pairing ask, is good for: 10 minutes, in milliseconds (D5,
/// spec: "the one-time QR code (10 minutes)").
pub(crate) const PAIRING_TTL_MS: i64 = 10 * 60 * 1000;

/// How many codes a pairing takes in total, right or wrong.
pub(crate) const PAIRING_TRIES: u8 = 5;

/// The most pairing asks open at once (D15): one more is `4403 busy`, so a local program
/// cannot fill the desktop with PAIR cards.
pub const MAX_ASKS: usize = 4;

/// How many devices paired by itself may share one name of the fixed lists (D18): a join by
/// itself past it replaces the oldest of them, so a phone that clears its storage does not grow
/// the list without end.
pub(crate) const MAX_SAME_NAME_BY_ITSELF: usize = 8;

/// Whether "pair by itself" is on in a new store and in a store from before schema 11 (a P5
/// store, whose gateway has no such key): on, as spec §5.7 says. This awaits the user's ruling
/// at Task 5 (the plan's "Rulings still to take at Task 5", finding 2 (a): keep it on, or off):
/// a flip is this line and the test `a_p5_store_has_pair_by_itself_on`.
pub const PAIR_BY_ITSELF_DEFAULT: bool = true;

/// The name of a device whose browser and system the fixed lists do not know (D6).
const UNKNOWN_DEVICE_NAME: &str = "A browser on a device";

/// How old a device's stored `lastSeenAt` must be before a new sight of it is committed
/// (Ruling RB-4): each commit rewrites the store and sends every client a snapshot.
pub(crate) const SEEN_EVERY_MS: i64 = 60 * 1000;

/// A paired device's name, as the user gave it at pairing: 1 to 64 characters, not only
/// blanks, no control characters (Ruling RB-10: it goes on a history line and a card).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[ts(export, type = "string")]
pub struct DeviceName(String);

/// A device name that is empty, blank, longer than [`MAX_DEVICE_NAME`] characters or holds a
/// control character.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "a device name has 1 to {MAX_DEVICE_NAME} characters, not only blanks, no control characters: {0:?}"
)]
pub struct DeviceNameError(pub String);

impl DeviceName {
    /// Wraps `text`.
    ///
    /// # Errors
    /// [`DeviceNameError`] when `text` is blank, longer than [`MAX_DEVICE_NAME`] characters
    /// or holds a control character.
    pub fn new(text: impl Into<String>) -> Result<Self, DeviceNameError> {
        let text = text.into();
        if text.trim().is_empty()
            || text.chars().count() > MAX_DEVICE_NAME
            || text.chars().any(char::is_control)
        {
            return Err(DeviceNameError(text));
        }
        Ok(Self(text))
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DeviceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for DeviceName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for DeviceName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// Lower-case hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|byte| [HEX[usize::from(byte >> 4)], HEX[usize::from(byte & 0xf)]])
        .map(char::from)
        .collect()
}

/// Whether `text` is `len` lower-case hex digits.
fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A paired device's id: 16 lower-case hex digits, from 8 random bytes. No secret: the
/// snapshot shows it, and `gateway.revoke` names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[ts(export, type = "string")]
pub struct DeviceId(String);

/// A device id that is not 16 lower-case hex digits.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a device id is 16 lower-case hex digits: {0:?}")]
pub struct DeviceIdError(pub String);

impl DeviceId {
    /// The id of 8 random bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(hex(&bytes))
    }

    /// Wraps `text`.
    ///
    /// # Errors
    /// [`DeviceIdError`] when `text` is not 16 lower-case hex digits.
    pub fn new(text: impl Into<String>) -> Result<Self, DeviceIdError> {
        let text = text.into();
        if is_hex(&text, 16) {
            Ok(Self(text))
        } else {
            Err(DeviceIdError(text))
        }
    }

    /// The id as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for DeviceId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for DeviceId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// A device's token: 256 random bits as 64 lower-case hex digits. The device keeps it; the
/// engine sends it once, at pairing, and keeps only its [`TokenHash`]. It never serializes and
/// its `Debug` hides it, so no log or store holds it by mistake.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// The token of 32 random bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(hex(&bytes))
    }

    /// The token's text, as the device sends it back.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its hash, the one form the store keeps.
    #[must_use]
    pub fn hash(&self) -> TokenHash {
        TokenHash::of_text(&self.0)
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

/// The SHA-256 of a token's text, as 64 lower-case hex digits: what the store keeps of a
/// device's token, and what the gateway compares a presented token's hash with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TokenHash(String);

/// A stored token hash that is not 64 lower-case hex digits.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a token hash is 64 lower-case hex digits")]
pub struct TokenHashError;

impl TokenHash {
    /// The hash of a token's text, as a device presents it: any text, so a wrong token
    /// hashes to a hash no device holds.
    #[must_use]
    pub fn of_text(token: &str) -> Self {
        Self(hex(&Sha256::digest(token.as_bytes())))
    }

    /// Wraps a stored hash.
    ///
    /// # Errors
    /// [`TokenHashError`] when `text` is not 64 lower-case hex digits.
    pub fn new(text: impl Into<String>) -> Result<Self, TokenHashError> {
        let text = text.into();
        if is_hex(&text, 64) {
            Ok(Self(text))
        } else {
            Err(TokenHashError)
        }
    }

    /// The hash as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for TokenHash {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for TokenHash {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// Whether the gateway listens, and on which loopback port: off by default, on
/// [`DEFAULT_GATEWAY_PORT`]. A port below [`LOWEST_GATEWAY_PORT`] is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawSettings")]
pub struct GatewaySettings {
    /// Whether it listens.
    pub enabled: bool,
    /// The loopback port it listens on.
    port: u16,
}

/// A gateway port below [`LOWEST_GATEWAY_PORT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("port {0} is the system's; choose a port from {LOWEST_GATEWAY_PORT} to 65535")]
pub struct PortRefusal(pub u16);

#[derive(Deserialize)]
struct RawSettings {
    enabled: bool,
    port: u16,
}

impl TryFrom<RawSettings> for GatewaySettings {
    type Error = PortRefusal;

    fn try_from(raw: RawSettings) -> Result<Self, Self::Error> {
        Self::new(raw.enabled, raw.port)
    }
}

impl GatewaySettings {
    /// The settings `gateway.set` asks for.
    ///
    /// # Errors
    /// [`PortRefusal`] for a port below [`LOWEST_GATEWAY_PORT`].
    pub fn new(enabled: bool, port: u16) -> Result<Self, PortRefusal> {
        if port < LOWEST_GATEWAY_PORT {
            return Err(PortRefusal(port));
        }
        Ok(Self { enabled, port })
    }

    /// The port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Default for GatewaySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_GATEWAY_PORT,
        }
    }
}

/// How a device paired: with a one-time code and PAIR, or by itself on the Tailscale-only
/// channel (D3). A device stored before schema 11 paired with a code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PairedBy {
    /// With a code: the HUD says "paired with a code".
    #[default]
    Code,
    /// By itself: the HUD says "paired by itself" (D18).
    Itself,
}

/// A paired device, as the store keeps it: its token only as a hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// Its id.
    pub id: DeviceId,
    /// Its name: the one `gateway.pair` gave, else the fixed lists' ([`device_name_of`]).
    pub name: DeviceName,
    /// How it paired; a device stored before schema 11 reads as [`PairedBy::Code`].
    #[serde(default)]
    pub paired_by: PairedBy,
    /// The SHA-256 of its token.
    pub token_hash: TokenHash,
    /// When its pairing landed.
    pub paired_at: Timestamp,
    /// When it was last seen, at most [`SEEN_EVERY_MS`] stale.
    pub last_seen_at: Timestamp,
}

/// What the gateway needs of a device to let it in: no time, so a sight of it does not
/// republish the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceAuth {
    /// Its id.
    pub id: DeviceId,
    /// Its name, for the remote mark.
    pub name: DeviceName,
    /// The SHA-256 of its token.
    pub hash: TokenHash,
}

/// The gateway as the store keeps it: its settings, the switch "pair by itself" and the paired
/// devices, in pairing order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gateway {
    /// Whether it listens, and where.
    pub settings: GatewaySettings,
    /// Whether a join on the Tailscale-only channel by the desktop's own Tailscale user pairs
    /// by itself (D3, D7). Beside the settings, not in them: a change of it is no new start, so
    /// it closes no socket. A store before schema 11 reads [`PAIR_BY_ITSELF_DEFAULT`].
    #[serde(default = "pair_by_itself_default")]
    pub pair_by_itself: bool,
    /// Whether a paired device may change what runs (issue #10): the Setup's commands, the
    /// permission mode, the allow list and the Tie, and a repository's flow texts, own steps
    /// and step 9 (`remote_edit::judge`). Off by default and in a store from before it; set
    /// only by `gateway.set`, which no remote client may send. Stored only while on, so a
    /// store that never turned it on keeps its bytes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub devices_change_what_runs: bool,
    /// Whether the Remote HUD was ever turned on with this store (final review, Task 15 M1):
    /// set by every store of the gateway on, never cleared. Only then does a start with it off
    /// remove a handler at `/` of 443 that proxies to the gateway's port ([`Gateway::was_ever_on`]),
    /// so a handler of the user's own on that port, in a store that never served, stays. Stored
    /// only while on, so a store that never turned it on keeps its bytes (no schema bump).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ever_on: bool,
    /// The paired devices.
    pub devices: Vec<Device>,
    /// The changes of what runs paired devices made (issue #10), oldest first, at most
    /// [`MAX_REMOTE_CHANGES`]: the settings' history names the device, and each open one is a
    /// notice on the desktop.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<RemoteChange>,
}

/// [`PAIR_BY_ITSELF_DEFAULT`], for serde.
fn pair_by_itself_default() -> bool {
    PAIR_BY_ITSELF_DEFAULT
}

impl Default for Gateway {
    /// Off on its default port, "pair by itself" at [`PAIR_BY_ITSELF_DEFAULT`], no device.
    fn default() -> Self {
        Self {
            settings: GatewaySettings::default(),
            pair_by_itself: PAIR_BY_ITSELF_DEFAULT,
            devices_change_what_runs: false,
            ever_on: false,
            devices: Vec::new(),
            changes: Vec::new(),
        }
    }
}

impl Gateway {
    /// Whether the store shows the Remote HUD was ever on: its mark ([`Gateway::ever_on`]), the
    /// gateway on now, or a paired device (a pairing needs it on: a store from before the mark).
    #[must_use]
    pub fn was_ever_on(&self) -> bool {
        self.ever_on || self.settings.enabled || !self.devices.is_empty()
    }
}

impl Gateway {
    /// What the gateway checks a token against, one entry per device.
    #[must_use]
    pub fn auths(&self) -> Vec<DeviceAuth> {
        self.devices
            .iter()
            .map(|device| DeviceAuth {
                id: device.id.clone(),
                name: device.name.clone(),
                hash: device.token_hash.clone(),
            })
            .collect()
    }

    /// Forgets device `id`, its hash with it, and closes the notice of each change it made
    /// (issue #10: the notice's Revoke ends its access; the changes stay in the history);
    /// `false` when no device has that id.
    pub fn revoke(&mut self, id: &DeviceId) -> bool {
        let before = self.devices.len();
        self.devices.retain(|device| device.id != *id);
        let revoked = self.devices.len() != before;
        if revoked {
            self.changes
                .iter_mut()
                .filter(|change| change.device == *id)
                .for_each(|change| change.open = false);
        }
        revoked
    }

    /// Keeps `change` (issue #10), its notice open, unless its doc is kept already (the same
    /// doc sent again is one change); the oldest goes past [`MAX_REMOTE_CHANGES`]. `true` when
    /// it was added.
    pub fn note_change(&mut self, change: RemoteChange) -> bool {
        if self.changes.iter().any(|kept| kept.doc == change.doc) {
            return false;
        }
        self.changes.push(change);
        let over = self.changes.len().saturating_sub(MAX_REMOTE_CHANGES);
        self.changes.drain(..over);
        true
    }

    /// Notes what a Revoke did to each change `undone` names (issue #10 follow-up,
    /// `remote_edit::revocation`); `true` when one changed.
    pub fn note_undone(&mut self, undone: &[(InboxId, Undo)]) -> bool {
        let mut noted = false;
        for (doc, undo) in undone {
            if let Some(change) = self.changes.iter_mut().find(|change| change.doc == *doc) {
                change.undo = Some(undo.clone());
                noted = true;
            }
        }
        noted
    }

    /// Closes the notice of the change doc `doc` made (the desktop's Keep, issue #10); the
    /// change stays in the history. `false` when no open notice is that doc's.
    pub fn keep_change(&mut self, doc: &InboxId) -> bool {
        let Some(change) = self
            .changes
            .iter_mut()
            .find(|change| change.doc == *doc && change.open)
        else {
            return false;
        };
        change.open = false;
        true
    }

    /// The device a join by itself named `base` (the fixed lists' name, no number) replaces
    /// (D18): the oldest of the devices paired by itself under that name, numbered or not, once
    /// [`MAX_SAME_NAME_BY_ITSELF`] of them are paired. A device paired with a code is never
    /// replaced: the user let it in by hand.
    #[must_use]
    pub fn replaced_by_a_join(&self, base: &DeviceName) -> Option<DeviceId> {
        let mut named = self.devices.iter().filter(|device| {
            device.paired_by == PairedBy::Itself && is_named(device.name.as_str(), base.as_str())
        });
        let oldest = named.next()?;
        (named.count() + 1 >= MAX_SAME_NAME_BY_ITSELF).then(|| oldest.id.clone())
    }

    /// Notes that device `id` was seen at `now`; `true` when that changed its `lastSeenAt`,
    /// which happens only when the stored one is over [`SEEN_EVERY_MS`] old (Ruling RB-4).
    pub fn seen(&mut self, id: &DeviceId, now: &Timestamp) -> bool {
        let Some(device) = self.devices.iter_mut().find(|device| device.id == *id) else {
            return false;
        };
        if now.epoch_millis() - device.last_seen_at.epoch_millis() <= SEEN_EVERY_MS {
            return false;
        }
        device.last_seen_at = now.clone();
        true
    }
}

/// The gateway's listener, as its task reports each try to bind (`GatewayPort::changed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GatewayStatus {
    /// It listens.
    Listening,
    /// It does not listen, and why: the port is taken, there is no web root.
    Failed(String),
}

/// A pairing code: [`PAIRING_CODE_LEN`] letters of [`PAIRING_ALPHABET`], read in any case.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingCode(String);

impl PairingCode {
    /// The code of 40 random bits: each 5 of them one letter, so every letter is as likely
    /// as any other (no modulo bias).
    #[must_use]
    pub fn from_bits(bytes: [u8; 5]) -> Self {
        let bits = bytes
            .iter()
            .fold(0_u64, |bits, byte| (bits << 8) | u64::from(*byte));
        let code = (0..PAIRING_CODE_LEN)
            .rev()
            .map(|place| {
                let index = (bits >> (place * 5)) & 0x1f;
                // `index` is below 32 by the mask.
                char::from(PAIRING_ALPHABET[usize::try_from(index).unwrap_or_default()])
            })
            .collect();
        Self(code)
    }

    /// The code as shown at the desktop.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `typed` is this code, in any case.
    #[must_use]
    pub fn matches(&self, typed: &str) -> bool {
        self.0.eq_ignore_ascii_case(typed)
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairingCode(..)")
    }
}

/// Why a code did not pair. Its text is the close reason the pair screen reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PairRefusal {
    /// Not the pending code, or no code is pending.
    #[error("wrong")]
    Wrong,
    /// The code is over [`PAIRING_TTL_MS`] old.
    #[error("expired")]
    Expired,
    /// The code paired a device already.
    #[error("spent")]
    Spent,
    /// The pairing took [`PAIRING_TRIES`] codes already.
    #[error("too many tries")]
    TooManyTries,
    /// [`MAX_ASKS`] asks wait for PAIR already (D15): the code is not read.
    #[error("busy")]
    Busy,
}

/// The one pending pairing: its code, until when it is good, and how many codes it took. The
/// actor holds it in memory; a new `gateway.pair` replaces it. A right code makes a
/// [`PairingAsk`], which waits for PAIR (D5).
#[derive(Debug, Clone)]
pub struct Pairing {
    code: PairingCode,
    expires_at: Timestamp,
    tries: u8,
    spent: bool,
}

impl Pairing {
    /// A pairing asked at `now`, with `code`.
    #[must_use]
    pub fn new(now: &Timestamp, code: PairingCode) -> Self {
        Self {
            code,
            expires_at: Timestamp::from_epoch_millis(now.epoch_millis() + PAIRING_TTL_MS),
            tries: 0,
            spent: false,
        }
    }

    /// The code to show at the desktop.
    #[must_use]
    pub fn code(&self) -> &PairingCode {
        &self.code
    }

    /// The first instant the code no longer pairs.
    #[must_use]
    pub fn expires_at(&self) -> &Timestamp {
        &self.expires_at
    }

    /// Takes `typed` at `now`. In order: a spent pairing is [`PairRefusal::Spent`], one that
    /// took [`PAIRING_TRIES`] codes [`PairRefusal::TooManyTries`], one at or past its
    /// `expires_at` [`PairRefusal::Expired`]; else the code counts as a try, and pairs (the
    /// pairing is then spent) or is [`PairRefusal::Wrong`].
    ///
    /// # Errors
    /// The [`PairRefusal`] above.
    pub fn try_code(&mut self, typed: &str, now: &Timestamp) -> Result<(), PairRefusal> {
        if self.spent {
            return Err(PairRefusal::Spent);
        }
        if self.tries >= PAIRING_TRIES {
            return Err(PairRefusal::TooManyTries);
        }
        if *now >= self.expires_at {
            return Err(PairRefusal::Expired);
        }
        self.tries += 1;
        if !self.code.matches(typed) {
            return Err(PairRefusal::Wrong);
        }
        self.spent = true;
        Ok(())
    }
}

/// A pairing ask's id: 16 lower-case hex digits, from 8 random bytes. No secret: the snapshot
/// shows it, and `gateway.answer` names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[ts(export, type = "string")]
pub struct AskId(String);

/// An ask id that is not 16 lower-case hex digits.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("an ask id is 16 lower-case hex digits: {0:?}")]
pub struct AskIdError(pub String);

impl AskId {
    /// The id of 8 random bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(hex(&bytes))
    }

    /// Wraps `text`.
    ///
    /// # Errors
    /// [`AskIdError`] when `text` is not 16 lower-case hex digits.
    pub fn new(text: impl Into<String>) -> Result<Self, AskIdError> {
        let text = text.into();
        if is_hex(&text, 16) {
            Ok(Self(text))
        } else {
            Err(AskIdError(text))
        }
    }

    /// The id as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for AskId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for AskId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

/// A **Pairing ask**: a device that typed a right code and waits for PAIR (D5, D15). Memory
/// only, a live fact: it ends at PAIR, DENY, its 10 minutes, its socket's close, `remote.off`
/// or an engine restart. It holds no code; its name is the fixed lists' ([`device_name_of`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingAsk {
    /// Its id, which `gateway.answer` names.
    pub id: AskId,
    /// The device's name to be.
    pub name: DeviceName,
    /// When it asked.
    pub asked_at: Timestamp,
    /// The first instant it no longer waits: [`PAIRING_TTL_MS`] after it asked.
    pub expires_at: Timestamp,
}

impl PairingAsk {
    /// The ask `id` of a device to be called `name`, made at `now`.
    #[must_use]
    pub fn new(id: AskId, name: DeviceName, now: &Timestamp) -> Self {
        Self {
            id,
            name,
            asked_at: now.clone(),
            expires_at: Timestamp::from_epoch_millis(now.epoch_millis() + PAIRING_TTL_MS),
        }
    }

    /// Whether it still waits for PAIR at `now`: before its `expires_at`.
    #[must_use]
    pub fn waits_at(&self, now: &Timestamp) -> bool {
        *now < self.expires_at
    }
}

/// Whether a new ask may open beside the `open` ones (D15): at most [`MAX_ASKS`] at once.
///
/// # Errors
/// [`PairRefusal::Busy`] when [`MAX_ASKS`] are open.
pub fn may_ask(open: &[PairingAsk]) -> Result<(), PairRefusal> {
    if open.len() >= MAX_ASKS {
        return Err(PairRefusal::Busy);
    }
    Ok(())
}

/// The pair address the QR code shows (D5): `https://<dns name>/#pair=<code>`. The code is in
/// the fragment, which a browser never sends to a server.
#[must_use]
pub fn pair_url(dns_name: &str, code: &PairingCode) -> String {
    format!("https://{dns_name}/#pair={}", code.as_str())
}

/// The browsers a device's name may say (D6), each with the `User-Agent` words that tell it,
/// in the order they are tried: Edge says Chrome and Safari too, Chrome says Safari.
const BROWSERS: [(&str, &[&str]); 4] = [
    ("Edge", &["Edg/", "EdgA/", "EdgiOS/"]),
    ("Firefox", &["Firefox/", "FxiOS/"]),
    ("Chrome", &["Chrome/", "CriOS/"]),
    ("Safari", &["Safari/"]),
];

/// The systems a device's name may say (D6), in the order they are tried: an iPhone and an
/// iPad say "like Mac OS X", Android says Linux.
const SYSTEMS: [(&str, &[&str]); 6] = [
    ("iPhone", &["iPhone"]),
    ("iPad", &["iPad"]),
    ("Android", &["Android"]),
    ("Mac", &["Macintosh", "Mac OS X"]),
    ("Windows", &["Windows"]),
    ("Linux", &["Linux"]),
];

/// The first entry of `list` one of whose words `text` holds.
fn first_named<'a>(list: &[(&'a str, &[&str])], text: &str) -> Option<&'a str> {
    list.iter()
        .find(|(_, words)| words.iter().any(|word| text.contains(word)))
        .map(|(name, _)| *name)
}

/// The fixed lists' name of a browser, with no number: `<browser> on <system>`, "A browser"
/// and "a device" for what the lists do not know.
fn base_name(user_agent: Option<&str>) -> String {
    let text = user_agent.unwrap_or_default();
    match (first_named(&BROWSERS, text), first_named(&SYSTEMS, text)) {
        (None, None) => UNKNOWN_DEVICE_NAME.to_owned(),
        (browser, system) => format!(
            "{} on {}",
            browser.unwrap_or("A browser"),
            system.unwrap_or("a device")
        ),
    }
}

/// A new device's name, from its browser's `User-Agent` and the names already `taken` (D6):
/// `<browser> on <system>` from fixed lists, ` 2`, ` 3` for a name taken, so no text a client
/// chose reaches a card, a history line or a notification.
#[must_use]
pub fn device_name_of(user_agent: Option<&str>, taken: &[DeviceName]) -> DeviceName {
    let base = base_name(user_agent);
    let free = |name: &str| !taken.iter().any(|taken| taken.as_str() == name);
    if free(&base) {
        return DeviceName(base);
    }
    let numbered = (2..=taken.len() + 2)
        .map(|number| format!("{base} {number}"))
        .find(|name| free(name))
        .unwrap_or(base);
    DeviceName(numbered)
}

/// Whether `name` is `base`, or `base` with a number the fixed lists add (` 2`, ` 3`, …).
fn is_named(name: &str, base: &str) -> bool {
    name.strip_prefix(base).is_some_and(|rest| {
        rest.is_empty()
            || rest.strip_prefix(' ').is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
            })
    })
}

#[cfg(test)]
mod tests {
    use super::{
        AskId, DEFAULT_GATEWAY_PORT, Device, DeviceId, DeviceName, Gateway, GatewaySettings,
        MAX_ASKS, MAX_DEVICE_NAME, PAIR_BY_ITSELF_DEFAULT, PAIRING_ALPHABET, PairRefusal, PairedBy,
        Pairing, PairingAsk, PairingCode, PortRefusal, Token, TokenHash, device_name_of, may_ask,
        pair_url,
    };
    use super::{MAX_REMOTE_CHANGES, RemoteChange};
    use crate::domain::Timestamp;

    const NOW: &str = "2026-11-09T12:00:00.000Z";
    const IPHONE_SAFARI: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";

    fn at(text: &str) -> Timestamp {
        Timestamp::new(text).unwrap()
    }

    fn pairing() -> Pairing {
        Pairing::new(
            &at(NOW),
            PairingCode::from_bits([0x12, 0x34, 0x56, 0x78, 0x9a]),
        )
    }

    fn name(text: &str) -> DeviceName {
        DeviceName::new(text).unwrap()
    }

    /// D6: the browser and the system from closed lists, in an order that reads each right
    /// (Edge says Chrome and Safari too; an iPhone says "like Mac OS X"; Android says Linux).
    #[test]
    fn the_ask_name_comes_from_the_fixed_lists() {
        let cases = [
            (Some(IPHONE_SAFARI), "Safari on iPhone"),
            (
                Some(
                    "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/120.0 Mobile/15E148 Safari/604.1",
                ),
                "Chrome on iPad",
            ),
            (
                Some(
                    "Mozilla/5.0 (Linux; Android 14; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36",
                ),
                "Chrome on Android",
            ),
            (
                Some(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36 Edg/131.0",
                ),
                "Edge on Windows",
            ),
            (
                Some(
                    "Mozilla/5.0 (Macintosh; Intel Mac OS X 14.1; rv:133.0) Gecko/20100101 Firefox/133.0",
                ),
                "Firefox on Mac",
            ),
            (
                Some("Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0"),
                "Firefox on Linux",
            ),
            (Some("curl/8.5.0"), "A browser on a device"),
            (
                Some("<script>alert('Safari')</script> on <b>mine</b>"),
                "A browser on a device",
            ),
            (None, "A browser on a device"),
        ];
        for (agent, expected) in cases {
            assert_eq!(device_name_of(agent, &[]).as_str(), expected, "{agent:?}");
        }
    }

    /// D6: a name already paired, or asked, takes the next number.
    #[test]
    fn a_second_safari_on_iphone_is_named_2() {
        let taken = [name("Safari on iPhone")];
        assert_eq!(
            device_name_of(Some(IPHONE_SAFARI), &taken).as_str(),
            "Safari on iPhone 2"
        );
        let taken = [
            name("Safari on iPhone"),
            name("Safari on iPhone 2"),
            name("Safari on iPhone 4"),
        ];
        assert_eq!(
            device_name_of(Some(IPHONE_SAFARI), &taken).as_str(),
            "Safari on iPhone 3"
        );
    }

    fn by_itself(id: u8, text: &str) -> Device {
        Device {
            name: name(text),
            paired_by: PairedBy::Itself,
            ..device(&format!("00000000000000{id:02x}"), NOW)
        }
    }

    /// D18: a join by itself whose name is paired by itself 8 times already replaces the oldest
    /// of them; a device paired with a code is never replaced.
    #[test]
    fn a_ninth_safari_on_iphone_replaces_the_oldest() {
        let mut devices = vec![Device {
            name: name("Safari on iPhone"),
            ..device("00000000000000ff", NOW)
        }];
        devices.push(by_itself(1, "Safari on iPhone 2"));
        devices.push(by_itself(2, "Chrome on Android"));
        for n in 3..=9 {
            devices.push(by_itself(n, &format!("Safari on iPhone {n}")));
        }
        let gateway = Gateway {
            devices,
            ..Gateway::default()
        };
        assert_eq!(
            gateway.replaced_by_a_join(&name("Safari on iPhone")),
            Some(DeviceId::new("0000000000000001").unwrap()),
            "8 paired by itself: the oldest of them goes"
        );
        assert_eq!(gateway.replaced_by_a_join(&name("Chrome on Android")), None);
        let seven = Gateway {
            devices: gateway.devices[..9].to_vec(),
            ..Gateway::default()
        };
        assert_eq!(
            seven.replaced_by_a_join(&name("Safari on iPhone")),
            None,
            "7 paired by itself and one with a code"
        );
    }

    fn ask(id: u8) -> PairingAsk {
        PairingAsk::new(
            AskId::from_bytes([id; 8]),
            name("Safari on iPhone"),
            &at(NOW),
        )
    }

    /// D15: at most 4 asks at once; a fifth is `busy`.
    #[test]
    fn a_fifth_ask_is_busy() {
        let open: Vec<PairingAsk> = (0..4).map(ask).collect();
        assert_eq!(MAX_ASKS, 4);
        assert_eq!(may_ask(&open[..3]), Ok(()));
        assert_eq!(may_ask(&open), Err(PairRefusal::Busy));
    }

    /// D15: an ask waits its 10 minutes, and not a millisecond more.
    #[test]
    fn an_ask_ends_after_ten_minutes() {
        let ask = ask(1);
        assert!(ask.waits_at(&at("2026-11-09T12:09:59.999Z")));
        assert!(!ask.waits_at(&at("2026-11-09T12:10:00.000Z")));
    }

    /// D5: the code is in the fragment, which a browser never sends to a server.
    #[test]
    fn the_pair_url_holds_the_code_in_the_fragment() {
        let code = PairingCode::from_bits([0; 5]);
        assert_eq!(
            pair_url("desk.tail-example.invalid", &code),
            "https://desk.tail-example.invalid/#pair=00000000"
        );
    }

    fn device(id: &str, seen: &str) -> Device {
        Device {
            id: DeviceId::new(id).unwrap(),
            name: DeviceName::new("Pixel 9").unwrap(),
            paired_by: PairedBy::Code,
            token_hash: Token::from_bytes([7; 32]).hash(),
            paired_at: at(NOW),
            last_seen_at: at(seen),
        }
    }

    #[test]
    fn a_device_name_of_1_to_64_characters_is_kept_as_written() {
        let longest = "é".repeat(MAX_DEVICE_NAME);
        for text in ["P", "Pixel 9", " my phone ", longest.as_str()] {
            assert_eq!(DeviceName::new(text).unwrap().as_str(), text);
        }
    }

    #[test]
    fn a_blank_or_too_long_device_name_is_refused() {
        let too_long = "x".repeat(MAX_DEVICE_NAME + 1);
        for text in ["", "   ", "\u{a0}", too_long.as_str()] {
            assert!(DeviceName::new(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_device_name_with_a_control_character_is_refused() {
        for text in [
            "Pixel\n9",
            "Pixel\t9",
            "Pixel\u{1b}[31m",
            "Pixel\u{7f}",
            "Pixel\u{85}",
        ] {
            assert!(DeviceName::new(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_device_name_reads_through_its_rule() {
        let name: DeviceName = serde_json::from_str("\"Pixel 9\"").unwrap();
        assert_eq!(serde_json::to_string(&name).unwrap(), "\"Pixel 9\"");
        assert!(serde_json::from_str::<DeviceName>("\"a\\nb\"").is_err());
    }

    #[test]
    fn a_pairing_code_is_8_letters_of_the_32_letter_alphabet() {
        for bytes in [[0; 5], [0xff; 5], [0x12, 0x34, 0x56, 0x78, 0x9a]] {
            let code = PairingCode::from_bits(bytes);
            assert_eq!(code.as_str().len(), 8, "{bytes:?}");
            assert!(
                code.as_str().bytes().all(|b| PAIRING_ALPHABET.contains(&b)),
                "{}",
                code.as_str()
            );
        }
        assert_eq!(PairingCode::from_bits([0; 5]).as_str(), "00000000");
        assert_eq!(PairingCode::from_bits([0xff; 5]).as_str(), "ZZZZZZZZ");
    }

    /// Each letter is 5 bits of its own: no letter is more likely than another.
    #[test]
    fn each_5_bits_pick_one_letter() {
        // 0b00001_00010_00011_00100_00101_00110_00111_01000
        let bits: u64 =
            (1 << 35) | (2 << 30) | (3 << 25) | (4 << 20) | (5 << 15) | (6 << 10) | (7 << 5) | 8;
        let bytes = bits.to_be_bytes();
        let code = PairingCode::from_bits([bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]]);
        assert_eq!(code.as_str(), "12345678");
        let code = PairingCode::from_bits([0xf8, 0, 0, 0, 0]);
        assert_eq!(
            code.as_str(),
            "Z0000000",
            "the first 5 bits are the first letter"
        );
    }

    #[test]
    fn the_alphabet_has_32_letters_and_no_look_alikes() {
        let mut letters = PAIRING_ALPHABET.to_vec();
        letters.sort_unstable();
        letters.dedup();
        assert_eq!(letters.len(), 32);
        for absent in *b"ILOU" {
            assert!(!PAIRING_ALPHABET.contains(&absent));
        }
    }

    #[test]
    fn a_code_pairs_in_any_case() {
        let mut pairing = pairing();
        let typed = pairing.code().as_str().to_ascii_lowercase();
        assert_eq!(pairing.try_code(&typed, &at(NOW)), Ok(()));
    }

    /// D5: "the one-time QR code (10 minutes)".
    #[test]
    fn a_pairing_code_lives_ten_minutes() {
        let mut pairing = pairing();
        assert_eq!(pairing.expires_at(), &at("2026-11-09T12:10:00.000Z"));
        let code = pairing.code().as_str().to_owned();
        assert_eq!(
            pairing.try_code(&code, &at("2026-11-09T12:10:00.000Z")),
            Err(PairRefusal::Expired),
            "at 10 minutes it is expired"
        );
        assert_eq!(
            pairing.try_code(&code, &at("2026-11-09T12:09:59.999Z")),
            Ok(()),
            "a millisecond before it pairs"
        );
    }

    /// D15: an ask waits as long as a code lives, and holds no code.
    #[test]
    fn a_pairing_ask_waits_ten_minutes() {
        let id = AskId::from_bytes([0, 1, 2, 3, 0xfc, 0xfd, 0xfe, 0xff]);
        assert_eq!(id.as_str(), "00010203fcfdfeff");
        assert_eq!(AskId::new(id.as_str()).unwrap(), id);
        assert!(AskId::new("0001").is_err());
        let ask = PairingAsk::new(id, DeviceName::new("Safari on iPhone").unwrap(), &at(NOW));
        assert_eq!(ask.asked_at, at(NOW));
        assert_eq!(ask.expires_at, at("2026-11-09T12:10:00.000Z"));
    }

    #[test]
    fn a_code_pairs_once() {
        let mut pairing = pairing();
        let code = pairing.code().as_str().to_owned();
        assert_eq!(pairing.try_code(&code, &at(NOW)), Ok(()));
        assert_eq!(pairing.try_code(&code, &at(NOW)), Err(PairRefusal::Spent));
    }

    #[test]
    fn a_pairing_takes_5_codes_in_total() {
        let mut pairing = pairing();
        let code = pairing.code().as_str().to_owned();
        for _ in 0..5 {
            assert_eq!(
                pairing.try_code("WRONG000", &at(NOW)),
                Err(PairRefusal::Wrong)
            );
        }
        assert_eq!(
            pairing.try_code(&code, &at(NOW)),
            Err(PairRefusal::TooManyTries),
            "the right code after five wrong ones"
        );
    }

    #[test]
    fn a_right_code_on_the_fifth_try_pairs() {
        let mut pairing = pairing();
        let code = pairing.code().as_str().to_owned();
        for _ in 0..4 {
            assert_eq!(pairing.try_code("x", &at(NOW)), Err(PairRefusal::Wrong));
        }
        assert_eq!(pairing.try_code(&code, &at(NOW)), Ok(()));
    }

    #[test]
    fn a_refusal_reads_as_the_close_reason() {
        let words: Vec<String> = [
            PairRefusal::Wrong,
            PairRefusal::Expired,
            PairRefusal::Spent,
            PairRefusal::TooManyTries,
            PairRefusal::Busy,
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            words,
            ["wrong", "expired", "spent", "too many tries", "busy"]
        );
    }

    #[test]
    fn a_token_is_64_hex_digits_and_stored_only_as_its_sha256() {
        let token = Token::from_bytes([0xab; 32]);
        assert_eq!(token.as_str(), "ab".repeat(32));
        let hash = token.hash();
        assert_eq!(hash.as_str().len(), 64);
        assert_ne!(hash.as_str(), token.as_str());
        assert_eq!(hash, TokenHash::of_text(&"ab".repeat(32)));
        assert_eq!(format!("{token:?}"), "Token(..)", "no log shows it");
    }

    #[test]
    fn a_token_hash_is_the_sha256_of_its_text() {
        // SHA-256 of the empty string.
        assert_eq!(
            TokenHash::of_text("").as_str(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn a_device_id_is_16_hex_digits() {
        let id = DeviceId::from_bytes([0, 1, 2, 3, 0xfc, 0xfd, 0xfe, 0xff]);
        assert_eq!(id.as_str(), "00010203fcfdfeff");
        assert_eq!(DeviceId::new(id.as_str()).unwrap(), id);
        for bad in ["", "00010203FCFDFEFF", "0001", "zz010203fcfdfeff"] {
            assert!(DeviceId::new(bad).is_err(), "{bad:?}");
        }
    }

    /// Issue #10: the switch "Paired devices can change commands and instructions" is off in a
    /// new store and in a store written before it, and a store before it keeps no change.
    #[test]
    fn devices_change_what_runs_is_off_by_default_and_in_an_older_store() {
        assert!(!Gateway::default().devices_change_what_runs);
        let older: Gateway = serde_json::from_value(serde_json::json!({
            "settings": {"enabled": true, "port": 18765}, "pairByItself": true, "devices": []
        }))
        .unwrap();
        assert!(!older.devices_change_what_runs);
        assert_eq!(older.changes, Vec::new());
        let on = Gateway {
            devices_change_what_runs: true,
            ..Gateway::default()
        };
        let stored = serde_json::to_value(&on).unwrap();
        assert_eq!(stored["devicesChangeWhatRuns"], true);
        assert_eq!(serde_json::from_value::<Gateway>(stored).unwrap(), on);
    }

    fn change(doc: &str, device: &str) -> RemoteChange {
        crate::domain::remote_edit::WhatRuns {
            rows: vec![crate::domain::repo_setup::SetupRow::Checks],
            ..crate::domain::remote_edit::WhatRuns::default()
        }
        .change(
            crate::domain::InboxId::new(doc).unwrap(),
            DeviceId::new(device).unwrap(),
            DeviceName::new("Pixel 9").unwrap(),
            Some("acme/demo".to_owned()),
            at(NOW),
        )
    }

    /// Issue #10 follow-up: what a Revoke did to each change is kept on it, for the history;
    /// a doc no change names is passed over.
    #[test]
    fn what_a_revoke_did_is_noted_on_each_change() {
        let mut gateway = Gateway::default();
        gateway.note_change(change("d-1", "0000000000000001"));
        gateway.note_change(change("d-2", "0000000000000001"));
        let by = crate::domain::InboxId::new("r-1").unwrap();
        let undone = [
            (
                crate::domain::InboxId::new("d-1").unwrap(),
                super::Undo::Undone { by: by.clone() },
            ),
            (
                crate::domain::InboxId::new("d-2").unwrap(),
                super::Undo::ChangedSince,
            ),
            (
                crate::domain::InboxId::new("d-9").unwrap(),
                super::Undo::ChangedSince,
            ),
        ];

        assert!(gateway.note_undone(&undone));

        assert_eq!(gateway.changes[0].undo, Some(super::Undo::Undone { by }));
        assert_eq!(gateway.changes[1].undo, Some(super::Undo::ChangedSince));
        assert!(!gateway.note_undone(&[]));
    }

    /// Issue #10: each remote change is kept once, its notice open, the newest
    /// [`MAX_REMOTE_CHANGES`] of them; Keep closes one notice and keeps the change.
    #[test]
    fn a_remote_change_is_noted_once_and_kept_by_the_desktop() {
        let mut gateway = Gateway::default();
        assert!(gateway.note_change(change("d-1", "0000000000000001")));
        assert!(
            !gateway.note_change(change("d-1", "0000000000000001")),
            "the same doc again (a resend) is one change"
        );
        assert_eq!(gateway.changes.len(), 1);
        assert!(gateway.keep_change(&crate::domain::InboxId::new("d-1").unwrap()));
        assert!(!gateway.changes[0].open, "its notice closed");
        assert_eq!(gateway.changes.len(), 1, "the change stays in its history");
        assert!(
            !gateway.keep_change(&crate::domain::InboxId::new("d-1").unwrap()),
            "no open notice"
        );
        for n in 2..=(MAX_REMOTE_CHANGES + 1) {
            gateway.note_change(change(&format!("d-{n}"), "0000000000000001"));
        }
        assert_eq!(gateway.changes.len(), MAX_REMOTE_CHANGES);
        assert_eq!(gateway.changes[0].doc.as_str(), "d-2", "the oldest went");
    }

    /// Issue #10: Revoke on a remote change's notice ends the device's access, and closes
    /// every open notice of that device; another device's stays open.
    #[test]
    fn a_revoke_closes_the_devices_notices() {
        let mut gateway = Gateway {
            devices: vec![
                device("0000000000000001", NOW),
                device("0000000000000002", NOW),
            ],
            ..Gateway::default()
        };
        gateway.note_change(change("d-1", "0000000000000001"));
        gateway.note_change(change("d-2", "0000000000000002"));

        assert!(gateway.revoke(&DeviceId::new("0000000000000001").unwrap()));

        assert_eq!(gateway.devices.len(), 1);
        let open: Vec<_> = gateway
            .changes
            .iter()
            .map(|change| (change.doc.as_str(), change.open))
            .collect();
        assert_eq!(open, [("d-1", false), ("d-2", true)]);
    }

    #[test]
    fn the_gateway_starts_off_on_port_18765() {
        let settings = GatewaySettings::default();
        assert_eq!((settings.enabled, settings.port()), (false, 18765));
        assert_eq!(DEFAULT_GATEWAY_PORT, 18765);
        assert_eq!(Gateway::default().devices, Vec::new());
        assert_eq!(Gateway::default().pair_by_itself, PAIR_BY_ITSELF_DEFAULT);
    }

    #[test]
    fn a_port_below_1024_is_refused() {
        assert_eq!(GatewaySettings::new(true, 1023), Err(PortRefusal(1023)));
        assert_eq!(GatewaySettings::new(true, 1024).unwrap().port(), 1024);
        assert_eq!(GatewaySettings::new(false, 65535).unwrap().port(), 65535);
        assert!(
            serde_json::from_str::<GatewaySettings>(r#"{"enabled": true, "port": 80}"#).is_err(),
            "a stored one too"
        );
    }

    #[test]
    fn a_revoked_device_and_its_hash_are_gone() {
        let mut gateway = Gateway {
            devices: vec![
                device("0000000000000001", NOW),
                device("0000000000000002", NOW),
            ],
            ..Gateway::default()
        };
        assert!(gateway.revoke(&DeviceId::new("0000000000000001").unwrap()));
        let auths = gateway.auths();
        let ids: Vec<&str> = auths.iter().map(|auth| auth.id.as_str()).collect();
        assert_eq!(ids, ["0000000000000002"]);
        assert!(!gateway.revoke(&DeviceId::new("0000000000000001").unwrap()));
    }

    #[test]
    fn a_sight_is_kept_only_once_the_stored_one_is_over_60_s_old() {
        let id = DeviceId::new("0000000000000001").unwrap();
        let mut gateway = Gateway {
            devices: vec![device(id.as_str(), NOW)],
            ..Gateway::default()
        };
        assert!(!gateway.seen(&id, &at("2026-11-09T12:01:00.000Z")), "60 s");
        assert!(gateway.seen(&id, &at("2026-11-09T12:01:00.001Z")));
        assert_eq!(
            gateway.devices[0].last_seen_at,
            at("2026-11-09T12:01:00.001Z")
        );
        assert!(!gateway.seen(&DeviceId::new("0000000000000009").unwrap(), &at(NOW)));
    }

    #[test]
    fn a_stored_device_holds_its_hash_and_no_token() {
        let device = device("0000000000000001", NOW);
        let stored = serde_json::to_value(&device).unwrap();
        assert_eq!(
            stored.as_object().unwrap().keys().collect::<Vec<_>>(),
            [
                "id",
                "lastSeenAt",
                "name",
                "pairedAt",
                "pairedBy",
                "tokenHash"
            ]
        );
        assert_eq!(stored["pairedBy"], "code");
        assert_eq!(serde_json::from_value::<Device>(stored).unwrap(), device);
    }

    /// Schema 11: the store's keys are `settings`, `pairByItself` and `devices` (issue #10's
    /// `devicesChangeWhatRuns` only while on, `changes` only once a device made one); a gateway
    /// stored before (no `pairByItself`, no device's `pairedBy`) reads with the switch at its
    /// default and each device paired with a code.
    #[test]
    fn the_stored_gateway_keeps_the_switch_beside_the_settings() {
        let stored = serde_json::to_value(Gateway::default()).unwrap();
        assert_eq!(
            stored.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["devices", "pairByItself", "settings"]
        );
        let mut old = serde_json::to_value(Gateway {
            devices: vec![device("0000000000000001", NOW)],
            ..Gateway::default()
        })
        .unwrap();
        old.as_object_mut().unwrap().remove("pairByItself");
        old["devices"][0]
            .as_object_mut()
            .unwrap()
            .remove("pairedBy");
        let read: Gateway = serde_json::from_value(old).unwrap();
        assert_eq!(read.pair_by_itself, PAIR_BY_ITSELF_DEFAULT);
        // No `everOn` (final review, Task 15 M1): a paired device shows it was on all the same.
        assert!(!read.ever_on);
        assert!(read.was_ever_on());
        assert!(!Gateway::default().was_ever_on());
        assert_eq!(read.devices[0].paired_by, PairedBy::Code);
        assert_eq!(
            serde_json::to_value([PairedBy::Code, PairedBy::Itself]).unwrap(),
            serde_json::json!(["code", "itself"])
        );
    }
}

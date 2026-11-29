//! The gateway's domain: what a remote client (a paired device's browser) is to the engine.
//!
//! Remote Part B, Task 5 made [`DeviceName`] alone, for the remote mark on an `approval`
//! (Ruling RB-1, RB-2). Task 3 adds the gateway's stored settings and devices ([`Gateway`]),
//! the tokens a device holds ([`Token`], stored only as its [`TokenHash`]) and the pairing
//! ([`Pairing`]): one code at a time, held in the actor's memory, never in the store. Every
//! rule here is pure: the randomness a code, a token or a device id needs is handed in.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest as _, Sha256};
use ts_rs::TS;

use super::Timestamp;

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

/// How long a pairing code is good for: 5 minutes, in milliseconds.
pub(crate) const PAIRING_TTL_MS: i64 = 5 * 60 * 1000;

/// How many codes a pairing takes in total, right or wrong.
pub(crate) const PAIRING_TRIES: u8 = 5;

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

/// A paired device, as the store keeps it: its token only as a hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// Its id.
    pub id: DeviceId,
    /// The name the user gave it at `gateway.pair`.
    pub name: DeviceName,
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

/// The gateway as the store keeps it: its settings and the paired devices, in pairing order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gateway {
    /// Whether it listens, and where.
    pub settings: GatewaySettings,
    /// The paired devices.
    pub devices: Vec<Device>,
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

    /// Forgets device `id`, its hash with it; `false` when no device has that id.
    pub fn revoke(&mut self, id: &DeviceId) -> bool {
        let before = self.devices.len();
        self.devices.retain(|device| device.id != *id);
        self.devices.len() != before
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
}

/// The one pending pairing: the name `gateway.pair` gave, its code, until when it is good,
/// and how many codes it took. The actor holds it in memory; a new `gateway.pair` replaces it.
#[derive(Debug, Clone)]
pub struct Pairing {
    name: DeviceName,
    code: PairingCode,
    expires_at: Timestamp,
    tries: u8,
    spent: bool,
}

impl Pairing {
    /// A pairing of a device to be called `name`, asked at `now`, with `code`.
    #[must_use]
    pub fn new(name: DeviceName, now: &Timestamp, code: PairingCode) -> Self {
        Self {
            name,
            code,
            expires_at: Timestamp::from_epoch_millis(now.epoch_millis() + PAIRING_TTL_MS),
            tries: 0,
            spent: false,
        }
    }

    /// The device's name to be.
    #[must_use]
    pub fn name(&self) -> &DeviceName {
        &self.name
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

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_GATEWAY_PORT, Device, DeviceId, DeviceName, Gateway, GatewaySettings,
        MAX_DEVICE_NAME, PAIRING_ALPHABET, PairRefusal, Pairing, PairingCode, PortRefusal, Token,
        TokenHash,
    };
    use crate::domain::Timestamp;

    const NOW: &str = "2026-11-09T12:00:00.000Z";

    fn at(text: &str) -> Timestamp {
        Timestamp::new(text).unwrap()
    }

    fn pairing() -> Pairing {
        Pairing::new(
            DeviceName::new("Pixel 9").unwrap(),
            &at(NOW),
            PairingCode::from_bits([0x12, 0x34, 0x56, 0x78, 0x9a]),
        )
    }

    fn device(id: &str, seen: &str) -> Device {
        Device {
            id: DeviceId::new(id).unwrap(),
            name: DeviceName::new("Pixel 9").unwrap(),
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

    #[test]
    fn a_code_is_good_for_5_minutes() {
        let mut pairing = pairing();
        assert_eq!(pairing.expires_at(), &at("2026-11-09T12:05:00.000Z"));
        let code = pairing.code().as_str().to_owned();
        assert_eq!(
            pairing.try_code(&code, &at("2026-11-09T12:05:00.000Z")),
            Err(PairRefusal::Expired),
            "at 5 minutes it is expired"
        );
        assert_eq!(
            pairing.try_code(&code, &at("2026-11-09T12:04:59.999Z")),
            Ok(()),
            "a millisecond before it pairs"
        );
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
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(words, ["wrong", "expired", "spent", "too many tries"]);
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

    #[test]
    fn the_gateway_starts_off_on_port_18765() {
        let settings = GatewaySettings::default();
        assert_eq!((settings.enabled, settings.port()), (false, 18765));
        assert_eq!(DEFAULT_GATEWAY_PORT, 18765);
        assert_eq!(Gateway::default().devices, Vec::new());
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
            ["id", "lastSeenAt", "name", "pairedAt", "tokenHash"]
        );
        assert_eq!(serde_json::from_value::<Device>(stored).unwrap(), device);
    }
}

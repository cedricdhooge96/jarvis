//! The gateway's request ids: a remote client's `req` renamed `web<conn>-<req>`, so the writer
//! routes its reply back to connection `conn` and two clients' identical ids never meet.
//!
//! This type is the one owner of the form: the gateway builds it ([`GatewayReqId`]'s
//! `Display`), the writer reads it back ([`GatewayReqId::parse`]), and the gate refuses any
//! id a source sends in it ([`GatewayReqId::claims`]).

use std::fmt;

/// The prefix of every gateway request id.
const PREFIX: &str = "web";

/// A remote client's request id as the gateway renamed it: `web<conn>-<req>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatewayReqId<'a> {
    /// The connection the request came on.
    pub conn: u64,
    /// The client's own id.
    pub req: &'a str,
}

impl<'a> GatewayReqId<'a> {
    /// `id` as `web<conn>-<req>`; none for any other id, and none when `conn` is no `u64`
    /// (an id [`claims`](Self::claims) still refuses).
    #[must_use]
    pub fn parse(id: &'a str) -> Option<Self> {
        let (digits, req) = split(id)?;
        // The digits are ASCII digits only, so no sign or space reaches the parse.
        let conn = digits.parse().ok()?;
        Some(Self { conn, req })
    }

    /// Whether `id` has the gateway's form, `^web\d+-` (`\d` an ASCII digit), whatever its
    /// number: no source may send one, however long its digits run.
    #[must_use]
    pub fn claims(id: &str) -> bool {
        split(id).is_some()
    }
}

impl fmt::Display for GatewayReqId<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{PREFIX}{}-{}", self.conn, self.req)
    }
}

/// `web<digits>-<req>` as `(digits, req)`: one or more ASCII digits, then `-`.
fn split(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix(PREFIX)?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    // `digits` counts ASCII bytes, so both splits fall on character boundaries.
    let (number, after) = rest.split_at(digits);
    Some((number, after.strip_prefix('-')?))
}

#[cfg(test)]
mod tests {
    use super::GatewayReqId;

    #[test]
    fn an_id_built_reads_back_as_its_connection_and_request() {
        let id = GatewayReqId {
            conn: 12,
            req: "withdraw-a",
        };

        let text = id.to_string();

        assert_eq!(text, "web12-withdraw-a");
        assert_eq!(GatewayReqId::parse(&text), Some(id));
        assert!(GatewayReqId::claims(&text));
    }

    #[test]
    fn an_empty_request_after_the_dash_is_still_the_gateways() {
        assert_eq!(
            GatewayReqId::parse("web12-"),
            Some(GatewayReqId { conn: 12, req: "" })
        );
    }

    #[test]
    fn an_id_that_only_starts_like_the_gateways_is_none() {
        for id in [
            "webhook-1",
            "web-1",
            "web1x-2",
            "web12",
            "Web1-r",
            "r-web1-2",
            "web+1-r",
            "web 1-r",
            // Arabic-Indic and full-width digits are no ASCII digits.
            "web\u{0661}-r",
            "web\u{ff11}-r",
            "",
        ] {
            assert_eq!(GatewayReqId::parse(id), None, "{id}");
            assert!(!GatewayReqId::claims(id), "{id}");
        }
    }

    /// A number past `u64` reads as no connection, but the form is still the gateway's: no
    /// source may send it, so the gate and the router never disagree on who owns it.
    #[test]
    fn a_connection_past_u64_is_claimed_but_routes_nowhere() {
        let id = "web99999999999999999999999-r";

        assert!(GatewayReqId::claims(id));
        assert_eq!(GatewayReqId::parse(id), None);
    }
}

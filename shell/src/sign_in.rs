//! The sign-in addresses the shell opens in the desktop's browser (D7, P5-R13, ruling P5-C9).
//!
//! A tool's sign-in (`gh auth login --web`, `claude auth login`) prints an address the HUD shows
//! with Sign in. The HUD opens it through the shell's own command `open_sign_in`
//! (`commands.rs`), never through the opener plugin's wide scope, which the QA links need for any
//! `https` address (`capabilities/main.json`). The command opens an address only by one of two
//! rules, never a prefix or a host alone:
//!
//! - GitHub's device page, [`SIGN_IN_ADDRESSES`], compared as an exact string: no other path, no
//!   query, no fragment, no other case.
//! - Claude Code's sign-in page ([`is_claude_sign_in`], check C1 of 2026-11-28): its address
//!   carries a query of its own for each sign-in, so it is parsed and each part is checked.
//!
//! Any other address is refused, and the HUD's row offers Copy the command.

use url::Url;

/// The exact addresses `open_sign_in` opens: GitHub's device page (`gh auth login --web`).
pub const SIGN_IN_ADDRESSES: &[&str] = &["https://github.com/login/device"];

/// Claude Code's sign-in page (C1): `https://claude.ai/oauth/authorize?<query>`.
const CLAUDE_HOST: &str = "claude.ai";
const CLAUDE_PATH: &str = "/oauth/authorize";

/// Why `open_sign_in` opened nothing. The text never holds the address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SignInRefusal {
    /// The address is neither exactly one of [`SIGN_IN_ADDRESSES`] nor Claude Code's sign-in.
    #[error("Jarvis opens only a tool's own sign-in page; copy the command instead")]
    NotASignInAddress,
}

/// The address to open for `url`: the listed address it is exactly, or Claude Code's sign-in
/// address as `url::Url` writes it (the form that was checked is the form that opens).
///
/// # Errors
///
/// [`SignInRefusal::NotASignInAddress`] for any other text.
pub fn sign_in_address(url: &str) -> Result<String, SignInRefusal> {
    if let Some(address) = SIGN_IN_ADDRESSES.iter().find(|address| **address == url) {
        return Ok((*address).to_owned());
    }
    Url::parse(url)
        .ok()
        .filter(is_claude_sign_in)
        .map(String::from)
        .ok_or(SignInRefusal::NotASignInAddress)
}

/// Whether `url` is Claude Code's sign-in page: `https`, the host exactly `claude.ai` (no other
/// name under it, no trailing dot), no port, no user or password, the path exactly
/// `/oauth/authorize` (after the parser resolved any `..`), any query, and no fragment.
fn is_claude_sign_in(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some(CLAUDE_HOST)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == CLAUDE_PATH
        && url.fragment().is_none()
}

#[cfg(test)]
mod tests {
    use super::{SignInRefusal, sign_in_address};

    const REFUSED: Result<String, SignInRefusal> = Err(SignInRefusal::NotASignInAddress);

    #[test]
    fn the_opener_takes_only_the_exact_sign_in_addresses() {
        assert_eq!(
            sign_in_address("https://github.com/login/device").as_deref(),
            Ok("https://github.com/login/device")
        );
        for url in [
            "",
            "https://github.com/login/device/",
            "https://github.com/login/device?user_code=ABCD-1234",
            "https://github.com/login/device#code",
            "HTTPS://GITHUB.COM/login/device",
            "http://github.com/login/device",
            " https://github.com/login/device",
            "https://github.com/login/device\n",
            "https://github.com:443/login/device",
            "https://github.com.evil.test/login/device",
            "https://evil.test/?https://github.com/login/device",
            "https://github.com@evil.test/login/device",
            "file:///etc/passwd",
        ] {
            assert_eq!(sign_in_address(url), REFUSED, "{url:?}");
        }
    }

    #[test]
    fn the_opener_refuses_another_page_on_github_com() {
        for url in [
            "https://github.com/someone/page",
            "https://github.com/",
            "https://github.com/login",
            "https://github.com/settings/tokens",
        ] {
            assert_eq!(sign_in_address(url), REFUSED, "{url}");
        }
    }

    #[test]
    fn the_opener_refuses_the_device_address_with_another_path() {
        for url in [
            "https://github.com/login/device/select_account",
            "https://github.com/login/devices",
            "https://github.com/login/device/../../someone/page",
            "https://github.com/login/oauth/authorize",
        ] {
            assert_eq!(sign_in_address(url), REFUSED, "{url}");
        }
    }

    /// The shape C1 read (2026-11-28): `https://claude.ai/oauth/authorize?<a query of its own
    /// for each sign-in>`. The query here is a made-up one of that shape.
    const CLAUDE: &str = "https://claude.ai/oauth/authorize?code=true&client_id=c0ffee&response_type=code&redirect_uri=https%3A%2F%2Fconsole.anthropic.com%2Foauth%2Fcode%2Fcallback&scope=user%3Ainference&code_challenge=abc123&code_challenge_method=S256&state=s7a7e";

    #[test]
    fn the_opener_takes_claude_code_s_sign_in_address_with_its_query() {
        assert_eq!(sign_in_address(CLAUDE).as_deref(), Ok(CLAUDE));
        assert_eq!(
            sign_in_address("https://claude.ai/oauth/authorize").as_deref(),
            Ok("https://claude.ai/oauth/authorize")
        );
    }

    #[test]
    fn the_opener_refuses_an_address_near_claude_code_s() {
        for url in [
            "https://claude.ai.evil.com/oauth/authorize?x",
            "https://evil@claude.ai/oauth/authorize",
            "https://evil:pw@claude.ai/oauth/authorize?x",
            "https://claude.ai:444/oauth/authorize",
            "https://claude.ai/oauth/authorize/../x",
            "http://claude.ai/oauth/authorize?x",
            "https://claude.ai/other?x",
            "https://claude.ai/oauth/authorize/?x",
            "https://claude.ai/oauth/authorizex?x",
            "https://claude.ai/oauth/authorize?x#y",
            "https://claude.ai/oauth/authorize#y",
            "https://www.claude.ai/oauth/authorize?x",
            "https://claude.ai./oauth/authorize?x",
            "https://evil.test/https://claude.ai/oauth/authorize?x",
            "https://evil.test/?https://claude.ai/oauth/authorize",
            "claude.ai/oauth/authorize?x",
        ] {
            assert_eq!(
                sign_in_address(url),
                Err(SignInRefusal::NotASignInAddress),
                "{url}"
            );
        }
    }
}

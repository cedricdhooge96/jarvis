//! A GitHub client against the fake GitHub, as the `github*.rs` tests make one: a back-off base
//! of 20 ms (60 s on GitHub) with no jitter, so a test that waits a back-off out stays quick.
//! Included by `github.rs`, `github_board.rs`, `github_rating.rs` and `github_logs.rs`.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap inside #[test] fns only, not in the helpers they share"
)]

use std::sync::Arc;
use std::time::Duration;

use jarvis_engine::domain::BackOff;
use jarvis_engine::github::{GithubClient, GithubOptions, Token, TokenFuture, TokenSource, Url};
use jarvis_engine::store::SystemClock;
use testkit::github::FakeGithub;

/// The token [`Fixed`] hands out.
pub const TOKEN: &str = "gho_acme_secret_1234";

/// Hands out [`TOKEN`], always.
pub struct Fixed;

impl TokenSource for Fixed {
    fn token(&self) -> TokenFuture<'_> {
        Box::pin(async { Ok(Token::new(TOKEN)) })
    }
}

/// The write guard off, the back-off at 20 ms, no jitter.
pub fn options() -> GithubOptions {
    GithubOptions {
        back_off: BackOff {
            base: Duration::from_millis(20),
        },
        jitter: || 0.0,
        ..GithubOptions::default()
    }
}

pub fn client_with(
    fake: &FakeGithub,
    tokens: Arc<dyn TokenSource>,
    options: GithubOptions,
) -> GithubClient {
    GithubClient::new(
        Url::parse(fake.url()).unwrap(),
        tokens,
        Arc::new(SystemClock),
        options,
    )
}

pub fn client(fake: &FakeGithub) -> GithubClient {
    client_with(fake, Arc::new(Fixed), options())
}

/// [`client`] with the write guard on.
pub fn guarded(fake: &FakeGithub) -> GithubClient {
    client_with(
        fake,
        Arc::new(Fixed),
        GithubOptions {
            write_guard: true,
            ..options()
        },
    )
}

pub fn fake_serving(fixtures: &[&str]) -> FakeGithub {
    let fake = FakeGithub::start().unwrap();
    for name in fixtures {
        fake.serve_fixture(name).unwrap();
    }
    fake
}

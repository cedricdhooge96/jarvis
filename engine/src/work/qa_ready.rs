//! The QA readiness check's request (issue #84, `domain::qa_ready`): one `GET` of the card's
//! address with the Setup's path, from this machine, as the user's browser opens the card's link
//! (a QA address in place of `localhost`, or the QA tunnel of an `ssh` machine). With a saved
//! session, its cookies go with the request: the session file is read from the Worker's worktree
//! on the Item's machine. The verdict is the domain's; this module only reads, and sends one
//! [`WorkOutcome::QaReadyChecked`].
//!
//! No redirect is followed (a redirect to a sign-in page is the answer), no proxy is used (the
//! address is this machine's, a tailnet's or a tunnel's), and a refused connect is tried again for
//! a few seconds: a QA tunnel opens with the card, beside this check.

use std::path::Path;
use std::time::Duration;

use crate::domain::qa_ready::{QaReadyCheck, QaReadyRead, session_cookies};
use crate::domain::worker::{WorkerName, worktree_of};
use crate::domain::{HostName, ItemId, QuestionId, RepoName, Timestamp, WorkOutcome};
use crate::host::{HostTokens, RatingHost};

/// How long one request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a connect may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// How long refused connects are tried again: a QA tunnel opens with the card.
const CONNECT_RETRY_FOR: Duration = Duration::from_secs(10);

/// The wait between two tries of a refused connect.
const CONNECT_RETRY_EVERY: Duration = Duration::from_millis(500);

/// The largest session file read.
const MAX_SESSION_BYTES: u64 = 256 * 1024;

/// One readiness check, as the actor builds it from the store ([`Work::CheckQaReady`] with the
/// card's address, the Setup's check and the Item's machine).
///
/// [`Work::CheckQaReady`]: crate::domain::Work::CheckQaReady
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaReadyOrder {
    /// The Item.
    pub item: ItemId,
    /// Its open `qa` Question.
    pub question: QuestionId,
    /// When the check was asked: its key.
    pub at: Timestamp,
    /// The address the request asks (`qa_ready::check_url`); none: the card's address is none.
    pub url: Option<String>,
    /// The Setup's check.
    pub check: QaReadyCheck,
    /// Its repository: the host of its clone holds the worktree.
    pub repo: RepoName,
    /// Its Worker's name: the worktree the session file is in.
    pub name: WorkerName,
    /// The machine the Item's work runs on; none: the first that holds the clone.
    pub host: Option<HostName>,
}

/// Runs the check of `order` (see the module's doc).
pub(super) async fn check(hosts: HostTokens, order: QaReadyOrder) -> WorkOutcome {
    let read = read_of(&hosts, &order).await;
    tracing::info!(item = %order.item, ?read, "the QA readiness check read");
    WorkOutcome::QaReadyChecked {
        item: order.item,
        question: order.question,
        at: order.at,
        read,
    }
}

async fn read_of(hosts: &HostTokens, order: &QaReadyOrder) -> QaReadyRead {
    let Some(url) = order.url.as_deref() else {
        return QaReadyRead::NoAnswer("the card has no address".to_owned());
    };
    let cookies = match &order.check.session {
        None => None,
        Some(session) => match session_of(hosts, order, &session.file).await {
            Ok(cookies) => Some(cookies),
            Err(why) => return QaReadyRead::SessionGone(why),
        },
    };
    get(url, cookies.as_deref()).await
}

/// The `Cookie` header of the session file `file` in the Worker's worktree, or why it is gone.
async fn session_of(
    hosts: &HostTokens,
    order: &QaReadyOrder,
    file: &str,
) -> Result<String, String> {
    let (clone, client) = match hosts.rating_host_on(&order.repo, order.host.as_ref()) {
        RatingHost::Ready { clone, client, .. } | RatingHost::Unfit { clone, client, .. } => {
            (clone, client)
        }
        RatingHost::Down { host } => return Err(format!("{host} is down")),
        RatingHost::NoClone => return Err(crate::host::no_clone_reason(order.host.as_ref())),
    };
    let path = worktree_of(&clone, &order.name).join(Path::new(file));
    let read = client
        .read(&path, MAX_SESSION_BYTES)
        .await
        .map_err(|error| format!("the session file did not read: {error}"))?
        .ok_or_else(|| format!("no session file at {file}"))?;
    let text =
        String::from_utf8(read.bytes).map_err(|_| "the session file is no text".to_owned())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        });
    session_cookies(&text, now)
}

/// One `GET` of `url` with `cookies`: its status, or why nothing answered. A refused connect is
/// tried again for [`CONNECT_RETRY_FOR`].
async fn get(url: &str, cookies: Option<&str>) -> QaReadyRead {
    get_within(url, cookies, CONNECT_RETRY_FOR).await
}

/// [`get`], a refused connect tried again for `retry_for`.
async fn get_within(url: &str, cookies: Option<&str>, retry_for: Duration) -> QaReadyRead {
    let client = match client() {
        Ok(client) => client,
        Err(why) => return QaReadyRead::NoAnswer(why),
    };
    let deadline = tokio::time::Instant::now() + retry_for;
    loop {
        let mut request = client.get(url);
        if let Some(cookies) = cookies {
            request = request.header(reqwest::header::COOKIE, cookies);
        }
        match request.send().await {
            Ok(response) => {
                return QaReadyRead::Answered {
                    status: response.status().as_u16(),
                    with_session: cookies.is_some(),
                };
            }
            Err(error) if error.is_connect() && tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(CONNECT_RETRY_EVERY).await;
            }
            Err(error) => return QaReadyRead::NoAnswer(why_not(&error)),
        }
    }
}

/// Why a request got no answer, in a few words.
fn why_not(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "timed out".to_owned()
    } else if error.is_connect() {
        "connection refused".to_owned()
    } else if error.is_builder() {
        "not an address".to_owned()
    } else {
        "the request failed".to_owned()
    }
}

/// The check's client: no redirect, no proxy, short timeouts.
fn client() -> Result<reqwest::Client, String> {
    // rustls takes its crypto from the process default; `ring` is the one built in (as the
    // GitHub client's). A second client finds it installed, which is the `Err` ignored here.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(concat!("jarvis-engine/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| format!("the request cannot start: {error}"))
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// A server on a free port that answers each request with `status` and a `Location` to
    /// `/login`; the request heads it read come back on the channel.
    async fn server(status: u16) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut head = vec![0_u8; 4096];
                let read = socket.read(&mut head).await.unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&head[..read]).into_owned());
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nLocation: /login\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    #[tokio::test]
    async fn a_500_is_read_as_its_status() {
        let (base, _) = server(500).await;

        let read = get(&format!("{base}/api/me"), None).await;

        assert_eq!(
            read,
            QaReadyRead::Answered {
                status: 500,
                with_session: false
            }
        );
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed_and_the_cookies_go_with_the_request() {
        let (base, mut heads) = server(302).await;

        let read = get(&format!("{base}/api/me"), Some("sid=a1; tab=c3")).await;

        assert_eq!(
            read,
            QaReadyRead::Answered {
                status: 302,
                with_session: true
            }
        );
        let head = heads.recv().await.unwrap();
        assert!(head.starts_with("GET /api/me HTTP/1.1"), "{head}");
        assert!(
            head.to_lowercase().contains("cookie: sid=a1; tab=c3"),
            "{head}"
        );
        assert!(heads.try_recv().is_err(), "the redirect was not followed");
    }

    #[tokio::test]
    async fn nothing_listening_is_no_answer_after_the_retries() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let url = format!("http://127.0.0.1:{port}/api/me");
        let read = get_within(&url, None, Duration::from_secs(1)).await;

        assert_eq!(read, QaReadyRead::NoAnswer("connection refused".to_owned()));
    }
}

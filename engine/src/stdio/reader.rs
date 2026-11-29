//! The reader: stdin to [`Inbound`] lines, one per newline, each at most 32 MiB.

use std::io;

use serde::Deserialize as _;
use serde_json::Value;
use tokio::io::AsyncRead;
use tokio::sync::mpsc;

use super::Inbound;
use crate::lines::{Line, LineReader};
use crate::protocol::GatewayReqId;
use crate::protocol::gate::{Source, admit};
use crate::protocol::{ErrorCode, MAX_LINE_BYTES, ProtocolError, Request, unread_request};

/// Reads `input` until it ends, sending each line to the actor.
///
/// A line over [`MAX_LINE_BYTES`] becomes a `too_large` error and a line that is not UTF-8 a
/// `protocol` one, both without `req` (the line is not read); a request the gate refuses for
/// [`Source::Stdin`] becomes its refusal under its `req`. A `req` of the gateway's shape
/// (`web<n>-`) is never answered under: the router would hand the refusal to connection `n`,
/// so it goes with no `req`, as a line with no id does. Reading goes on after each.
///
/// # Errors
/// An I/O error of `input`.
pub(super) async fn run<R: AsyncRead + Unpin>(
    input: R,
    requests: mpsc::Sender<Inbound>,
) -> io::Result<()> {
    let mut lines = LineReader::new(input, MAX_LINE_BYTES);
    while let Some(line) = lines.next().await? {
        let inbound = match line {
            Line::Text(line) => {
                tracing::trace!(bytes = line.len(), "line read");
                parse(&line)
            }
            // The error reply reports these, and the actor logs it with every refusal.
            Line::TooLong => unreadable(
                None,
                ErrorCode::TooLarge,
                "the line is over 32 MiB".to_owned(),
            ),
            Line::NotUtf8(_) => unreadable(None, ErrorCode::Protocol, "not UTF-8".to_owned()),
        };
        // Awaiting the bounded queue holds the next read back while the actor is busy.
        if requests.send(inbound).await.is_err() {
            // The actor stopped; nothing reads requests any more.
            return Ok(());
        }
    }
    Ok(())
}

/// A line as a request, or as the error that answers it. The `req` of a JSON object that is
/// not a request, or of a request the gate refuses, is kept, so the caller can match the error
/// to what it sent.
fn parse(line: &str) -> Inbound {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => return unreadable(None, ErrorCode::Protocol, format!("not JSON: {error}")),
    };
    let req = value.get("req").and_then(Value::as_str).map(str::to_owned);
    let request = match Request::deserialize(&value) {
        Ok(request) => request,
        Err(error) => {
            let error = unread_request(&value, &error);
            return unreadable(req, error.code, error.message);
        }
    };
    match admit(&request, Source::Stdin) {
        Ok(()) => Inbound::Request(Box::new(request)),
        Err(refusal) => {
            let error: ProtocolError = refusal.into();
            unreadable(req, error.code, error.message)
        }
    }
}

fn unreadable(req: Option<String>, code: ErrorCode, message: String) -> Inbound {
    Inbound::Unreadable {
        req: req.filter(|req| !GatewayReqId::claims(req)),
        error: ProtocolError { code, message },
    }
}

#[cfg(test)]
mod tests {
    use super::{Inbound, run};
    use crate::protocol::{ErrorCode, MAX_LINE_BYTES, PROTOCOL_VERSION, Request};
    use tokio::sync::mpsc;

    async fn read_all(input: Vec<u8>) -> Vec<Inbound> {
        let (tx, mut rx) = mpsc::channel(8);
        let reader = tokio::spawn(run(std::io::Cursor::new(input), tx));
        let mut lines = Vec::new();
        while let Some(line) = rx.recv().await {
            lines.push(line);
        }
        reader.await.unwrap().unwrap();
        lines
    }

    fn code(inbound: &Inbound) -> Option<ErrorCode> {
        match inbound {
            Inbound::Unreadable { error, .. } => Some(error.code),
            Inbound::Request(_)
            | Inbound::Remote { .. }
            | Inbound::Engine(_)
            | Inbound::Gateway(_)
            | Inbound::InputEnded => None,
        }
    }

    #[tokio::test]
    async fn a_line_over_the_cap_is_too_large_and_reading_goes_on() {
        let mut input = vec![b'x'; MAX_LINE_BYTES + 1];
        input.extend_from_slice(b"\n{\"type\":\"hello\",\"req\":\"h\",\"protocol\":1}\n");
        let lines = read_all(input).await;
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(code(&lines[0]), Some(ErrorCode::TooLarge));
        assert!(
            matches!(&lines[1], Inbound::Request(request) if matches!(**request, Request::Hello { .. }))
        );
    }

    #[tokio::test]
    async fn a_line_that_is_not_utf8_is_a_protocol_error_and_reading_goes_on() {
        let lines =
            read_all(b"\xff\xfe\n{\"type\":\"asset.get\",\"req\":\"g\",\"id\":\"a\"}\n".to_vec())
                .await;
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(code(&lines[0]), Some(ErrorCode::Protocol));
        assert!(matches!(
            &lines[1],
            Inbound::Request(request) if matches!(**request, Request::AssetGet { .. })
        ));
    }

    /// A `web<n>-` id is the gateway's: answered under it, the refusal would be routed to
    /// connection n. It is answered with no `req`, as a line with no id is, whatever the reason.
    #[tokio::test]
    async fn a_gateway_id_on_stdin_is_answered_with_no_req() {
        let lines = read_all(
            b"{\"type\":\"asset.get\",\"req\":\"web3-r-1\",\"id\":\"a\"}\n\
              {\"type\":\"inbox.shout\",\"req\":\"web4-r-2\"}\n"
                .to_vec(),
        )
        .await;
        assert_eq!(lines.len(), 2, "{lines:?}");
        for line in &lines {
            let Inbound::Unreadable { req, .. } = line else {
                panic!("{lines:?}");
            };
            assert_eq!(req.as_deref(), None, "{lines:?}");
        }
        assert_eq!(code(&lines[0]), Some(ErrorCode::Invalid));
        assert_eq!(code(&lines[1]), Some(ErrorCode::Protocol));
    }

    #[tokio::test]
    async fn an_approval_naming_a_device_is_unreadable() {
        let doc = include_str!("../../../fixtures/samples/inbox-approval-remote.json");
        let line = format!(
            "{{\"type\":\"inbox.add\",\"req\":\"r-1\",\"id\":\"1793353560000-approval-ab12\",\"doc\":{}}}\n",
            doc.replace('\n', "")
        );
        let lines = read_all(line.into_bytes()).await;
        assert_eq!(code(&lines[0]), Some(ErrorCode::Invalid), "{lines:?}");
        let Inbound::Unreadable { req, .. } = &lines[0] else {
            panic!("{lines:?}");
        };
        assert_eq!(req.as_deref(), Some("r-1"), "a refusal keeps its req");
    }

    #[tokio::test]
    async fn the_shells_own_hello_and_ids_are_read() {
        let input = format!(
            "{{\"type\":\"hello\",\"req\":\"shell-hello-1\",\"protocol\":{PROTOCOL_VERSION}}}\n\
             {{\"type\":\"asset.get\",\"req\":\"shell-asset-get-1\",\"id\":\"a\"}}\n"
        );
        let lines = read_all(input.into_bytes()).await;
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines.iter().all(|line| matches!(line, Inbound::Request(_))),
            "{lines:?}"
        );
    }

    /// Task 4b: a request of a known type whose field holds a word no type takes (a cell that
    /// is no step of the ladder) is `invalid` with that sentence, under its `req`: the HUD
    /// shows it as any refusal.
    #[tokio::test]
    async fn a_known_request_with_a_word_no_type_takes_is_invalid_with_its_sentence() {
        let line = "{\"type\":\"inbox.add\",\"req\":\"r-1\",\"id\":\"1793353560000-repoSettings-ab12\",\
                    \"doc\":{\"kind\":\"repoSettings\",\"repo\":\"acme/demo\",\"workerFloor\":\"c3/low\",\
                    \"at\":\"2026-11-12T09:00:00Z\",\"doneAt\":null,\"note\":null}}\n";
        let lines = read_all(line.as_bytes().to_vec()).await;
        let Inbound::Unreadable { req, error } = &lines[0] else {
            panic!("{lines:?}");
        };
        assert_eq!(req.as_deref(), Some("r-1"));
        assert_eq!(
            (error.code, error.message.as_str()),
            (ErrorCode::Invalid, "c3/low is not a step of the ladder")
        );
    }

    #[tokio::test]
    async fn a_json_object_that_is_not_a_request_keeps_its_req() {
        let lines = read_all(b"{\"type\":\"inbox.shout\",\"req\":\"r-1\"}\n".to_vec()).await;
        let Inbound::Unreadable { req, error } = &lines[0] else {
            panic!("{lines:?}");
        };
        assert_eq!(req.as_deref(), Some("r-1"));
        assert_eq!(error.code, ErrorCode::Protocol);
    }
}

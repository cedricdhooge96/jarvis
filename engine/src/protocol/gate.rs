//! The gatekeeper: which requests a source may send, decided once for every way in.
//!
//! Three sources reach the engine: the HUD through the shell ([`Source::Hud`]), the engine's
//! own stdin ([`Source::Stdin`], where the shell's frames arrive beside the HUD's it already
//! admitted), and a remote client through the gateway ([`Source::Remote`]). The shell, the
//! stdin reader and the gateway each call [`admit`] and keep no check of their own.

use super::{ErrorCode, GatewayReqId, ProtocolError, Request};
use crate::domain::clean_up::{REMOVE_AT_THE_DESKTOP, refuses_remotely};
use crate::domain::file_card;
use crate::domain::{CommandType, InboxDoc};

/// The longest line the engine reads: 32 MiB, room for a 20 MiB file in base64.
pub const MAX_LINE_BYTES: usize = 32 * 1024 * 1024;

/// The longest request a source may send: the line cap less a margin for the newline and the
/// relay's own framing, so an over-long request is refused whole instead of being cut off at
/// the line reader.
pub const SEND_LIMIT: usize = MAX_LINE_BYTES - 64 * 1024;

/// The prefix of every `req` the shell sends of its own (`shell-hello-<generation>`,
/// `shell-asset-get-<n>`): no other source may use it, or a reply meant for the shell would be
/// taken by another waiter, or the other way round.
pub const SHELL_REQ_PREFIX: &str = "shell-";

/// Where a request comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The HUD, through the shell's `engine_send`.
    Hud,
    /// A line of the engine's stdin: the shell's own frames (`hello`, `shell-` ids) and the
    /// HUD's requests the shell admitted.
    Stdin,
    /// A remote client, through the gateway.
    Remote,
}

/// Why a request was refused: its wire code and a sentence for the log or the reply.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    /// The reply's error code.
    pub code: ErrorCode,
    /// Why, in a sentence.
    pub message: String,
}

impl Refusal {
    fn invalid(message: impl Into<String>) -> Self {
        Self {
            code: ErrorCode::Invalid,
            message: message.into(),
        }
    }
}

impl From<Refusal> for ProtocolError {
    fn from(refusal: Refusal) -> Self {
        Self {
            code: refusal.code,
            message: refusal.message,
        }
    }
}

/// Whether `source` may send `request`.
///
/// - `hello` and a [`SHELL_REQ_PREFIX`] id are the shell's: allowed on [`Source::Stdin`] only.
/// - A `req` the gateway's form claims ([`GatewayReqId::claims`], `^web\d+-`) is the gateway's
///   own renaming of a remote client's ids: no source may send one.
/// - An `approval` or a `planAnswer` with `via` is the gateway's stamp, put on after this
///   check: no source may send one.
/// - An inbox doc's `doneAt`, `note`, and a request's `item` and `question` are the engine's
///   to write (`doneAt` orders the `settings` and `repoSettings` docs,
///   `InboxDoc::taking_order`; a request's `question` names the Question its answer goes to):
///   no source may send a doc with any of them set.
/// - [`Source::Remote`] may send only what [`Request::remote_allowed`] allows, and no
///   `repoSettings` doc that names `raterAccess` or `raterAccessTrusted`, `false` too (only the
///   desktop sets what a rating may reach; Review Focus 6), and no `answer` that reads
///   Remove (in any case) to a clean-up card (`clean-up-…`): a remote device may answer Keep
///   only (spec §10 rule 7). It may answer the setup card, Looks right too (Decision D4). A
///   remote `repoSetup` doc passes the gate: whether its command rows differ from the newest
///   taken doc's (Rulings R16, R17: a remote tab neither sets, clears nor resets what runs on
///   the machine, and may repeat it unchanged) needs the inbox, so the actor checks it
///   (`remote_edit::judge`, which issue #10's desktop switch, read at each doc, opens).
/// - [`Source::Remote`] may not accept a flow file (`Use it` or `Accept` to a `flowfile-` card)
///   nor send a `flows` doc with `imported`: either brings commands that run on the machine
///   (P4 Task 11); `flows.save` is in [`Request::remote_refusal`].
/// - A remote `approval` with `always` passes the gate: an Always adds to the repository's
///   allow list, which only the desktop widens (user-flow P2 Task 6, D6, §10 rule 7) unless its
///   switch "Paired devices can change commands and instructions" is on (issue #10), which the
///   actor reads at each doc (`remote_edit::judge`); a remote Allow or Deny once is taken.
/// - [`Source::Remote`] may send no `setupPassed` command: the first launch is the desktop's
///   (user-flow P5, D2), so its end is too.
/// - [`Source::Remote`] may send no `settings` doc: the usage rules and the rate card's
///   threshold are limits, which a remote device may not raise (Ruling R30, §10 rule 7); the
///   HUD shows them read only there.
/// - [`Source::Remote`] may send a `newBatch` or `batchSettings` doc: a batch has no agents at
///   once of its own (issue #35). Every start needs a free place on its machine
///   (`HostSettings.agentsAtOnce`, set only by `hosts.set`, which a remote device may not send)
///   and passes the usage rules (a `settings` doc, which it may not send either), so a remote
///   batch cannot run more agents, or spend more usage, than the desktop's limits let through.
/// - A request over [`SEND_LIMIT`] as a JSON line is `too_large`, for every source; on stdin
///   this counts each line once more, which the line reader's own cap does not replace (the
///   reader's cap is [`MAX_LINE_BYTES`], above the limit).
///
/// # Errors
///
/// A [`Refusal`]: `invalid` with the rule's sentence, or `too_large`.
pub fn admit(request: &Request, source: Source) -> Result<(), Refusal> {
    let shells_own = source == Source::Stdin;
    if !shells_own && matches!(request, Request::Hello { .. }) {
        return Err(Refusal::invalid(
            "hello is the shell's handshake; no other source may send it",
        ));
    }
    let req = request.req();
    if !shells_own && req.starts_with(SHELL_REQ_PREFIX) {
        return Err(Refusal::invalid(format!(
            "a `{SHELL_REQ_PREFIX}` request id is the shell's; no other source may use it"
        )));
    }
    if GatewayReqId::claims(req) {
        return Err(Refusal::invalid(
            "a `web<n>-` request id is the gateway's; no source may send one",
        ));
    }
    if stamps_a_device(request) {
        return Err(Refusal::invalid(
            "an approval's, a plan answer's, a flows, repoSetup or myDefaults doc's `via` is \
             the gateway's stamp; no source may send one",
        ));
    }
    if carries_engine_fields(request) {
        return Err(Refusal::invalid(
            "an inbox doc's `doneAt`, `note`, and a request's `item` and `question` are the \
             engine's; no source may send them",
        ));
    }
    if source == Source::Remote
        && let Some(reason) = request.remote_refusal()
    {
        return Err(Refusal::invalid(reason));
    }
    if source == Source::Remote && removes_unpushed_work(request) {
        return Err(Refusal::invalid(REMOVE_AT_THE_DESKTOP));
    }
    if source == Source::Remote && accepts_a_flow_file(request) {
        return Err(Refusal::invalid(FLOW_FILE_AT_THE_DESKTOP));
    }
    if source == Source::Remote && imports_flows(request) {
        return Err(Refusal::invalid(IMPORT_AT_THE_DESKTOP));
    }
    if source == Source::Remote && sets_usage_rules(request) {
        return Err(Refusal::invalid(USAGE_RULES_AT_THE_DESKTOP));
    }
    if source == Source::Remote && passes_setup(request) {
        return Err(Refusal::invalid(SETUP_AT_THE_DESKTOP));
    }
    if encoded_len(request) > SEND_LIMIT {
        return Err(Refusal {
            code: ErrorCode::TooLarge,
            message: format!("the request is over {SEND_LIMIT} bytes"),
        });
    }
    Ok(())
}

/// Why a remote Use it or Accept of a flow file card is refused (P4 Task 11).
pub(crate) const FLOW_FILE_AT_THE_DESKTOP: &str =
    "a flow file brings commands that run on this machine; accept it at the desktop";

/// Why a remote Import is refused (P4 Task 11).
pub(crate) const IMPORT_AT_THE_DESKTOP: &str =
    "an import brings commands that run on this machine; import at the desktop";

/// Whether `request` answers a flow file card with Use it or Accept.
fn accepts_a_flow_file(request: &Request) -> bool {
    matches!(
        request,
        Request::InboxAdd {
            doc: InboxDoc::Answer { question, answer, .. },
            ..
        } if file_card::accepts_remotely(question, answer)
    )
}

/// Whether `request` adds a `flows` doc that came from Import.
fn imports_flows(request: &Request) -> bool {
    matches!(
        request,
        Request::InboxAdd {
            doc: InboxDoc::Flows { imported: true, .. },
            ..
        }
    )
}

/// Whether `request` adds an approval, a plan answer or a `flows`, `repoSetup` or `myDefaults`
/// doc that names a device.
fn stamps_a_device(request: &Request) -> bool {
    matches!(
        request,
        Request::InboxAdd {
            doc: InboxDoc::Approval { via: Some(_), .. }
                | InboxDoc::PlanAnswer { via: Some(_), .. }
                | InboxDoc::Flows { via: Some(_), .. }
                | InboxDoc::RepoSetup { via: Some(_), .. }
                | InboxDoc::MyDefaults { via: Some(_), .. },
            ..
        }
    )
}

/// Why a remote `settings` doc is refused (Ruling R30): the usage rules are limits (§10 rule 7).
pub(crate) const USAGE_RULES_AT_THE_DESKTOP: &str =
    "the usage rules are limits; set them at the desktop";

/// Whether `request` adds a `settings` doc: its content is the usage rules and the rate card's
/// threshold (`rateAskAbove`, final review I2), each a usage limit (a doc that names neither sets
/// the defaults), so any such doc changes them.
///
/// A `settings` doc is a whole layer: the newest taken one wins, and a value it leaves out is
/// the default (review M7 of Task 7b). So the desktop HUD sends both values in every doc (the
/// one it does not change as it holds, `rateAskAbove` left out only at its default), and a
/// remote device sends none: the rate card's threshold is a usage limit too (§10 rule 7), so
/// the whole doc stays the desktop's.
fn sets_usage_rules(request: &Request) -> bool {
    matches!(
        request,
        Request::InboxAdd {
            doc: InboxDoc::Settings { .. },
            ..
        }
    )
}

/// Why a remote `setupPassed` command is refused (user-flow P5, D2).
pub(crate) const SETUP_AT_THE_DESKTOP: &str =
    "the first launch is set up at the desktop; pass it there";

/// Whether `request` adds a `setupPassed` command.
fn passes_setup(request: &Request) -> bool {
    matches!(
        request,
        Request::InboxAdd {
            doc: InboxDoc::Command {
                command: CommandType::SetupPassed,
                ..
            },
            ..
        }
    )
}

/// Whether `request` adds an `answer` that removes work that is not pushed: the clean-up
/// card's Remove.
fn removes_unpushed_work(request: &Request) -> bool {
    matches!(
        request,
        Request::InboxAdd {
            doc: InboxDoc::Answer { question, answer, .. },
            ..
        } if refuses_remotely(question, answer)
    )
}

/// Whether `request` adds an inbox doc with a field set that only the engine writes.
fn carries_engine_fields(request: &Request) -> bool {
    matches!(request, Request::InboxAdd { doc, .. } if doc.carries_jarvis_fields())
}

/// The length of `request` as a JSON line, counted without building the line.
fn encoded_len(request: &Request) -> usize {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    // Writing to a counter cannot fail; a request that cannot serialize is counted as over.
    match serde_json::to_writer(&mut counter, request) {
        Ok(()) => counter.0,
        Err(_) => usize::MAX,
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use serde_json::{Value, json};

    use super::{Refusal, SEND_LIMIT, Source, admit};
    use crate::protocol::{ErrorCode, PROTOCOL_VERSION, Request};

    type TestResult = Result<(), Box<dyn Error>>;

    const ALL: [Source; 3] = [Source::Hud, Source::Stdin, Source::Remote];

    fn request(value: Value) -> Result<Request, Box<dyn Error>> {
        Ok(serde_json::from_value(value)?)
    }

    fn inbox_add(req: &str, sample: &str) -> Result<Request, Box<dyn Error>> {
        let doc: Value = serde_json::from_str(sample)?;
        request(
            json!({"type": "inbox.add", "req": req, "id": "1793353560000-doc-ab12", "doc": doc}),
        )
    }

    fn code(result: Result<(), Refusal>) -> Option<ErrorCode> {
        result.err().map(|refusal| refusal.code)
    }

    fn withdraw(req: &str) -> Result<Request, Box<dyn Error>> {
        request(json!({"type": "inbox.withdraw", "req": req, "id": "1793353560000-doc-ab12"}))
    }

    #[test]
    fn hello_is_the_shells_alone() -> TestResult {
        let hello = request(
            json!({"type": "hello", "req": "shell-hello-1", "protocol": PROTOCOL_VERSION}),
        )?;
        assert_eq!(admit(&hello, Source::Stdin), Ok(()));
        for source in [Source::Hud, Source::Remote] {
            let plain =
                request(json!({"type": "hello", "req": "r-1", "protocol": PROTOCOL_VERSION}))?;
            assert_eq!(
                code(admit(&plain, source)),
                Some(ErrorCode::Invalid),
                "{source:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_shell_id_is_the_shells_alone() -> TestResult {
        let get = request(json!({"type": "asset.get", "req": "shell-asset-get-1", "id": "a-1"}))?;
        assert_eq!(admit(&get, Source::Stdin), Ok(()));
        for source in [Source::Hud, Source::Remote] {
            assert_eq!(
                code(admit(&get, source)),
                Some(ErrorCode::Invalid),
                "{source:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_gateway_id_is_refused_for_every_source() -> TestResult {
        for req in [
            "web1-",
            "web12-r-3",
            "web0-x",
            "web99999999999999999999999-r",
        ] {
            let withdraw = withdraw(req)?;
            for source in ALL {
                assert_eq!(
                    code(admit(&withdraw, source)),
                    Some(ErrorCode::Invalid),
                    "{req} {source:?}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn an_id_that_only_starts_like_the_gateways_is_allowed() -> TestResult {
        for req in [
            "webhook-1",
            "web-1",
            "web1x-2",
            "web12",
            "Web1-r",
            "r-web1-2",
            "web+1-r",
        ] {
            let withdraw = withdraw(req)?;
            for source in ALL {
                assert_eq!(admit(&withdraw, source), Ok(()), "{req} {source:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn an_approval_naming_a_device_is_refused_for_every_source() -> TestResult {
        let stamped = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-approval-remote.json"),
        )?;
        for source in ALL {
            assert_eq!(
                code(admit(&stamped, source)),
                Some(ErrorCode::Invalid),
                "{source:?}"
            );
        }
        let plain = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-approval.json"),
        )?;
        for source in ALL {
            assert_eq!(admit(&plain, source), Ok(()), "{source:?}");
        }
        Ok(())
    }

    /// Issue #10: a remote Always passes the gate, which knows no switch: the actor judges it
    /// with the desktop's switch read at that doc (`remote_edit::judge`); Allow or Deny once
    /// passes from every source. No source may claim the actor's mark that the switch let it
    /// through (`alwaysBy`).
    #[test]
    fn a_remote_always_is_left_to_the_actors_judge() -> TestResult {
        let once: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-approval.json"
        ))?;
        let mut always = once.clone();
        always["always"] = json!("npm run");
        let added = inbox_add("r-1", &always.to_string())?;
        for source in ALL {
            assert_eq!(admit(&added, source), Ok(()), "{source:?}");
        }
        let once = inbox_add("r-1", &once.to_string())?;
        assert_eq!(admit(&once, Source::Remote), Ok(()), "Allow or Deny once");
        always["alwaysBy"] = json!("0123456789abcdef");
        let claimed = inbox_add("r-1", &always.to_string())?;
        for source in ALL {
            assert_eq!(
                code(admit(&claimed, source)),
                Some(ErrorCode::Invalid),
                "{source:?}"
            );
        }
        Ok(())
    }

    /// Issue #10: a `myDefaults` doc's `via` is the gateway's stamp too.
    #[test]
    fn a_my_defaults_doc_naming_a_device_is_refused_for_every_source() -> TestResult {
        let doc = json!({"kind": "myDefaults", "permissionMode": "ask", "via": "Pixel",
            "at": "2026-12-01T09:00:00.000Z", "doneAt": null, "note": null});
        let stamped = inbox_add("r-1", &doc.to_string())?;
        for source in ALL {
            assert_eq!(
                code(admit(&stamped, source)),
                Some(ErrorCode::Invalid),
                "{source:?}"
            );
        }
        Ok(())
    }

    /// Review desk Task 11 (design §5.10): the phone answers a Review card as the desktop does.
    #[test]
    fn a_remote_device_may_answer_a_review_card() -> TestResult {
        let answer = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-review-answer.json"),
        )?;
        for source in ALL {
            assert_eq!(admit(&answer, source), Ok(()), "{source:?}");
        }
        Ok(())
    }

    /// Review desk Task 13 (design §5.3): the phone's "Not in the lane" is the desktop's.
    #[test]
    fn a_remote_device_may_take_a_row_out_of_the_lane() -> TestResult {
        let out = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-command-out-of-lane.json"),
        )?;
        for source in ALL {
            assert_eq!(admit(&out, source), Ok(()), "{source:?}");
        }
        Ok(())
    }

    /// Review desk Task 17a (design §5.7): the phone's Deep review is the desktop's.
    #[test]
    fn a_remote_device_may_ask_a_deep_review() -> TestResult {
        let deep = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-command-deep-review.json"),
        )?;
        for source in ALL {
            assert_eq!(admit(&deep, source), Ok(()), "{source:?}");
        }
        Ok(())
    }

    /// Review desk Task 17d: the phone's Run QA on a deep review is the desktop's.
    #[test]
    fn a_remote_device_may_run_qa_on_a_deep_review() -> TestResult {
        let qa = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-command-deep-review-qa.json"),
        )?;
        for source in ALL {
            assert_eq!(admit(&qa, source), Ok(()), "{source:?}");
        }
        Ok(())
    }

    /// Review desk Task 15 (design §5.5): the phone's APPROVE n and its Confirm are the
    /// desktop's.
    #[test]
    fn a_remote_device_may_approve_the_lane() -> TestResult {
        let approve = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-batch-settings-approve-lane.json"),
        )?;
        let confirm = inbox_add(
            "r-2",
            &json!({
                "kind": "answer", "question": "b3-approve-1",
                "questionAskedAt": "2026-12-07T10:00:00.000Z", "answer": "Confirm 2",
                "attachments": [], "at": "2026-12-07T10:01:00.000Z", "doneAt": null,
                "note": null
            })
            .to_string(),
        )?;
        for request in [approve, confirm] {
            assert_eq!(admit(&request, Source::Remote), Ok(()));
        }
        Ok(())
    }

    /// User-flow P3 Task 5 (spec §5.7): a remote device may pause, resume and stop one agent.
    #[test]
    fn a_remote_device_may_pause_resume_and_stop_an_agent() -> TestResult {
        let pause: Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-command-pause.json"
        ))?;
        let mut resume = pause.clone();
        resume["type"] = json!("resume");
        let stop = include_str!("../../../fixtures/samples/inbox-command-stop-agent.json");
        for doc in [pause.to_string(), resume.to_string(), stop.to_owned()] {
            let add = inbox_add("r-1", &doc)?;
            assert_eq!(admit(&add, Source::Remote), Ok(()), "{doc}");
        }
        Ok(())
    }

    /// User-flow P2 fix round 1: a plan answer's `via` is the gateway's stamp too.
    #[test]
    fn a_plan_answer_naming_a_device_is_refused_for_every_source() -> TestResult {
        let mut doc: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-plan-answer.json"
        ))?;
        let plain = inbox_add("r-1", &doc.to_string())?;
        doc["via"] = serde_json::json!("Pixel 9");
        let stamped = inbox_add("r-1", &doc.to_string())?;
        for source in ALL {
            assert_eq!(
                code(admit(&stamped, source)),
                Some(ErrorCode::Invalid),
                "{source:?}"
            );
            assert_eq!(admit(&plain, source), Ok(()), "{source:?}");
        }
        Ok(())
    }

    /// The engine orders `settings` and `repoSettings` docs by the `doneAt` it stamps
    /// (`InboxDoc::taking_order`), and keeps a `doneAt` it finds (`InboxDoc::take`): a doc that
    /// arrives with one would pick its own place, or never be taken. No source may send one.
    #[test]
    fn a_doc_already_marked_taken_is_refused_for_every_source() -> TestResult {
        for sample in [
            include_str!("../../../fixtures/samples/inbox-settings.json"),
            include_str!("../../../fixtures/samples/inbox-repo-settings-floor.json"),
            include_str!("../../../fixtures/samples/inbox-answer.json"),
        ] {
            let mut doc: Value = serde_json::from_str(sample)?;
            doc["doneAt"] = json!("2099-01-01T00:00:00.000Z");
            let taken = request(
                json!({"type": "inbox.add", "req": "r-1", "id": "1793353560000-doc-ab12", "doc": doc}),
            )?;
            for source in ALL {
                let refusal = admit(&taken, source).err().ok_or("admitted")?;
                assert_eq!(refusal.code, ErrorCode::Invalid, "{source:?} {sample}");
                assert!(refusal.message.contains("doneAt"), "{}", refusal.message);
            }
        }
        Ok(())
    }

    /// Every field the engine writes is its own: a `note` on any doc, and a request's `item`
    /// (the HUD would show it accepted, and it is never taken) or `question` (the answer to
    /// that Question would be read as the request's repository).
    #[test]
    fn a_doc_with_any_field_the_engine_writes_is_refused_for_every_source() -> TestResult {
        let answer: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/inbox-answer.json"))?;
        let asked: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/inbox-request.json"))?;
        let mut forged = Vec::new();
        let mut noted = answer.clone();
        noted["note"] = json!("sent to gh-17");
        forged.push(noted);
        let mut accepted = asked.clone();
        accepted["item"] = json!("acme-demo-130");
        forged.push(accepted);
        let mut questioned = asked.clone();
        questioned["question"] = json!("run-3");
        forged.push(questioned);
        for doc in forged {
            let add = request(
                json!({"type": "inbox.add", "req": "r-1", "id": "1793353560000-doc-ab12", "doc": doc}),
            )?;
            for source in ALL {
                let refusal = admit(&add, source)
                    .err()
                    .ok_or(format!("admitted: {doc}"))?;
                assert_eq!(refusal.code, ErrorCode::Invalid, "{source:?} {doc}");
            }
        }
        for sample in [answer, asked] {
            let add = request(
                json!({"type": "inbox.add", "req": "r-1", "id": "1793353560000-doc-ab12", "doc": sample}),
            )?;
            assert_eq!(admit(&add, Source::Hud), Ok(()), "as the HUD writes it");
        }
        Ok(())
    }

    #[test]
    fn a_request_over_the_send_limit_is_too_large_for_every_source() -> TestResult {
        let over = request(json!({"type": "dev.apply", "req": "r-1",
            "patch": {"text": "x".repeat(SEND_LIMIT)}}))?;
        for source in [Source::Hud, Source::Stdin] {
            assert_eq!(
                code(admit(&over, source)),
                Some(ErrorCode::TooLarge),
                "{source:?}"
            );
        }
        let put = request(json!({"type": "asset.put", "req": "r-1",
            "asset": {"id": "a-1", "name": "big.bin", "contentType": "application/octet-stream"},
            "base64": "A".repeat(SEND_LIMIT)}))?;
        assert_eq!(code(admit(&put, Source::Remote)), Some(ErrorCode::TooLarge));
        Ok(())
    }

    #[test]
    fn a_request_just_under_the_send_limit_is_allowed() -> TestResult {
        let under = request(json!({"type": "dev.apply", "req": "r-1",
            "patch": {"text": "x".repeat(SEND_LIMIT - 1024)}}))?;
        assert_eq!(admit(&under, Source::Hud), Ok(()));
        Ok(())
    }

    #[test]
    fn a_remote_client_is_refused_each_desktop_kind_with_its_reason() -> TestResult {
        let settings =
            json!({"claudePath": null, "ghPath": null, "cloneRoots": [], "qaAddress": null});
        for refused in [
            json!({"type": "hosts.set", "req": "r-1", "hosts": []}),
            json!({"type": "host.test", "req": "r-1", "kind": {"type": "local"}, "settings": settings}),
            json!({"type": "dev.apply", "req": "r-1", "patch": {}}),
            json!({"type": "gateway.set", "req": "r-1", "enabled": true, "port": 18765}),
            json!({"type": "gateway.pair", "req": "r-1", "name": "Pixel 9"}),
            json!({"type": "gateway.revoke", "req": "r-1", "device": "00000000000000a1"}),
        ] {
            let request = request(refused.clone())?;
            assert!(!request.remote_allowed(), "{refused}");
            let refusal = admit(&request, Source::Remote).err().ok_or("admitted")?;
            assert_eq!(refusal.code, ErrorCode::Invalid, "{refused}");
            assert!(
                refusal
                    .message
                    .contains(refused["type"].as_str().ok_or("no type")?),
                "the reason names the kind: {}",
                refusal.message
            );
            for source in [Source::Hud, Source::Stdin] {
                assert_eq!(admit(&request, source), Ok(()), "{refused} {source:?}");
            }
        }
        Ok(())
    }

    /// Whether a remote client is refused `line`, with a reason that names its kind, while the
    /// desktop and stdin are admitted.
    fn desktop_only(line: &Value) -> Result<(), Box<dyn Error>> {
        let request = request(line.clone())?;
        assert!(!request.remote_allowed(), "{line}");
        let refusal = admit(&request, Source::Remote).err().ok_or("admitted")?;
        assert_eq!(refusal.code, ErrorCode::Invalid, "{line}");
        let kind = line["type"].as_str().ok_or("no type")?;
        assert!(refusal.message.contains(kind), "{}", refusal.message);
        for source in [Source::Hud, Source::Stdin] {
            assert_eq!(admit(&request, source), Ok(()), "{line} {source:?}");
        }
        Ok(())
    }

    /// User-flow P6 (D4, §10 rule 7): the switch changes the desktop's Tailscale, so a remote
    /// device may not turn the Remote HUD on or off.
    #[test]
    fn remote_on_and_off_are_refused_from_a_remote_device() -> TestResult {
        for line in [
            json!({"type": "remote.on", "req": "r-1"}),
            json!({"type": "remote.off", "req": "r-1"}),
            json!({"type": "remote.check", "req": "r-1"}),
        ] {
            desktop_only(&line)?;
        }
        Ok(())
    }

    /// D4 (spec §5.7): a paired device may press PAIR or DENY on a PAIR card.
    #[test]
    fn gateway_answer_is_admitted_from_a_paired_device() -> TestResult {
        for pair in [true, false] {
            let answer = request(json!({"type": "gateway.answer", "req": "r-1",
                "ask": "00000000000000a1", "pair": pair}))?;
            assert!(answer.remote_allowed());
            for source in [Source::Remote, Source::Hud, Source::Stdin] {
                assert_eq!(admit(&answer, source), Ok(()), "{pair} {source:?}");
            }
        }
        Ok(())
    }

    /// D4: a remote device may not show a QR code, change "pair by itself" or revoke a device,
    /// in the new shapes of protocol 12 too.
    #[test]
    fn gateway_pair_set_and_revoke_stay_desktop_only() -> TestResult {
        for line in [
            json!({"type": "gateway.pair", "req": "r-1"}),
            json!({"type": "gateway.set", "req": "r-1", "enabled": true, "port": 18765,
                "pairByItself": false}),
            json!({"type": "gateway.set", "req": "r-1", "enabled": true, "port": 18765}),
            json!({"type": "gateway.revoke", "req": "r-1", "device": "00000000000000a1"}),
        ] {
            desktop_only(&line)?;
        }
        Ok(())
    }

    /// Issue #10: the switch "Paired devices can change commands and instructions" is the
    /// desktop's alone, so a paired device cannot turn it on for itself, nor close the
    /// desktop's notice of a change it made (`gateway.keep`), whatever the switch says.
    #[test]
    fn the_devices_change_what_runs_switch_and_keep_stay_desktop_only() -> TestResult {
        for line in [
            json!({"type": "gateway.set", "req": "r-1", "devicesChangeWhatRuns": true}),
            json!({"type": "gateway.set", "req": "r-1", "devicesChangeWhatRuns": false}),
            json!({"type": "gateway.keep", "req": "r-1", "change": "1796000000000-repoSetup-a"}),
        ] {
            desktop_only(&line)?;
        }
        Ok(())
    }

    /// User-flow P4: the old prompt frames are gone; a remote tab may read a prompt (`prompt.get`)
    /// and the other flow requests, which change nothing.
    #[test]
    fn a_remote_prompt_get_is_admitted() -> TestResult {
        let request = request(
            json!({"type": "prompt.get", "req": "r-1", "repo": "acme/demo", "flow": "feature",
                "step": "plan", "which": "main"}),
        )?;
        assert_eq!(admit(&request, Source::Remote), Ok(()));
        Ok(())
    }

    /// User-flow P4: what a rating may reach is step 2's now; a remote `flows` doc that raises
    /// it is the actor's to refuse (`flow::changes_what_runs`), and the gate is stateless: a
    /// `flows` doc passes it from every source.
    #[test]
    fn a_flows_doc_passes_the_gate_from_every_source() -> TestResult {
        let request = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-flows.json"),
        )?;
        let mut doc: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/inbox-flows.json"))?;
        doc["doneAt"] = Value::Null;
        let untaken = inbox_add("r-1", &doc.to_string())?;
        for source in [Source::Hud, Source::Stdin, Source::Remote] {
            assert_eq!(admit(&untaken, source), Ok(()), "{source:?}");
        }
        assert!(admit(&request, Source::Hud).is_err(), "a doc marked taken");
        Ok(())
    }

    /// A clean-up card's answer `answer`, as a sample answer to `clean-up-acme-demo-21`.
    fn clean_up_answer(answer: &str) -> Result<Request, Box<dyn Error>> {
        let mut doc: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/inbox-answer.json"))?;
        doc["question"] = json!("clean-up-acme-demo-21");
        doc["answer"] = json!(answer);
        inbox_add("r-1", &doc.to_string())
    }

    /// Spec §10 rule 7: a remote device may not remove work that is not pushed.
    #[test]
    fn a_remote_remove_of_a_clean_up_is_refused() -> TestResult {
        for answer in ["Remove", " remove ", "REMOVE"] {
            let refusal = admit(&clean_up_answer(answer)?, Source::Remote)
                .err()
                .ok_or("admitted")?;
            assert_eq!(
                (refusal.code, refusal.message.as_str()),
                (
                    ErrorCode::Invalid,
                    "removing work that is not pushed is done at the desktop"
                ),
                "{answer:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_remote_keep_is_let_through() -> TestResult {
        assert_eq!(admit(&clean_up_answer("Keep")?, Source::Remote), Ok(()));
        Ok(())
    }

    #[test]
    fn a_desktop_remove_is_let_through() -> TestResult {
        for source in [Source::Hud, Source::Stdin] {
            assert_eq!(
                admit(&clean_up_answer("Remove")?, source),
                Ok(()),
                "{source:?}"
            );
        }
        Ok(())
    }

    /// Ruling R30: the usage rules are limits; a remote tab never sets them, lower or higher,
    /// nor turns one off. The desktop does.
    #[test]
    fn a_remote_usage_rules_change_is_refused() -> TestResult {
        let settings = |rules: Value| -> Result<Request, Box<dyn Error>> {
            let mut doc: Value = serde_json::from_str(include_str!(
                "../../../fixtures/samples/inbox-settings.json"
            ))?;
            doc["usageRules"] = rules;
            inbox_add("r-1", &doc.to_string())
        };
        for rules in [
            json!({"askAbove": 80, "holdAbove": 95}),
            json!({"askAbove": 99, "holdAbove": 100}),
            json!({"askAbove": null, "holdAbove": null}),
        ] {
            let request = settings(rules.clone())?;
            let refusal = admit(&request, Source::Remote).err().ok_or("admitted")?;
            assert_eq!(
                (refusal.code, refusal.message.as_str()),
                (
                    ErrorCode::Invalid,
                    "the usage rules are limits; set them at the desktop"
                ),
                "{rules}"
            );
            for source in [Source::Hud, Source::Stdin] {
                assert_eq!(admit(&request, source), Ok(()), "{source:?} {rules}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_remote_client_may_send_repo_settings_and_an_answer() -> TestResult {
        for sample in [
            include_str!("../../../fixtures/samples/inbox-repo-settings-floor.json"),
            include_str!("../../../fixtures/samples/inbox-answer.json"),
        ] {
            let request = inbox_add("r-1", sample)?;
            assert!(request.remote_allowed(), "{sample}");
            assert_eq!(admit(&request, Source::Remote), Ok(()), "{sample}");
        }
        Ok(())
    }

    /// Ruling R17: the gate is stateless, so a remote `repoSetup` doc passes it whatever its
    /// rows, command rows too: the actor refuses one whose command rows differ from the newest
    /// taken doc's (R16, `gateway::a_paired_tab_keeps_the_desktops_commands_and_changes_another_row`).
    #[test]
    fn a_remote_setup_doc_passes_the_gate() -> TestResult {
        for rows in [
            json!({}),
            json!({"reviewers": {"kind": "none"}, "mergeAsk": false}),
            json!({"checks": ["npm test"], "install": "npm ci", "cleared": ["devServer"]}),
        ] {
            let mut doc: Value = serde_json::from_str(include_str!(
                "../../../fixtures/samples/inbox-repo-setup.json"
            ))?;
            doc["rows"] = rows;
            let request = inbox_add("r-1", &doc.to_string())?;
            assert_eq!(admit(&request, Source::Remote), Ok(()), "{doc}");
        }
        Ok(())
    }

    /// §10 rule 7, D14: a remote device may answer a start card and change a row's model and
    /// machine (a choice for one Item, not a machine or limit change); the actor checks the
    /// rows against the bounds and the clones (`start_card::rows_refusal`), any device's.
    #[test]
    fn a_remote_start_card_answer_with_rows_is_let_through() -> TestResult {
        let mut doc: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/inbox-answer.json"))?;
        doc["question"] = json!("b2-1");
        doc["answer"] = json!("Start");
        doc["leftOut"] = json!(["acme-demo-104"]);
        doc["rows"] = json!([{"item": "acme-demo-102", "tier": "c3/high", "host": "Desktop"}]);
        let request = inbox_add("r-1", &doc.to_string())?;
        assert_eq!(admit(&request, Source::Remote), Ok(()));
        Ok(())
    }

    /// §10 rule 7, D5: a remote device may answer a loose Item's start card too, its row's chips
    /// with it. A guard: it passed before the loose card existed (`admit` refuses only the clean
    /// up card's Remove), and fails if a rule ever refuses a remote start card answer.
    #[test]
    fn a_remote_loose_start_card_answer_is_let_through() -> TestResult {
        let mut doc: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/inbox-answer.json"))?;
        doc["question"] = json!("acme-demo-40-start-1");
        doc["answer"] = json!("Start");
        doc["rows"] = json!([{"item": "acme-demo-40", "tier": "c2/high", "host": null}]);
        let request = inbox_add("r-1", &doc.to_string())?;
        assert_eq!(admit(&request, Source::Remote), Ok(()));
        Ok(())
    }

    /// Decision D4: any device may press Looks right on the setup card.
    #[test]
    fn a_remote_looks_right_is_let_through() -> TestResult {
        let mut doc: Value =
            serde_json::from_str(include_str!("../../../fixtures/samples/inbox-answer.json"))?;
        doc["question"] = json!("setup-acme--demo");
        doc["answer"] = json!("Looks right");
        let request = inbox_add("r-1", &doc.to_string())?;
        assert_eq!(admit(&request, Source::Remote), Ok(()));
        Ok(())
    }

    /// D1, D2: the first launch is the desktop's, so its end is too.
    #[test]
    fn setup_passed_is_refused_from_a_remote_device() -> TestResult {
        let add = inbox_add(
            "r-1",
            include_str!("../../../fixtures/samples/inbox-command-setup-passed.json"),
        )?;
        let refusal = admit(&add, Source::Remote).err().ok_or("admitted")?;
        assert_eq!(refusal.code, ErrorCode::Invalid);
        assert_eq!(refusal.message, super::SETUP_AT_THE_DESKTOP);
        for source in [Source::Hud, Source::Stdin] {
            assert_eq!(admit(&add, source), Ok(()), "{source:?}");
        }
        Ok(())
    }

    /// Global Constraints (§10 rule 7): what changes a machine stays the desktop's; each tool
    /// request, a clone and the GitHub list are refused from a remote device, naming the kind.
    #[test]
    fn each_tool_request_is_refused_from_a_remote_device() -> TestResult {
        for refused in [
            json!({"type": "tool.install", "req": "r-1", "host": "Ubuntu", "tool": "claude"}),
            json!({"type": "tool.signIn", "req": "r-1", "host": "Ubuntu", "tool": "gh"}),
            json!({"type": "tool.code", "req": "r-1", "host": "Ubuntu", "tool": "claude",
                   "code": "ABCD-1234"}),
            json!({"type": "tool.cancel", "req": "r-1", "host": "Ubuntu", "tool": "gh"}),
            json!({"type": "repo.clone", "req": "r-1", "repo": "acme/demo", "host": "Ubuntu"}),
            json!({"type": "github.repos", "req": "r-1", "query": null}),
        ] {
            let request = request(refused.clone())?;
            let refusal = admit(&request, Source::Remote).err().ok_or("admitted")?;
            assert_eq!(refusal.code, ErrorCode::Invalid, "{refused}");
            assert!(
                refusal
                    .message
                    .contains(refused["type"].as_str().ok_or("no type")?),
                "the reason names the kind: {}",
                refusal.message
            );
            for source in [Source::Hud, Source::Stdin] {
                assert_eq!(admit(&request, source), Ok(()), "{refused} {source:?}");
            }
        }
        Ok(())
    }
}

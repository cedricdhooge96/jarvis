//! A Worker's transcript, read from its text alone (spec §3; Task 1's claims): the helper
//! runs it on the host over the bytes it read past its offset, and answers the
//! [`TranscriptTail`] the engine decides by.
//!
//! The transcript is `<config>/projects/<slug>/<sessionId>.jsonl`, one JSON object per line.
//! Only `assistant` and `user` entries of the main thread (not `isSidechain: true`) whose
//! `message.content` is an array count: the prompt's string content, `api-request-blob`,
//! `attachment` and the rest carry system text. Each content block of `claude` 2.1.317 is
//! its own `assistant` entry (thinking, text and `tool_use` under one message id), so the
//! result line is in the last `assistant` entry that holds a text block, and the pending
//! call is the last `tool_use` no `tool_result` answered (`fixtures/port-cases/transcript.json`
//! holds the cases); what that call is and the rules that clear it are `held_call`'s. The tail is `ended` when its last `user`/`assistant` entry is an assistant
//! one that stopped the turn (`end_turn`, `stop_sequence`; Rust-only cases).
//!
//! **Tokens** (issue #96): every `assistant` entry carries its API message's
//! `message.usage` (`input_tokens`, `cache_creation_input_tokens`, `cache_read_input_tokens`,
//! `output_tokens`, beside objects such as `cache_creation` and `server_tool_use`; checked on a
//! real transcript on 2026-12-03), the same on each block's entry of one `message.id`. A
//! message counts once, by its id, as the sum of the usage's `*_tokens` numbers ([`usage_tokens`],
//! the one-shot call's `AgentResult::tokens` too), a sidechain's as well: they are the session's
//! use. The real tool keeps a subagent's messages in their own files, `<sessionId>/subagents/
//! agent-<id>.jsonl` beside the session's file (checked on 2026-12-04: the session's file holds
//! none of them); the helper reads each as one more transcript and adds its tokens
//! ([`TranscriptTail::add_subagent`]). A resumed session's file copies the earlier messages with their own `timestamp`, so the
//! tail counts only the messages written after the `since` the engine asks with
//! ([`TranscriptTail::counted_to`] of its last count).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A tool call a session waits on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCall {
    /// The tool's name.
    pub tool: String,
    /// Its input, as the transcript holds it.
    pub input: Value,
    /// The folder it runs in, when the transcript names one.
    pub cwd: Option<String>,
}

/// What the helper answers of a session's transcript (the `transcript` reply).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptTail {
    /// The transcript file is there.
    pub found: bool,
    /// The text of its last assistant entry with a text block.
    pub last_text: Option<String>,
    /// Its last tool call that has no result yet.
    pub pending: Option<PendingCall>,
    /// Its last main-thread `user` or `assistant` entry is an `assistant` one whose
    /// `stop_reason` ends the turn (`end_turn`, `stop_sequence`: any but `tool_use`,
    /// `max_tokens`, `pause_turn` or none); the `system`, `attachment` and request lines after
    /// it do not count. claude 2.1.318 can leave such a session's row `working`/`idle`, as a
    /// booting one shows, so only this tells the two apart. The default (false) only spares a
    /// test or a hand-written frame the field: the helper is locked to the engine's version.
    #[serde(default)]
    pub ended: bool,
    /// The tokens of the messages written after [`TranscriptTail::since`] (all of them without
    /// one), each message once (issue #96). An older helper's reply reads 0.
    #[serde(default)]
    pub tokens: u64,
    /// The time the count starts after, as the request gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The time of the newest message counted; none when none was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counted_to: Option<String>,
}

/// The tokens one `usage` object says: the sum of its `*_tokens` numbers.
#[must_use]
pub(crate) fn usage_tokens(usage: &Value) -> u64 {
    usage.as_object().map_or(0, |usage| {
        usage
            .iter()
            .filter(|(key, _)| key.ends_with("_tokens"))
            .filter_map(|(_, count)| count.as_u64())
            .sum()
    })
}

impl TranscriptTail {
    /// Adds the tokens of a subagent's own file (`other`, read with the same `since`): the
    /// real tool keeps a subagent's messages beside the session's file, so the session's use is
    /// both (issue #96). Its time mark is the newest of the two.
    pub(crate) fn add_subagent(&mut self, other: &TranscriptTail) {
        self.tokens = self.tokens.saturating_add(other.tokens);
        self.counted_to = self.counted_to.take().max(other.counted_to.clone());
    }

    /// Whether a [`crate::domain::agents::Turn::Settled`] row's turn ended by this tail: the
    /// file is there, its last message ended the turn, and no call waits.
    #[must_use]
    pub(crate) fn settled_ended(&self) -> bool {
        self.found && self.ended && self.pending.is_none()
    }
}

/// The parse of one transcript so far: fed its bytes in order, it keeps what the tail says
/// and the unfinished last line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TranscriptState {
    /// The open calls by `tool_use` id, in the order they were made (a call made again keeps
    /// its place).
    open: Vec<(String, PendingCall)>,
    /// The text blocks of the last main-thread `assistant` entry that holds one, joined with
    /// `\n`: the Worker's result line is its last non-empty line.
    last_text: Option<String>,
    /// The last `user` or `assistant` entry ended the turn ([`TranscriptTail::ended`]).
    ended: bool,
    /// The bytes after the last newline: a line still being written.
    unfinished: Vec<u8>,
    /// The ids of the messages counted.
    counted: BTreeSet<String>,
    /// Each message counted, in order: when its first entry was written, and its tokens.
    messages: Vec<(Option<String>, u64)>,
}

impl TranscriptState {
    /// Feeds the next `bytes` of the file: each line they finish is parsed
    /// ([`TranscriptState::feed_line`]); what follows the last newline waits for the rest.
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        self.unfinished.extend_from_slice(bytes);
        let Some(end) = self.unfinished.iter().rposition(|byte| *byte == b'\n') else {
            return;
        };
        let rest = self.unfinished.split_off(end + 1);
        let done = std::mem::replace(&mut self.unfinished, rest);
        for line in done.split(|byte| *byte == b'\n') {
            if let Ok(line) = std::str::from_utf8(line) {
                self.feed_line(line);
            }
        }
    }

    /// Parses one whole line: an `assistant` or `user` object of the main thread with an
    /// array `message.content`; any other line (not JSON, another type, a sidechain's)
    /// changes nothing.
    fn feed_line(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            return;
        };
        self.count(&entry);
        if entry.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            return;
        }
        // Every message entry moves the end, the prompt's string content too: a resume's
        // prompt after an ended turn starts the next one.
        match entry.get("type").and_then(Value::as_str) {
            // A stop that is no call, cut-off or pause ends the turn: `end_turn`, and
            // `stop_sequence` as real transcripts show it too.
            Some("assistant") => {
                self.ended = entry
                    .pointer("/message/stop_reason")
                    .and_then(Value::as_str)
                    .is_some_and(|stop| !matches!(stop, "tool_use" | "max_tokens" | "pause_turn"));
            }
            Some("user") => self.ended = false,
            _ => {}
        }
        let Some(blocks) = entry.pointer("/message/content").and_then(Value::as_array) else {
            return;
        };
        match entry.get("type").and_then(Value::as_str) {
            Some("assistant") => self.assistant(&entry, blocks),
            Some("user") => {
                for block in blocks.iter().filter(|block| is(block, "tool_result")) {
                    if let Some(id) = block.get("tool_use_id").and_then(Value::as_str) {
                        self.open.retain(|(open, _)| open != id);
                    }
                }
            }
            _ => {}
        }
    }

    fn assistant(&mut self, entry: &Value, blocks: &[Value]) {
        let texts: Vec<&str> = blocks
            .iter()
            .filter(|block| is(block, "text"))
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect();
        if !texts.is_empty() {
            self.last_text = Some(texts.join("\n"));
        }
        let cwd = entry.get("cwd").and_then(Value::as_str).map(str::to_owned);
        for block in blocks.iter().filter(|block| is(block, "tool_use")) {
            let (Some(id), Some(tool)) = (
                block.get("id").and_then(Value::as_str),
                block.get("name").and_then(Value::as_str),
            ) else {
                continue;
            };
            let call = PendingCall {
                tool: tool.to_owned(),
                input: block
                    .get("input")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(serde_json::Map::new())),
                cwd: cwd.clone(),
            };
            match self.open.iter_mut().find(|(open, _)| open == id) {
                Some((_, open)) => *open = call,
                None => self.open.push((id.to_owned(), call)),
            }
        }
    }

    /// Counts `entry`'s message, an `assistant` one with a `usage` and an id not counted yet.
    fn count(&mut self, entry: &Value) {
        if entry.get("type").and_then(Value::as_str) != Some("assistant") {
            return;
        }
        let (Some(usage), Some(id)) = (
            entry.pointer("/message/usage"),
            entry.pointer("/message/id").and_then(Value::as_str),
        ) else {
            return;
        };
        if self.counted.insert(id.to_owned()) {
            let at = entry.get("timestamp").and_then(Value::as_str);
            self.messages
                .push((at.map(str::to_owned), usage_tokens(usage)));
        }
    }

    /// The last `tool_use` no `tool_result` answered after it.
    #[must_use]
    fn pending(&self) -> Option<&PendingCall> {
        self.open.last().map(|(_, call)| call)
    }

    /// The tail as the `transcript` reply carries it, its tokens counted after `since` (an
    /// ISO time as the transcript writes them): a message with no time counts only with no
    /// `since`.
    #[must_use]
    pub(crate) fn tail(&self, since: Option<&str>) -> TranscriptTail {
        let after: Vec<&(Option<String>, u64)> = self
            .messages
            .iter()
            .filter(|(at, _)| match (since, at.as_deref()) {
                (None, _) => true,
                (Some(since), Some(at)) => at > since,
                (Some(_), None) => false,
            })
            .collect();
        TranscriptTail {
            found: true,
            last_text: self.last_text.clone(),
            pending: self.pending().cloned(),
            ended: self.ended,
            tokens: after.iter().map(|(_, tokens)| tokens).sum(),
            since: since.map(str::to_owned),
            counted_to: after.iter().filter_map(|(at, _)| at.clone()).max(),
        }
    }
}

/// Whether `block` is a content block of `kind`.
fn is(block: &Value, kind: &str) -> bool {
    block.get("type").and_then(Value::as_str) == Some(kind)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::{Value, json};

    use super::{PendingCall, TranscriptState};

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        name: String,
        lines: Vec<Value>,
        last_text: Option<String>,
        pending: Option<PendingCall>,
    }

    fn cases() -> Vec<Case> {
        let Cases { cases } =
            serde_json::from_str(include_str!("../../../fixtures/port-cases/transcript.json"))
                .unwrap();
        assert!(!cases.is_empty());
        cases
    }

    #[derive(Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }

    fn fed(lines: &[Value]) -> TranscriptState {
        let mut state = TranscriptState::default();
        for line in lines {
            state.feed(format!("{line}\n").as_bytes());
        }
        state
    }

    #[test]
    fn the_parser_gives_the_cases_last_text_and_pending_call() {
        for case in cases() {
            let state = fed(&case.lines);
            assert_eq!(
                state.last_text.as_deref(),
                case.last_text.as_deref(),
                "{}",
                case.name
            );
            assert_eq!(state.pending(), case.pending.as_ref(), "{}", case.name);
        }
    }

    #[test]
    fn a_half_written_line_waits_for_the_rest() {
        let line = json!({"type": "assistant", "message": {"id": "m1",
            "content": [{"type": "text", "text": "PR: https://github.com/acme/demo/pull/171"}]}})
        .to_string();
        let (head, rest) = line.split_at(line.len() / 2);
        let mut state = TranscriptState::default();
        state.feed(head.as_bytes());
        assert_eq!(state.last_text.as_deref(), None, "half a line is no entry");
        state.feed(format!("{rest}\n").as_bytes());
        assert_eq!(
            state.last_text.as_deref(),
            Some("PR: https://github.com/acme/demo/pull/171")
        );
    }

    #[test]
    fn a_line_split_inside_a_character_is_read_whole() {
        let line = json!({"type": "assistant", "message": {"id": "m1",
            "content": [{"type": "text", "text": "Klaar: é"}]}})
        .to_string();
        let split = line.find('é').unwrap() + 1;
        let mut state = TranscriptState::default();
        state.feed(&line.as_bytes()[..split]);
        state.feed(&line.as_bytes()[split..]);
        state.feed(b"\n");
        assert_eq!(state.last_text.as_deref(), Some("Klaar: é"));
    }

    fn said(text: &str, stop: Option<&str>) -> Value {
        json!({"type": "assistant", "message": {"id": "m1", "stop_reason": stop,
            "content": [{"type": "text", "text": text}]}})
    }

    #[test]
    fn a_tail_whose_last_message_ended_its_turn_is_ended() {
        let qa = "QA: http://127.0.0.1:4302/?name=Ada @ 5d45b10";
        let ended = fed(&[
            json!({"type": "user", "message": {"role": "user", "content": "Do gh-2."}}),
            said("Thinking it over.", None),
            said(qa, Some("end_turn")),
        ]);
        assert!(ended.tail(None).ended);
        assert_eq!(ended.tail(None).last_text.as_deref(), Some(qa));
        // claude 2.1.318 writes the turn's length, an attachment and a request after it.
        let after = fed(&[
            said(qa, Some("end_turn")),
            json!({"type": "attachment", "attachment": {"type": "todo"}}),
            json!({"type": "api-request-blob", "message": {"content": [{"type": "text", "text": "x"}]}}),
            json!({"type": "system", "subtype": "turn_duration", "durationMs": 5000}),
        ]);
        assert!(
            after.tail(None).ended,
            "system lines after the end change nothing"
        );
    }

    /// Any stop but a call, a cut-off or none ends the turn: `stop_sequence` shows up in real
    /// transcripts; `max_tokens` is cut off mid-turn.
    #[test]
    fn a_stop_sequence_ends_the_turn_and_max_tokens_does_not() {
        assert!(
            fed(&[said("Done.", Some("stop_sequence"))])
                .tail(None)
                .ended
        );
        assert!(fed(&[said("Done.", Some("refusal"))]).tail(None).ended);
        assert!(!fed(&[said("Do", Some("max_tokens"))]).tail(None).ended);
        assert!(!fed(&[said("Do", None)]).tail(None).ended);
        assert!(!fed(&[said("Do", Some("tool_use"))]).tail(None).ended);
        assert!(!fed(&[said("Do", Some("pause_turn"))]).tail(None).ended);
    }

    #[test]
    fn a_tail_mid_turn_or_booting_is_not_ended() {
        assert!(
            !TranscriptState::default().tail(None).ended,
            "no transcript yet"
        );
        let prompt_only =
            fed(&[json!({"type": "user", "message": {"role": "user", "content": "Do gh-2."}})]);
        assert!(!prompt_only.tail(None).ended, "only the prompt: booting");
        let calling = fed(&[json!({"type": "assistant", "message": {"id": "m1",
            "stop_reason": "tool_use",
            "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {}}]}})]);
        assert!(!calling.tail(None).ended, "a tool call is mid-turn");
        let answered = fed(&[
            said("Done.", Some("end_turn")),
            json!({"type": "user", "message": {"role": "user", "content": "Go on."}}),
        ]);
        assert!(
            !answered.tail(None).ended,
            "a resume's prompt after the end starts a turn"
        );
        let resumed = fed(&[
            said("Done.", Some("end_turn")),
            json!({"type": "user", "message": {"role": "user",
                "content": [{"type": "text", "text": "Go on."}]}}),
        ]);
        assert!(!resumed.tail(None).ended);
        let side = fed(&[
            json!({"type": "user", "message": {"role": "user", "content": "Do gh-2."}}),
            json!({"type": "assistant", "isSidechain": true, "message": {"id": "m2",
                "stop_reason": "end_turn", "content": [{"type": "text", "text": "Sub."}]}}),
        ]);
        assert!(
            !side.tail(None).ended,
            "a sidechain's end is not the Worker's"
        );
    }

    #[test]
    fn a_tail_without_ended_parses_as_not_ended() {
        let tail: super::TranscriptTail =
            serde_json::from_value(json!({"found": true, "lastText": "x", "pending": null}))
                .unwrap();
        assert!(!tail.ended);
    }

    /// One assistant entry in the real format (claude, read 2026-12-03): each content block is
    /// its own entry under the message's id, and each carries the same `message.usage`.
    fn used(id: &str, at: &str, usage: &Value) -> Value {
        json!({"type": "assistant", "timestamp": at, "message": {"id": id, "usage": usage,
            "content": [{"type": "text", "text": "x"}]}})
    }

    fn usage(input: u64, output: u64) -> Value {
        json!({"input_tokens": input, "cache_creation_input_tokens": 100,
            "cache_read_input_tokens": 1000, "output_tokens": output,
            "cache_creation": {"ephemeral_5m_input_tokens": 100}, "service_tier": "standard",
            "server_tool_use": {"web_search_requests": 0}})
    }

    #[test]
    fn a_message_counts_its_tokens_once_whatever_its_blocks() {
        let state = fed(&[
            used("m1", "2026-12-03T10:00:00.000Z", &usage(3, 7)),
            used("m1", "2026-12-03T10:00:01.000Z", &usage(3, 7)),
            used("m2", "2026-12-03T10:00:02.000Z", &usage(1, 2)),
        ]);
        let tail = state.tail(None);
        assert_eq!(tail.tokens, (3 + 100 + 1000 + 7) + (1 + 100 + 1000 + 2));
        assert_eq!(tail.counted_to.as_deref(), Some("2026-12-03T10:00:02.000Z"));
    }

    /// A resumed session's file copies the earlier messages with their times: only what came
    /// after the last time counted is new.
    #[test]
    fn only_the_messages_after_since_count() {
        let state = fed(&[
            used("m1", "2026-12-03T10:00:00.000Z", &usage(3, 7)),
            used("m2", "2026-12-03T10:05:00.000Z", &usage(1, 2)),
        ]);
        let tail = state.tail(Some("2026-12-03T10:00:00.000Z"));
        assert_eq!(tail.tokens, 1 + 100 + 1000 + 2);
        assert_eq!(tail.since.as_deref(), Some("2026-12-03T10:00:00.000Z"));
        assert_eq!(tail.counted_to.as_deref(), Some("2026-12-03T10:05:00.000Z"));
        let none = state.tail(Some("2026-12-03T10:05:00.000Z"));
        assert_eq!((none.tokens, none.counted_to), (0, None));
    }

    #[test]
    fn a_sidechain_counts_its_tokens_and_a_message_with_no_usage_counts_none() {
        let state = fed(&[
            json!({"type": "assistant", "isSidechain": true,
                "timestamp": "2026-12-03T10:00:00.000Z",
                "message": {"id": "s1", "usage": {"input_tokens": 5, "output_tokens": 5}}}),
            json!({"type": "assistant", "timestamp": "2026-12-03T10:00:01.000Z",
                "message": {"id": "m1", "content": []}}),
        ]);
        assert_eq!(state.tail(None).tokens, 10);
    }

    #[test]
    fn a_sidechain_entry_changes_nothing() {
        let mut state = fed(&[json!({"type": "assistant", "message": {"id": "m1",
            "content": [{"type": "text", "text": "Main."}]}})]);
        let before = state.clone();
        state.feed(
            format!(
                "{}\n{}\n",
                json!({"type": "assistant", "isSidechain": true, "message": {"id": "m2",
                    "content": [{"type": "text", "text": "Sub."}]}}),
                json!({"type": "assistant", "isSidechain": true, "message": {"id": "m2",
                    "content": [{"type": "tool_use", "id": "t", "name": "Bash", "input": {}}]}})
            )
            .as_bytes(),
        );
        assert_eq!(state, before);
    }
}

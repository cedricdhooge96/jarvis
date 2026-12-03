use serde_json::json;

use super::{
    QaReady, QaReadyCheck, QaReadyRead, QaSession, check_url, restart_words, session_cookies,
    session_path, verdict,
};
use crate::domain::examples::at;

const AT: &str = "2026-12-03T10:00:00Z";

fn check(session: bool) -> QaReadyCheck {
    QaReadyCheck {
        path: "/api/me".to_owned(),
        status: 200,
        session: session.then(|| QaSession {
            file: ".auth/admin.json".to_owned(),
            renew: Some("npm run auth:save".to_owned()),
        }),
    }
}

fn answered(status: u16, with_session: bool) -> QaReadyRead {
    QaReadyRead::Answered {
        status,
        with_session,
    }
}

#[test]
fn the_expected_status_is_ready() {
    assert_eq!(
        verdict(&check(true), &answered(200, true), &at(AT)),
        QaReady::Ready {
            at: at(AT),
            status: 200
        }
    );
}

/// Acceptance: a server that answers 500 behind the sign-in does not show as ready.
#[test]
fn a_500_behind_the_sign_in_is_not_ready() {
    assert_eq!(
        verdict(&check(true), &answered(500, true), &at(AT)),
        QaReady::NotReady {
            at: at(AT),
            reason: "500 on /api/me".to_owned()
        }
    );
}

/// Acceptance: an expired session shows as "session expired", not as a failed test.
#[test]
fn a_401_403_or_a_redirect_with_a_session_is_an_expired_session() {
    for status in [401, 403, 302, 307] {
        assert_eq!(
            verdict(&check(true), &answered(status, true), &at(AT)),
            QaReady::SessionExpired {
                at: at(AT),
                file: ".auth/admin.json".to_owned(),
                renew: "npm run auth:save".to_owned()
            },
            "{status}"
        );
    }
}

#[test]
fn a_401_without_a_session_is_not_ready() {
    assert_eq!(
        verdict(&check(false), &answered(401, false), &at(AT)),
        QaReady::NotReady {
            at: at(AT),
            reason: "401 on /api/me".to_owned()
        }
    );
}

#[test]
fn a_redirect_the_check_expects_is_ready() {
    let mut expects = check(true);
    expects.status = 302;
    assert!(matches!(
        verdict(&expects, &answered(302, true), &at(AT)),
        QaReady::Ready { .. }
    ));
}

#[test]
fn no_answer_is_not_ready_with_why() {
    assert_eq!(
        verdict(
            &check(false),
            &QaReadyRead::NoAnswer("connection refused".to_owned()),
            &at(AT)
        ),
        QaReady::NotReady {
            at: at(AT),
            reason: "no answer on /api/me: connection refused".to_owned()
        }
    );
}

#[test]
fn a_session_gone_before_the_request_is_expired_with_the_default_step() {
    let mut no_renew = check(true);
    no_renew.session = Some(QaSession {
        file: ".auth/admin.json".to_owned(),
        renew: None,
    });
    assert_eq!(
        verdict(
            &no_renew,
            &QaReadyRead::SessionGone("every cookie of the session expired".to_owned()),
            &at(AT)
        ),
        QaReady::SessionExpired {
            at: at(AT),
            file: ".auth/admin.json".to_owned(),
            renew: "sign in again and save the session to .auth/admin.json".to_owned()
        }
    );
}

#[test]
fn the_live_cookies_of_a_storage_state_make_the_cookie_header() {
    let state = json!({"cookies": [
        {"name": "sid", "value": "a1", "expires": 2_000.0},
        {"name": "old", "value": "b2", "expires": 500.0},
        {"name": "tab", "value": "c3", "expires": -1},
    ], "origins": []});

    assert_eq!(
        session_cookies(&state.to_string(), 1_000),
        Ok("sid=a1; tab=c3".to_owned())
    );
}

#[test]
fn a_storage_state_whose_cookies_all_expired_is_gone() {
    let state = json!({"cookies": [{"name": "sid", "value": "a1", "expires": 500}]});

    assert_eq!(
        session_cookies(&state.to_string(), 1_000),
        Err("every cookie of the session expired".to_owned())
    );
    assert!(session_cookies("not json", 1_000).is_err());
}

/// P5-R39: the session file of a Worker on a WSL or ssh machine is that machine's POSIX path,
/// joined with `/` whatever the controller's system.
#[test]
fn the_session_file_is_joined_by_its_machines_rule() {
    let worktree = std::path::Path::new("/home/dev/Repositories/demo/.claude/worktrees/gh-15");

    assert_eq!(
        session_path(worktree, ".auth/admin.json").to_string_lossy(),
        "/home/dev/Repositories/demo/.claude/worktrees/gh-15/.auth/admin.json"
    );
}

#[test]
fn the_check_asks_the_cards_address_with_its_path() {
    assert_eq!(
        check_url("http://localhost:3105/login", "/api/me", None).as_deref(),
        Some("http://localhost:3105/api/me")
    );
    assert_eq!(
        check_url("localhost:3105", "/api/me?full=1", None).as_deref(),
        Some("http://localhost:3105/api/me?full=1")
    );
}

#[test]
fn a_qa_address_replaces_a_local_host_only() {
    assert_eq!(
        check_url("http://127.0.0.1:3105/", "/api/me", Some("acme-box.tail")).as_deref(),
        Some("http://acme-box.tail:3105/api/me")
    );
    assert_eq!(
        check_url("http://review.acme.test/", "/api/me", Some("acme-box.tail")).as_deref(),
        Some("http://review.acme.test/api/me")
    );
}

#[test]
fn a_card_with_no_address_has_no_check() {
    assert_eq!(check_url("n/a", "/api/me", None), None);
    assert_eq!(check_url("", "/api/me", None), None);
    assert_eq!(check_url("ftp://localhost/", "/api/me", None), None);
}

#[test]
fn a_check_refuses_a_path_status_or_session_file_that_is_none() {
    let refused = |value: serde_json::Value| {
        serde_json::from_value::<QaReadyCheck>(value)
            .unwrap()
            .refusal()
    };
    assert_eq!(refused(json!({"path": "/api/me", "status": 200})), None);
    assert!(refused(json!({"path": "api/me", "status": 200})).is_some());
    assert!(refused(json!({"path": "//evil.test/x", "status": 200})).is_some());
    assert!(refused(json!({"path": "/api/ me", "status": 200})).is_some());
    assert!(refused(json!({"path": "/api/me", "status": 99})).is_some());
    assert!(refused(json!({"path": "/api/me", "status": 600})).is_some());
    for file in [
        "",
        "/etc/passwd",
        "../up.json",
        "a/../../b",
        "C:\\x.json",
        "~/.auth",
    ] {
        assert!(
            refused(json!({"path": "/", "status": 200, "session": {"file": file}})).is_some(),
            "{file}"
        );
    }
    assert!(
        refused(
            json!({"path": "/", "status": 200, "session": {"file": "a.json", "renew": "one\ntwo"}})
        )
        .is_some()
    );
}

#[test]
fn the_restart_words_name_the_failure_and_the_step_for_a_new_session() {
    let failed = QaReady::NotReady {
        at: at(AT),
        reason: "500 on /api/me".to_owned(),
    };
    let words = restart_words(&check(true), Some(&failed));
    assert!(words.contains("failed: 500 on /api/me"), "{words}");
    assert!(words.contains("/api/me answers 200"), "{words}");

    let expired = verdict(&check(true), &answered(401, true), &at(AT));
    let words = restart_words(&check(true), Some(&expired));
    assert!(words.contains(".auth/admin.json expired"), "{words}");
    assert!(
        words.contains("Make a new one: npm run auth:save."),
        "{words}"
    );
}

#[test]
fn the_card_state_is_tagged_on_the_wire() {
    assert_eq!(
        serde_json::to_value(QaReady::NotReady {
            at: at(AT),
            reason: "500 on /api/me".to_owned()
        })
        .unwrap(),
        json!({"kind": "notReady", "at": AT, "reason": "500 on /api/me"})
    );
}

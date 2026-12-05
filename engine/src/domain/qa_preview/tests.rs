use serde_json::{Value, json};

use super::{
    PreviewServer, QaServe, QaServeMode, author_sentence, mode_words, needs_serving, parse_serve,
    serve_text,
};
use crate::domain::qa_port::ServerEnvValue;
use crate::domain::repo_setup::{Command, RepoSetup, SetupRefusal};

fn preview() -> PreviewServer {
    PreviewServer {
        build: Command::parse("npm run build").unwrap(),
        start: Command::parse("npm run start").unwrap(),
    }
}

fn serve(mode: QaServeMode, instances: u8) -> QaServe {
    QaServe {
        mode,
        instances,
        why: "the rate limit runs only in a production build".to_owned(),
        state: None,
    }
}

fn parsed(value: &Value) -> Result<Option<QaServe>, String> {
    parse_serve(Some(value))
}

#[test]
fn the_authors_serve_is_read_with_its_mode_instances_and_reason() {
    assert_eq!(
        parsed(&json!({"mode": "preview", "instances": 2,
            "why": "the rate limit runs only in a production build"})),
        Ok(Some(serve(QaServeMode::Preview, 2)))
    );
    // One instance when the author names no number.
    assert_eq!(
        parsed(&json!({"mode": "dev", "why": "the rate limit runs only in a production build"})),
        Ok(Some(serve(QaServeMode::Dev, 1)))
    );
    // No serve at all (an older author's answer): the dev server, as before.
    assert_eq!(parse_serve(None), Ok(None));
    assert_eq!(parse_serve(Some(&Value::Null)), Ok(None));
}

#[test]
fn a_serve_with_another_mode_a_bad_number_or_no_reason_is_refused() {
    let refused = |value: Value| parsed(&value).unwrap_err();
    assert_eq!(
        refused(json!({"mode": "staging", "why": "x"})),
        "its serve mode is dev or preview"
    );
    for instances in [json!(0), json!(5), json!("2"), json!(1.5)] {
        assert_eq!(
            refused(json!({"mode": "preview", "instances": instances, "why": "x"})),
            "its serve instances are 1 to 4",
            "{instances}"
        );
    }
    assert_eq!(
        refused(json!({"mode": "preview", "why": "  "})),
        "its serve has no why"
    );
    assert_eq!(refused(json!("preview")), "its serve is no object");
}

#[test]
fn only_a_preview_or_more_than_one_instance_is_served_again() {
    assert!(!needs_serving(&serve(QaServeMode::Dev, 1)));
    assert!(needs_serving(&serve(QaServeMode::Dev, 2)));
    assert!(needs_serving(&serve(QaServeMode::Preview, 1)));
}

/// Acceptance: the QA card names the mode, for example "production preview, 2 instances".
#[test]
fn the_mode_words_name_the_mode_and_the_instances() {
    assert_eq!(
        mode_words(&serve(QaServeMode::Preview, 2)),
        "production preview, 2 instances"
    );
    assert_eq!(
        mode_words(&serve(QaServeMode::Preview, 1)),
        "production preview"
    );
    assert_eq!(mode_words(&serve(QaServeMode::Dev, 1)), "dev server");
    assert_eq!(
        mode_words(&serve(QaServeMode::Dev, 3)),
        "dev server, 3 instances"
    );
}

/// Acceptance: Jarvis serves a plan that needs production behaviour from the production
/// preview command.
#[test]
fn the_serve_text_names_the_build_the_start_the_port_and_the_values() {
    let env = [ServerEnvValue {
        name: "BASE_URL".to_owned(),
        value: "http://localhost:{port}".to_owned(),
    }];
    let text = serve_text(
        &serve(QaServeMode::Preview, 2),
        Some(&preview()),
        ("http://localhost:3010/sign-in", "4f2c1ab"),
        3010,
        &env,
    );

    assert_eq!(
        text,
        "qa-serve: the QA plan needs a production preview, 2 instances (the rate limit runs \
         only in a production build). Jarvis stopped its dev server on port 3010; stop any dev \
         server you started on it. Build commit 4f2c1ab with `npm run build`, then start it with `npm run start` on port 3010, and 1 more \
         instance of the same build on a free port of your choice, so that every instance \
         shares the same data. Set these environment values in each instance's environment, \
         over any value a copied file holds: `BASE_URL=http://localhost:3010`. Keep every \
         instance running: the QA card stays open. Commit nothing, and end with the same line \
         'QA: http://localhost:3010/sign-in @ 4f2c1ab'."
    );
}

#[test]
fn a_dev_plan_with_more_instances_starts_more_dev_servers() {
    let text = serve_text(
        &serve(QaServeMode::Dev, 3),
        None,
        ("http://localhost:3010/", "4f2c1ab"),
        3010,
        &[],
    );

    assert_eq!(
        text,
        "qa-serve: the QA plan needs the dev server, 3 instances (the rate limit runs only in \
         a production build). The dev server on port 3010 serves commit 4f2c1ab and stays: \
         start 2 more instances of it on free ports of your choice, so that every instance \
         shares the same data. Keep every instance running: the QA card stays open. Commit \
         nothing, and end with the same line 'QA: http://localhost:3010/ @ 4f2c1ab'."
    );
}

#[test]
fn the_author_reads_whether_the_setup_has_a_production_preview() {
    assert_eq!(
        author_sentence(Some(&preview())),
        "The repository's Setup has a production preview: it builds with `npm run build` and \
         starts with `npm run start`."
    );
    assert_eq!(
        author_sentence(None),
        "The repository's Setup has no production preview command: a plan in mode `preview` \
         tells the user so before the first test."
    );
}

#[test]
fn the_setup_row_refuses_a_command_with_a_long_dash() {
    let layer: RepoSetup = serde_json::from_value(
        json!({"previewServer": {"build": "npm run build \u{2014}prod", "start": "npm start"}}),
    )
    .unwrap();

    assert!(
        matches!(layer.refusal(), Some(SetupRefusal::Command { ref what, .. }) if what == "the production preview's build"),
        "{:?}",
        layer.refusal()
    );
    let fine: RepoSetup = serde_json::from_value(
        json!({"previewServer": {"build": "npm run build", "start": "npm start"}}),
    )
    .unwrap();
    assert_eq!(fine.refusal(), None);
}

/// The production preview names commands a Worker runs: only the desktop changes it, and a
/// layer may clear it.
#[test]
fn the_production_preview_is_a_machine_row_a_layer_may_clear() {
    use crate::domain::repo_setup::{ResolvedSetup, SetupRow, SetupSource};

    assert!(RepoSetup::machine_rows_for_tests().contains(&SetupRow::PreviewServer));
    assert!(SetupRow::PreviewServer.may_be_cleared());
    assert_eq!(SetupRow::PreviewServer.name(), "previewServer");
    assert_eq!(ResolvedSetup::defaults().preview_server.value, None);
    let layer: RepoSetup = serde_json::from_value(
        json!({"previewServer": {"build": "npm run build", "start": "npm run start"}}),
    )
    .unwrap();
    let setup = ResolvedSetup::defaults().with_for_tests(&layer, &|_| SetupSource::SetHere);
    assert_eq!(setup.preview_server.value, Some(preview()));
    assert_eq!(setup.preview_server.source, SetupSource::SetHere);
}

/// A restart of the QA server serves the plan's mode again.
#[test]
fn a_restart_names_the_production_preview_again() {
    use super::restart_sentence;

    assert_eq!(
        restart_sentence(Some(&serve(QaServeMode::Preview, 1)), Some(&preview())).as_deref(),
        Some(
            "The QA plan runs on the production preview: restart it from the build of `npm run \
             build` with `npm run start`, not with your dev server."
        )
    );
    assert_eq!(
        restart_sentence(Some(&serve(QaServeMode::Dev, 1)), Some(&preview())),
        None
    );
    assert_eq!(restart_sentence(None, Some(&preview())), None);
}

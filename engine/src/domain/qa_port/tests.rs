use serde_json::{Value, json};

use super::{
    ServerEnvValue, env_refusal, env_sentence, filled, fixed_port, port_refusal, serve_port,
};
use crate::domain::repo_setup::{RepoSetup, ResolvedSetup, SetupRefusal, SetupRow, SetupSource};

fn value(name: &str, value: &str) -> ServerEnvValue {
    ServerEnvValue {
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

fn layer(rows: Value) -> RepoSetup {
    serde_json::from_value(rows).unwrap()
}

fn resolved(rows: Value) -> ResolvedSetup {
    ResolvedSetup::defaults().with_for_tests(&layer(rows), &|_| SetupSource::SetHere)
}

/// Acceptance: a Worker's server gets its own port in the configured environment values.
#[test]
fn each_value_gets_the_servers_port() {
    let values = [
        value("BASE_URL", "http://localhost:{port}"),
        value("AUTH_URL", "http://localhost:{port}/api/auth"),
        value("NODE_ENV", "development"),
    ];

    assert_eq!(
        filled(&values, 3010),
        [
            "BASE_URL=http://localhost:3010",
            "AUTH_URL=http://localhost:3010/api/auth",
            "NODE_ENV=development"
        ]
    );
    assert_eq!(
        env_sentence(&values[..1], 3015).as_deref(),
        Some(
            "Start the dev server on port 3015 with these environment values set in its \
             environment, over any value a copied file holds: \
             `BASE_URL=http://localhost:3015`."
        )
    );
    assert_eq!(env_sentence(&[], 3015), None);
}

#[test]
fn a_value_is_refused_with_a_bad_name_a_second_line_or_its_name_twice() {
    assert_eq!(
        env_refusal(&[value("BASE_URL", "http://localhost:{port}")]),
        None
    );
    assert_eq!(env_refusal(&[value("_A1", "")]), None);
    for name in ["", "1A", "A-B", "A B", "A=B"] {
        assert!(env_refusal(&[value(name, "x")]).is_some(), "{name:?}");
    }
    assert_eq!(
        env_refusal(&[value("A", "one\ntwo")]).as_deref(),
        Some("the value of A must be one line")
    );
    assert_eq!(
        env_refusal(&[value("A", "1"), value("A", "2")]).as_deref(),
        Some("A is named twice")
    );
    let many: Vec<ServerEnvValue> = (0..33).map(|at| value(&format!("V{at}"), "x")).collect();
    assert!(env_refusal(&many).is_some());
}

#[test]
fn a_fixed_port_below_1024_is_refused() {
    assert!(port_refusal(80).is_some());
    assert_eq!(port_refusal(1024), None);
    assert_eq!(port_refusal(3000), None);
}

/// Acceptance: a test covers the two Setup options. Both are machine rows, layered as any row;
/// the fixed port may be cleared, and is refused when it is the same layer's dev server port.
#[test]
fn the_two_setup_options_are_machine_rows_with_their_own_refusals() {
    let set = layer(json!({
        "serverEnv": [{"name": "BASE_URL", "value": "http://localhost:{port}"}],
        "qaPort": 3000
    }));
    assert_eq!(set.refusal(), None);
    assert!(RepoSetup::machine_rows_for_tests().contains(&SetupRow::ServerEnv));
    assert!(RepoSetup::machine_rows_for_tests().contains(&SetupRow::QaPort));
    assert!(SetupRow::QaPort.may_be_cleared());
    assert!(!SetupRow::ServerEnv.may_be_cleared());
    assert_eq!(layer(json!({"cleared": ["qaPort"]})).refusal(), None);
    assert!(matches!(
        layer(json!({"serverEnv": [{"name": "A B", "value": "x"}]})).refusal(),
        Some(SetupRefusal::ServerEnv(_))
    ));
    assert!(matches!(
        layer(json!({"qaPort": 443})).refusal(),
        Some(SetupRefusal::QaPort(_))
    ));
    assert!(matches!(
        layer(json!({"qaPort": 3000,
            "devServer": {"command": "npm run dev", "port": 3000, "workerPorts": 3010}}))
        .refusal(),
        Some(SetupRefusal::QaPort(_))
    ));

    let defaults = ResolvedSetup::defaults();
    assert_eq!(
        (defaults.server_env.value.len(), defaults.qa_port.value),
        (0, None)
    );
    let setup = resolved(json!({
        "serverEnv": [{"name": "BASE_URL", "value": "http://localhost:{port}"}],
        "qaPort": 3000
    }));
    assert_eq!(setup.qa_port.value, Some(3000));
    assert_eq!(setup.server_env.value.len(), 1);
}

/// The QA serves on the fixed port, else on the Worker's own; a fixed port that another
/// layer's dev server listens on is none, as the engine runs that server from the clone.
#[test]
fn the_qa_serves_on_the_fixed_port_unless_a_dev_server_has_it() {
    let dev = json!({"command": "npm run dev", "port": 4000, "workerPorts": 3010});
    assert_eq!(serve_port(&resolved(json!({"devServer": dev})), 3010), 3010);
    let fixed = resolved(json!({"devServer": dev, "qaPort": 3000}));
    assert_eq!(fixed_port(&fixed), Some(3000));
    assert_eq!(serve_port(&fixed, 3010), 3000);

    let on_the_server = ResolvedSetup::defaults()
        .with_for_tests(&layer(json!({"qaPort": 3000})), &|_| SetupSource::SetHere)
        .with_for_tests(
            &layer(json!({"devServer": {"command": "npm run dev", "port": 3000,
                "workerPorts": 3010}})),
            &|_| SetupSource::SetHere,
        );
    assert_eq!(fixed_port(&on_the_server), None);
}

/// The fixed port is never a Worker's own port: `free_port` never hands it out.
#[test]
fn the_fixed_port_is_no_worker_port() {
    let setup = resolved(json!({
        "devServer": {"command": "npm run dev", "port": 4000, "workerPorts": 3000},
        "qaPort": 3001
    }));

    let ports = setup.worker_ports();
    assert!(!ports.contains(&3001), "{ports:?}");
    assert!(ports.contains(&3000) && ports.contains(&3002));
}

/// The HUD reads a waiting Item's `next` by its lead (`held.ts`'s `waitsForQaPort`).
#[test]
fn the_huds_lead_is_the_engines() {
    let lines: Value =
        serde_json::from_str(include_str!("../../../../fixtures/hud-lines.json")).unwrap();
    assert_eq!(
        lines["waitsForTheQaPort"],
        json!(super::WAITS_FOR_THE_QA_PORT)
    );
}

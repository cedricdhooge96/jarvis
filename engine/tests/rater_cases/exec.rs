//! What runs a call: the real `claude` (the controller's run only) or a [`Scripted`] stream
//! (every other test).

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use jarvis_engine::domain::AgentEnv;
use serde_json::{Value, json};

use crate::common::which;

/// Runs `argv` (its first element `claude`, the real one on `PATH`) in `cwd` under `env` with
/// `prompt` on stdin, for at most `timeout`; its stdout, whatever it wrote before it ended or
/// was killed. Its stderr goes to this test's stderr.
pub fn run_claude(
    argv: &[String],
    cwd: &Path,
    env: &AgentEnv,
    prompt: &str,
    timeout: Duration,
) -> String {
    let mut command = Command::new(which("claude"));
    command
        .args(&argv[1..])
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in &env.env_remove {
        command.env_remove(name);
    }
    command.envs(&env.env);
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let prompt = prompt.to_owned();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(prompt.as_bytes());
    });
    let mut stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut out = String::new();
        let _ = stdout.read_to_string(&mut out);
        out
    });
    let mut stderr = child.stderr.take().unwrap();
    let errors = thread::spawn(move || {
        let mut out = String::new();
        let _ = stderr.read_to_string(&mut out);
        out
    });
    let deadline = Instant::now() + timeout;
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() > deadline {
            eprintln!("claude ran past {timeout:?}: killed");
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    let _ = writer.join();
    let errors = errors.join().unwrap_or_default();
    if !errors.trim().is_empty() {
        eprintln!("claude's stderr: {}", errors.trim());
    }
    reader.join().unwrap_or_default()
}

/// A fake `claude`: each prompt is answered by the stream of the first rule whose needle it
/// contains; every prompt is kept.
#[derive(Default)]
pub struct Scripted {
    rules: Vec<(String, String)>,
    pub prompts: Vec<String>,
}

impl Scripted {
    /// Answers a prompt holding `needle` with `stdout`.
    pub fn answer(mut self, needle: &str, stdout: String) -> Self {
        self.rules.push((needle.to_owned(), stdout));
        self
    }

    pub fn call(&mut self, prompt: &str) -> String {
        self.prompts.push(prompt.to_owned());
        self.rules
            .iter()
            .find(|(needle, _)| prompt.contains(needle.as_str()))
            .map_or_else(
                || panic!("no scripted answer for the prompt:\n{prompt}"),
                |(_, stdout)| stdout.clone(),
            )
    }
}

/// A `stream-json` stdout of a call that answered `object`, as claude 2.1.322 writes one: the
/// `init` line, a `rate_limit_event`, the result line, then a `task_summary`.
pub fn stream(object: &Value, cost_usd: f64, duration_ms: u64) -> String {
    [
        json!({"type": "system", "subtype": "init", "model": "claude-scripted-5-5"}),
        json!({"type": "rate_limit_event", "rate_limit_info": {}}),
        json!({
            "type": "result", "subtype": "success", "is_error": false, "result": "done",
            "total_cost_usd": cost_usd, "duration_ms": duration_ms,
            "usage": {"input_tokens": 1000, "output_tokens": 200},
            "permission_denials": [], "structured_output": object
        }),
        json!({"type": "system", "subtype": "task_summary"}),
    ]
    .iter()
    .fold(String::new(), |mut out, line| {
        out.push_str(&line.to_string());
        out.push('\n');
        out
    })
}

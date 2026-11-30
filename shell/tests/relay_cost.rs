//! The shell's part of the snapshot path (P6 Task 2, finding P9): an `#[ignore]` measure of one
//! snapshot line on the old path (a typed parse to `Event`, a clone into the supervisor's last
//! snapshot and one into the sink's, a serialise into the UI's `Channel`) and on the kept one
//! (`SnapshotLine`: the envelope read, the text in its envelope, one copy for the send). Its
//! input is the line the engine's `snapshot_cost` measure writes to
//! `target/snapshot_cost_line.json`:
//! `cargo nextest run --release -p jarvis-shell -E 'binary(relay_cost)' --run-ignored only --no-capture`.

use std::error::Error;
use std::fs;
use std::hint::black_box;
use std::path::Path;
use std::time::{Duration, Instant};

use jarvis_engine::protocol::{Event, RelayFrame, RelayPayload};
use jarvis_shell::engine::SnapshotLine;

const ROUNDS: usize = 21;

fn median(mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..ROUNDS)
        .map(|_| {
            let at = Instant::now();
            f();
            at.elapsed()
        })
        .collect();
    times.sort();
    times[ROUNDS / 2]
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[test]
#[ignore = "a measure: run it by hand in a release build"]
fn relay_cost() -> Result<(), Box<dyn Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/snapshot_cost_line.json");
    let line = fs::read_to_string(path)?;
    let parse = median(|| {
        black_box(serde_json::from_str::<Event>(&line).ok());
    });
    let event: Event = serde_json::from_str(&line)?;
    let frame = RelayFrame {
        generation: 1,
        frame: RelayPayload::Event(event),
    };
    let clone = median(|| {
        black_box(frame.clone());
    });
    let serialise = median(|| {
        black_box(serde_json::to_string(&frame).ok());
    });
    // The kept path: the envelope read (as `on_stdout` does it), the text in its envelope, and
    // the one copy the channel's send takes.
    let kept = median(|| {
        #[derive(serde::Deserialize)]
        struct Envelope<'a> {
            #[serde(rename = "type", borrow)]
            _kind: std::borrow::Cow<'a, str>,
        }
        black_box(serde_json::from_str::<Envelope<'_>>(&line).ok());
        let snapshot = SnapshotLine::of_engine_line(1, &line);
        black_box(snapshot.map(|snapshot| snapshot.text().to_owned()));
    });
    println!("line: {} bytes", line.len());
    println!("parse to Event:        {:8.3} ms", ms(parse));
    println!(
        "one frame clone:       {:8.3} ms (two per snapshot)",
        ms(clone)
    );
    println!("serialise RelayFrame:  {:8.3} ms", ms(serialise));
    println!(
        "old path per snapshot: {:8.3} ms",
        ms(parse + clone * 2 + serialise)
    );
    println!("kept text path:        {:8.3} ms", ms(kept));
    Ok(())
}

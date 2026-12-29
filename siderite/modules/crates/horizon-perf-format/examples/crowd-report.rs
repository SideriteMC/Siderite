//! Summarize the server tick window from the pinned engine's own capture schema.
use flate2::read::GzDecoder;
use horizon_perf_format::{ProtoMessage, v1::Capture};
use std::{error::Error, fs::File, io::Read};

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("expected a .hzperf file")?;
    let mut bytes = Vec::new();
    GzDecoder::new(File::open(path)?).read_to_end(&mut bytes)?;
    let capture = Capture::decode(bytes.as_slice())?;
    let ticks = capture
        .spans
        .iter()
        .find(|row| {
            capture
                .strings
                .iter()
                .any(|s| s.side == row.side && s.id == row.thread && s.text == "Server thread")
        })
        .ok_or("missing server tick timings")?;
    let hist = ticks.histogram.as_ref().ok_or("missing tick histogram")?;
    let boundary = hist
        .edges_ms
        .iter()
        .position(|&x| x == 50.0)
        .ok_or("no 50ms bucket")?;
    let worst = ticks.worst.first().ok_or("missing worst tick")?;
    let samples: Vec<_> = capture
        .health
        .iter()
        .filter(|s| s.side == ticks.side && s.tps.is_some())
        .collect();
    if samples.is_empty()
        || ticks.count == 0
        || hist.counts.len() != hist.edges_ms.len() + 1
        || hist.counts.iter().sum::<u64>() != ticks.count
    {
        return Err("incomplete server capture".into());
    }
    let total: f32 = samples.iter().filter_map(|s| s.tps).sum();
    // Whitespace-delimited numeric fields for tools/crowd_bench.py.
    println!("ticks {}", ticks.count);
    println!("mspt {:.3}", ticks.wall_ms_total / ticks.count as f64);
    println!("worst_ms {:.3}", worst.wall_ms);
    println!(
        "ticks_at_least_50ms {}",
        hist.counts[boundary + 1..].iter().sum::<u64>()
    );
    println!("seconds_sampled {}", samples.len());
    println!("mean_tps {:.4}", total / samples.len() as f32);
    println!(
        "min_tps {}",
        samples
            .iter()
            .filter_map(|s| s.tps)
            .reduce(f32::min)
            .unwrap()
    );
    println!(
        "min_players {}",
        samples.iter().map(|s| s.players).min().unwrap()
    );
    println!(
        "max_players {}",
        samples.iter().map(|s| s.players).max().unwrap()
    );
    Ok(())
}

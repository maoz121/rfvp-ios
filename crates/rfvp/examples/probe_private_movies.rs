//! Local movie decode verification. No frames, PCM or subtitles are exported.
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::{fs::File, io::BufReader, path::Path, time::Instant};

#[derive(Default, Serialize)]
struct Timeline {
    frames: usize,
    first_pts_ms: Option<u32>,
    last_pts_ms: Option<u32>,
    max_pts_ms: u32,
    backwards_steps: usize,
    duplicate_steps: usize,
    max_forward_step_ms: u32,
}

impl Timeline {
    fn push(&mut self, pts: u32) {
        self.first_pts_ms.get_or_insert(pts);
        if let Some(previous) = self.last_pts_ms {
            if pts < previous {
                self.backwards_steps += 1;
            } else if pts == previous {
                self.duplicate_steps += 1;
            } else {
                self.max_forward_step_ms = self.max_forward_step_ms.max(pts - previous);
            }
        }
        self.frames += 1;
        self.last_pts_ms = Some(pts);
        self.max_pts_ms = self.max_pts_ms.max(pts);
    }
}

fn video(path: &Path, full: bool) -> Result<Value> {
    let mut decoder = wmv_decoder::AsfWmv2Decoder::open(BufReader::new(File::open(path)?))?;
    let info = decoder.video_stream_info();
    let codec = String::from_utf8_lossy(&info.codec_four_cc).into_owned();
    let (width, height) = (info.width, info.height);
    let duration = decoder.duration_ms();
    let start = Instant::now();
    let mut timeline = Timeline::default();
    let mut pts = Vec::new();
    let mut checks = Vec::new();
    let mut eof = false;
    while full || timeline.frames < 30 {
        let Some(frame) = decoder.next_frame().with_context(|| format!("video after {} frames", timeline.frames))? else {
            eof = true;
            break;
        };
        let frame_size = (frame.frame.width as usize, frame.frame.height as usize);
        ensure!(frame_size == (width as usize, height as usize), "video dimensions changed");
        let (w, h) = frame_size;
        let chroma_len = w.div_ceil(2) * h.div_ceil(2);
        ensure!(frame.frame.y.len() == w * h && frame.frame.cb.len() == chroma_len && frame.frame.cr.len() == chroma_len, "invalid YUV plane size");
        timeline.push(frame.pts_ms);
        if pts.len() < 30 {
            let mut hash = 0xcbf29ce484222325u64;
            for byte in frame.frame.y.iter().chain(&frame.frame.cb).chain(&frame.frame.cr) {
                hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
            }
            checks.push(format!("{hash:016x}"));
            pts.push(frame.pts_ms);
        }
        if full && timeline.frames % 1000 == 0 {
            eprintln!("{}: video {} frames, PTS {} ms", path.display(), timeline.frames, timeline.max_pts_ms);
        }
    }
    ensure!(timeline.frames > 0, "no decoded video frames");
    if full {
        ensure!(eof, "video did not reach EOF");
        if let Some(duration_ms) = duration {
            ensure!(u64::from(timeline.max_pts_ms) + 1_000 >= duration_ms,
                "video ended at {} ms before container duration {duration_ms} ms", timeline.max_pts_ms);
        }
    }
    Ok(json!({"status": if full {"decoded to EOF"} else {"sample decoded"},
        "codec": codec, "width": width, "height": height, "duration_ms": duration,
        "frames": timeline.frames, "timeline": timeline, "eof": eof,
        "pts_ms": pts, "yuv_hashes": checks, "elapsed_ms": start.elapsed().as_millis()}))
}

fn audio(path: &Path, full: bool) -> Result<Value> {
    let mut decoder = wmv_decoder::AsfWmaDecoder::open(BufReader::new(File::open(path)?))?;
    let rate = decoder.sample_rate();
    let channels = decoder.channels();
    ensure!(rate > 0 && channels > 0, "invalid audio format");
    let mut timeline = Timeline::default();
    let mut pts = Vec::new();
    let mut samples = 0u64;
    let mut peak = 0.0f32;
    let mut eof = false;
    let start = Instant::now();
    while full || timeline.frames < 30 {
        let Some(frame) = decoder.next_frame().with_context(|| format!("audio after {} frames", timeline.frames))? else {
            eof = true;
            break;
        };
        timeline.push(frame.pts_ms);
        if pts.len() < 30 {
            pts.push(frame.pts_ms);
        }
        ensure!(frame.frame.samples.len() % usize::from(channels) == 0, "unaligned audio frame");
        samples += frame.frame.samples.len() as u64;
        for sample in frame.frame.samples {
            ensure!(sample.is_finite(), "nonfinite PCM sample");
            peak = peak.max(sample.abs());
        }
    }
    ensure!(samples > 0, "no decoded audio samples");
    let pcm_duration_ms = samples * 1000 / (u64::from(rate) * u64::from(channels));
    Ok(json!({"status": if full {"decoded to EOF"} else {"sample decoded"},
        "rate": rate, "channels": channels, "frames": timeline.frames,
        "timeline": timeline, "eof": eof, "pts_ms": pts,
        "sample_count": samples, "pcm_duration_ms": pcm_duration_ms,
        "pcm16_bytes": samples * 2, "peak": peak, "elapsed_ms": start.elapsed().as_millis()}))
}

fn record(result: Result<Value>) -> Value {
    match result {
        Ok(value) => value,
        Err(error) => json!({"status": "failed", "error": format!("{error:#}")}),
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let directory = args.next().context("MOVIE_DIR OUTPUT_JSON [--full]")?;
    let output = args.next().context("missing output JSON")?;
    let full = match args.next() {
        None => false,
        Some(flag) if flag == "--full" => true,
        Some(flag) => anyhow::bail!("unknown argument {flag:?}"),
    };
    ensure!(args.next().is_none(), "too many arguments");

    let mut rows = Vec::new();
    for name in ["01.wmv", "02.wmv"] {
        let path = Path::new(&directory).join(name);
        eprintln!("Decoding {name}");
        let video_track = record(video(&path, full));
        let audio_track = record(audio(&path, full));
        rows.push(json!({"file": name, "bytes": path.metadata()?.len(),
            "video": video_track, "audio": audio_track}));
    }
    let failed = rows.iter().any(|row| row["video"]["status"] == "failed" || row["audio"]["status"] == "failed");
    let scope = if full { "decode both tracks to EOF" } else { "first 30 decoded frames per track" };
    std::fs::write(output, serde_json::to_vec_pretty(&json!({
        "scope": format!("{scope}; no playback or AV-sync claim"), "movies": rows,
    }))?)?;
    ensure!(!failed, "a local movie track failed; details saved to JSON");
    Ok(())
}

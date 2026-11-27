use std::{path::PathBuf, sync::Arc, thread, time::Duration};
use anyhow::{Context, Result};
use rfvp::{
    host_api::{std_fs::StdDir, AudioParams, AudioStreamId},
    rfvp_audio::{kira::KiraBackend, AudioBackend, SoundSource, Tween},
    script::parser::Nls, subsystem::resources::vfs::Vfs,
};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().context("expected game directory")?);
    let name = args.next().context("expected logical audio resource")?;
    let vfs = Vfs::from_dir(Nls::GBK, Arc::new(StdDir::new(root)))?;
    let backend = KiraBackend::new();
    let channel = match args.next().as_deref() {
        Some("backlog") => AudioStreamId::bgm(2),
        None => AudioStreamId::se(0),
        Some(other) => anyhow::bail!("unknown playback mode: {other}"),
    };
    backend.load(channel, &SoundSource::Named(name), &vfs)?;
    thread::sleep(Duration::from_millis(600));
    backend.play(channel, AudioParams::default(), Tween::default(), &vfs)?;
    thread::sleep(Duration::from_secs(3));
    backend.stop(channel, Tween::default());
    Ok(())
}

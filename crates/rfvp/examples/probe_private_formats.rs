//! Verify the local Windows game through the same parsers as the engine.
use anyhow::{ensure, Context, Result};
use rfvp::{
    app::App,
    host_api::std_fs::StdDir,
    script::parser::{Nls, Parser},
    subsystem::resources::{
        texture::{NvsgTexture, TextureType},
        vfs::Vfs,
    },
    utils::ani::Decoder,
};
use serde_json::json;
use std::{fs::File, path::PathBuf, sync::Arc};

fn main() -> Result<()> {
    let root = PathBuf::from(std::env::args_os().nth(1).context("expected game directory")?);
    let script = App::find_hcb(&root)?;
    let parser = Parser::new(&script, Nls::GBK)?;
    let screen = parser.get_screen_size();
    ensure!(screen == (1280, 720), "unexpected game dimensions");
    ensure!(parser.is_code_area(parser.get_entry_point()), "invalid script entry point");
    ensure!(!parser.get_all_syscalls().is_empty(), "empty syscall table");

    let mut cursors = Vec::new();
    for name in ["cursor1.ani", "cursor2.ani"] {
        let file = File::open(root.join(name)).with_context(|| format!("open {name}"))?;
        let cursor = Decoder::new(file).decode().with_context(|| format!("decode {name}"))?;
        ensure!(!cursor.frames.is_empty(), "empty cursor {name}");
        ensure!(cursor.frames.len() == cursor.metadata.frame_count as usize, "wrong frame count for {name}");
        for frame in &cursor.frames {
            let entry = frame.entries().first().with_context(|| format!("no bitmap in a frame of {name}"))?;
            let pixels = entry.decode().with_context(|| format!("decode a frame of {name}"))?;
            ensure!(!pixels.rgba_data().is_empty(), "empty bitmap in {name}");
        }
        cursors.push(json!({
            "file": name,
            "frames": cursor.frames.len(),
            "ticks_per_frame": cursor.metadata.ticks_per_frame,
        }));
    }

    let vfs = Vfs::from_dir(Nls::GBK, Arc::new(StdDir::new(root)))?;
    let mut images = Vec::new();
    for (name, kind, size, count) in [
        ("graph_bg/BG001_000", TextureType::Single24Bit, (1600, 900), 1),
        ("graph/010100W", TextureType::Single32Bit, (365, 203), 1),
        ("graph/010100W_F", TextureType::Multi32Bit, (99, 86), 46),
        ("graph/diss00", TextureType::Single8Bit, (1280, 720), 1),
        ("graph/gaiji_shiru156", TextureType::Single1Bit, (156, 156), 1),
    ] {
        let buffer = vfs.read_file(name).with_context(|| format!("read {name} from BIN"))?;
        let mut texture = NvsgTexture::new(name);
        texture.read_texture(&buffer, |actual| actual == kind)?;
        ensure!(texture.get_entry_count() == count, "unexpected frame count for {name}");
        for index in 0..count {
            let frame = texture.get_texture(index as usize)?;
            ensure!(
                (frame.width(), frame.height()) == size,
                "unexpected dimensions for {name} frame {index}"
            );
        }
        images.push(json!({"resource": name, "width": size.0, "height": size.1, "frames": count}));
    }
    println!("{}", serde_json::to_string_pretty(&json!({
        "script": script.file_name().and_then(|name| name.to_str()),
        "script_resolution": [screen.0, screen.1],
        "syscalls": parser.get_all_syscalls().len(),
        "cursors": cursors,
        "textures": images,
    }))?);
    Ok(())
}

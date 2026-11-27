//! Decode the catalogued CG resources through the engine VFS without exporting images.
use anyhow::{ensure, Context, Result};
use rfvp::{
    host_api::std_fs::StdDir,
    script::parser::Nls,
    subsystem::resources::{texture::NvsgTexture, vfs::Vfs},
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::PathBuf, sync::Arc, time::Instant};

fn decode(vfs: &Vfs, path: &str) -> Result<Value> {
    let bytes = vfs.read_file(path)?;
    let mut texture = NvsgTexture::new("gallery validation");
    texture.read_texture(&bytes, |_| true)?;
    let (width, height) = (texture.get_width(), texture.get_height());
    ensure!(width > 0 && height > 0, "zero-sized image");
    Ok(json!({"width": width, "height": height, "frames": texture.get_entry_count(),
        "compressed_bytes": bytes.len()}))
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let game = PathBuf::from(args.next().context("GAME_DIR PATH_LIST OUTPUT_JSON")?);
    let inventory = fs::read_to_string(args.next().context("missing path list")?)?;
    let output = args.next().context("missing output JSON")?;
    ensure!(args.next().is_none(), "too many arguments");
    let vfs = Vfs::from_dir(Nls::GBK, Arc::new(StdDir::new(game)))?;
    let start = Instant::now();
    let mut by_archive = BTreeMap::new();
    let mut dimensions = BTreeMap::new();
    let mut failures = Vec::new();
    let mut total = 0;
    let mut decoded = 0;
    for path in inventory.lines() {
        let (archive, name) = path.split_once('/').context("missing archive prefix")?;
        ensure!(matches!(archive, "graph_vis" | "graph_vish" | "graph_sd") && !name.is_empty() && !name.contains(['/', '\\']), "invalid path {path}");
        total += 1;
        match decode(&vfs, path) {
            Ok(info) => {
                decoded += 1;
                *by_archive.entry(archive).or_insert(0) += 1;
                *dimensions.entry(format!("{}x{}", info["width"], info["height"])).or_insert(0) += 1;
            }
            Err(error) => failures.push(json!({"path": path, "error": format!("{error:#}")})),
        }
        if total % 100 == 0 {
            eprintln!("Gallery {decoded}/{total} decoded");
        }
    }
    fs::write(output, serde_json::to_vec_pretty(&json!({
        "scope": "RFVP VFS and NVSG decode; no gallery UI or pixel export",
        "total": total, "decoded": decoded, "by_archive": by_archive,
        "dimensions": dimensions, "failures": failures, "elapsed_ms": start.elapsed().as_millis(),
    }))?)?;
    println!("Gallery {decoded}/{total} decoded");
    ensure!(total == 683 && decoded == total, "gallery decode incomplete; see metadata report");
    Ok(())
}

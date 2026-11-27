//! Verify private archive lookups and a few image decodes, exporting metadata only.
use std::{path::PathBuf, sync::Arc};
use anyhow::{ensure, Result};
use rfvp::{host_api::std_fs::StdDir, script::parser::Nls,
    subsystem::resources::{vfs::Vfs, texture::NvsgTexture}};

fn main() -> Result<()> {
    let mut args=std::env::args_os().skip(1);
    let root=PathBuf::from(args.next().ok_or_else(||anyhow::anyhow!("GAME_DIR OUTPUT_JSON"))?);
    let output=args.next().ok_or_else(||anyhow::anyhow!("missing output"))?;
    let vfs=Vfs::from_dir(Nls::GBK,Arc::new(StdDir::new(root.clone())))?;
    let mut names=Vec::new();
    // Independently decode the raw name table as the original Japanese encoding.
    let mut file=std::fs::File::open(root.join("graph_bs.bin"))?;
    use std::io::Read;
    let mut header=[0u8;8];file.read_exact(&mut header)?;
    let count=u32::from_le_bytes(header[0..4].try_into()?) as usize;
    let size=u32::from_le_bytes(header[4..8].try_into()?) as usize;
    let mut index=vec![0;count*12];file.read_exact(&mut index)?;
    let mut table=vec![0;size];file.read_exact(&mut table)?;
    for row in index.chunks_exact(12) {
        let start=u32::from_le_bytes(row[0..4].try_into()?) as usize;
        let end=start+table[start..].iter().position(|&b|b==0).ok_or_else(||anyhow::anyhow!("bad name"))?;
        let (name,errors)=rfvp::text_codec::decode(Nls::ShiftJIS,&table[start..end]);
        ensure!(!errors,"invalid SJIS archive name");names.push(name);
    }
    for name in &names {
        let (mut stream,len)=vfs.open_stream_with_len(&format!("graph_bs/{name}"))?;
        let mut magic=[0;4];stream.read_exact(&mut magic)?;
        ensure!(&magic==b"hzc1","unexpected sprite header");ensure!(len.unwrap_or(0)>4,"empty sprite");
    }
    let mut samples=Vec::new();
    for name in names.iter().take(3) {
        let bytes=vfs.read_file(&format!("graph_bs/{name}"))?;
        let mut texture=NvsgTexture::new("private validation");
        texture.read_texture(&bytes, |_|true)?;
        samples.push(serde_json::json!({"name":name,"compressed_bytes":bytes.len(),"status":"decoded"}));
    }
    std::fs::write(output,serde_json::to_vec_pretty(&serde_json::json!({"script_encoding":"gbk","pack_encoding":"sjis","lookup_count":count,"all_headers_valid":true,"decode_samples":samples,"scope":"names and decode metadata only; no images exported"}))?)?;
    println!("Verified {count} Japanese sprite names and decoded 3 samples");
    Ok(())
}

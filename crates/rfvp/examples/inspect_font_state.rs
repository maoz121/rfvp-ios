//! Read-only save diagnostic. Writes metadata only; never exports dialogue or pixel buffers.
use rfvp::subsystem::save_state::try_decode_state_chunk_v1;
fn main() -> anyhow::Result<()> {
    let mut args=std::env::args_os().skip(1);
    let input=args.next().ok_or_else(||anyhow::anyhow!("usage: inspect_font_state INPUT_SAVE OUTPUT_JSON"))?;
    let output=args.next().ok_or_else(||anyhow::anyhow!("missing output JSON path"))?;
    let bytes=std::fs::read(input)?;
    let snap=try_decode_state_chunk_v1(&bytes)?.ok_or_else(||anyhow::anyhow!("no RFVP state chunk"))?;
    let rows=snap.motion.text_manager.items.iter().enumerate().filter(|(_,t)|t.loaded&&!t.content_text.is_empty()).map(|(i,t)|serde_json::json!({
        "slot":i,"font_main":t.text_font_idx1,"font_ruby":t.text_font_idx2,
        "size_main":t.text_size1,"size_ruby":t.text_size2,"outline_main":t.outline_size1,
        "shadow":t.shadow_distance,"position":[t.x,t.y],"buffer":[t.w,t.h],
        "line_gap":t.line_gap_y,"main_gap":t.main_gap_x,"line_start":t.line_start_x,
        "reserve_right":t.wrap_reserve_right,"ruby_mode":t.ruby_text_mode,
        "character_count":t.content_text.chars().count(),
        "leading_codepoints":t.content_text.chars().take(8).map(|c|format!("U+{:04X}",c as u32)).collect::<Vec<_>>()
    })).collect::<Vec<_>>();
    let global_path=args.next();
    let current_font=if let Some(path)=global_path {
        let b=std::fs::read(path)?;
        rfvp::subsystem::global_savedata::try_decode_global_savedata_v1(&b)?.map(|g|g.current_font_name)
    } else {None};
    let report=serde_json::json!({"current_font_from_global_save":current_font,"text_slots":rows});
    std::fs::write(output,serde_json::to_vec_pretty(&report)?)?;
    println!("Read {} nonempty text slots; wrote metadata only.",rows.len());
    Ok(())
}

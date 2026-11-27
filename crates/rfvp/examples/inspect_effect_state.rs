//! Metadata only; never exports dialogue, masks, thumbnails or previous-frame pixels.
use rfvp::subsystem::save_state::try_decode_state_chunk_v1;
fn main() -> anyhow::Result<()> {
    let mut args=std::env::args_os().skip(1);
    let input=args.next().ok_or_else(||anyhow::anyhow!("INPUT_SAVE OUTPUT_JSON"))?;
    let output=args.next().ok_or_else(||anyhow::anyhow!("missing output"))?;
    let s=try_decode_state_chunk_v1(&std::fs::read(input)?)?.ok_or_else(||anyhow::anyhow!("no state"))?;
    let effects=s.motion.effects.as_ref().map(|e| serde_json::json!({
        "version":e.version,"sprites":e.sprites,"configured_lips":e.lips.configured_count(),
        "snow":e.snow.slots.iter().enumerate().map(|(i,slot)|serde_json::json!({
            "slot":i,"enabled":slot.settings.enabled,"texture":slot.settings.texture_id,
            "count":slot.settings.flake_count,"sample":slot.flakes.iter().take(3).collect::<Vec<_>>()
        })).collect::<Vec<_>>(),
        "mask_frame":e.mask_frame.as_ref().map(|f|serde_json::json!({"width":f.width,"height":f.height,"bytes":f.rgba.len()}))
    }));
    let texts=s.motion.text_manager.items.iter().enumerate().filter(|(_,t)|t.loaded && !t.content_text.is_empty())
        .map(|(id,t)|serde_json::json!({"slot":id,"chars":t.content_text.chars().count(),"visible_cols":t.visible_chars,"total_cols":t.total_chars})).collect::<Vec<_>>();
    let report=serde_json::json!({"effects":effects,"texts":texts,"dissolve_type":s.motion.dissolve1.dissolve_type,
        "dissolve_elapsed":s.motion.dissolve1.dissolve_elapsed_ms,"dissolve_duration":s.motion.dissolve1.dissolve_duration_ms});
    std::fs::write(output,serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}

//! Local metadata only: no dialogue, textures, thumbnails, or resource payloads.
use rfvp::subsystem::save_state::try_decode_state_chunk_v1;
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let input = args.next().ok_or_else(||anyhow::anyhow!("INPUT_SAVE OUTPUT_JSON"))?;
    let output = args.next().ok_or_else(||anyhow::anyhow!("missing output path"))?;
    let state = try_decode_state_chunk_v1(&std::fs::read(input)?)?.ok_or_else(||anyhow::anyhow!("no state"))?;
    let texts = state.motion.text_manager.items.iter().enumerate()
        .filter(|(_,t)|t.loaded && !t.content_text.is_empty())
        .map(|(id,t)|serde_json::json!({"slot":id,"chars":t.content_text.chars().count(),"visible_cols":t.visible_chars,"total_cols":t.total_chars}))
        .collect::<Vec<_>>();
    let report = serde_json::json!({"texts":texts,"alpha_motions":state.motion.alpha_motions,"timed_motions":state.motion.timed_motions});
    std::fs::write(output,serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}

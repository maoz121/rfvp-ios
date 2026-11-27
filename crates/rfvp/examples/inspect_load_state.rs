//! Local, read-only metadata probe for a save-state repaint investigation.
use rfvp::subsystem::save_state::try_decode_state_chunk_v1;
fn main()->anyhow::Result<()> {
 let mut a=std::env::args_os().skip(1);
 let input=a.next().ok_or_else(||anyhow::anyhow!("INPUT_SAVE OUTPUT_JSON"))?;
 let output=a.next().ok_or_else(||anyhow::anyhow!("missing output"))?;
 let s=try_decode_state_chunk_v1(&std::fs::read(input)?)?.ok_or_else(||anyhow::anyhow!("no state"))?;
 let texts=s.motion.text_manager.items.iter().enumerate().filter(|(_,t)|t.loaded&&!t.content_text.is_empty()).map(|(id,t)|serde_json::json!({"slot":id,"chars":t.content_text.chars().count(),"total_cols":t.total_chars,"visible_cols":t.visible_chars,"elapsed":t.elapsed,"loaded":t.loaded,"suspended":t.is_suspended,"speed":t.speed,"wait_ms":t.pending_wait_ms,"special_wait":t.pending_special_wait,"dirty":t.dirty,"pixel_bytes":t.pixel_buffer.len(),"color":t.color1})).collect::<Vec<_>>();
 let prims=s.motion.prim_manager.prims.iter().enumerate().filter(|(_,p)|p.draw_flag||p.text_index>=0).map(|(i,p)|serde_json::json!({"id":s.motion.prim_manager.ids.get(i).copied().unwrap_or(i as u16),"type":p.typ,"draw":p.draw_flag,"alpha":p.alpha,"parent":p.parent,"text":p.text_index,"texture":p.texture_id,"attr":p.attr})).collect::<Vec<_>>();
 let vm=s.vm.contexts.iter().filter(|c|c.state_bits!=0).map(|c|serde_json::json!({"thread":c.id,"pc":format!("0x{:X}",c.cursor),"state":c.state_bits,"return":c.return_value,"wait":c.wait_ms,"sleep":c.sleep_ms,"break":c.should_break,"stack_depth":c.cur_stack_pos})).collect::<Vec<_>>();
 let report=serde_json::json!({"texts":texts,"prims":prims,"alpha_motions":s.motion.alpha_motions,"threads":vm,"dissolve1":s.motion.dissolve1,"dissolve2":s.motion.dissolve2});
 std::fs::write(output,serde_json::to_vec_pretty(&report)?)?;Ok(())
}

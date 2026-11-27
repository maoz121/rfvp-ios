//! Local metadata only: script positions and effect flags, never dialogue or image buffers.
use anyhow::Result;
use rfvp::subsystem::save_state::try_decode_state_chunk_v1;
use rfvp::script::Variant;

fn main() -> Result<()> {
    let mut args=std::env::args_os().skip(1);
    let input=args.next().ok_or_else(||anyhow::anyhow!("INPUT_SAVE OUTPUT_JSON"))?;
    let output=args.next().ok_or_else(||anyhow::anyhow!("missing output"))?;
    let s=try_decode_state_chunk_v1(&std::fs::read(input)?)?.ok_or_else(||anyhow::anyhow!("missing state"))?;
    let threads=s.vm.contexts.iter().filter(|c|c.state_bits!=0).map(|c| {
        let frames=c.stack.iter().take(c.cur_stack_base+c.cur_stack_pos).filter(|v|v.is_saved_stack_info())
            .filter_map(|v|serde_json::to_value(v).ok()).collect::<Vec<_>>();
        serde_json::json!({"id":c.id,"cursor":c.cursor,"start":c.start_addr,"state":c.state_bits,"frames":frames})
    }).collect::<Vec<_>>();
    let effects=s.motion.effects.as_ref().map(|e| {
        let bytes=serde_json::to_vec(&e.snow).expect("serializable snow metadata");
        let hash=bytes.iter().fold(0xcbf29ce484222325u64,|h,b|(h^u64::from(*b)).wrapping_mul(0x100000001b3));
        serde_json::json!({"snow_snapshot_fnv64":format!("{hash:016x}"),
        "snow":e.snow.slots.iter().map(|x|serde_json::json!({"enabled":x.settings.enabled,"count":x.settings.flake_count,"texture":x.settings.texture_id,"particles":x.flakes.len(),"order":x.order.len(),"sample":x.flakes.iter().take(3).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "mask_frame":e.mask_frame.as_ref().map(|f|serde_json::json!({"width":f.width,"height":f.height}))})
    });
    let snow_prims=s.motion.prim_manager.prims.iter().enumerate().filter(|(_,p)|p.typ==7).map(|(i,p)|serde_json::json!({"id":s.motion.prim_manager.ids.get(i).copied().unwrap_or(i as u16),"draw":p.draw_flag,"alpha":p.alpha,"parent":p.parent,"snow_slot":p.texture_id})).collect::<Vec<_>>();
    let dissolve=serde_json::json!({"type":s.motion.dissolve1.dissolve_type,"elapsed_ms":s.motion.dissolve1.dissolve_elapsed_ms,"duration_ms":s.motion.dissolve1.dissolve_duration_ms});
    // Only numeric/boolean control slots identified by static HCB analysis. Never dump text.
    let control_globals=[23usize,56,95,103,116,118,1268,1269,1270,1274,1278].iter().map(|&id| {
        let value=match s.globals_non_volatile.get(id) {
            Some(Variant::Int(n))=>serde_json::json!({"Int":n}),
            Some(Variant::Nil)=>serde_json::json!("Nil"),
            Some(Variant::True)=>serde_json::json!("True"),
            Some(_)=>serde_json::json!({"redacted":true}),
            None=>serde_json::Value::Null,
        };
        serde_json::json!({"id":id,"value":value})
    }).collect::<Vec<_>>();
    std::fs::write(output,serde_json::to_vec_pretty(&serde_json::json!({"threads":threads,"effects":effects,"snow_prims":snow_prims,"dissolve":dissolve,"control_globals":control_globals}))?)?;
    Ok(())
}

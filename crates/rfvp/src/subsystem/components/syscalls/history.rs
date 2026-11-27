#[cfg(feature = "no_std")]
use alloc::borrow::ToOwned;
#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use anyhow::Result;

use crate::script::Variant;
use crate::subsystem::resources::history_manager::HistoryFunction;
use crate::subsystem::world::GameData;

use super::Syscaller;

pub fn history_set(game_data: &mut GameData, fnid: &Variant, value: &Variant) -> Result<Variant> {
    apply_history_set(&mut game_data.history_manager, fnid, value)
}

fn apply_history_set(history: &mut crate::subsystem::resources::history_manager::HistoryManager, fnid: &Variant, value: &Variant) -> Result<Variant> {
    if fnid.is_nil() {
        history.push();
        return Ok(Variant::Nil);
    }

    let id = match fnid.as_int() {
        Some(id) => id,
        None => {
            log::error!("history_set: unexpected fnid: {:?}", fnid);
            return Ok(Variant::Nil);
        }
    };

    match id.try_into() {
        Ok(HistoryFunction::Name) => match value.as_string() {
            Some(value) => {
                history.set_name(value.to_owned());
            }
            _ if value.is_nil() => {}, // native string resolver returns null: preserve the field
            _ => {
                log::error!("history_set: unexpected value for set_name : {:?}", value);
            }
        },
        Ok(HistoryFunction::Content) => match value.as_string() {
            Some(value) => {
                history.set_content(value.to_owned());
            }
            _ if value.is_nil() => {},
            _ => {
                log::error!(
                    "history_set: unexpected value for set_content : {:?}",
                    value
                );
            }
        },
        Ok(HistoryFunction::Voice) => match value.as_int() {
            Some(value) if value >= 0 => {
                history.set_voice(value);
            }
            Some(_) => {}
            _ if value.is_nil() => {}, // native accepts only nonnegative Int for voice
            _ => {
                log::error!("history_set: unexpected value for set_voice : {:?}", value);
            }
        },
        _ => {
            log::error!("history_set: unexpected fnid value: {:?}", id);
        }
    };

    Ok(Variant::Nil)
}

pub fn history_get(game_data: &mut GameData, kind: &Variant, idx: &Variant) -> Result<Variant> {
    apply_history_get(&mut game_data.history_manager, kind, idx)
}

fn apply_history_get(history: &mut crate::subsystem::resources::history_manager::HistoryManager, kind: &Variant, idx: &Variant) -> Result<Variant> {
    // Original engine behavior (HistoryGet):
    // - If arg0 is nil, return the current history count as an int.
    // - Otherwise, arg0 is kind (0=name, 1=content, 2=voice), arg1 is index (0=most recent).
    if kind.is_nil() {
        return Ok(Variant::Int(history.len() as i32));
    }

    let kind = match kind.as_int() {
        Some(v) => v,
        None => {
            log::error!("history_get: unexpected kind: {:?}", kind);
            return Ok(Variant::Nil);
        }
    };

    let idx = match idx.as_int() {
        Some(v) => v,
        None => {
            log::error!("history_get: unexpected idx: {:?}", idx);
            return Ok(Variant::Nil);
        }
    };

    if idx < 0 || idx as usize >= history.len() {
        return Ok(Variant::Nil);
    }

    let value = match kind.try_into() {
        // Native 0x43a518..0x43a5a4 allocates a String even for a null field;
        // returning Nil here makes the script treat narration as an unknown speaker.
        Ok(HistoryFunction::Name) => Variant::String(history.get_name(idx as u32).unwrap_or_default()),
        Ok(HistoryFunction::Content) => Variant::String(history.get_content(idx as u32).unwrap_or_default()),
        Ok(HistoryFunction::Voice) => match history.get_voice(idx as u32) {
            Some(i) => Variant::Int(i),
            None => Variant::Nil,
        },
        _ => {
            log::error!("history_get: unexpected kind value: {:?}", kind);
            Variant::Nil
        }
    };

    Ok(value)
}

///
/// Retrieves a value from the history manager.
/// Arguments:
/// Arg1: kind (int or nil) - 0=name, 1=content, 2=voice. If nil, returns the history count.
/// Arg2: idx (int) - 0 means the most recent entry, 1 the one before that, etc.
///
pub struct HistoryGet;
impl Syscaller for HistoryGet {
    fn call(&self, game_data: &mut GameData, args: &[Variant]) -> Result<Variant> {
        history_get(
            game_data,
            super::get_var!(args, 0),
            super::get_var!(args, 1),
        )
    }
}

unsafe impl Send for HistoryGet {}
unsafe impl Sync for HistoryGet {}

///
/// Sets a certain value in the history manager.
/// Arguments:
/// Arg1: fnid (int or nil) - The kind of value to set.
/// Arg2: The value
///
pub struct HistorySet;
impl Syscaller for HistorySet {
    fn call(&self, game_data: &mut GameData, args: &[Variant]) -> Result<Variant> {
        history_set(
            game_data,
            super::get_var!(args, 0),
            super::get_var!(args, 1),
        )
    }
}

unsafe impl Send for HistorySet {}
unsafe impl Sync for HistorySet {}

#[cfg(all(test, not(feature = "no_std")))]
mod history_validation {
    use super::*;
    use crate::subsystem::resources::history_manager::HistoryManager;
    fn set(h: &mut HistoryManager, kind: i32, value: Variant) { apply_history_set(h,&Variant::Int(kind),&value).unwrap(); }
    fn push(h: &mut HistoryManager) { apply_history_set(h,&Variant::Nil,&Variant::Nil).unwrap(); }
    #[test]
    fn new_entry_is_immediately_readable_at_index_zero() {
        let mut h=HistoryManager::default();push(&mut h);
        set(&mut h,0,Variant::String("speaker".into()));set(&mut h,1,Variant::String("line".into()));set(&mut h,2,Variant::Int(70));
        assert_eq!(h.len(),2);assert_eq!(h.get_name(0).as_deref(),Some("speaker"));
        assert_eq!(h.get_content(0).as_deref(),Some("line"));assert_eq!(h.get_voice(0),Some(70));
    }
    #[test]
    fn newest_entry_does_not_reuse_previous_name_or_voice() {
        let mut h=HistoryManager::default();push(&mut h);
        set(&mut h,0,Variant::String("speaker".into()));set(&mut h,1,Variant::String("first".into()));set(&mut h,2,Variant::Int(70));
        push(&mut h);set(&mut h,1,Variant::String("narration".into()));
        assert_eq!(h.get_content(0).as_deref(),Some("narration"));assert_eq!(h.get_name(0),None);assert_eq!(h.get_voice(0),None);
        assert_eq!(h.get_content(1).as_deref(),Some("first"));assert_eq!(h.get_voice(1),Some(70));
    }
    #[test]
    fn capacity_matches_native_one_hundred_entry_ring() {
        let mut h=HistoryManager::default();
        for i in 0..105 { push(&mut h);set(&mut h,1,Variant::String(format!("own line {i}")));set(&mut h,2,Variant::Int(i)); }
        assert_eq!(h.len(),100);assert_eq!(h.get_voice(0),Some(104));assert_eq!(h.get_voice(99),Some(5));assert_eq!(h.get_voice(100),None);
    }
    #[test]
    fn nil_values_and_negative_voice_preserve_current_entry() {
        let mut h=HistoryManager::default();push(&mut h);set(&mut h,0,Variant::String("speaker".into()));set(&mut h,2,Variant::Int(7));
        for kind in 0..3 {set(&mut h,kind,Variant::Nil);}set(&mut h,2,Variant::Int(-1));
        assert_eq!(h.get_name(0).as_deref(),Some("speaker"));assert_eq!(h.get_voice(0),Some(7));
    }
    #[test]
    fn initial_slot_retains_first_line_when_next_entry_begins() {
        let mut h=HistoryManager::default();set(&mut h,1,Variant::String("first".into()));
        assert_eq!(h.len(),1);assert_eq!(h.get_content(0).as_deref(),Some("first"));push(&mut h);
        set(&mut h,1,Variant::String("second".into()));
        assert_eq!(h.len(),2);assert_eq!(h.get_content(0).as_deref(),Some("second"));assert_eq!(h.get_content(1).as_deref(),Some("first"));
    }
    #[test]
    fn blank_entries_and_invalid_kind_do_not_corrupt_history() {
        let mut h=HistoryManager::default();push(&mut h);push(&mut h);set(&mut h,3,Variant::String("ignored".into()));
        assert_eq!(h.len(),3);assert_eq!(h.get_content(0),None);assert_eq!(h.get_content(1),None);
    }
    #[test]
    fn valid_blank_name_and_content_are_strings_but_missing_voice_is_nil() {
        let mut h=HistoryManager::default();
        for kind in [0,1] {
            let result=apply_history_get(&mut h,&Variant::Int(kind),&Variant::Int(0)).unwrap();
            assert_eq!(result.as_string().map(|s|s.as_str()),Some(""));
        }
        assert!(apply_history_get(&mut h,&Variant::Int(2),&Variant::Int(0)).unwrap().is_nil());
        assert_eq!(apply_history_get(&mut h,&Variant::Nil,&Variant::Nil).unwrap().as_int(),Some(1));
    }
    #[test]
    fn out_of_range_history_indices_return_nil() {
        let mut h=HistoryManager::default();
        for idx in [-1,1,i32::MAX] {
            for kind in [0,1,2] {assert!(apply_history_get(&mut h,&Variant::Int(kind),&Variant::Int(idx)).unwrap().is_nil());}
        }
    }
}

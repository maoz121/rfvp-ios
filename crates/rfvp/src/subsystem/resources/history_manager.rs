#[cfg(feature = "no_std")]
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use serde::{Deserialize, Serialize};

const MAX_HISTORY_ENTRIES: usize = 100;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct HistoryEntry {
    /// character name - 0
    pub name: Option<String>,
    /// main text - 1
    pub content: Option<String>,
    /// voice id - 2
    pub voice_id: Option<i32>,
}

pub enum HistoryFunction {
    /// for name
    Name = 0,
    /// for text content
    Content = 1,
    /// for voice
    Voice = 2,
    // Nil allocates a new current entry, rather than committing a pending entry.
}

impl TryFrom<i32> for HistoryFunction {
    type Error = ();

    fn try_from(v: i32) -> core::result::Result<Self, Self::Error> {
        match v {
            x if x == HistoryFunction::Name as i32 => Ok(HistoryFunction::Name),
            x if x == HistoryFunction::Content as i32 => Ok(HistoryFunction::Content),
            x if x == HistoryFunction::Voice as i32 => Ok(HistoryFunction::Voice),
            _ => Err(()),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HistoryManager {
    histories: Vec<HistoryEntry>,
    // Retained for the existing serialized struct layout; normal writes use histories[0].
    current: HistoryEntry,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub(crate) struct HistorySnapshotV1 {
    entries: Vec<HistoryEntry>,
}

impl HistorySnapshotV1 {
    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (1..=MAX_HISTORY_ENTRIES).contains(&self.entries.len()),
            "invalid history entry count: {}",
            self.entries.len()
        );
        Ok(())
    }
}

impl Default for HistoryManager {
    fn default() -> Self {
        // Sakura.exe constructor 0x442be0 starts with count=1, current index=0.
        // The first line is written without an earlier HistorySet(Nil).
        Self {
            histories: vec![HistoryEntry::default()],
            current: HistoryEntry::default(),
        }
    }
}

impl HistoryManager {
    pub(crate) fn capture_snapshot_v1(&self) -> HistorySnapshotV1 {
        HistorySnapshotV1 {
            entries: self.histories.clone(),
        }
    }

    pub(crate) fn restore_snapshot_v1(&mut self, snapshot: Option<&HistorySnapshotV1>) {
        *self = match snapshot {
            Some(snapshot) => Self {
                histories: snapshot.entries.clone(),
                current: HistoryEntry::default(),
            },
            // Older RFVP saves have no history. A fresh list prevents later
            // dialogue from leaking into a previously saved point.
            None => Self::default(),
        };
    }

    fn current_mut(&mut self) -> &mut HistoryEntry {
        self.histories.first_mut().unwrap_or(&mut self.current)
    }

    pub fn set_name(&mut self, name: String) {
        self.current_mut().name = Some(name);
    }

    pub fn set_content(&mut self, content: String) {
        self.current_mut().content = Some(content);
    }

    pub fn set_voice(&mut self, voice_id: i32) {
        self.current_mut().voice_id = Some(voice_id);
    }

    pub fn push(&mut self) {
        // Sakura.exe 0x43a5e0 allocates/clears the new counted slot first;
        // getters 0x438090/0x4380c0/0x4380f0 immediately read that current slot.
        self.histories.insert(0, HistoryEntry::default());
        self.histories.truncate(MAX_HISTORY_ENTRIES);
        self.current = Default::default();
    }

    pub fn len(&self) -> usize {
        self.histories.len()
    }

    pub fn get_name(&mut self, id: u32) -> Option<String> {
        self.histories.get(id as usize).and_then(|h| h.name.clone())
    }

    pub fn get_content(&mut self, id: u32) -> Option<String> {
        self.histories
            .get(id as usize)
            .and_then(|h| h.content.clone())
    }

    pub fn get_voice(&mut self, id: u32) -> Option<i32> {
        self.histories.get(id as usize).and_then(|h| h.voice_id)
    }
}

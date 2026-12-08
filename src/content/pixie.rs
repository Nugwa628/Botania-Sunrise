//! The Pixie entity and spawn queue (docs/slices/s8.md §4; lane s8-pixie).
use std::sync::{Mutex, PoisonError};

use mod_api::{EntityRef, LevelRef, LevelTickPostEvent, ServerHost};

use crate::module::BotaniaModule;

pub const ID: &str = "botania:pixie";

/// Parameters for spawning a pixie (`s8.md` §4.3).
#[derive(Clone, Debug, PartialEq)]
pub struct PixieSpawn {
    pub at: [f64; 3],
    pub target: Option<EntityRef>,
    pub summoner: Option<u128>,
    pub damage: f32,
    pub effect: Option<(String, i32, i32)>,
}

static QUEUE: Mutex<Vec<(LevelRef, PixieSpawn)>> = Mutex::new(Vec::new());

/// Spawn a pixie immediately in `level`; stubbed until `s8-pixie`.
pub fn spawn(host: &mut dyn ServerHost, level: LevelRef, spawn: PixieSpawn) -> Option<EntityRef> {
    let _ = (host, level, spawn);
    None
}

/// Enqueue a pixie spawn from hooks whose host cannot spawn entities; drained in `level_tick_post`.
pub fn queue(spawn: PixieSpawn, level: LevelRef) {
    QUEUE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((level, spawn));
}

fn drain_for(level: LevelRef) -> Vec<PixieSpawn> {
    let mut guard = QUEUE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut ready = Vec::new();
    let mut i = 0;
    while i < guard.len() {
        if guard[i].0 == level {
            ready.push(guard.remove(i).1);
        } else {
            i += 1;
        }
    }
    ready
}

pub struct PixieModule;

impl BotaniaModule for PixieModule {
    fn level_tick_post(&self, host: &mut dyn ServerHost, event: &mut LevelTickPostEvent) {
        for item in drain_for(event.level) {
            let _ = spawn(host, event.level, item);
        }
    }
}

//! Terra Blade burst firing, C2S swing payload and burst hit callback (docs/slices/s10.md §1.2, §7.1; lane s10-terra-sword).
use std::sync::Arc;

use mod_api::{
    EntityRef, IPayloadContext, IPayloadHandler, LevelRef, PayloadBytes, PayloadHandleError,
    PayloadId, Registrar, RegistrationContext, ServerHost,
};

use crate::content::burst::BurstState;
use crate::module::BotaniaModule;

pub const ID: &str = "botania:terra_sword";
pub const SWING_PAYLOAD: &str = "botania:terra_blade_swing";

/// Called each tick by [`crate::content::burst`] when the burst's lens stack is `botania:terra_sword`.
pub fn update_burst(
    host: &mut dyn ServerHost,
    level: LevelRef,
    burst: EntityRef,
    state: &mut BurstState,
) -> bool {
    let _ = (host, level, burst, state);
    false
}

struct SwingHandler;

impl IPayloadHandler for SwingHandler {
    fn handle(
        &self,
        _payload: PayloadBytes,
        _context: &mut dyn IPayloadContext,
    ) -> Result<(), PayloadHandleError> {
        Ok(())
    }
}

pub struct SwordModule;

impl BotaniaModule for SwordModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.payload_handlers()
            .registrar("1")
            .play_to_server(PayloadId(SWING_PAYLOAD.to_owned()), Arc::new(SwingHandler));
    }
}

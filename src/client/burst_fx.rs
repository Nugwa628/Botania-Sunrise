//! The burst's renderer: upstream's `NoopRenderer`. The trail is the server's (`content::particles::send_trail`).
use std::sync::Arc;

use mod_api::{
    BlockEntityDrawContext, EntityRenderState, EntityRenderer, RegisterEntityRenderersEvent,
    RegistrationContext,
};

use crate::content::burst;
use crate::module::BotaniaModule;

struct NoopRenderer;

impl EntityRenderer for NoopRenderer {
    fn submit(
        &self,
        _: &EntityRenderState,
        _: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        Ok(())
    }
}

pub struct BurstFxModule;

impl BotaniaModule for BurstFxModule {
    fn register_entity_renderers(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        event
            .renderers
            .register(burst::KIND.to_owned(), Arc::new(NoopRenderer));
    }
}

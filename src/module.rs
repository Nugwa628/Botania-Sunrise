//! One part of the mod (a block, the commands, ...); the root's `impl Hooks` forwards each hook here to every module.
use mod_api::{
    ClientHost, ClientReloadHost, ClientResourcesReloadedEvent, ClientSetupContext,
    ClientSetupEvent, ClientTickPostEvent, Flow, HostSide, RegisterBlockTintSourcesEvent,
    RegisterCommandsEvent, RegisterEntityRenderersEvent, RegisterGuiLayersEvent,
    RegisterParticleProvidersEvent, Registrar, RegistrationContext, RenderGuiPostEvent,
    RightClickBlockEvent, ServerHost, StandaloneModelsEvent,
};

use crate::mana::ManaBlock;

pub trait BotaniaModule: Sync {
    /// The block this module adds to the mana lookup ([`crate::mana::block_at`]), if any.
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        None
    }

    /// `Hooks::register`: blocks, block entity types, Parts, particle types.
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        let _ = (r, cx);
    }

    /// `Hooks::register_commands`.
    fn register_commands(&self, host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::right_click_block`: the first module that answers `Flow::Cancel` ends the click.
    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::register_entity_renderers` (client).
    fn register_entity_renderers(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::register_particle_providers` (client).
    fn register_particle_providers(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterParticleProvidersEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::register_block_tint_sources` (client).
    fn register_block_tint_sources(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterBlockTintSourcesEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::register_gui_layers` (client).
    fn register_gui_layers(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterGuiLayersEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::render_gui_post` (client).
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::standalone_models` (client).
    fn standalone_models(&self, cx: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        let _ = (cx, event);
    }

    /// `Hooks::client_setup` (client, once per game process).
    fn client_setup(&self, cx: &mut dyn ClientSetupContext, event: &mut ClientSetupEvent) {
        let _ = (cx, event);
    }

    /// `Hooks::client_resources_reloaded` (client, every reload after the first load).
    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        event: &mut ClientResourcesReloadedEvent,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::client_tick_post` (client).
    fn client_tick_post(&self, host: &mut dyn ClientHost, event: &mut ClientTickPostEvent) {
        let _ = (host, event);
    }
}

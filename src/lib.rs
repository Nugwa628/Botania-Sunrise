//! Botania for Sunrise: slice 1, the mana loop (endoflame -> mana spreader -> mana pool).
//!
//! A port of AdLf0208's Horizon port (github.com/AdLf0208/botania, 0e2c4b6) of Botania 1.20.1-456 by Vazkii
//! (Botania License). This project is an alteration of Botania, not Botania itself. See NOTICE.
//!
//! Each block lives in its own [`content`] module (its saved compound, readout, block entity Parts);
//! [`mana`] holds the mana traits and the block lookup, [`commands`] the `/botania` harness surface,
//! and [`runtime`] the upstream numbers. This root keeps the one `impl Hooks`, forwarding each hook
//! to every [`BotaniaModule`].
pub mod client;
pub mod commands;
pub mod content;
pub mod mana;
pub mod module;
pub mod recipes;
pub mod runtime;
pub mod state;

use mod_api::{
    self, ClientHost, ClientReloadHost, ClientResourcesReloadedEvent, ClientSetupContext,
    ClientSetupEvent, ClientTickPostEvent, Flow, Hooks, HostSide, RegisterBlockTintSourcesEvent,
    RegisterCommandsEvent, RegisterEntityRenderersEvent, RegisterGuiLayersEvent,
    RegisterParticleProvidersEvent, Registrar, RegistrationContext, ReloadContext,
    RenderGuiPostEvent, RightClickBlockEvent, ServerHost, StandaloneModelsEvent, TagsUpdatedEvent,
};
use module::BotaniaModule;

const MODULES: &[&[&dyn BotaniaModule]] = &[
    &[&commands::Commands],
    content::MODULES,
    client::MODULES,
    recipes::MODULES,
];

fn modules() -> impl Iterator<Item = &'static dyn BotaniaModule> {
    MODULES.iter().flat_map(|list| list.iter().copied())
}

/// A second borrow of the hook's host, for the next module.
fn reborrow<'a>(host: &'a mut HostSide<'_>) -> HostSide<'a> {
    match host {
        HostSide::Server(host) => HostSide::Server(&mut **host),
        HostSide::Client(host) => HostSide::Client(&mut **host),
    }
}

#[derive(Default)]
struct Botania;

#[mod_api::sunrise_mod]
impl Hooks for Botania {
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        modules().for_each(|module| module.register(r, cx));
    }

    fn register_commands(&self, host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        modules().for_each(|module| module.register_commands(host, event));
    }

    fn tags_updated(&self, cx: &dyn ReloadContext, event: &mut TagsUpdatedEvent) {
        modules().for_each(|module| module.tags_updated(cx, event));
    }

    fn right_click_block(
        &self,
        mut host: HostSide<'_>,
        event: &mut RightClickBlockEvent<'_>,
    ) -> Flow {
        for module in modules() {
            if let Flow::Cancel = module.right_click_block(reborrow(&mut host), event) {
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    fn register_entity_renderers(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        modules().for_each(|module| module.register_entity_renderers(cx, event));
    }

    fn register_particle_providers(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterParticleProvidersEvent<'_>,
    ) {
        modules().for_each(|module| module.register_particle_providers(cx, event));
    }

    fn register_block_tint_sources(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterBlockTintSourcesEvent<'_>,
    ) {
        modules().for_each(|module| module.register_block_tint_sources(cx, event));
    }

    fn register_gui_layers(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterGuiLayersEvent<'_>,
    ) {
        modules().for_each(|module| module.register_gui_layers(cx, event));
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        modules().for_each(|module| module.render_gui_post(host, event));
    }

    fn standalone_models(&self, cx: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        modules().for_each(|module| module.standalone_models(cx, event));
    }

    fn client_setup(&self, cx: &mut dyn ClientSetupContext, event: &mut ClientSetupEvent) {
        modules().for_each(|module| module.client_setup(cx, event));
    }

    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        event: &mut ClientResourcesReloadedEvent,
    ) {
        modules().for_each(|module| module.client_resources_reloaded(cx, event));
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, event: &mut ClientTickPostEvent) {
        modules().for_each(|module| module.client_tick_post(host, event));
    }
}

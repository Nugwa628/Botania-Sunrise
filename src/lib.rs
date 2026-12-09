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
pub mod mana_item;
pub mod module;
pub mod recipes;
pub mod runtime;
pub mod state;

use mod_api::{
    self, AddClientReloadListenersEvent, AttackEntityEvent, BlockDropsEvent, BreakBlockEvent,
    CanPlayerSleepEvent, ClientHost, ClientReloadHost, ClientReloadListenerContext,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, ClientTickPostEvent,
    ComponentTypesEvent, CreateSkullModelsEvent, CriticalHitEvent, CustomizeBossEventProgressEvent,
    DataLoadContext, EnderEntityTeleportEvent, EntityInteractEvent, EntityJoinLevelEvent,
    EntityTickPostEvent, FinalizeSpawnEvent, Flow, HitHost, Hooks, Host, HostSide,
    InteractionResult, ItemModelPropertyEvent, LeftClickEmptyEvent, LevelHost, LevelTickPostEvent,
    LivingDamagePostEvent, LivingDeathEvent, LivingDropsEvent, LivingEntityUseItemFinishEvent,
    LivingHealEvent, LivingIncomingDamageEvent, LoopContext, LootDropsEvent, LootTableLoadEvent,
    MobDespawnEvent, MusicEvent, PlaySoundEvent, PlayerStartTrackingEvent, PlayerStopTrackingEvent,
    PlayerToggleFlightEvent, RegisterBlockTintSourcesEvent, RegisterClientItemExtensionsEvent,
    RegisterClientTooltipComponentFactoriesEvent, RegisterCommandsEvent, RegisterEntityLayersEvent,
    RegisterEntityRenderersEvent, RegisterGuiLayersEvent, RegisterItemTintSourcesEvent,
    RegisterParticleProvidersEvent, RegisterRangeSelectItemModelPropertyEvent, Registrar,
    RegistrationContext, ReloadContext, RenderGuiPostEvent, RightClickBlockEvent,
    ScreenClosingEvent, ScreenInitPostEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseScrolledPreEvent, ScreenRenderPostEvent,
    ServerHost, StandaloneModelsEvent, TagsUpdatedEvent, VanillaGameEventEvent,
};
use module::BotaniaModule;

const MODULES: &[&[&dyn BotaniaModule]] = &[
    &[&commands::Commands],
    content::MODULES,
    client::MODULES,
    recipes::MODULES,
];

pub(crate) fn modules() -> impl Iterator<Item = &'static dyn BotaniaModule> {
    MODULES.iter().flat_map(|list| list.iter().copied())
}

/// Ask each module in turn; the first that answers `Flow::Cancel` ends the hook.
fn first_cancel(mut ask: impl FnMut(&'static dyn BotaniaModule) -> Flow) -> Flow {
    if modules().any(|module| matches!(ask(module), Flow::Cancel)) {
        Flow::Cancel
    } else {
        Flow::Continue
    }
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
        first_cancel(|module| module.right_click_block(reborrow(&mut host), event))
    }

    fn entity_interact(
        &self,
        mut host: HostSide<'_>,
        event: &mut EntityInteractEvent<'_>,
    ) -> Option<InteractionResult> {
        modules().find_map(|module| module.entity_interact(reborrow(&mut host), event))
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

    fn component_types(&self, cx: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        modules().for_each(|module| module.component_types(cx, event));
    }

    fn register_item_tint_sources(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterItemTintSourcesEvent<'_>,
    ) {
        modules().for_each(|module| module.register_item_tint_sources(cx, event));
    }

    fn item_model_property(&self, host: &dyn ClientHost, event: &mut ItemModelPropertyEvent<'_>) {
        modules().for_each(|module| module.item_model_property(host, event));
    }

    fn register_range_select_item_model_property(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>,
    ) {
        content::bottle::register_range_select_item_model_property(cx, event);
    }

    fn add_client_reload_listeners(
        &self,
        cx: &dyn ClientReloadListenerContext,
        event: &mut AddClientReloadListenersEvent<'_>,
    ) {
        modules().for_each(|module| module.add_client_reload_listeners(cx, event));
    }

    fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
        modules().for_each(|module| module.screen_init_post(host, event));
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        modules().for_each(|module| module.screen_render_post(host, event));
    }

    fn screen_closing(&self, host: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        modules().for_each(|module| module.screen_closing(host, event));
    }

    fn screen_key_pressed_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        first_cancel(|module| module.screen_key_pressed_pre(&mut *host, event))
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        first_cancel(|module| module.screen_mouse_button_pressed_pre(&mut *host, event))
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        first_cancel(|module| module.screen_mouse_scrolled_pre(&mut *host, event))
    }

    fn register_client_item_extensions(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterClientItemExtensionsEvent<'_>,
    ) {
        modules().for_each(|module| module.register_client_item_extensions(cx, event));
    }

    fn register_client_tooltip_component_factories(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterClientTooltipComponentFactoriesEvent<'_>,
    ) {
        modules().for_each(|module| module.register_client_tooltip_component_factories(cx, event));
    }

    fn register_entity_layers(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterEntityLayersEvent<'_>,
    ) {
        modules().for_each(|module| module.register_entity_layers(cx, event));
    }

    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.block_drops(level, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn loot_table_load(&self, cx: &dyn DataLoadContext, event: &mut LootTableLoadEvent<'_>) {
        modules().for_each(|module| module.loot_table_load(cx, event));
    }

    fn living_entity_use_item_finish(
        &self,
        mut host: HostSide<'_>,
        event: &mut LivingEntityUseItemFinishEvent<'_>,
    ) {
        let before = event.result.clone();
        for module in modules() {
            module.living_entity_use_item_finish(reborrow(&mut host), event);
            if *event.result != before {
                break;
            }
        }
    }

    fn living_heal(&self, context: &dyn LoopContext, event: &mut LivingHealEvent<'_>) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.living_heal(context, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn create_skull_models(
        &self,
        cx: &RegistrationContext,
        event: &mut CreateSkullModelsEvent<'_>,
    ) {
        modules().for_each(|module| module.create_skull_models(cx, event));
    }

    fn living_damage_post(&self, level: &mut dyn HitHost, event: &mut LivingDamagePostEvent<'_>) {
        modules().for_each(|module| module.living_damage_post(level, event));
    }

    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.living_drops(host, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn level_tick_post(&self, host: HostSide<'_>, event: &mut LevelTickPostEvent) {
        if let HostSide::Server(host) = host {
            modules().for_each(|module| module.level_tick_post(host, event));
        }
    }

    fn loot_drops(&self, host: &mut dyn ServerHost, event: &mut LootDropsEvent<'_, '_>) {
        modules().for_each(|module| module.loot_drops(host, event));
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.break_block(host, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn finalize_spawn(&self, host: &dyn Host, event: &mut FinalizeSpawnEvent<'_>) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.finalize_spawn(host, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn entity_join_level(
        &self,
        host: &mut dyn ServerHost,
        event: &mut EntityJoinLevelEvent<'_>,
    ) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.entity_join_level(host, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn ender_entity_teleport(
        &self,
        context: &dyn LoopContext,
        event: &mut EnderEntityTeleportEvent<'_>,
    ) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.ender_entity_teleport(context, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn vanilla_game_event(
        &self,
        host: &mut dyn ServerHost,
        event: &mut VanillaGameEventEvent<'_>,
    ) -> Flow {
        first_cancel(|module| module.vanilla_game_event(host, event))
    }

    fn mob_despawn(&self, host: &dyn Host, event: &mut MobDespawnEvent<'_>) {
        modules().for_each(|module| module.mob_despawn(host, event));
    }

    fn play_sound(&self, host: &mut dyn ClientHost, event: &mut PlaySoundEvent<'_>) {
        modules().for_each(|module| module.play_sound(host, event));
    }

    fn attack_entity(&self, host: &mut dyn ServerHost, event: &mut AttackEntityEvent<'_>) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.attack_entity(host, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn critical_hit(&self, mut host: HostSide<'_>, event: &mut CriticalHitEvent<'_>) {
        for module in modules() {
            module.critical_hit(reborrow(&mut host), event);
        }
    }

    fn living_incoming_damage(
        &self,
        level: &mut dyn HitHost,
        event: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.living_incoming_damage(level, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn entity_tick_post(&self, mut host: HostSide<'_>, event: &mut EntityTickPostEvent<'_>) {
        for module in modules() {
            module.entity_tick_post(reborrow(&mut host), event);
        }
    }

    fn living_death(&self, host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.living_death(host, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn can_player_sleep(&self, host: &mut dyn ServerHost, event: &mut CanPlayerSleepEvent<'_>) {
        modules().for_each(|module| module.can_player_sleep(host, event));
    }

    fn player_toggle_flight(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerToggleFlightEvent<'_>,
    ) -> Flow {
        let mut flow = Flow::Continue;
        for module in modules() {
            if matches!(module.player_toggle_flight(host, event), Flow::Cancel) {
                flow = Flow::Cancel;
            }
        }
        flow
    }

    fn player_start_tracking(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerStartTrackingEvent<'_>,
    ) {
        modules().for_each(|module| module.player_start_tracking(host, event));
    }

    fn player_stop_tracking(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerStopTrackingEvent<'_>,
    ) {
        modules().for_each(|module| module.player_stop_tracking(host, event));
    }

    fn left_click_empty(&self, host: &mut dyn ClientHost, event: &mut LeftClickEmptyEvent) {
        modules().for_each(|module| module.left_click_empty(host, event));
    }

    fn music(&self, host: &dyn ClientHost, event: &mut MusicEvent<'_>) {
        modules().for_each(|module| module.music(host, event));
    }

    fn customize_boss_event_progress(
        &self,
        host: &dyn ClientHost,
        event: &mut CustomizeBossEventProgressEvent<'_>,
    ) -> Flow {
        first_cancel(|module| module.customize_boss_event_progress(host, event))
    }
}

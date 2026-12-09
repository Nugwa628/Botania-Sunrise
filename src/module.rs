//! One part of the mod (a block, the commands, ...); the root's `impl Hooks` forwards each hook here to every module.
use mod_api::{
    AddClientReloadListenersEvent, AttackEntityEvent, BlockDropsEvent, BreakBlockEvent,
    CanPlayerSleepEvent, ClientHost, ClientReloadHost, ClientReloadListenerContext,
    ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent, ClientTickPostEvent,
    ComponentTypesEvent, CreateSkullModelsEvent, CriticalHitEvent, CustomizeBossEventProgressEvent,
    DataLoadContext, EnderEntityTeleportEvent, EntityInteractEvent, EntityJoinLevelEvent,
    EntityTickPostEvent, FinalizeSpawnEvent, Flow, HitHost, Host, HostSide, InteractionResult,
    ItemModelPropertyEvent, LeftClickEmptyEvent, LevelHost, LevelRef, LevelTickPostEvent,
    LivingDamagePostEvent, LivingDeathEvent, LivingDropsEvent, LivingEntityUseItemFinishEvent,
    LivingHealEvent, LivingIncomingDamageEvent, LoopContext, LootDropsEvent, LootTableLoadEvent,
    MobDespawnEvent, MusicEvent, PlaySoundEvent, PlayerStartTrackingEvent, PlayerStopTrackingEvent,
    PlayerToggleFlightEvent, RegisterBlockTintSourcesEvent, RegisterClientItemExtensionsEvent,
    RegisterClientTooltipComponentFactoriesEvent, RegisterCommandsEvent, RegisterEntityLayersEvent,
    RegisterEntityRenderersEvent, RegisterGuiLayersEvent, RegisterItemTintSourcesEvent,
    RegisterParticleProvidersEvent, Registrar, RegistrationContext, ReloadContext,
    RenderGuiPostEvent, RightClickBlockEvent, ScreenClosingEvent, ScreenInitPostEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseScrolledPreEvent,
    ScreenRenderPostEvent, ServerHost, StandaloneModelsEvent, TagsUpdatedEvent,
    VanillaGameEventEvent,
};

use crate::client::hud::{WandHudBlock, WandHudEntity};
use crate::content::spark::SparkAttachable;
use crate::content::wand::{BindableBlock, WandableBlock};
use crate::mana::ManaBlock;

pub trait BotaniaModule: Sync {
    /// The block this module adds to the mana lookup ([`crate::mana::block_at`]), if any.
    fn mana_block(&self) -> Option<&'static ManaBlock> {
        None
    }

    /// The block this module lets the wand select and bind ([`crate::content::wand::bindable_at`]), if any.
    fn bindable(&self) -> Option<&'static dyn BindableBlock> {
        None
    }

    /// The block this module lets answer a wand click ([`crate::content::wand::wandable_at`]), if any.
    fn wandable(&self) -> Option<&'static dyn WandableBlock> {
        None
    }

    /// The block whose wand HUD this module draws ([`crate::client::hud::hud_at`]), if any.
    fn wand_hud(&self) -> Option<&'static dyn WandHudBlock> {
        None
    }

    /// The entity whose wand HUD this module draws ([`crate::client::hud::hud_for_entity`]), if any.
    fn wand_hud_entity(&self) -> Option<&'static dyn WandHudEntity> {
        None
    }

    /// The block this module lets a spark attach above ([`crate::content::spark::attachable_at`]), if any.
    fn spark_attachable(&self) -> Option<&'static dyn SparkAttachable> {
        None
    }

    /// `/botania info`'s line for a block at `pos` that is not a mana block, if this module owns it.
    fn readout(&self, host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<String> {
        let _ = (host, level, pos);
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

    /// `Hooks::tags_updated` (both sides): rebuild what is derived from recipes and tags.
    fn tags_updated(&self, cx: &dyn ReloadContext, event: &mut TagsUpdatedEvent) {
        let _ = (cx, event);
    }

    /// `Hooks::right_click_block`: the first module that answers `Flow::Cancel` ends the click.
    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::entity_interact`: the first module that answers `Some(_)` handles the click.
    fn entity_interact(
        &self,
        host: HostSide<'_>,
        event: &mut EntityInteractEvent<'_>,
    ) -> Option<InteractionResult> {
        let _ = (host, event);
        None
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

    /// `Hooks::component_types` (both sides).
    fn component_types(&self, cx: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        let _ = (cx, event);
    }

    /// `Hooks::register_item_tint_sources` (client).
    fn register_item_tint_sources(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterItemTintSourcesEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::item_model_property` (client): set the value only for a property this module owns.
    fn item_model_property(&self, host: &dyn ClientHost, event: &mut ItemModelPropertyEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::add_client_reload_listeners` (client).
    fn add_client_reload_listeners(
        &self,
        cx: &dyn ClientReloadListenerContext,
        event: &mut AddClientReloadListenersEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::screen_init_post` (client).
    fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::screen_render_post` (client).
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::screen_closing` (client).
    fn screen_closing(&self, host: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::screen_key_pressed_pre` (client): the first module that answers `Flow::Cancel` takes the key.
    fn screen_key_pressed_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::screen_mouse_button_pressed_pre` (client): the first `Flow::Cancel` takes the click.
    fn screen_mouse_button_pressed_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::screen_mouse_scrolled_pre` (client): the first `Flow::Cancel` takes the scroll.
    fn screen_mouse_scrolled_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::register_client_item_extensions` (client).
    fn register_client_item_extensions(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterClientItemExtensionsEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::register_client_tooltip_component_factories` (client).
    fn register_client_tooltip_component_factories(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterClientTooltipComponentFactoriesEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::register_entity_layers` (client).
    fn register_entity_layers(
        &self,
        cx: &RegistrationContext,
        event: &mut RegisterEntityLayersEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::block_drops` (server): every module sees the live drops in turn.
    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        let _ = (level, event);
        Flow::Continue
    }

    /// `Hooks::loot_table_load` (server): every module sees each table in turn.
    fn loot_table_load(&self, cx: &dyn DataLoadContext, event: &mut LootTableLoadEvent<'_>) {
        let _ = (cx, event);
    }

    /// `Hooks::living_entity_use_item_finish` (both sides): the first module that replaces `result` wins.
    fn living_entity_use_item_finish(
        &self,
        host: HostSide<'_>,
        event: &mut LivingEntityUseItemFinishEvent<'_>,
    ) {
        let _ = (host, event);
    }

    /// `Hooks::living_heal` (both sides): every module runs in turn; any cancel cancels the heal.
    fn living_heal(&self, context: &dyn LoopContext, event: &mut LivingHealEvent<'_>) -> Flow {
        let _ = (context, event);
        Flow::Continue
    }

    /// `Hooks::create_skull_models` (client): every module registers its skull types.
    fn create_skull_models(
        &self,
        cx: &RegistrationContext,
        event: &mut CreateSkullModelsEvent<'_>,
    ) {
        let _ = (cx, event);
    }

    /// `Hooks::living_damage_post` (server): every module listens in turn.
    fn living_damage_post(&self, level: &mut dyn HitHost, event: &mut LivingDamagePostEvent<'_>) {
        let _ = (level, event);
    }

    /// `Hooks::living_drops` (server): every module sees and may append to the drops in turn.
    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::level_tick_post` (server side): every module runs in turn.
    fn level_tick_post(&self, host: &mut dyn ServerHost, event: &mut LevelTickPostEvent) {
        let _ = (host, event);
    }

    /// `Hooks::loot_drops` (server): every module filters or edits rolled loot drops in turn.
    fn loot_drops(&self, host: &mut dyn ServerHost, event: &mut LootDropsEvent<'_, '_>) {
        let _ = (host, event);
    }

    /// `Hooks::break_block` (server): every module runs in turn; any cancel cancels the break.
    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::finalize_spawn` (server): every module runs in turn; any cancel cancels the spawn.
    fn finalize_spawn(&self, host: &dyn Host, event: &mut FinalizeSpawnEvent<'_>) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::entity_join_level` (server): every module runs in turn; any cancel cancels the join.
    fn entity_join_level(
        &self,
        host: &mut dyn ServerHost,
        event: &mut EntityJoinLevelEvent<'_>,
    ) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::ender_entity_teleport` (server, no host): every module runs in turn; any cancel cancels the teleport.
    fn ender_entity_teleport(
        &self,
        context: &dyn LoopContext,
        event: &mut EnderEntityTeleportEvent<'_>,
    ) -> Flow {
        let _ = (context, event);
        Flow::Continue
    }

    /// `Hooks::vanilla_game_event` (server): the first module that answers `Flow::Cancel` cancels the event.
    fn vanilla_game_event(
        &self,
        host: &mut dyn ServerHost,
        event: &mut VanillaGameEventEvent<'_>,
    ) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::mob_despawn` (server): every module runs in turn.
    fn mob_despawn(&self, host: &dyn Host, event: &mut MobDespawnEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::play_sound` (client): every module runs in turn.
    fn play_sound(&self, host: &mut dyn ClientHost, event: &mut PlaySoundEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::attack_entity` (server): every module runs in turn; any cancel cancels the attack.
    fn attack_entity(&self, host: &mut dyn ServerHost, event: &mut AttackEntityEvent<'_>) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::critical_hit` (both sides): every module runs in turn.
    fn critical_hit(&self, host: HostSide<'_>, event: &mut CriticalHitEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::living_incoming_damage` (server): every module runs in turn; any cancel cancels the damage.
    fn living_incoming_damage(
        &self,
        level: &mut dyn HitHost,
        event: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        let _ = (level, event);
        Flow::Continue
    }

    /// `Hooks::entity_tick_post` (both sides): every module runs in turn.
    fn entity_tick_post(&self, host: HostSide<'_>, event: &mut EntityTickPostEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::living_death` (server): every module runs in turn; any cancel cancels the death.
    fn living_death(&self, host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::can_player_sleep` (server): every module runs in turn.
    fn can_player_sleep(&self, host: &mut dyn ServerHost, event: &mut CanPlayerSleepEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::player_toggle_flight` (server): every module runs in turn; any cancel cancels the toggle.
    fn player_toggle_flight(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerToggleFlightEvent<'_>,
    ) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }

    /// `Hooks::player_start_tracking` (server): every module runs in turn.
    fn player_start_tracking(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerStartTrackingEvent<'_>,
    ) {
        let _ = (host, event);
    }

    /// `Hooks::player_stop_tracking` (server): every module runs in turn.
    fn player_stop_tracking(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerStopTrackingEvent<'_>,
    ) {
        let _ = (host, event);
    }

    /// `Hooks::left_click_empty` (client): every module runs in turn.
    fn left_click_empty(&self, host: &mut dyn ClientHost, event: &mut LeftClickEmptyEvent) {
        let _ = (host, event);
    }

    /// `Hooks::music` (client): every module runs in turn.
    fn music(&self, host: &dyn ClientHost, event: &mut MusicEvent<'_>) {
        let _ = (host, event);
    }

    /// `Hooks::customize_boss_event_progress` (client): the first module that answers `Flow::Cancel` skips vanilla's bar.
    fn customize_boss_event_progress(
        &self,
        host: &dyn ClientHost,
        event: &mut CustomizeBossEventProgressEvent<'_>,
    ) -> Flow {
        let _ = (host, event);
        Flow::Continue
    }
}

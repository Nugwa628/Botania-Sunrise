//! The Elven Gateway Core's swirl (`AlfheimPortalBlockEntityRenderer`; docs/slices/s8.md §1.7; lane s8-portal-client).
use std::collections::BTreeMap;
use std::sync::RwLock;

use mod_api::{
    self, BlockEntityDataReceivedEvent, BlockEntityPart, BlockEntityRenderBoundingBoxEvent,
    BlockEntitySubmitEvent, BlockPart, ClientHost, ClientReloadHost, ClientResourcesReloadedEvent,
    ClientSetupContext, ClientSetupEvent, Compound, HostBlockStates, Identifier, ModelRef,
    Registrar, RegistrationContext, StandaloneModelsEvent, TerrainModelOptions, TerrainShade,
};

use crate::content::portal;
use crate::module::BotaniaModule;
use crate::state::{key, whole_number};

/// North and south faces of `block/alfheim_portal_swirl`, 3×3 blocks, authored in `content/s8-portal.toml`.
pub const MODEL: &str = "botania:block/alfheim_portal_swirl";

/// A model element ends 2 blocks above its origin, so this puts the swirl 1 to 4 blocks above the core's floor.
const LIFT: f32 = 2.0;
/// The core and the swirl above it in either orientation.
const BOUNDS: [f32; 6] = [-1.0, 0.0, -1.0, 2.0, 4.0, 2.0];
const CENTRE: [f32; 3] = [0.5; 3];
const UP: [f32; 3] = [0.0, 1.0, 0.0];
const FULL_BRIGHT: u32 = 0x00F0_00F0;

static SWIRL: RwLock<Option<ModelRef>> = RwLock::new(None);
/// The game time each core's data last arrived: only the server ticks `ticksOpen`, so the client counts on from here.
static RECEIVED: RwLock<BTreeMap<[i32; 3], i64>> = RwLock::new(BTreeMap::new());

/// The swirl's turn about up for the block's `state`; `None` while the gateway is closed.
#[must_use]
pub fn turn(state: &str) -> Option<f32> {
    match state {
        "on_z" => Some(0.0),
        "on_x" => Some(90.0),
        _ => None,
    }
}

/// `ticksOpen` at game time `now`, for data that arrived at `received`.
#[must_use]
pub fn ticks_open(data: &Compound, received: Option<i64>, now: i64) -> i64 {
    let synced = data
        .get(&key(portal::KEY_TICKS_OPEN))
        .and_then(whole_number)
        .unwrap_or(0);
    let elapsed = received.map_or(0, |at| now.saturating_sub(at).max(0));
    synced.saturating_add(elapsed)
}

/// The swirl's `0xAARRGGBB` at animation time `time`: a pulse faded in over 60 open ticks; `None` when invisible.
#[must_use]
pub fn swirl_argb(ticks_open: i64, time: f64) -> Option<u32> {
    let pulse = (((time / 8.0).sin() + 1.0) / 7.0 + 0.6) as f32;
    let fade = ticks_open.clamp(0, 60) as f32 / 60.0;
    let alpha = (pulse * fade * 0.5 * 255.0) as u32;
    (alpha > 0).then_some(alpha << 24 | 0x00FF_FFFF)
}

fn resolve_swirl(host: &dyn ClientReloadHost) {
    let model = Identifier::parse(MODEL)
        .ok()
        .and_then(|id| host.render_assets().model(&id).ok());
    if let Ok(mut swirl) = SWIRL.write() {
        *swirl = model;
    }
}

pub struct PortalRenderModule;

impl BotaniaModule for PortalRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ty = r.block_entity_type_key(portal::ID);
        let _ = r.block_entity_part(&ty, PortalRenderPart);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.register_model(MODEL);
    }

    fn client_setup(&self, cx: &mut dyn ClientSetupContext, _: &mut ClientSetupEvent) {
        resolve_swirl(cx);
    }

    fn client_resources_reloaded(
        &self,
        cx: &dyn ClientReloadHost,
        _: &mut ClientResourcesReloadedEvent,
    ) {
        resolve_swirl(cx);
    }
}

struct PortalRenderPart;

#[mod_api::sunrise_part]
impl BlockPart for PortalRenderPart {}

#[mod_api::sunrise_part]
impl BlockEntityPart for PortalRenderPart {
    fn block_entity_data_received(&self, event: &mut BlockEntityDataReceivedEvent<'_>) {
        let Some((pos, level)) = event
            .subject
            .with_view(|view| (view.position(), view.level()))
        else {
            return;
        };
        let Some(now) = level.game_time(event.subject.host()) else {
            return;
        };
        if let Ok(mut received) = RECEIVED.write() {
            received.insert(pos, now);
        }
    }

    fn block_entity_render_bounding_box(
        &self,
        _: &dyn ClientHost,
        event: &mut BlockEntityRenderBoundingBoxEvent<'_>,
    ) {
        *event.bounds = BOUNDS;
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let states = host.block_states();
        let Some(degrees) = event
            .state
            .property(&states, portal::STATE_PROPERTY)
            .ok()
            .flatten()
            .and_then(turn)
        else {
            return;
        };
        let received = RECEIVED
            .read()
            .ok()
            .and_then(|received| received.get(&event.pos).copied());
        let draw = &mut *event.draw;
        let ticks = ticks_open(event.entity.nbt(), received, draw.game_time());
        let Some(color) = swirl_argb(ticks, draw.animation_time()) else {
            return;
        };
        let Some(model) = SWIRL.read().ok().and_then(|swirl| *swirl) else {
            return;
        };
        // Only `terrain_model` blends a faded standalone model.
        let mut options = TerrainModelOptions::default();
        options.shade = TerrainShade::Off;
        options.color = color;
        draw.push();
        draw.set_light(FULL_BRIGHT);
        draw.translate([0.0, LIFT, 0.0]);
        draw.rotate_about(UP, degrees, CENTRE);
        let _ = draw.terrain_model(model, options);
        draw.pop();
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use mod_api::Tag;

    use super::*;
    use crate::state::compound;

    fn alpha(ticks_open: i64, time: f64) -> u32 {
        swirl_argb(ticks_open, time).map_or(0, |argb| argb >> 24)
    }

    fn open_for(tag: Tag) -> Compound {
        compound(vec![(portal::KEY_TICKS_OPEN, tag)])
    }

    #[test]
    fn the_swirl_stands_along_the_frame_only_while_open() {
        assert_eq!(turn("on_z"), Some(0.0));
        assert_eq!(turn("on_x"), Some(90.0));
        assert_eq!(turn("off"), None);
    }

    #[test]
    fn the_alpha_pulses_between_the_jars_bounds() {
        assert_eq!(alpha(60, 0.0), 94);
        assert_eq!(alpha(60, 4.0 * PI), 112);
        assert_eq!(alpha(60, 12.0 * PI), 76);
        assert_eq!(swirl_argb(60, 0.0), Some(0x5EFF_FFFF));
    }

    #[test]
    fn the_alpha_fades_in_over_sixty_open_ticks() {
        assert_eq!(swirl_argb(0, 0.0), None);
        assert_eq!(swirl_argb(-5, 0.0), None);
        assert_eq!(alpha(1, 0.0), 1);
        assert_eq!(alpha(30, 0.0), 47);
        assert_eq!(alpha(61, 0.0), alpha(60, 0.0));
        assert_eq!(alpha(i64::MAX, 0.0), alpha(60, 0.0));
    }

    #[test]
    fn open_ticks_read_any_whole_number() {
        for tag in [
            Tag::Byte(40),
            Tag::Short(40),
            Tag::Int(40),
            Tag::Long(40),
            Tag::Double(40.0_f64.to_bits()),
        ] {
            assert_eq!(ticks_open(&open_for(tag), None, 0), 40);
        }
        assert_eq!(ticks_open(&compound(Vec::new()), None, 0), 0);
    }

    #[test]
    fn open_ticks_count_on_from_the_last_data() {
        let data = open_for(Tag::Int(0));
        assert_eq!(ticks_open(&data, Some(1_000), 1_000), 0);
        assert_eq!(ticks_open(&data, Some(1_000), 1_045), 45);
        assert_eq!(ticks_open(&open_for(Tag::Int(200)), Some(10), 15), 205);
        assert_eq!(ticks_open(&data, Some(1_000), 900), 0);
    }
}

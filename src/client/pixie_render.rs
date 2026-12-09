//! The Pixie's model and renderer (`PixieModel`, `PixieRenderer`; docs/slices/s8.md §4.5; lane s8-pixie-client).
use std::f32::consts::PI;
use std::sync::Arc;

use mod_api::{
    BlockEntityDrawContext, CubeListBuilder, EntityRenderState, EntityRenderer, LayerDefinition,
    MeshDefinition, ModelPart, PartPose, RegisterEntityRenderersEvent, RegistrationContext,
};

use crate::content::pixie;
use crate::module::BotaniaModule;

/// The jar's `textures/model/pixie.png`, which has to sit under `textures/entity/` to be stitched.
pub const SPRITE: &str = "botania:entity/pixie";

const TEXTURE_SIZE: u32 = 32;
const OPAQUE_WHITE: u32 = 0xFF_FFFF;
/// `LivingEntityRenderer`'s drop from the model's origin to its feet, in blocks.
const MODEL_ORIGIN_Y: f32 = 1.501;
const FLAP_SPEED: f32 = 1.7;

struct Wing {
    name: &'static str,
    tex_v: i32,
    origin: [f32; 3],
    size: [f32; 3],
    pivot_x: f32,
    rotation: [f32; 3],
    /// The share of half a turn the flap swings this wing's yaw, signed by side.
    flap: f32,
}

const fn top(name: &'static str, side: f32, rotation: [f32; 3]) -> Wing {
    Wing {
        name,
        tex_v: 4,
        origin: [0.0, -5.0, 0.0],
        size: [0.0, 5.0, 6.0],
        pivot_x: 2.5 * side,
        rotation,
        flap: 0.5 * side,
    }
}

const fn bottom(name: &'static str, side: f32, rotation: [f32; 3]) -> Wing {
    Wing {
        name,
        tex_v: 11,
        origin: [0.0; 3],
        size: [0.0, 3.0, 4.0],
        pivot_x: 2.5 * side,
        rotation,
        flap: 0.25 * side,
    }
}

const DEG_15: f32 = PI / 12.0;
const DEG_30: f32 = PI / 6.0;

const WINGS: [Wing; 4] = [
    top("leftWingT", 1.0, [DEG_15, DEG_30, DEG_15]),
    bottom("leftWingB", 1.0, [-DEG_15, DEG_15, -DEG_15]),
    top("rightWingT", -1.0, [DEG_15, -DEG_30, -DEG_15]),
    bottom("rightWingB", -1.0, [-DEG_15, -DEG_15, DEG_15]),
];

/// `PixieModel.createMesh` on its 32 by 32 layer.
fn layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.root();
    mesh.add_or_replace_child(
        root,
        "body",
        CubeListBuilder::create().add_box([-2.5, 0.0, -2.5], [5.0; 3]),
        PartPose::offset(0.0, 16.0, 0.0),
    );
    for wing in &WINGS {
        let [x_rot, y_rot, z_rot] = wing.rotation;
        mesh.add_or_replace_child(
            root,
            wing.name,
            CubeListBuilder::create()
                .tex_offs(0, wing.tex_v)
                .add_box(wing.origin, wing.size),
            PartPose::offset_and_rotation(wing.pivot_x, 18.0, 0.5, x_rot, y_rot, z_rot),
        );
    }
    LayerDefinition::create(mesh, TEXTURE_SIZE, TEXTURE_SIZE)
}

/// `PixieModel.setupAnim`: the flap replaces each wing's baked yaw.
fn setup_anim(model: &mut ModelPart, age: f32) {
    let swing = (age * FLAP_SPEED).cos() * PI;
    for (name, part) in model.children_mut() {
        if let Some(wing) = WINGS.iter().find(|wing| wing.name == name) {
            part.y_rot = swing * wing.flap;
        }
    }
}

/// One renderer for both pixie types: the jar's `PixieRenderer` ignores the type (the doppleganger shader's uniforms are set but it is never bound).
struct PixieRenderer {
    model: ModelPart,
}

impl PixieRenderer {
    fn new() -> Self {
        Self {
            model: layer().bake_root(),
        }
    }

    /// `LivingEntityRenderer`'s turn, flip and drop around the posed model; `yaw` is in degrees.
    fn draw(
        &self,
        age: f32,
        yaw: f32,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        let mut model = self.model.clone();
        setup_anim(&mut model, age);
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 - yaw, [0.0; 3]);
        draw.scale([-1.0, -1.0, 1.0]);
        draw.translate([0.0, -MODEL_ORIGIN_Y, 0.0]);
        let drawn = draw.model_part(&model, SPRITE, OPAQUE_WHITE);
        draw.pop();
        if drawn {
            Ok(())
        } else {
            Err(format!("the sprite {SPRITE} is not in the atlas"))
        }
    }
}

impl EntityRenderer for PixieRenderer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        self.draw(entity.age, entity.yaw, draw)
    }
}

pub struct PixieRenderModule;

impl BotaniaModule for PixieRenderModule {
    fn register_entity_renderers(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterEntityRenderersEvent<'_>,
    ) {
        event
            .renderers
            .register(pixie::ID.to_owned(), Arc::new(PixieRenderer::new()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn child<'a>(model: &'a ModelPart, name: &str) -> &'a ModelPart {
        model.get_child(name).expect(name)
    }

    fn bounds(part: &ModelPart) -> ([f32; 3], [f32; 3]) {
        let corners = || part.polygons.iter().flat_map(|p| p.vertices.map(|v| v.pos));
        let fold = |start: f32, pick: fn(f32, f32) -> f32| {
            std::array::from_fn(|axis| corners().map(|c| c[axis]).fold(start, pick))
        };
        (
            fold(f32::INFINITY, f32::min),
            fold(f32::NEG_INFINITY, f32::max),
        )
    }

    /// The `[u0, v0, u1, v1]` texels the face with `normal` samples.
    fn texels(part: &ModelPart, normal: [f32; 3]) -> [f32; 4] {
        let face = part
            .polygons
            .iter()
            .find(|p| p.normal == normal)
            .expect("face");
        let us = face.vertices.map(|v| v.u * TEXTURE_SIZE as f32);
        let vs = face.vertices.map(|v| v.v * TEXTURE_SIZE as f32);
        let min = |c: [f32; 4]| c.into_iter().fold(f32::INFINITY, f32::min);
        let max = |c: [f32; 4]| c.into_iter().fold(f32::NEG_INFINITY, f32::max);
        [min(us), min(vs), max(us), max(vs)]
    }

    fn pose(part: &ModelPart) -> ([f32; 3], [f32; 3]) {
        (
            [part.x, part.y, part.z],
            [part.x_rot, part.y_rot, part.z_rot],
        )
    }

    #[test]
    fn the_model_is_a_body_and_four_wings() {
        let model = layer().bake_root();
        let names: Vec<_> = model.children().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            ["body", "leftWingT", "leftWingB", "rightWingT", "rightWingB"]
        );
        assert!(model.is_empty());
        for (name, part) in model.children() {
            assert_eq!(part.polygons.len(), 6, "{name}");
            assert_eq!(part.children().count(), 0, "{name}");
        }
    }

    #[test]
    fn the_body_is_a_five_texel_cube_at_sixteen_down() {
        let model = layer().bake_root();
        let body = child(&model, "body");
        assert_eq!(bounds(body), ([-2.5, 0.0, -2.5], [2.5, 5.0, 2.5]));
        assert_eq!(pose(body), ([0.0, 16.0, 0.0], [0.0; 3]));
        assert_eq!(texels(body, [0.0, 0.0, -1.0]), [5.0, 5.0, 10.0, 10.0]);
    }

    #[test]
    fn the_wings_are_flat_plates_hinged_at_the_body_s_sides() {
        let model = layer().bake_root();
        for (name, x, rotation) in [
            ("leftWingT", 2.5, [15.0, 30.0, 15.0]),
            ("leftWingB", 2.5, [-15.0, 15.0, -15.0]),
            ("rightWingT", -2.5, [15.0, -30.0, -15.0]),
            ("rightWingB", -2.5, [-15.0, -15.0, 15.0]),
        ] {
            let wing = child(&model, name);
            let (at, turned) = pose(wing);
            assert_eq!(at, [x, 18.0, 0.5], "{name}");
            for (got, want) in turned.into_iter().zip(rotation.map(f32::to_radians)) {
                assert!((got - want).abs() < 1e-5, "{name}: {got} != {want}");
            }
            let plate = if name.ends_with('T') {
                ([0.0, -5.0, 0.0], [0.0, 0.0, 6.0])
            } else {
                ([0.0, 0.0, 0.0], [0.0, 3.0, 4.0])
            };
            assert_eq!(bounds(wing), plate, "{name}");
        }
    }

    /// The jar texture paints only each wing's west face; the coplanar east face samples blank texels.
    #[test]
    fn each_wing_samples_its_painted_strip() {
        let model = layer().bake_root();
        for side in ["left", "right"] {
            let top = child(&model, &format!("{side}WingT"));
            assert_eq!(texels(top, [-1.0, 0.0, 0.0]), [0.0, 10.0, 6.0, 15.0]);
            assert_eq!(texels(top, [1.0, 0.0, 0.0]), [6.0, 10.0, 12.0, 15.0]);
            let bottom = child(&model, &format!("{side}WingB"));
            assert_eq!(texels(bottom, [-1.0, 0.0, 0.0]), [0.0, 15.0, 4.0, 18.0]);
            assert_eq!(texels(bottom, [1.0, 0.0, 0.0]), [4.0, 15.0, 8.0, 18.0]);
        }
    }

    fn yaws(age: f32) -> [f32; 4] {
        let mut model = layer().bake_root();
        setup_anim(&mut model, age);
        ["leftWingT", "rightWingT", "leftWingB", "rightWingB"].map(|name| child(&model, name).y_rot)
    }

    #[test]
    fn the_wings_flap_in_mirror_with_the_top_pair_twice_as_far() {
        assert_eq!(yaws(0.0), [PI / 2.0, -PI / 2.0, PI / 4.0, -PI / 4.0]);
        let half_beat = PI / FLAP_SPEED;
        for (got, want) in
            yaws(half_beat)
                .into_iter()
                .zip([-PI / 2.0, PI / 2.0, -PI / 4.0, PI / 4.0])
        {
            assert!((got - want).abs() < 1e-5, "{got} != {want}");
        }
        assert!(yaws(half_beat / 2.0).iter().all(|yaw| yaw.abs() < 1e-5));
    }

    #[test]
    fn the_flap_turns_nothing_but_the_wings_yaw() {
        let rest = layer().bake_root();
        let mut model = rest.clone();
        setup_anim(&mut model, 0.7);
        for (name, part) in model.children() {
            let ([x, y, z], [x_rot, y_rot, z_rot]) = pose(child(&rest, name));
            let yaw = if name == "body" { y_rot } else { part.y_rot };
            assert_eq!(pose(part), ([x, y, z], [x_rot, yaw, z_rot]), "{name}");
            assert_eq!(part.y_rot == y_rot, name == "body", "{name}");
        }
    }

    #[derive(Debug, PartialEq)]
    enum Op {
        Push,
        Pop,
        Turn([f32; 3], f32, [f32; 3]),
        Scale([f32; 3]),
        Move([f32; 3]),
        Part(Box<ModelPart>, String, u32),
    }

    struct Recorder {
        ops: Vec<Op>,
        has_sprite: bool,
    }

    impl BlockEntityDrawContext for Recorder {
        fn push(&mut self) {
            self.ops.push(Op::Push);
        }
        fn pop(&mut self) {
            self.ops.push(Op::Pop);
        }
        fn rotate_about(&mut self, axis: [f32; 3], degrees: f32, pivot: [f32; 3]) {
            self.ops.push(Op::Turn(axis, degrees, pivot));
        }
        fn scale(&mut self, by: [f32; 3]) {
            self.ops.push(Op::Scale(by));
        }
        fn translate(&mut self, by: [f32; 3]) {
            self.ops.push(Op::Move(by));
        }
        fn model_part(&mut self, part: &ModelPart, sprite: &str, tint: u32) -> bool {
            self.ops
                .push(Op::Part(Box::new(part.clone()), sprite.to_owned(), tint));
            self.has_sprite
        }
    }

    #[test]
    fn the_pixie_is_drawn_untinted_facing_its_yaw_as_a_mob_model() {
        let mut draw = Recorder {
            ops: Vec::new(),
            has_sprite: true,
        };
        let renderer = PixieRenderer::new();
        assert_eq!(renderer.draw(3.5, 90.0, &mut draw), Ok(()));
        let mut posed = layer().bake_root();
        setup_anim(&mut posed, 3.5);
        assert_eq!(
            draw.ops,
            [
                Op::Push,
                Op::Turn([0.0, 1.0, 0.0], 90.0, [0.0; 3]),
                Op::Scale([-1.0, -1.0, 1.0]),
                Op::Move([0.0, -1.501, 0.0]),
                Op::Part(Box::new(posed), SPRITE.to_owned(), OPAQUE_WHITE),
                Op::Pop,
            ]
        );
    }

    #[test]
    fn a_missing_sprite_is_reported_with_the_pose_restored() {
        let mut draw = Recorder {
            ops: Vec::new(),
            has_sprite: false,
        };
        let error = PixieRenderer::new()
            .draw(0.0, 0.0, &mut draw)
            .expect_err("no sprite");
        assert!(error.contains(SPRITE), "{error}");
        assert_eq!(draw.ops.last(), Some(&Op::Pop));
    }
}

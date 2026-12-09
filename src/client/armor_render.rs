//! Custom armour models, registered as client item extensions (docs/slices/s7.md §8.4, s8.md §5.5, s10.md §7.4).
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_4, FRAC_PI_6};
use std::sync::{Arc, OnceLock};

use mod_api::{
    ArmorModelRef, ArmorTextureRef, ClientHost, ClientItemExtensions,
    ClientItemExtensionsRegistrar, CubeDeformation, CubeListBuilder, EquipmentLayer,
    EquipmentLayerType, ItemKey, ItemStackView, LayerDefinition, MeshDefinition, PartId, PartPose,
    RegisterClientItemExtensionsEvent, Registrar, RegistrationContext,
};

use crate::module::BotaniaModule;

const TEXTURE_SIZE: [u32; 2] = [64, 128];
const GROW: f32 = 0.01;
const ROOT: &str = "";
const SLOTS: [&str; 4] = ["helmet", "chestplate", "leggings", "boots"];
const LEGGINGS: usize = 2;

#[derive(Clone, Copy)]
struct Cube {
    tex: [i32; 2],
    mirror: bool,
    origin: [f32; 3],
    size: [f32; 3],
    grow: bool,
}

struct Part {
    name: &'static str,
    parent: &'static str,
    pose: PartPose,
    cubes: &'static [Cube],
}

const fn cube(tex: [i32; 2], origin: [f32; 3], size: [f32; 3]) -> Cube {
    Cube {
        tex,
        mirror: false,
        origin,
        size,
        grow: true,
    }
}

const fn mirrored(c: Cube) -> Cube {
    Cube { mirror: true, ..c }
}

const fn ungrown(c: Cube) -> Cube {
    Cube { grow: false, ..c }
}

const fn part(
    name: &'static str,
    parent: &'static str,
    pose: PartPose,
    cubes: &'static [Cube],
) -> Part {
    Part {
        name,
        parent,
        pose,
        cubes,
    }
}

const ZERO: PartPose = PartPose::ZERO;
const ANCHOR: Cube = cube([0, 0], [-1.0, 0.0, -1.0], [2.0, 2.0, 2.0]);
const HEAD_ANCHOR: Cube = cube([0, 0], [-1.0, -2.0, 0.0], [2.0, 2.0, 2.0]);
const LEFT_ARM_ANCHOR: Cube = mirrored(cube([0, 0], [0.0, -1.0, -1.0], [2.0, 2.0, 2.0]));
const RIGHT_ARM_ANCHOR: Cube = mirrored(cube([0, 0], [-2.0, -1.0, -1.0], [2.0, 2.0, 2.0]));
const LEFT_LEG: PartPose = PartPose::offset(1.9, 12.0, 0.0);
const RIGHT_LEG: PartPose = PartPose::offset(-1.9, 12.0, 0.0);
const LEFT_ARM: PartPose = PartPose::offset(4.0, 2.0, 0.0);
const RIGHT_ARM: PartPose = PartPose::offset(-4.0, 2.0, 0.0);
const EMPTY: &[Cube] = &[];

/// `ManasteelArmorModel.createInsideMesh`: the leggings (belt and legs).
const MANASTEEL_INSIDE: &[Part] = &[
    part("head", ROOT, ZERO, EMPTY),
    part("hat", ROOT, ZERO, EMPTY),
    part("left_arm", ROOT, ZERO, EMPTY),
    part("right_arm", ROOT, ZERO, EMPTY),
    part("body", ROOT, ZERO, &[ANCHOR]),
    part(
        "belt",
        "body",
        ZERO,
        &[cube([0, 51], [-4.5, 9.0, -3.0], [9.0, 3.0, 6.0])],
    ),
    part(
        "left_leg",
        ROOT,
        LEFT_LEG,
        &[mirrored(cube(
            [0, 60],
            [-0.39, 0.0, -2.49],
            [3.0, 6.0, 5.0],
        ))],
    ),
    part(
        "right_leg",
        ROOT,
        RIGHT_LEG,
        &[cube([0, 60], [-2.61, 0.0, -2.51], [3.0, 6.0, 5.0])],
    ),
];

/// `ManasteelArmorModel.createOutsideMesh`: helmet, chestplate and boots.
const MANASTEEL_OUTSIDE: &[Part] = &[
    part("head", ROOT, ZERO, &[HEAD_ANCHOR]),
    part(
        "helm",
        "head",
        ZERO,
        &[cube([0, 0], [-4.5, -8.5, -4.5], [9.0, 9.0, 9.0])],
    ),
    part(
        "helm_top",
        "helm",
        PartPose::offset_and_rotation(0.0, -8.5, 3.5, -0.2618, 0.0, 0.0),
        &[cube([36, 6], [-1.5, 0.0, -7.0], [3.0, 3.0, 7.0])],
    ),
    part(
        "helm_crystal",
        "helm",
        PartPose::offset_and_rotation(0.0, -7.5, -4.5, 0.0873, 0.0, 0.0),
        &[cube([36, 0], [-1.5, -4.0, -1.0], [3.0, 5.0, 1.0])],
    ),
    part("body", ROOT, ZERO, &[ANCHOR]),
    part(
        "body_top",
        "body",
        ZERO,
        &[cube([0, 18], [-4.5, -0.5, -3.0], [9.0, 6.0, 6.0])],
    ),
    part(
        "body_bottom",
        "body_top",
        ZERO,
        &[ungrown(cube([0, 30], [-2.5, 5.5, -2.5], [5.0, 3.0, 5.0]))],
    ),
    part("left_arm", ROOT, LEFT_ARM, &[LEFT_ARM_ANCHOR]),
    part(
        "left_arm_main",
        "left_arm",
        ZERO,
        &[mirrored(cube([22, 40], [1.5, 2.0, -2.49], [2.0, 6.0, 5.0]))],
    ),
    part(
        "left_arm_pauldron",
        "left_arm_main",
        ZERO,
        &[mirrored(cube([0, 40], [-0.5, -3.0, -3.0], [5.0, 4.0, 6.0]))],
    ),
    part(
        "left_arm_crystal",
        "left_arm_pauldron",
        PartPose::offset_and_rotation(2.0, -2.5, 0.0, 0.0, 0.0, -0.087_266_47),
        &[mirrored(cube(
            [36, 40],
            [-0.5, -2.5, -1.5],
            [2.0, 3.0, 3.0],
        ))],
    ),
    part("right_arm", ROOT, RIGHT_ARM, &[RIGHT_ARM_ANCHOR]),
    part(
        "right_arm_main",
        "right_arm",
        ZERO,
        &[cube([22, 40], [-3.5, 2.0, -2.51], [2.0, 6.0, 5.0])],
    ),
    part(
        "right_arm_pauldron",
        "right_arm_main",
        ZERO,
        &[cube([0, 40], [-4.5, -3.0, -3.0], [5.0, 4.0, 6.0])],
    ),
    part(
        "right_arm_crystal",
        "right_arm_pauldron",
        PartPose::offset_and_rotation(-2.0, -2.5, 0.0, 0.0, 0.0, 0.087_266_47),
        &[cube([36, 40], [-1.5, -2.5, -1.5], [2.0, 3.0, 3.0])],
    ),
    part(
        "left_leg",
        ROOT,
        LEFT_LEG,
        &[mirrored(cube(
            [0, 71],
            [-2.39, 8.5, -2.49],
            [5.0, 4.0, 5.0],
        ))],
    ),
    part(
        "left_leg_crystal",
        "left_leg",
        PartPose::offset_and_rotation(2.5, 9.0, 2.0, 0.0, 0.0, 0.087_266_47),
        &[mirrored(cube(
            [36, 46],
            [-1.0, -2.0, -1.5],
            [2.0, 3.0, 3.0],
        ))],
    ),
    part(
        "right_leg",
        ROOT,
        PartPose::offset(-2.0, 12.0, 0.0),
        &[cube([0, 71], [-2.5, 8.5, -2.51], [5.0, 4.0, 5.0])],
    ),
    part(
        "right_leg_crystal",
        "right_leg",
        PartPose::offset_and_rotation(-2.5, 9.0, 2.0, 0.0, 0.0, -0.087_266_47),
        &[cube([36, 46], [-1.0, -2.0, -1.5], [2.0, 3.0, 3.0])],
    ),
    part("hat", ROOT, ZERO, EMPTY),
];

/// `ManaweaveRobeModel.createInsideMesh`: the robe bottom (legs and skirt panels).
const MANAWEAVE_INSIDE: &[Part] = &[
    part("head", ROOT, ZERO, EMPTY),
    part("hat", ROOT, ZERO, EMPTY),
    part("left_arm", ROOT, ZERO, EMPTY),
    part("right_arm", ROOT, ZERO, EMPTY),
    part("body", ROOT, ZERO, EMPTY),
    part(
        "left_leg",
        ROOT,
        LEFT_LEG,
        &[mirrored(cube(
            [0, 78],
            [-2.39, -0.5, -2.49],
            [5.0, 6.0, 5.0],
        ))],
    ),
    part(
        "left_leg_skirt",
        "left_leg",
        PartPose::offset_and_rotation(-0.5, -2.0, -2.5, 0.0, -0.174_532_94, -0.261_799_4),
        &[mirrored(cube([0, 59], [-1.0, 0.0, -0.5], [5.0, 13.0, 6.0]))],
    ),
    part(
        "right_leg",
        ROOT,
        RIGHT_LEG,
        &[cube([0, 78], [-2.61, -0.5, -2.51], [5.0, 6.0, 5.0])],
    ),
    part(
        "right_leg_skirt",
        "right_leg",
        PartPose::offset_and_rotation(0.5, -2.0, -2.5, 0.0, 0.174_532_94, 0.261_799_4),
        &[cube([0, 59], [-4.0, 0.0, -0.5], [5.0, 13.0, 6.0])],
    ),
];

/// `ManaweaveRobeModel.createOutsideMesh`: cowl, robe top and boots.
const MANAWEAVE_OUTSIDE: &[Part] = &[
    part("head", ROOT, ZERO, &[HEAD_ANCHOR]),
    part(
        "helm",
        "head",
        PartPose::rotation(0.174_532_94, 0.0, 0.0),
        &[cube([0, 0], [-4.5, -9.5, -4.0], [9.0, 11.0, 10.0])],
    ),
    part("body", ROOT, ZERO, &[ANCHOR]),
    part(
        "body_top",
        "body",
        ZERO,
        &[ungrown(cube([0, 21], [-4.5, -0.5, -3.0], [9.0, 7.0, 6.0]))],
    ),
    part(
        "body_bottom",
        "body_top",
        ZERO,
        &[cube([0, 34], [-4.5, 6.5, -2.5], [9.0, 5.0, 5.0])],
    ),
    part("left_arm", ROOT, LEFT_ARM, &[LEFT_ARM_ANCHOR]),
    part(
        "left_arm_main",
        "left_arm",
        ZERO,
        &[ungrown(mirrored(cube(
            [0, 44],
            [-1.5, -2.5, -2.49],
            [5.0, 10.0, 5.0],
        )))],
    ),
    part(
        "left_arm_pauldron",
        "left_arm_main",
        PartPose::rotation(0.0, 0.0, -0.087_266_47),
        &[ungrown(mirrored(cube(
            [20, 44],
            [-1.0, -3.0, -3.0],
            [6.0, 5.0, 6.0],
        )))],
    ),
    part("right_arm", ROOT, RIGHT_ARM, &[RIGHT_ARM_ANCHOR]),
    part(
        "right_arm_main",
        "right_arm",
        ZERO,
        &[cube([0, 44], [-3.5, -2.5, -2.51], [5.0, 10.0, 5.0])],
    ),
    part(
        "right_arm_pauldron",
        "right_arm_main",
        PartPose::rotation(0.0, 0.0, 0.087_266_47),
        &[cube([20, 44], [-5.0, -3.0, -3.0], [6.0, 5.0, 6.0])],
    ),
    part(
        "left_leg",
        ROOT,
        LEFT_LEG,
        &[mirrored(cube(
            [0, 89],
            [-2.39, 8.5, -2.49],
            [5.0, 4.0, 5.0],
        ))],
    ),
    part(
        "right_leg",
        ROOT,
        RIGHT_LEG,
        &[cube([0, 89], [-2.61, 8.5, -2.51], [5.0, 4.0, 5.0])],
    ),
    part("hat", ROOT, ZERO, EMPTY),
];

/// `ElementiumArmorModel.createInsideMesh`: the leggings (belt and legs).
const ELEMENTIUM_INSIDE: &[Part] = &[
    part("head", ROOT, ZERO, EMPTY),
    part("hat", ROOT, ZERO, EMPTY),
    part("left_arm", ROOT, ZERO, EMPTY),
    part("right_arm", ROOT, ZERO, EMPTY),
    part("body", ROOT, ZERO, &[ANCHOR]),
    part(
        "belt",
        "body",
        ZERO,
        &[cube([0, 53], [-4.5, 8.0, -3.0], [9.0, 5.0, 6.0])],
    ),
    part(
        "left_leg",
        ROOT,
        LEFT_LEG,
        &[mirrored(cube(
            [0, 64],
            [-2.39, 0.0, -2.49],
            [5.0, 6.0, 5.0],
        ))],
    ),
    part(
        "right_leg",
        ROOT,
        RIGHT_LEG,
        &[cube([0, 64], [-2.61, 0.0, -2.51], [5.0, 6.0, 5.0])],
    ),
];

const fn rotated(x: f32, y: f32, z: f32, [x_rot, y_rot, z_rot]: [f32; 3]) -> PartPose {
    PartPose::offset_and_rotation(x, y, z, x_rot, y_rot, z_rot)
}

const DEG_5: f32 = 0.087_266_47;
const TILT: f32 = 0.261_799_4;
const SWEEP: f32 = FRAC_PI_6;
const LEFT_UPPER_WING: [f32; 3] = [TILT, SWEEP, TILT];
const LEFT_LOWER_WING: [f32; 3] = [-TILT, TILT, -TILT];
const RIGHT_UPPER_WING: [f32; 3] = [TILT, -SWEEP, -TILT];
const RIGHT_LOWER_WING: [f32; 3] = [-TILT, -TILT, TILT];

/// `ElementiumArmorModel.createOutsideMesh`: winged helmet, chestplate and boots.
const ELEMENTIUM_OUTSIDE: &[Part] = &[
    part("head", ROOT, ZERO, &[HEAD_ANCHOR]),
    part(
        "helm",
        "head",
        ZERO,
        &[cube([0, 0], [-4.5, -9.0, -4.5], [9.0, 9.0, 9.0])],
    ),
    part(
        "helm_fairy",
        "helm",
        ZERO,
        &[cube([36, 11], [-2.5, -10.0, -5.5], [5.0, 5.0, 5.0])],
    ),
    part(
        "helm_wing_1l",
        "helm",
        rotated(4.5, -6.0, -0.5, LEFT_UPPER_WING),
        &[mirrored(cube([36, 0], [-1.0, -5.0, 0.0], [1.0, 5.0, 6.0]))],
    ),
    part(
        "helm_wing_2l",
        "helm",
        rotated(4.5, -6.0, -0.5, LEFT_LOWER_WING),
        &[cube([50, 0], [-1.0, 0.0, 0.0], [1.0, 3.0, 4.0])],
    ),
    part(
        "helm_wing_1r",
        "helm",
        rotated(-4.5, -6.0, -0.5, RIGHT_UPPER_WING),
        &[cube([36, 0], [0.0, -5.0, 0.0], [1.0, 5.0, 6.0])],
    ),
    part(
        "helm_wing_2r",
        "helm",
        rotated(-4.5, -6.0, -0.5, RIGHT_LOWER_WING),
        &[mirrored(cube([50, 0], [0.0, 0.0, 0.0], [1.0, 3.0, 4.0]))],
    ),
    part("body", ROOT, ZERO, &[ANCHOR]),
    part(
        "body_top",
        "body",
        ZERO,
        &[cube([0, 19], [-4.5, 0.0, -3.0], [9.0, 6.0, 6.0])],
    ),
    part(
        "body_bottom",
        "body_top",
        ZERO,
        &[cube([0, 31], [-3.5, 5.0, -2.5], [7.0, 3.0, 5.0])],
    ),
    part("left_arm", ROOT, LEFT_ARM, &[LEFT_ARM_ANCHOR]),
    part(
        "left_arm_main",
        "left_arm",
        ZERO,
        &[mirrored(cube([24, 40], [0.5, 4.5, -2.49], [3.0, 6.0, 5.0]))],
    ),
    part(
        "left_arm_pauldron",
        "left_arm_main",
        ZERO,
        &[mirrored(cube([0, 40], [-0.5, -3.0, -3.0], [6.0, 7.0, 6.0]))],
    ),
    part(
        "left_arm_wing_1",
        "left_arm_pauldron",
        rotated(6.0, -1.0, 0.0, LEFT_UPPER_WING),
        &[cube([40, 35], [0.0, -4.0, 0.0], [0.0, 4.0, 5.0])],
    ),
    part(
        "left_arm_wing_2",
        "left_arm_pauldron",
        rotated(6.0, -1.0, 0.0, LEFT_LOWER_WING),
        &[cube([40, 40], [0.0, 0.0, 0.0], [0.0, 3.0, 4.0])],
    ),
    part("right_arm", ROOT, RIGHT_ARM, &[RIGHT_ARM_ANCHOR]),
    part(
        "right_arm_main",
        "right_arm",
        ZERO,
        &[cube([24, 40], [-3.5, 4.5, -2.51], [3.0, 6.0, 5.0])],
    ),
    part(
        "right_arm_pauldron",
        "right_arm_main",
        ZERO,
        &[cube([0, 40], [-5.5, -3.0, -3.0], [6.0, 7.0, 6.0])],
    ),
    part(
        "right_arm_wing_1",
        "right_arm_pauldron",
        rotated(-6.5, -1.0, 0.0, RIGHT_UPPER_WING),
        &[mirrored(cube([40, 35], [0.0, -4.0, 0.0], [0.0, 4.0, 5.0]))],
    ),
    part(
        "right_arm_wing_2",
        "right_arm_pauldron",
        rotated(-6.5, -1.0, 0.0, RIGHT_LOWER_WING),
        &[mirrored(cube([40, 40], [0.0, 0.0, 0.0], [0.0, 3.0, 4.0]))],
    ),
    part(
        "left_leg",
        ROOT,
        LEFT_LEG,
        &[mirrored(cube(
            [0, 75],
            [-2.39, 8.5, -2.49],
            [5.0, 5.0, 5.0],
        ))],
    ),
    part(
        "left_boot_wing_1",
        "left_leg",
        rotated(2.5, 8.5, 0.0, LEFT_UPPER_WING),
        &[cube([40, 40], [0.0, -3.0, 0.0], [0.0, 3.0, 4.0])],
    ),
    part(
        "left_boot_wing_2",
        "left_leg",
        rotated(2.5, 8.5, 0.0, LEFT_LOWER_WING),
        &[cube([40, 44], [0.0, 0.0, 0.0], [0.0, 2.0, 3.0])],
    ),
    part(
        "right_leg",
        ROOT,
        RIGHT_LEG,
        &[cube([0, 75], [-2.61, 8.5, -2.51], [5.0, 5.0, 5.0])],
    ),
    part(
        "right_boot_wing_1",
        "right_leg",
        rotated(-2.6, 8.5, 0.0, RIGHT_UPPER_WING),
        &[mirrored(cube([40, 40], [0.0, -3.0, 0.0], [0.0, 3.0, 4.0]))],
    ),
    part(
        "right_boot_wing_2",
        "right_leg",
        rotated(-2.5, 8.5, 0.0, RIGHT_LOWER_WING),
        &[mirrored(cube([40, 44], [0.0, 0.0, 0.0], [0.0, 2.0, 3.0]))],
    ),
    part("hat", ROOT, ZERO, EMPTY),
];

/// `TerrasteelArmorModel.createInsideMesh`: the leggings (belt and legs).
const TERRASTEEL_INSIDE: &[Part] = &[
    part("head", ROOT, ZERO, EMPTY),
    part("hat", ROOT, ZERO, EMPTY),
    part("left_arm", ROOT, ZERO, EMPTY),
    part("right_arm", ROOT, ZERO, EMPTY),
    part("body", ROOT, ZERO, &[ANCHOR]),
    part(
        "belt",
        "body",
        ZERO,
        &[cube([0, 65], [-4.5, 8.0, -3.0], [9.0, 5.0, 6.0])],
    ),
    part(
        "left_leg",
        ROOT,
        LEFT_LEG,
        &[mirrored(cube(
            [0, 76],
            [-2.39, -0.01, -2.49],
            [5.0, 6.0, 5.0],
        ))],
    ),
    part(
        "right_leg",
        ROOT,
        RIGHT_LEG,
        &[cube([0, 76], [-2.61, -0.01, -2.51], [5.0, 6.0, 5.0])],
    ),
];

/// `TerrasteelArmorModel.createOutsideMesh`: leafed helmet, chestplate with pauldrons, and boots.
const TERRASTEEL_OUTSIDE: &[Part] = &[
    part("head", ROOT, ZERO, &[HEAD_ANCHOR]),
    part(
        "helm",
        "head",
        ZERO,
        &[cube([0, 0], [-4.5, -9.0, -4.5], [9.0, 11.0, 9.0])],
    ),
    part(
        "helm_front",
        "helm",
        ZERO,
        &[cube([36, 0], [-1.5, -10.0, -5.5], [3.0, 8.0, 7.0])],
    ),
    part(
        "helm_leaf_1l",
        "helm",
        rotated(4.5, -6.0, -2.5, [-TILT, -TILT, SWEEP]),
        &[mirrored(cube([56, 14], [0.0, -3.0, -1.0], [2.0, 3.0, 1.0]))],
    ),
    part(
        "helm_leaf_2l",
        "helm",
        rotated(4.5, -6.0, -0.5, [-SWEEP, -SWEEP, FRAC_PI_4]),
        &[mirrored(cube([56, 8], [0.0, -5.0, -1.0], [2.0, 5.0, 1.0]))],
    ),
    part(
        "helm_leaf_3l",
        "helm",
        rotated(4.5, -6.0, 2.5, [-FRAC_PI_4, -FRAC_PI_4, FRAC_PI_4]),
        &[mirrored(cube([56, 0], [0.0, -7.0, -1.0], [2.0, 7.0, 1.0]))],
    ),
    part(
        "helm_leaf_1r",
        "helm",
        rotated(-4.5, -6.0, -2.5, [-TILT, TILT, -SWEEP]),
        &[cube([56, 14], [-2.0, -3.0, -1.0], [2.0, 3.0, 1.0])],
    ),
    part(
        "helm_leaf_2r",
        "helm",
        rotated(-4.5, -6.0, -0.5, [-SWEEP, SWEEP, -FRAC_PI_4]),
        &[cube([56, 8], [-2.0, -5.0, -1.0], [2.0, 5.0, 1.0])],
    ),
    part(
        "helm_leaf_3r",
        "helm",
        rotated(-4.5, -6.0, 2.5, [-FRAC_PI_4, FRAC_PI_4, -FRAC_PI_4]),
        &[cube([56, 0], [-2.0, -7.0, -1.0], [2.0, 7.0, 1.0])],
    ),
    part(
        "helm_branch_1l",
        "helm",
        rotated(2.5, -9.0, -3.5, [SWEEP, TILT, 0.0]),
        &[mirrored(cube([36, 15], [-1.0, -1.0, 0.0], [2.0, 2.0, 7.0]))],
    ),
    part(
        "helm_branch_2l",
        "helm",
        rotated(4.5, -3.0, -2.5, [DEG_5, TILT, 0.0]),
        &[mirrored(cube([36, 15], [-1.0, -1.0, 0.0], [2.0, 2.0, 7.0]))],
    ),
    part(
        "helm_branch_1r",
        "helm",
        rotated(-2.5, -9.0, -3.5, [SWEEP, -TILT, 0.0]),
        &[cube([36, 15], [-1.0, -1.0, 0.0], [2.0, 2.0, 7.0])],
    ),
    part(
        "helm_branch_2r",
        "helm",
        rotated(-4.5, -3.0, -2.5, [DEG_5, -TILT, 0.0]),
        &[cube([36, 15], [-1.0, -1.0, 0.0], [2.0, 2.0, 7.0])],
    ),
    part("body", ROOT, ZERO, &[ANCHOR]),
    part(
        "body_top",
        "body",
        ZERO,
        &[cube([0, 20], [-5.5, 0.0, -3.0], [11.0, 6.0, 6.0])],
    ),
    part(
        "body_bottom",
        "body_top",
        ZERO,
        &[cube([0, 32], [-4.5, 5.0, -2.5], [9.0, 3.0, 5.0])],
    ),
    part("left_arm", ROOT, LEFT_ARM, &[LEFT_ARM_ANCHOR]),
    part(
        "left_arm_main",
        "left_arm",
        ZERO,
        &[mirrored(cube([0, 52], [-1.5, 3.0, -2.49], [5.0, 8.0, 5.0]))],
    ),
    part(
        "left_arm_pauldron",
        "left_arm_main",
        PartPose::offset(1.5, 0.0, 0.0),
        &[mirrored(cube([0, 40], [-1.0, -3.0, -3.0], [6.0, 6.0, 6.0]))],
    ),
    part(
        "left_arm_branch_1",
        "left_arm_pauldron",
        rotated(4.0, -3.0, -1.0, [SWEEP, SWEEP, 0.0]),
        &[mirrored(cube([36, 15], [-1.0, -1.0, 0.0], [2.0, 2.0, 7.0]))],
    ),
    part(
        "left_arm_branch_2",
        "left_arm_pauldron",
        rotated(5.0, -2.0, 0.0, [DEG_5, FRAC_PI_4, 0.0]),
        &[mirrored(cube([36, 24], [-1.0, 0.0, 0.0], [2.0, 2.0, 5.0]))],
    ),
    part("right_arm", ROOT, RIGHT_ARM, &[RIGHT_ARM_ANCHOR]),
    part(
        "right_arm_main",
        "right_arm",
        ZERO,
        &[cube([0, 52], [-3.5, 3.0, -2.51], [5.0, 8.0, 5.0])],
    ),
    part(
        "right_arm_pauldron",
        "right_arm_main",
        PartPose::offset(-1.5, 0.0, 0.0),
        &[cube([0, 40], [-5.0, -3.0, -3.0], [6.0, 6.0, 6.0])],
    ),
    part(
        "right_arm_branch_1",
        "right_arm_pauldron",
        rotated(-4.0, -3.0, -1.0, [SWEEP, -SWEEP, 0.0]),
        &[cube([36, 15], [-1.0, -1.0, 0.0], [2.0, 2.0, 7.0])],
    ),
    part(
        "right_arm_branch_2",
        "right_arm_pauldron",
        rotated(-5.0, -2.0, 0.0, [DEG_5, -FRAC_PI_4, 0.0]),
        &[cube([36, 24], [-1.0, 0.0, 0.0], [2.0, 2.0, 5.0])],
    ),
    part(
        "left_leg",
        ROOT,
        LEFT_LEG,
        &[mirrored(cube(
            [0, 94],
            [-2.39, 8.5, -2.49],
            [5.0, 4.0, 5.0],
        ))],
    ),
    part(
        "left_boot_top",
        "left_leg",
        ZERO,
        &[mirrored(cube(
            [0, 87],
            [-2.39, 6.0, -2.49],
            [6.0, 2.0, 5.0],
        ))],
    ),
    part(
        "left_boot_branch_1",
        "left_boot_top",
        rotated(3.5, 6.0, 0.0, [TILT, TILT, -DEG_5]),
        &[mirrored(cube([36, 15], [-1.0, -1.0, 0.0], [2.0, 2.0, 7.0]))],
    ),
    part(
        "left_boot_branch_2",
        "left_boot_top",
        rotated(2.5, 9.0, 0.0, [DEG_5, FRAC_PI_4, 0.0]),
        &[mirrored(cube([36, 24], [-1.0, -1.0, 0.0], [2.0, 2.0, 5.0]))],
    ),
    part(
        "right_leg",
        ROOT,
        RIGHT_LEG,
        &[cube([0, 94], [-2.61, 8.5, -2.51], [5.0, 4.0, 5.0])],
    ),
    part(
        "right_boot_top",
        "right_leg",
        ZERO,
        &[cube([0, 87], [-3.61, 6.0, -2.51], [6.0, 2.0, 5.0])],
    ),
    part(
        "right_boot_branch_1",
        "right_boot_top",
        rotated(-3.5, 6.0, 0.0, [TILT, -TILT, DEG_5]),
        &[cube([36, 15], [-1.0, -1.0, 0.0], [2.0, 2.0, 7.0])],
    ),
    part(
        "right_boot_branch_2",
        "right_boot_top",
        rotated(-2.5, 9.0, 0.5, [DEG_5, -FRAC_PI_4, 0.0]),
        &[cube([36, 24], [-1.0, -1.0, 0.0], [2.0, 2.0, 5.0])],
    ),
    part("hat", ROOT, ZERO, EMPTY),
];

fn mesh(parts: &[Part]) -> MeshDefinition {
    let mut mesh = MeshDefinition::new();
    let mut ids: HashMap<&str, PartId> = HashMap::from([(ROOT, mesh.root())]);
    for p in parts {
        let cubes = p.cubes.iter().fold(CubeListBuilder::create(), add_cube);
        let parent = ids[p.parent];
        ids.insert(
            p.name,
            mesh.add_or_replace_child(parent, p.name, cubes, p.pose),
        );
    }
    mesh
}

fn add_cube(into: CubeListBuilder, c: &Cube) -> CubeListBuilder {
    let grow = if c.grow {
        CubeDeformation::new(GROW)
    } else {
        CubeDeformation::NONE
    };
    into.set_mirror(c.mirror)
        .add_box_at(c.origin, c.size, grow, c.tex)
}

fn layer(parts: &[Part]) -> LayerDefinition {
    LayerDefinition::create(mesh(parts), TEXTURE_SIZE[0], TEXTURE_SIZE[1])
}

/// One armour set: the leggings mesh and the mesh the other three pieces share.
#[derive(Clone, Copy)]
struct Material {
    name: &'static str,
    inside: &'static [Part],
    outside: &'static [Part],
}

const MATERIALS: [Material; 4] = [
    Material {
        name: "manasteel",
        inside: MANASTEEL_INSIDE,
        outside: MANASTEEL_OUTSIDE,
    },
    Material {
        name: "manaweave",
        inside: MANAWEAVE_INSIDE,
        outside: MANAWEAVE_OUTSIDE,
    },
    Material {
        name: "elementium",
        inside: ELEMENTIUM_INSIDE,
        outside: ELEMENTIUM_OUTSIDE,
    },
    Material {
        name: "terrasteel",
        inside: TERRASTEEL_INSIDE,
        outside: TERRASTEEL_OUTSIDE,
    },
];

fn item_id(material: &Material, slot: usize) -> String {
    format!("botania:{}_{}", material.name, SLOTS[slot])
}

/// The equipment-asset sprite of a material's layer kind (docs/slices/s7.md §8.4).
fn sprite(material: &Material, leggings: bool) -> String {
    let kind = if leggings {
        "humanoid_leggings"
    } else {
        "humanoid"
    };
    format!("botania:entity/equipment/{kind}/{}", material.name)
}

/// One worn piece: its tree for every layer, and the texture override per layer kind.
struct PieceExtensions {
    model: ArmorModelRef,
    humanoid: ArmorTextureRef,
    leggings: ArmorTextureRef,
}

impl ClientItemExtensions for PieceExtensions {
    fn armor_layer_model(
        &self,
        _: &dyn ClientHost,
        _: &ItemStackView<'_>,
        _: EquipmentLayerType,
        _: &EquipmentLayer<'_>,
        _: u32,
    ) -> ArmorModelRef {
        self.model
    }

    fn armor_texture(
        &self,
        _: &dyn ClientHost,
        _: &ItemStackView<'_>,
        layer_type: EquipmentLayerType,
        _: &EquipmentLayer<'_>,
        _: &str,
    ) -> ArmorTextureRef {
        match layer_type {
            EquipmentLayerType::HumanoidLeggings => self.leggings,
            _ => self.humanoid,
        }
    }
}

fn texture(reg: &mut dyn ClientItemExtensionsRegistrar, name: &str) -> ArmorTextureRef {
    reg.register_texture(name).unwrap_or_else(|e| {
        eprintln!("[botania] armour texture {name} refused, keeping the equipment asset's: {e}");
        ArmorTextureRef::DEFAULT
    })
}

/// Registers the trees and textures; the pieces come back in `item_ids()` order, skipping a refused material.
fn build_extensions(
    reg: &mut dyn ClientItemExtensionsRegistrar,
) -> Vec<(usize, Arc<PieceExtensions>)> {
    let mut built = Vec::new();
    for (m, material) in MATERIALS.iter().enumerate() {
        let inside = reg.register_model(
            &format!("botania:{}_inside", material.name),
            &layer(material.inside).bake_root(),
        );
        let outside = reg.register_model(
            &format!("botania:{}_outside", material.name),
            &layer(material.outside).bake_root(),
        );
        let (inside, outside) = match (inside, outside) {
            (Ok(inside), Ok(outside)) => (inside, outside),
            (a, b) => {
                let why = a.err().or(b.err()).unwrap_or_default();
                eprintln!("[botania] {} armour model refused: {why}", material.name);
                continue;
            }
        };
        let humanoid = texture(reg, &sprite(material, false));
        let leggings = texture(reg, &sprite(material, true));
        for slot in 0..SLOTS.len() {
            let model = if slot == LEGGINGS { inside } else { outside };
            built.push((
                m * SLOTS.len() + slot,
                Arc::new(PieceExtensions {
                    model,
                    humanoid,
                    leggings,
                }),
            ));
        }
    }
    built
}

static KEYS: OnceLock<Vec<ItemKey>> = OnceLock::new();

fn item_ids() -> Vec<String> {
    MATERIALS
        .iter()
        .flat_map(|m| (0..SLOTS.len()).map(move |slot| item_id(m, slot)))
        .collect()
}

pub struct ArmorRenderModule;

impl BotaniaModule for ArmorRenderModule {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let _ = KEYS.set(item_ids().iter().map(|id| r.item_key(id)).collect());
    }

    fn register_client_item_extensions(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterClientItemExtensionsEvent<'_>,
    ) {
        let Some(keys) = KEYS.get() else { return };
        let reg = &mut *event.extensions;
        for (index, extensions) in build_extensions(reg) {
            if let Err(e) = reg.client_item_extensions(keys[index], extensions) {
                eprintln!("[botania] armour extensions for {index} refused: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::ModelPart;

    const HUMANOID_PARTS: [&str; 7] = [
        "head",
        "hat",
        "body",
        "left_arm",
        "right_arm",
        "left_leg",
        "right_leg",
    ];

    #[derive(Default)]
    struct Recorder {
        models: Vec<String>,
        textures: Vec<String>,
        refuse_textures: bool,
    }

    impl ClientItemExtensionsRegistrar for Recorder {
        fn register_model(
            &mut self,
            name: &str,
            model: &ModelPart,
        ) -> Result<ArmorModelRef, String> {
            if self.models.iter().any(|m| m == name) {
                return Err(format!("duplicate {name}"));
            }
            assert!(model.get_child("head").is_some());
            self.models.push(name.to_owned());
            Ok(ArmorModelRef::__new(1, self.models.len() as u32))
        }

        fn register_texture(&mut self, name: &str) -> Result<ArmorTextureRef, String> {
            if self.refuse_textures {
                return Err(format!("unknown {name}"));
            }
            self.textures.push(name.to_owned());
            Ok(ArmorTextureRef::__new(1, self.textures.len() as u32))
        }

        fn client_item_extensions(
            &mut self,
            _: ItemKey,
            _: Arc<dyn ClientItemExtensions>,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    fn all_tables() -> [(&'static str, &'static [Part]); 8] {
        [
            ("manasteel inside", MANASTEEL_INSIDE),
            ("manasteel outside", MANASTEEL_OUTSIDE),
            ("manaweave inside", MANAWEAVE_INSIDE),
            ("manaweave outside", MANAWEAVE_OUTSIDE),
            ("elementium inside", ELEMENTIUM_INSIDE),
            ("elementium outside", ELEMENTIUM_OUTSIDE),
            ("terrasteel inside", TERRASTEEL_INSIDE),
            ("terrasteel outside", TERRASTEEL_OUTSIDE),
        ]
    }

    fn walk<'a>(part: &'a ModelPart, out: &mut Vec<&'a ModelPart>) {
        out.push(part);
        for (_, child) in part.children() {
            walk(child, out);
        }
    }

    fn flatten(root: &ModelPart) -> Vec<&ModelPart> {
        let mut out = Vec::new();
        walk(root, &mut out);
        out
    }

    #[test]
    fn every_table_has_the_humanoid_parts_under_the_root() {
        for (label, table) in all_tables() {
            let root = layer(table).bake_root();
            for name in HUMANOID_PARTS {
                assert!(root.get_child(name).is_some(), "{label}: no {name}");
            }
        }
    }

    #[test]
    fn part_names_are_unique_and_parents_come_first() {
        for (label, table) in all_tables() {
            let mut seen = vec![ROOT];
            for p in table {
                assert!(!seen.contains(&p.name), "{label}: {} twice", p.name);
                assert!(
                    seen.contains(&p.parent),
                    "{label}: {} before its parent",
                    p.name
                );
                seen.push(p.name);
            }
        }
    }

    #[test]
    fn part_counts_match_the_upstream_trees() {
        let counts = all_tables().map(|(_, t)| flatten(&layer(t).bake_root()).len());
        assert_eq!(counts, [9, 21, 10, 15, 9, 28, 9, 36]);
    }

    #[test]
    fn cube_texture_footprints_stay_inside_64_by_128() {
        for (label, table) in all_tables() {
            for p in table {
                for c in p.cubes {
                    let [w, h, d] = c.size.map(|s| s as i32);
                    assert_eq!(c.size, [w as f32, h as f32, d as f32], "{label} {}", p.name);
                    assert!(c.tex[0] >= 0 && c.tex[1] >= 0, "{label} {}", p.name);
                    assert!(c.tex[0] + 2 * (w + d) <= 64, "{label} {} wide", p.name);
                    assert!(c.tex[1] + d + h <= 128, "{label} {} tall", p.name);
                }
            }
        }
    }

    #[test]
    fn baked_uvs_are_normalised_into_the_unit_square() {
        for (label, table) in all_tables() {
            let root = layer(table).bake_root();
            for part in flatten(&root) {
                for polygon in &part.polygons {
                    for v in &polygon.vertices {
                        assert!((0.0..=1.0).contains(&v.u), "{label}: u {}", v.u);
                        assert!((0.0..=1.0).contains(&v.v), "{label}: v {}", v.v);
                    }
                }
            }
        }
    }

    #[test]
    fn every_cube_bakes_six_faces() {
        for (label, table) in all_tables() {
            let root = layer(table).bake_root();
            let baked: usize = flatten(&root).iter().map(|p| p.polygons.len()).sum();
            let cubes: usize = table.iter().map(|p| p.cubes.len()).sum();
            assert_eq!(baked, cubes * 6, "{label}");
        }
    }

    fn find<'a>(part: &'a ModelPart, name: &str) -> Option<&'a ModelPart> {
        part.get_child(name)
            .or_else(|| part.children().find_map(|(_, c)| find(c, name)))
    }

    fn extent(part: &ModelPart, axis: usize) -> (f32, f32) {
        part.polygons
            .iter()
            .flat_map(|p| p.vertices.iter().map(move |v| v.pos[axis]))
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
    }

    #[test]
    fn leg_and_arm_roots_sit_where_upstream_pins_them() {
        let pins = [
            ("manasteel inside", MANASTEEL_INSIDE, [1.9, -1.9]),
            ("manasteel outside", MANASTEEL_OUTSIDE, [1.9, -2.0]),
            ("manaweave inside", MANAWEAVE_INSIDE, [1.9, -1.9]),
            ("manaweave outside", MANAWEAVE_OUTSIDE, [1.9, -1.9]),
            ("elementium inside", ELEMENTIUM_INSIDE, [1.9, -1.9]),
            ("elementium outside", ELEMENTIUM_OUTSIDE, [1.9, -1.9]),
            ("terrasteel inside", TERRASTEEL_INSIDE, [1.9, -1.9]),
            ("terrasteel outside", TERRASTEEL_OUTSIDE, [1.9, -1.9]),
        ];
        for (label, table, [left, right]) in pins {
            let root = layer(table).bake_root();
            for (name, x) in [("left_leg", left), ("right_leg", right)] {
                let leg = root.get_child(name).unwrap();
                assert_eq!((leg.x, leg.y, leg.z), (x, 12.0, 0.0), "{label} {name}");
            }
        }
        let root = layer(MANAWEAVE_OUTSIDE).bake_root();
        assert_eq!(root.get_child("left_arm").unwrap().x, 4.0);
        assert_eq!(root.get_child("right_arm").unwrap().x, -4.0);
    }

    #[test]
    fn mirrored_cubes_keep_their_grown_extent() {
        let root = layer(MANAWEAVE_OUTSIDE).bake_root();
        let (lo, hi) = extent(root.get_child("left_leg").unwrap(), 0);
        assert!((lo + 2.39 + GROW).abs() < 1e-4 && (hi - 2.61 - GROW).abs() < 1e-4);
        let (lo, hi) = extent(root.get_child("right_leg").unwrap(), 0);
        assert!((lo + 2.61 + GROW).abs() < 1e-4 && (hi - 2.39 - GROW).abs() < 1e-4);
    }

    #[test]
    fn growth_is_applied_only_where_upstream_grows() {
        let root = layer(MANASTEEL_OUTSIDE).bake_root();
        let (lo, hi) = extent(find(&root, "body_top").unwrap(), 1);
        assert!((hi - lo - 6.0 - 2.0 * GROW).abs() < 1e-4);
        let (lo, hi) = extent(find(&root, "body_bottom").unwrap(), 1);
        assert!((hi - lo - 3.0).abs() < 1e-4);
    }

    #[test]
    fn elementium_wings_hang_off_their_upstream_parents() {
        let root = layer(ELEMENTIUM_OUTSIDE).bake_root();
        let wings = [
            ("helm", "helm_wing_1l", [4.5, -6.0, -0.5]),
            ("helm", "helm_wing_2l", [4.5, -6.0, -0.5]),
            ("helm", "helm_wing_1r", [-4.5, -6.0, -0.5]),
            ("helm", "helm_wing_2r", [-4.5, -6.0, -0.5]),
            ("left_arm_pauldron", "left_arm_wing_1", [6.0, -1.0, 0.0]),
            ("left_arm_pauldron", "left_arm_wing_2", [6.0, -1.0, 0.0]),
            ("right_arm_pauldron", "right_arm_wing_1", [-6.5, -1.0, 0.0]),
            ("right_arm_pauldron", "right_arm_wing_2", [-6.5, -1.0, 0.0]),
            ("left_leg", "left_boot_wing_1", [2.5, 8.5, 0.0]),
            ("left_leg", "left_boot_wing_2", [2.5, 8.5, 0.0]),
            ("right_leg", "right_boot_wing_1", [-2.6, 8.5, 0.0]),
            ("right_leg", "right_boot_wing_2", [-2.5, 8.5, 0.0]),
        ];
        for (parent, name, at) in wings {
            let wing = find(&root, parent).unwrap().get_child(name).unwrap();
            assert_eq!([wing.x, wing.y, wing.z], at, "{name}");
        }
    }

    #[test]
    fn elementium_flat_wings_are_only_as_thick_as_the_growth() {
        let root = layer(ELEMENTIUM_OUTSIDE).bake_root();
        for name in ["left_arm_wing_1", "right_boot_wing_2"] {
            let (lo, hi) = extent(find(&root, name).unwrap(), 0);
            assert!((hi - lo - 2.0 * GROW).abs() < 1e-4, "{name}");
        }
    }

    #[test]
    fn terrasteel_foliage_hangs_off_its_upstream_parents() {
        let root = layer(TERRASTEEL_OUTSIDE).bake_root();
        let foliage = [
            ("helm", "helm_leaf_1l", [4.5, -6.0, -2.5]),
            ("helm", "helm_leaf_3l", [4.5, -6.0, 2.5]),
            ("helm", "helm_leaf_2r", [-4.5, -6.0, -0.5]),
            ("helm", "helm_branch_1l", [2.5, -9.0, -3.5]),
            ("helm", "helm_branch_2r", [-4.5, -3.0, -2.5]),
            ("left_arm_pauldron", "left_arm_branch_1", [4.0, -3.0, -1.0]),
            ("left_arm_pauldron", "left_arm_branch_2", [5.0, -2.0, 0.0]),
            (
                "right_arm_pauldron",
                "right_arm_branch_1",
                [-4.0, -3.0, -1.0],
            ),
            ("left_boot_top", "left_boot_branch_2", [2.5, 9.0, 0.0]),
            ("right_boot_top", "right_boot_branch_2", [-2.5, 9.0, 0.5]),
        ];
        for (parent, name, at) in foliage {
            let part = find(&root, parent).unwrap().get_child(name).unwrap();
            assert_eq!([part.x, part.y, part.z], at, "{name}");
        }
    }

    #[test]
    fn terrasteel_leaves_fan_out_in_steps_of_15_degrees() {
        let root = layer(TERRASTEEL_OUTSIDE).bake_root();
        let helm = root.get_child("head").unwrap().get_child("helm").unwrap();
        let leaves = [
            ("helm_leaf_1l", [-TILT, -TILT, FRAC_PI_6]),
            ("helm_leaf_2l", [-FRAC_PI_6, -FRAC_PI_6, FRAC_PI_4]),
            ("helm_leaf_3l", [-FRAC_PI_4, -FRAC_PI_4, FRAC_PI_4]),
            ("helm_leaf_1r", [-TILT, TILT, -FRAC_PI_6]),
            ("helm_leaf_2r", [-FRAC_PI_6, FRAC_PI_6, -FRAC_PI_4]),
            ("helm_leaf_3r", [-FRAC_PI_4, FRAC_PI_4, -FRAC_PI_4]),
        ];
        for (name, [x, y, z]) in leaves {
            let leaf = helm.get_child(name).unwrap();
            assert_eq!([leaf.x_rot, leaf.y_rot, leaf.z_rot], [x, y, z], "{name}");
        }
    }

    #[test]
    fn terrasteel_branch_tilts_mirror_between_the_sides() {
        let root = layer(TERRASTEEL_OUTSIDE).bake_root();
        let pairs = [
            ("helm", "helm_branch_1l", "helm_branch_1r"),
            ("helm", "helm_branch_2l", "helm_branch_2r"),
            (
                "left_arm_pauldron",
                "left_arm_branch_1",
                "right_arm_branch_1",
            ),
            (
                "left_arm_pauldron",
                "left_arm_branch_2",
                "right_arm_branch_2",
            ),
        ];
        for (parent, left, right) in pairs {
            let left_part = find(&root, left).unwrap();
            let right_part = find(&root, right).unwrap();
            assert_eq!(left_part.x, -right_part.x, "{left}");
            assert_eq!(left_part.x_rot, right_part.x_rot, "{left}");
            assert_eq!(left_part.y_rot, -right_part.y_rot, "{left}");
            assert!(find(&root, parent).is_some(), "{parent}");
        }
    }

    #[test]
    fn terrasteel_helm_is_eleven_tall_and_the_chest_plate_is_wider_than_elementium() {
        let terra = layer(TERRASTEEL_OUTSIDE).bake_root();
        let (lo, hi) = extent(find(&terra, "helm").unwrap(), 1);
        assert!((hi - lo - 11.0 - 2.0 * GROW).abs() < 1e-4);
        let (lo, hi) = extent(find(&terra, "body_top").unwrap(), 0);
        assert!((hi - lo - 11.0 - 2.0 * GROW).abs() < 1e-4);
        let elementium = layer(ELEMENTIUM_OUTSIDE).bake_root();
        let (lo, hi) = extent(find(&elementium, "body_top").unwrap(), 0);
        assert!(hi - lo < 11.0);
    }

    #[test]
    fn terrasteel_belt_and_leg_cubes_sit_on_the_65_and_76_texture_rows() {
        let cube_at = |table: &'static [Part], name: &str| {
            table
                .iter()
                .find(|p| p.name == name)
                .and_then(|p| p.cubes.first().copied())
                .unwrap()
        };
        assert_eq!(cube_at(TERRASTEEL_INSIDE, "belt").tex, [0, 65]);
        assert_eq!(cube_at(TERRASTEEL_INSIDE, "left_leg").tex, [0, 76]);
        assert_eq!(cube_at(TERRASTEEL_INSIDE, "right_leg").tex, [0, 76]);
        assert_eq!(cube_at(TERRASTEEL_OUTSIDE, "left_leg").tex, [0, 94]);
        assert_eq!(cube_at(TERRASTEEL_OUTSIDE, "left_boot_top").tex, [0, 87]);
    }

    #[test]
    fn terrasteel_legs_start_a_hundredth_above_the_hip_like_upstream() {
        let root = layer(TERRASTEEL_INSIDE).bake_root();
        let (lo, _) = extent(root.get_child("left_leg").unwrap(), 1);
        assert!((lo + 0.01 + GROW).abs() < 1e-4);
    }

    #[test]
    fn terrasteel_mirrored_cubes_come_in_opposite_pairs() {
        for (left, right) in [
            ("left_arm_main", "right_arm_main"),
            ("left_arm_pauldron", "right_arm_pauldron"),
            ("left_boot_top", "right_boot_top"),
            ("helm_leaf_1l", "helm_leaf_1r"),
            ("helm_branch_2l", "helm_branch_2r"),
        ] {
            let mirror_of = |name: &str| {
                TERRASTEEL_OUTSIDE
                    .iter()
                    .find(|p| p.name == name)
                    .map(|p| p.cubes[0].mirror)
                    .unwrap()
            };
            assert!(mirror_of(left), "{left}");
            assert!(!mirror_of(right), "{right}");
        }
    }

    #[test]
    fn registers_two_trees_and_two_sprites_per_material() {
        let mut reg = Recorder::default();
        let built = build_extensions(&mut reg);
        assert_eq!(
            reg.models,
            [
                "botania:manasteel_inside",
                "botania:manasteel_outside",
                "botania:manaweave_inside",
                "botania:manaweave_outside",
                "botania:elementium_inside",
                "botania:elementium_outside",
                "botania:terrasteel_inside",
                "botania:terrasteel_outside"
            ]
        );
        assert_eq!(
            reg.textures,
            [
                "botania:entity/equipment/humanoid/manasteel",
                "botania:entity/equipment/humanoid_leggings/manasteel",
                "botania:entity/equipment/humanoid/manaweave",
                "botania:entity/equipment/humanoid_leggings/manaweave",
                "botania:entity/equipment/humanoid/elementium",
                "botania:entity/equipment/humanoid_leggings/elementium",
                "botania:entity/equipment/humanoid/terrasteel",
                "botania:entity/equipment/humanoid_leggings/terrasteel"
            ]
        );
        assert_eq!(
            built.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            (0..16).collect::<Vec<_>>()
        );
    }

    #[test]
    fn leggings_take_the_inside_tree_and_the_rest_the_outside_one() {
        let mut reg = Recorder::default();
        let built = build_extensions(&mut reg);
        for (index, piece) in &built {
            let material = index / SLOTS.len();
            let expected = if index % SLOTS.len() == LEGGINGS {
                1
            } else {
                2
            } + 2 * material as u32;
            assert_eq!(
                piece.model,
                ArmorModelRef::__new(1, expected),
                "piece {index}"
            );
            assert_eq!(
                piece.humanoid,
                ArmorTextureRef::__new(1, 1 + 2 * material as u32)
            );
            assert_eq!(
                piece.leggings,
                ArmorTextureRef::__new(1, 2 + 2 * material as u32)
            );
        }
    }

    #[test]
    fn a_refused_texture_keeps_the_equipment_asset_texture() {
        let mut reg = Recorder {
            refuse_textures: true,
            ..Recorder::default()
        };
        let built = build_extensions(&mut reg);
        assert_eq!(built.len(), 16);
        assert!(
            built
                .iter()
                .all(|(_, p)| p.humanoid == ArmorTextureRef::DEFAULT
                    && p.leggings == ArmorTextureRef::DEFAULT)
        );
    }

    #[test]
    fn a_refused_model_skips_only_that_material() {
        let mut reg = Recorder::default();
        reg.models.push("botania:manasteel_inside".to_owned());
        let built = build_extensions(&mut reg);
        assert_eq!(
            built.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            (4..16).collect::<Vec<_>>()
        );
    }

    #[test]
    fn item_ids_cover_the_sixteen_pieces() {
        let ids = item_ids();
        assert_eq!(ids.len(), 16);
        assert_eq!(ids[0], "botania:manasteel_helmet");
        assert_eq!(ids[2], "botania:manasteel_leggings");
        assert_eq!(ids[7], "botania:manaweave_boots");
        assert_eq!(
            ids[8..12],
            [
                "botania:elementium_helmet",
                "botania:elementium_chestplate",
                "botania:elementium_leggings",
                "botania:elementium_boots"
            ]
        );
        assert_eq!(
            ids[12..],
            [
                "botania:terrasteel_helmet",
                "botania:terrasteel_chestplate",
                "botania:terrasteel_leggings",
                "botania:terrasteel_boots"
            ]
        );
    }
}

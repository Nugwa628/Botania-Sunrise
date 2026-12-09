// Pure Botania mana arithmetic (standalone crate lib, injected as
// `crate::game::botania`). No game access lives here: the endoflame's fuel burn
// and mana trickle, the spreader's burst and its loss over flight, the pool's
// capacity, and the flower-to-spreader link.
//
// Every number below is upstream's own, read from VazkiiMods/Botania at
// `release-1.20.1-456`:
//
// - `EndoflameBlockEntity`: `getMaxMana()` 300, `addMana(3)` every second tick
//   (`ticksExisted % 2 == 0`), `RANGE` 3, `FUEL_CAP` 32000, and
//   `burnTime = min(FUEL_CAP, smeltingBurnTime) / 2`.
// - `GeneratingFlowerBlockEntity`: `LINK_RANGE` 6 and `emptyManaIntoCollector`
//   (the flower pushes everything it holds into its bound spreader each tick).
// - `ManaSpreaderBlock.Variant.MANA`: `burstMana` 160, `manaCapacity` 1000,
//   `preLossTicks` 60, `lossPerTick` 4, `motionModifier` 1.
// - `ManaBurstEntity`: velocity `0.4 / 2` blocks a tick and, from flight tick
//   `ticksBeforeManaLoss` on, `manaLossPerTick` mana a tick.
// - `ManaPoolBlockEntity`: `MAX_MANA` 1,000,000.
//
// See `../../FINDINGS.md` for the file-and-line record.

use crate::content::burst::BurstState;
use crate::content::lens::{self, BurstProps, LensKind};

/// `EndoflameBlockEntity.getMaxMana()`: the flower's own buffer.
pub const ENDOFLAME_MAX_MANA: i32 = 300;
/// `EndoflameBlockEntity.tickFlower`'s `addMana(3)`.
pub const ENDOFLAME_MANA_PER_ADD: i32 = 3;
/// The `ticksExisted % 2 == 0` gate on that add.
pub const ENDOFLAME_ADD_PERIOD: u32 = 2;
/// `EndoflameBlockEntity.FUEL_CAP`: the longest burn a single item may give.
pub const ENDOFLAME_FUEL_CAP: u32 = 32_000;
/// `EndoflameBlockEntity.RANGE`: the square the flower picks items up from.
pub const ENDOFLAME_RANGE: i32 = 3;
/// `GeneratingFlowerBlockEntity.LINK_RANGE`: how far a flower reaches a spreader.
pub const FLOWER_LINK_RANGE: i32 = 6;
/// `ManaSpreaderBlock.Variant.MANA.manaCapacity`.
pub const SPREADER_CAPACITY: i32 = 1000;
/// `ManaSpreaderBlock.Variant.MANA.burstMana`.
pub const SPREADER_BURST_MANA: i32 = 160;
/// `ManaSpreaderBlock.Variant.MANA.preLossTicks`: flight ticks at full mana.
pub const BURST_PRE_LOSS_TICKS: u32 = 60;
/// `ManaSpreaderBlock.Variant.MANA.lossPerTick`.
pub const BURST_LOSS_PER_TICK: i32 = 4;
/// `ManaPoolBlockEntity.MAX_MANA`.
pub const POOL_CAPACITY: i32 = 1_000_000;
/// `calculateBurstVelocity`'s `0.4F / 2D` as Java widens it: 0.20000000298023224 blocks a tick.
pub const BURST_SPEED: f64 = 0.4_f32 as f64 / 2.0;
/// `ManaBurstEntity`'s spawn point in the spreader's block (`Burst:142`); below the half-height pool's top.
pub const BURST_ORIGIN: [f64; 3] = [0.5, 0.499_023_437_5, 0.5];
/// `ManaSpreaderBlock.Variant.MANA`'s burst colour.
pub const BURST_COLOR: u32 = 0x0020_FF20;
/// `spreaderTraceTime`'s default: the most ticks the simulated burst flies.
pub const BURST_TRACE_TICKS: u32 = 400;
/// `ManaSpreaderBlockEntity.pingback`'s `pingbackTicks`.
pub const PINGBACK_TICKS: i32 = 20;

/// The next dropped item the flower may burn, as the world reads it.
pub trait FuelSource {
    /// The item's smelting burn time in ticks, `None` when the item may not be
    /// burned at all (`EndoflameBlockEntity.getBurnTime`: an empty stack, a mana
    /// spreader item, or an item with no smelting recipe).
    fn peek(&self) -> Option<u32>;
    /// `EntityHelper.shrinkItem`: take one item out of the stack.
    fn take(&mut self);
}

/// What one tick of the flower did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EndoflameTick {
    /// Mana the flower added to its own buffer this tick (0 or 3).
    pub added: i32,
    /// Items taken out of the world this tick (0 or 1).
    pub taken: u32,
    /// The burn time the item it took this tick gives, in ticks.
    pub ignited: u32,
}

/// `EndoflameBlockEntity`'s saved state: its mana, the burn left, and the
/// `ticksExisted` its `% 2` gate reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Endoflame {
    /// Mana in the flower (0..=`ENDOFLAME_MAX_MANA`).
    pub mana: i32,
    /// Burn ticks left; upstream's `burnTime`.
    pub burn_time: u32,
    /// `BlockEntity.ticksExisted`, saved so the parity survives a reload.
    pub age: u32,
}

impl Endoflame {
    /// An empty flower.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The mana the flower can still take.
    #[must_use]
    pub fn room(&self) -> i32 {
        ENDOFLAME_MAX_MANA.saturating_sub(self.mana).max(0)
    }

    /// One server tick of `tickFlower`: spend a burn tick, add 3 mana on the
    /// flower's even ticks while it burns, and take the next burnable item when
    /// the burn has run out and the flower has room.
    ///
    /// Upstream's order is kept exactly: the burn is decremented *first*, the
    /// mana is added only while `burnTime > 0` afterwards, and the fuel scan
    /// runs in the same tick the burn reaches zero, so a coal is picked up on
    /// the tick after the previous one ended.
    pub fn tick(&mut self, fuel: &mut impl FuelSource) -> EndoflameTick {
        let mut tick = EndoflameTick::default();
        let was_burning = self.burn_time > 0;
        if was_burning {
            self.burn_time -= 1;
        }
        if self.burn_time > 0 && self.age.is_multiple_of(ENDOFLAME_ADD_PERIOD) {
            let added = ENDOFLAME_MANA_PER_ADD.min(self.room());
            self.mana += added;
            tick.added = added;
        }
        if self.burn_time == 0
            && self.mana < ENDOFLAME_MAX_MANA
            && let Some(burn_time) = fuel.peek().filter(|burn| *burn > 0)
        {
            fuel.take();
            tick.taken = 1;
            self.burn_time = fuel_burn_ticks(burn_time);
            tick.ignited = self.burn_time;
        }
        self.age = self.age.wrapping_add(1);
        tick
    }

    /// `GeneratingFlowerBlockEntity.emptyManaIntoCollector`: hand everything the
    /// flower holds to its spreader, as far as the spreader has room.
    pub fn empty_into(&mut self, collector_mana: i32, collector_capacity: i32) -> i32 {
        let room = collector_capacity.saturating_sub(collector_mana).max(0);
        let moved = self.mana.clamp(0, room);
        self.mana -= moved;
        moved
    }
}

/// `EndoflameBlockEntity`: `min(FUEL_CAP, burnTime) / 2`.
#[must_use]
pub fn fuel_burn_ticks(smelting_burn_time: u32) -> u32 {
    smelting_burn_time.min(ENDOFLAME_FUEL_CAP) / 2
}

/// The spreader's saved state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spreader {
    /// Mana in the spreader (0..=`capacity`).
    pub mana: i32,
    /// Per-variant capacity (defaults to [`SPREADER_CAPACITY`]).
    pub capacity: i32,
    /// `canShootBurst`: false while a burst of this spreader's is in flight.
    pub can_shoot: bool,
    /// Flight ticks left for the burst in flight.
    pub ticks_left: u32,
    /// The mana that burst started with.
    pub payload: i32,
    /// The mana that burst will hand its receiver when it lands, after its loss.
    pub arrival: i32,
}

impl Default for Spreader {
    fn default() -> Self {
        Self {
            mana: 0,
            capacity: SPREADER_CAPACITY,
            can_shoot: true,
            ticks_left: 0,
            payload: 0,
            arrival: 0,
        }
    }
}

impl Spreader {
    /// An empty spreader.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The mana the spreader can still take.
    #[must_use]
    pub fn room(&self) -> i32 {
        self.capacity.saturating_sub(self.mana).max(0)
    }

    /// `ManaSpreaderBlockEntity.receiveMana`.
    pub fn receive(&mut self, mana: i32) -> i32 {
        let before = self.mana;
        self.mana = self.mana.saturating_add(mana).clamp(0, self.capacity);
        self.mana - before
    }
}

/// `ManaSpreaderBlock.setPlacedBy`: a spreader fires the way its placer looked
/// (place it facing the pool). Upstream stores that as a `rotationX` /
/// `rotationY` degree pair, and `ManaBurstEntity.calculateBurstVelocity` reads
/// the pair back into one of the six axes; `rotation_for_aim` is that pair and
/// `aim_direction` is the inverse.
#[must_use]
pub fn aim_direction(rotation_x: f32, rotation_y: f32) -> [i32; 3] {
    if rotation_y <= -45.0 {
        [0, -1, 0]
    } else if rotation_y >= 45.0 {
        [0, 1, 0]
    } else if (135.0..225.0).contains(&rotation_x) {
        [1, 0, 0]
    } else if (225.0..315.0).contains(&rotation_x) {
        [0, 0, -1]
    } else if (45.0..135.0).contains(&rotation_x) {
        [0, 0, 1]
    } else {
        [-1, 0, 0]
    }
}

/// The `rotationX` / `rotationY` upstream's `setPlacedBy` stores for an aim.
#[must_use]
pub fn rotation_for_aim(aim: [i32; 3]) -> (f32, f32) {
    match aim {
        [0, -1, 0] => (0.0, -90.0),
        [0, 1, 0] => (0.0, 90.0),
        [0, 0, -1] => (270.0, 0.0),
        [0, 0, 1] => (90.0, 0.0),
        [1, 0, 0] => (180.0, 0.0),
        _ => (0.0, 0.0),
    }
}

/// `Direction.orderedByNearest(placer)[0]`: the axis closest to the player's
/// look, from their yaw and pitch in degrees (the direction the spreader fires).
#[must_use]
pub fn aim_away_from(yaw: f32, pitch: f32) -> [i32; 3] {
    let yaw = yaw.to_radians();
    let pitch = pitch.to_radians();
    let look = [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    let axes = [
        (look[0].abs(), [1, 0, 0]),
        (look[1].abs(), [0, 1, 0]),
        (look[2].abs(), [0, 0, 1]),
    ];
    let mut best = axes[0];
    for axis in axes {
        if axis.0 > best.0 {
            best = axis;
        }
    }
    let [x, y, z] = best.1;
    let sign = if look[0] * f32::from(x as i8)
        + look[1] * f32::from(y as i8)
        + look[2] * f32::from(z as i8)
        >= 0.0
    {
        1
    } else {
        -1
    };
    [x * sign, y * sign, z * sign]
}

/// A mana pool's saved state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pool {
    /// Mana held (0..=`POOL_CAPACITY`).
    pub mana: i32,
}

impl Pool {
    /// An empty pool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The mana the pool can still take.
    #[must_use]
    pub fn room(&self) -> i32 {
        POOL_CAPACITY.saturating_sub(self.mana).max(0)
    }

    /// `ManaPoolBlockEntity.receiveMana`: clamped to the pool's capacity, a
    /// negative amount drains it. Answers what was actually taken.
    pub fn receive(&mut self, mana: i32) -> i32 {
        let before = self.mana;
        self.mana = self.mana.saturating_add(mana).clamp(0, POOL_CAPACITY);
        self.mana - before
    }

    /// `isFull`: a pool at its capacity takes no burst.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.mana >= POOL_CAPACITY
    }
}

/// A spreader's firing lock beyond `canShootBurst`: the burst it waits for and its watchdog.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BurstLock {
    /// The UUID of the burst this spreader fired last (upstream's shooter identity).
    pub burst: Option<u128>,
    /// `pingbackTicks`: ticks until the watchdog looks for the burst.
    pub pingback_ticks: i32,
    /// `lastPingbackX/Y/Z`: where the burst last pinged from.
    pub last_pingback: [f64; 3],
}

/// What the spreader's watchdog does this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Watchdog {
    /// Nothing to do (free, or still counting down).
    Idle,
    /// Look for the burst within ±0.5 of this point, then [`Spreader::watchdog_found`].
    Search([f64; 3]),
}

impl Spreader {
    /// `tryShootBurst`'s gate: free, the lens's whole burst stored (`getBurst`, `SpreaderBE:503`), and `gate` open.
    #[must_use]
    pub fn ready_to_fire(&self, burst_mana: i32, gate: bool) -> bool {
        self.can_shoot && self.mana >= burst_mana && gate
    }

    /// The fire itself: take the burst's `burst_mana`, lock on `burst` and ping it from `at` (`SpreaderBE:441–446`).
    pub fn fire(&mut self, lock: &mut BurstLock, burst: u128, at: [f64; 3], burst_mana: i32) {
        self.mana -= burst_mana;
        lock.burst = Some(burst);
        self.pingback(lock, burst, at);
    }

    /// `pingback`: a live burst of this spreader's keeps it locked. Answers whether `burst` is its own.
    pub fn pingback(&mut self, lock: &mut BurstLock, burst: u128, at: [f64; 3]) -> bool {
        if lock.burst != Some(burst) {
            return false;
        }
        self.can_shoot = false;
        lock.pingback_ticks = PINGBACK_TICKS;
        lock.last_pingback = at;
        true
    }

    /// The burst's `remove`: its own burst gone, the spreader may fire again. Answers whether it was its own.
    pub fn release(&mut self, lock: &BurstLock, burst: u128) -> bool {
        if lock.burst != Some(burst) {
            return false;
        }
        self.can_shoot = true;
        true
    }

    /// `commonTick`'s watchdog (`SpreaderBE:194–217`): count down, then look for the burst.
    pub fn watchdog(&mut self, lock: &mut BurstLock) -> Watchdog {
        if self.can_shoot {
            Watchdog::Idle
        } else if lock.pingback_ticks <= 0 {
            Watchdog::Search(lock.last_pingback)
        } else {
            lock.pingback_ticks -= 1;
            Watchdog::Idle
        }
    }

    /// The watchdog's search answer: the burst found at `at` re-arms the lock, none frees the spreader.
    pub fn watchdog_found(&mut self, lock: &mut BurstLock, found: Option<[f64; 3]>) {
        match (found, lock.burst) {
            (Some(at), Some(burst)) => {
                self.pingback(lock, burst, at);
            }
            _ => self.can_shoot = true,
        }
    }
}

/// A fresh `Variant.MANA` burst fired by the spreader at `source`; its velocity is unset (zero).
#[must_use]
pub fn new_burst(source: [i32; 3]) -> BurstState {
    BurstState {
        mana: SPREADER_BURST_MANA,
        starting_mana: SPREADER_BURST_MANA,
        min_mana_loss: i32::try_from(BURST_PRE_LOSS_TICKS).unwrap_or(i32::MAX),
        loss_per_tick: BURST_LOSS_PER_TICK as f32,
        accumulated_loss: 0.0,
        ticks_existed: 0,
        color: BURST_COLOR,
        source,
        left_source: false,
        last_collision: None,
        gravity: 0.0,
        lens: None,
        velocity: [0.0; 3],
    }
}

/// The burst `getBurst` builds (`SpreaderBE:494–522`): the spreader at `source` firing along `aim` with `props` through `lens`.
#[must_use]
pub fn burst_from_props(
    source: [i32; 3],
    aim: [i32; 3],
    props: &BurstProps,
    lens: Option<LensKind>,
) -> BurstState {
    BurstState {
        mana: props.mana,
        starting_mana: props.mana,
        min_mana_loss: props.pre_loss,
        loss_per_tick: props.loss,
        accumulated_loss: 0.0,
        ticks_existed: 0,
        color: props.color,
        source,
        left_source: false,
        last_collision: None,
        gravity: props.gravity,
        lens,
        velocity: launch_velocity(aim, props.motion),
    }
}

/// Where a spreader at `pos` spawns its burst.
#[must_use]
pub fn burst_origin(pos: [i32; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| f64::from(pos[axis]) + BURST_ORIGIN[axis])
}

/// The burst's speed along one of the six axes (`calculateBurstVelocity`); no drag.
#[must_use]
pub fn burst_velocity(aim: [i32; 3]) -> [f64; 3] {
    aim.map(|d| f64::from(d) * BURST_SPEED)
}

/// [`burst_velocity`] scaled by the lens's `motionModifier` (`SpreaderBE:522`, `Vec3.scale(f2d(motion))`).
#[must_use]
pub fn launch_velocity(aim: [i32; 3], motion: f32) -> [f64; 3] {
    burst_velocity(aim).map(|v| v * f64::from(motion))
}

/// What a block ray met on a burst's move this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BlockClip {
    /// The first collider the ray enters (or starts inside), the hit point and the outward normal of the face entered.
    Hit {
        block: [i32; 3],
        location: [f64; 3],
        face: [i32; 3],
    },
    Miss,
    /// The ray entered a column that is not loaded.
    Unloaded,
}

/// The level a burst tick reads; the real burst and the spreader's trace answer it differently.
pub trait BurstWorld {
    /// `level.clip` along the move, colliders only, no fluids.
    fn clip(&mut self, from: [f64; 3], to: [f64; 3]) -> BlockClip;
    /// Whether an entity the burst may hit lies on `from`..`to` (`ProjectileUtil.getEntityHitResult`); the trace has none.
    fn hits_entity(&mut self, from: [f64; 3], to: [f64; 3]) -> bool;
    /// Whether the block at `pos` lets bursts through (`LeavesBlock`).
    fn is_leaves(&mut self, pos: [i32; 3]) -> bool;
    /// The mana block at `pos` (`findManaReceiver`), if any, and whether it takes bursts right now.
    fn target(&mut self, pos: [i32; 3]) -> Option<Target>;
}

/// A mana block a burst meets, by `canReceiveManaFromBursts` at that moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A receiver that takes no burst now (an altar with no recipe): the trace still records it.
    Idle,
    /// A receiver that takes the burst.
    Open,
}

/// One burst tick's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BurstStep {
    /// The burst moved on and is alive.
    Flying,
    /// The move entered an unloaded column: no move, no decay this tick.
    Held,
    /// A block stopped it at `at`; an [`Target::Open`] receiver there takes `mana`. The burst is gone.
    Landed {
        at: [i32; 3],
        target: Option<Target>,
        mana: i32,
    },
    /// Its mana ran out in flight.
    Spent,
}

/// One `ManaBurstEntity.tick` (`Burst:163–211` around `ThrowableProjectile.tick`), shared by the
/// real burst and the spreader's trace so the two cannot drift.
pub fn burst_step(
    world: &mut dyn BurstWorld,
    pos: &mut [f64; 3],
    state: &mut BurstState,
) -> BurstStep {
    let bounces = state.lens.is_some_and(lens::bounces);
    advance(world, pos, state, bounces)
}

/// [`burst_step`] with the lens's bounce rule given (`BounceLens.collideBurst`).
fn advance(
    world: &mut dyn BurstWorld,
    pos: &mut [f64; 3],
    state: &mut BurstState,
    bounces: bool,
) -> BurstStep {
    let to = moved(*pos, state.velocity);
    let block = match world.clip(*pos, to) {
        BlockClip::Unloaded => return BurstStep::Held,
        BlockClip::Hit {
            block,
            location,
            face,
        } => Some((block, location, face)),
        BlockClip::Miss => None,
    };
    state.ticks_existed += 1;
    if block_of(*pos) != state.source {
        state.left_source = true;
    }
    let end = block.map_or(to, |(_, location, _)| location);
    // An entity hit replaces the block hit this tick (`getHitResultOnMoveVector`); a lensless burst flies on.
    let block = block.filter(|_| !world.hits_entity(*pos, end));
    if let Some((at, _, face)) = block
        && state.last_collision != Some(at)
    {
        state.last_collision = Some(at);
        let passes = world.is_leaves(at) || (at == state.source && !state.left_source);
        if !passes {
            let target = world.target(at);
            if bounces && target != Some(Target::Open) {
                state.velocity = reflect(state.velocity, face);
            } else {
                return BurstStep::Landed {
                    at,
                    target,
                    mana: state.mana,
                };
            }
        }
    }
    // Vanilla reads the velocity after the hit: a bounce moves the reflected way from where it was.
    *pos = moved(*pos, state.velocity);
    state.velocity[1] -= f64::from(state.gravity);
    if state.ticks_existed >= state.min_mana_loss {
        state.accumulated_loss += state.loss_per_tick;
        let loss = state.accumulated_loss as i32;
        state.mana -= loss;
        state.accumulated_loss -= loss as f32;
    }
    if state.mana <= 0 {
        BurstStep::Spent
    } else {
        BurstStep::Flying
    }
}

fn moved(pos: [f64; 3], velocity: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| pos[axis] + velocity[axis])
}

/// `v + n × (−2 (v · n))` for the unit face normal `n` (`BounceLens:28–32`).
fn reflect(velocity: [f64; 3], normal: [i32; 3]) -> [f64; 3] {
    let n = normal.map(f64::from);
    let scale = -2.0 * (velocity[0] * n[0] + velocity[1] * n[1] + velocity[2] * n[2]);
    std::array::from_fn(|axis| velocity[axis] + n[axis] * scale)
}

/// The yaw and pitch a burst along `aim` faces; [`aim_away_from`] reads the axis back.
#[must_use]
pub fn burst_rotation(aim: [i32; 3]) -> [f32; 2] {
    match aim {
        [1, 0, 0] => [-90.0, 0.0],
        [-1, 0, 0] => [90.0, 0.0],
        [0, 0, -1] => [180.0, 0.0],
        [0, 1, 0] => [0.0, -90.0],
        [0, -1, 0] => [0.0, 90.0],
        _ => [0.0, 0.0],
    }
}

/// The block containing a point.
#[must_use]
pub fn block_of(pos: [f64; 3]) -> [i32; 3] {
    pos.map(|c| c.floor() as i32)
}

/// `checkForReceiver`'s simulated burst: where a burst fired now would end, and the cells it crossed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trace {
    /// The receiver the burst would land in, if any.
    pub receiver: Option<[i32; 3]>,
    /// Every cell the burst's path entered, in order, for the cache's change test.
    pub cells: Vec<[i32; 3]>,
    /// False when the path ran into an unloaded column: no fire.
    pub valid: bool,
}

/// Fly a fake burst from the spreader at `source` along `aim` with `props` through `lens`, with no entity test and no writes.
pub fn trace_burst(
    world: &mut dyn BurstWorld,
    source: [i32; 3],
    aim: [i32; 3],
    props: &BurstProps,
    lens: Option<LensKind>,
) -> Trace {
    let mut pos = burst_origin(source);
    let mut state = burst_from_props(source, aim, props, lens);
    let mut trace = Trace {
        receiver: None,
        cells: vec![source],
        valid: true,
    };
    for _ in 0..BURST_TRACE_TICKS {
        let step = burst_step(world, &mut pos, &mut state);
        let cell = match step {
            BurstStep::Landed { at, .. } => at,
            // The unloaded cell it would enter, so the cache sees the column load.
            BurstStep::Held => block_of(moved(pos, state.velocity)),
            _ => block_of(pos),
        };
        if trace.cells.last() != Some(&cell) {
            trace.cells.push(cell);
        }
        match step {
            BurstStep::Flying => {}
            BurstStep::Held => {
                trace.valid = false;
                break;
            }
            BurstStep::Landed { at, target, .. } => {
                trace.receiver = target.map(|_| at);
                break;
            }
            BurstStep::Spent => break,
        }
    }
    trace
}

/// The tick a burst first touches a receiver whose near face is `distance` blocks from the spreader's centre.
#[must_use]
pub fn hit_tick(distance: f64) -> u32 {
    (distance / BURST_SPEED).ceil().max(1.0) as u32
}

/// The mana a `Variant.MANA` burst delivers on hit tick `tick` (the landing tick pays no loss); none past its life.
#[must_use]
pub fn delivered(tick: u32) -> Option<i32> {
    let losing = tick.saturating_sub(BURST_PRE_LOSS_TICKS);
    let mana = SPREADER_BURST_MANA
        - i32::try_from(losing)
            .unwrap_or(i32::MAX)
            .saturating_mul(BURST_LOSS_PER_TICK);
    (mana > 0).then_some(mana)
}

/// `ManaNetwork.getClosestCollector`'s range test, squared so it stays integer:
/// a flower reaches a spreader within `FLOWER_LINK_RANGE` blocks of its centre.
#[must_use]
pub fn within_link_range(offset: [i32; 3]) -> bool {
    let squared: i32 = offset.iter().map(|d| d * d).sum();
    squared <= FLOWER_LINK_RANGE * FLOWER_LINK_RANGE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fuel source over a list of smelting burn times.
    struct FakeFuel {
        items: Vec<u32>,
    }

    impl FakeFuel {
        fn of(items: &[u32]) -> Self {
            Self {
                items: items.to_vec(),
            }
        }
    }

    impl FuelSource for FakeFuel {
        fn peek(&self) -> Option<u32> {
            self.items.first().copied()
        }

        fn take(&mut self) {
            if !self.items.is_empty() {
                self.items.remove(0);
            }
        }
    }

    /// Run a flower for `ticks` ticks, emptying it into a bottomless collector
    /// every tick, and answer the mana it made in all.
    fn run_flower(flower: &mut Endoflame, fuel: &mut FakeFuel, ticks: u32) -> i32 {
        let mut total = 0;
        for _ in 0..ticks {
            total += flower.tick(fuel).added;
            flower.empty_into(0, i32::MAX);
        }
        total
    }

    #[test]
    fn the_endoflame_constants_are_the_jars() {
        assert_eq!(ENDOFLAME_MAX_MANA, 300);
        assert_eq!(ENDOFLAME_MANA_PER_ADD, 3);
        assert_eq!(ENDOFLAME_FUEL_CAP, 32_000);
        assert_eq!(ENDOFLAME_RANGE, 3);
        assert_eq!(FLOWER_LINK_RANGE, 6);
        assert_eq!(SPREADER_CAPACITY, 1000);
        assert_eq!(SPREADER_BURST_MANA, 160);
        assert_eq!(BURST_PRE_LOSS_TICKS, 60);
        assert_eq!(BURST_LOSS_PER_TICK, 4);
        assert_eq!(POOL_CAPACITY, 1_000_000);
    }

    #[test]
    fn a_burning_flower_adds_three_mana_every_second_tick() {
        let mut flower = Endoflame {
            burn_time: 20,
            ..Endoflame::new()
        };
        let mut fuel = FakeFuel::of(&[]);
        // Age 0 (even) adds, age 1 (odd) does not: 3 mana every two ticks.
        assert_eq!(flower.tick(&mut fuel).added, 3);
        assert_eq!(flower.tick(&mut fuel).added, 0);
        assert_eq!(flower.tick(&mut fuel).added, 3);
        assert_eq!(flower.mana, 6);
    }

    #[test]
    fn one_coal_is_800_burn_ticks_and_about_1200_mana() {
        // A coal's smelting burn time is 1600 ticks; the endoflame halves it and
        // adds 3 mana on every second tick of the 800. 800 burn ticks at 3 mana
        // every other tick is 1200; the tick that ignites the coal also spends
        // an age slot without adding (`tickFlower` decrements before it adds and
        // ignites after), so an empty flower gets 399 adds and a burning one
        // 400. Both numbers are upstream's, not rounded.
        let mut burning = Endoflame {
            burn_time: 800,
            ..Endoflame::new()
        };
        let mut no_fuel = FakeFuel::of(&[]);
        assert_eq!(run_flower(&mut burning, &mut no_fuel, 900), 1200);

        let mut empty = Endoflame::new();
        let mut fuel = FakeFuel::of(&[1600]);
        let total = run_flower(&mut empty, &mut fuel, 900);
        assert_eq!(total, 1197);
        assert_eq!(empty.burn_time, 0);
        assert!(fuel.items.is_empty());
    }

    #[test]
    fn a_long_burn_is_capped_at_32000_smelting_ticks() {
        assert_eq!(fuel_burn_ticks(1600), 800);
        assert_eq!(fuel_burn_ticks(32_000), 16_000);
        assert_eq!(fuel_burn_ticks(40_000), 16_000);
        assert_eq!(fuel_burn_ticks(0), 0);
        assert_eq!(fuel_burn_ticks(1), 0);
    }

    #[test]
    fn a_flower_without_fuel_makes_no_mana() {
        let mut flower = Endoflame::new();
        let mut fuel = FakeFuel::of(&[]);
        let total = run_flower(&mut flower, &mut fuel, 200);
        assert_eq!(total, 0);
        assert_eq!(flower.mana, 0);
        assert_eq!(flower.burn_time, 0);
    }

    #[test]
    fn the_flower_takes_a_fuel_item_only_when_its_burn_ran_out() {
        let mut flower = Endoflame::new();
        let mut fuel = FakeFuel::of(&[200, 200]);
        let tick = flower.tick(&mut fuel);
        assert_eq!(tick.taken, 1);
        assert_eq!(tick.ignited, 100);
        assert_eq!(fuel.items.len(), 1);
        // While it burns, the next item stays on the ground.
        for _ in 0..50 {
            flower.tick(&mut fuel);
            flower.empty_into(0, i32::MAX);
        }
        assert_eq!(fuel.items.len(), 1);
        // ... and is taken the tick the burn reaches zero.
        for _ in 0..60 {
            flower.tick(&mut fuel);
            flower.empty_into(0, i32::MAX);
        }
        assert_eq!(fuel.items.len(), 0);
    }

    #[test]
    fn a_full_flower_takes_no_fuel() {
        let mut flower = Endoflame {
            mana: ENDOFLAME_MAX_MANA,
            ..Endoflame::new()
        };
        let mut fuel = FakeFuel::of(&[1600]);
        let tick = flower.tick(&mut fuel);
        assert_eq!(tick.taken, 0);
        assert_eq!(fuel.items.len(), 1);
        assert_eq!(flower.mana, ENDOFLAME_MAX_MANA);
    }

    #[test]
    fn the_flower_buffer_stops_at_300() {
        let mut flower = Endoflame {
            mana: 299,
            burn_time: 100,
            ..Endoflame::new()
        };
        let mut fuel = FakeFuel::of(&[]);
        assert_eq!(flower.tick(&mut fuel).added, 1);
        assert_eq!(flower.mana, ENDOFLAME_MAX_MANA);
        assert_eq!(flower.room(), 0);
    }

    #[test]
    fn the_flower_empties_into_its_spreader_only_as_far_as_its_room() {
        let mut flower = Endoflame {
            mana: 300,
            ..Endoflame::new()
        };
        assert_eq!(flower.empty_into(900, SPREADER_CAPACITY), 100);
        assert_eq!(flower.mana, 200);
        assert_eq!(flower.empty_into(0, SPREADER_CAPACITY), 200);
        assert_eq!(flower.mana, 0);
        assert_eq!(flower.empty_into(0, SPREADER_CAPACITY), 0);
    }

    #[test]
    fn the_spreader_takes_mana_up_to_1000() {
        let mut spreader = Spreader::new();
        assert_eq!(spreader.receive(600), 600);
        assert_eq!(spreader.receive(600), 400);
        assert_eq!(spreader.mana, SPREADER_CAPACITY);
        assert_eq!(spreader.room(), 0);
    }

    #[test]
    fn the_aim_is_the_axis_away_from_the_player() {
        // Looking down the +z axis: the spreader aims -z.
        assert_eq!(aim_away_from(0.0, 0.0), [0, 0, 1]);
        assert_eq!(aim_away_from(180.0, 0.0), [0, 0, -1]);
        assert_eq!(aim_away_from(90.0, 0.0), [-1, 0, 0]);
        assert_eq!(aim_away_from(-90.0, 0.0), [1, 0, 0]);
        // Minecraft's pitch: -90 looks up, 90 down.
        assert_eq!(aim_away_from(0.0, -89.0), [0, 1, 0]);
        assert_eq!(aim_away_from(0.0, 89.0), [0, -1, 0]);
    }

    #[test]
    fn the_rotation_pair_round_trips_through_the_aim() {
        for aim in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let (x, y) = rotation_for_aim(aim);
            assert_eq!(aim_direction(x, y), aim, "aim {aim:?}");
        }
        // Upstream's own numbers from `ManaSpreaderBlock.setPlacedBy`.
        assert_eq!(rotation_for_aim([0, 0, -1]), (270.0, 0.0));
        assert_eq!(rotation_for_aim([0, 0, 1]), (90.0, 0.0));
        assert_eq!(rotation_for_aim([1, 0, 0]), (180.0, 0.0));
        assert_eq!(rotation_for_aim([-1, 0, 0]), (0.0, 0.0));
    }

    #[test]
    fn a_pool_holds_a_million_and_never_more() {
        let mut pool = Pool::new();
        assert_eq!(pool.receive(160), 160);
        assert_eq!(pool.receive(POOL_CAPACITY), POOL_CAPACITY - 160);
        assert_eq!(pool.mana, POOL_CAPACITY);
        assert!(pool.is_full());
        assert_eq!(pool.room(), 0);
        assert_eq!(pool.receive(160), 0);
        assert_eq!(pool.receive(-60), -60);
        assert_eq!(pool.mana, POOL_CAPACITY - 60);
        assert!(!pool.is_full());
    }

    #[test]
    fn the_flower_reaches_six_blocks() {
        assert!(within_link_range([0, 0, 0]));
        assert!(within_link_range([6, 0, 0]));
        assert!(within_link_range([3, 4, 0]));
        assert!(!within_link_range([6, 1, 0]));
        assert!(!within_link_range([7, 0, 0]));
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Cell {
        Solid,
        Leaves,
        Pool,
        Spreader,
        /// A mana receiver that takes no burst yet (an altar with no recipe).
        IdleAltar,
    }

    /// A row of blocks along +x at y 64, with mob boxes (already padded by the 0.3 margin).
    #[derive(Default)]
    struct FakeLevel {
        cells: std::collections::HashMap<[i32; 3], Cell>,
        mobs: Vec<[f64; 6]>,
        unloaded_from_x: Option<i32>,
        traced: bool,
    }

    const SOURCE: [i32; 3] = [0, 64, 0];
    const EAST: [i32; 3] = [1, 0, 0];

    impl FakeLevel {
        fn with(cells: &[(i32, Cell)]) -> Self {
            let mut level = Self::default();
            level.cells.insert(SOURCE, Cell::Spreader);
            for &(x, cell) in cells {
                level.cells.insert([x, 64, 0], cell);
            }
            level
        }
    }

    /// The segment parameter where `from`..`to` enters `area`, 0 when it starts inside, and the normal of the face entered.
    fn enters_face(from: [f64; 3], to: [f64; 3], area: [f64; 6]) -> Option<(f64, [i32; 3])> {
        let (mut near, mut far) = (0.0_f64, 1.0_f64);
        let mut normal = [0; 3];
        for axis in 0..3 {
            let d = to[axis] - from[axis];
            if d == 0.0 {
                if from[axis] < area[axis] || from[axis] > area[axis + 3] {
                    return None;
                }
                continue;
            }
            let a = (area[axis] - from[axis]) / d;
            let b = (area[axis + 3] - from[axis]) / d;
            if a.min(b) > near {
                near = a.min(b);
                normal = [0; 3];
                normal[axis] = if d > 0.0 { -1 } else { 1 };
            }
            far = far.min(a.max(b));
        }
        (near < far).then_some((near, normal))
    }

    fn enters(from: [f64; 3], to: [f64; 3], area: [f64; 6]) -> Option<f64> {
        enters_face(from, to, area).map(|(t, _)| t)
    }

    impl BurstWorld for FakeLevel {
        fn clip(&mut self, from: [f64; 3], to: [f64; 3]) -> BlockClip {
            if self.unloaded_from_x.is_some_and(|x| block_of(to)[0] >= x) {
                return BlockClip::Unloaded;
            }
            let (lo, hi) = (block_of(from), block_of(to));
            let mut best: Option<(f64, [i32; 3], [i32; 3])> = None;
            for x in lo[0].min(hi[0])..=lo[0].max(hi[0]) {
                for y in lo[1].min(hi[1])..=lo[1].max(hi[1]) {
                    for z in lo[2].min(hi[2])..=lo[2].max(hi[2]) {
                        let Some(cell) = self.cells.get(&[x, y, z]) else {
                            continue;
                        };
                        let top = if *cell == Cell::Pool { 0.5 } else { 1.0 };
                        let [x0, y0, z0] = [f64::from(x), f64::from(y), f64::from(z)];
                        let area = [x0, y0, z0, x0 + 1.0, y0 + top, z0 + 1.0];
                        if let Some((t, face)) = enters_face(from, to, area)
                            && best.is_none_or(|(b, _, _)| t < b)
                        {
                            best = Some((t, [x, y, z], face));
                        }
                    }
                }
            }
            best.map_or(BlockClip::Miss, |(t, block, face)| BlockClip::Hit {
                block,
                location: std::array::from_fn(|a| from[a] + t * (to[a] - from[a])),
                face,
            })
        }

        fn hits_entity(&mut self, from: [f64; 3], to: [f64; 3]) -> bool {
            !self.traced
                && self
                    .mobs
                    .iter()
                    .any(|area| enters(from, to, *area).is_some_and(|t| t > 0.0))
        }

        fn is_leaves(&mut self, pos: [i32; 3]) -> bool {
            self.cells.get(&pos) == Some(&Cell::Leaves)
        }

        fn target(&mut self, pos: [i32; 3]) -> Option<Target> {
            match self.cells.get(&pos) {
                Some(Cell::Pool | Cell::Spreader) => Some(Target::Open),
                Some(Cell::IdleAltar) => Some(Target::Idle),
                _ => None,
            }
        }
    }

    fn plain() -> BurstProps {
        BurstProps {
            mana: SPREADER_BURST_MANA,
            pre_loss: 60,
            loss: 4.0,
            gravity: 0.0,
            motion: 1.0,
            color: BURST_COLOR,
        }
    }

    /// A burst east from the spreader, as `getBurst` builds it.
    fn burst(props: &BurstProps) -> BurstState {
        burst_from_props(SOURCE, EAST, props, None)
    }

    /// Fly a real burst east from the spreader until it stops: the burst tick and how.
    fn fly(level: &mut FakeLevel) -> (u32, BurstStep) {
        fly_with(level, &plain(), false)
    }

    fn fly_with(level: &mut FakeLevel, props: &BurstProps, bounces: bool) -> (u32, BurstStep) {
        let mut pos = burst_origin(SOURCE);
        let mut state = burst(props);
        for tick in 1..=BURST_TRACE_TICKS {
            let step = advance(level, &mut pos, &mut state, bounces);
            if step != BurstStep::Flying {
                return (tick, step);
            }
        }
        panic!("the burst outlived its trace");
    }

    fn landed(x: i32, mana: i32) -> BurstStep {
        BurstStep::Landed {
            at: [x, 64, 0],
            target: Some(Target::Open),
            mana,
        }
    }

    fn trace(level: &mut FakeLevel) -> Trace {
        level.traced = true;
        trace_burst(level, SOURCE, EAST, &plain(), None)
    }

    #[test]
    fn scenario_a_a_pool_two_blocks_away_takes_160_on_tick_8() {
        let mut level = FakeLevel::with(&[(2, Cell::Pool)]);
        assert_eq!(fly(&mut level), (8, landed(2, 160)));
        assert_eq!(hit_tick(1.5), 8);
        assert_eq!(delivered(8), Some(160));
        let trace = trace(&mut level);
        assert_eq!(trace.receiver, Some([2, 64, 0]));
        assert_eq!(trace.cells, vec![SOURCE, [1, 64, 0], [2, 64, 0]]);
        assert!(trace.valid);
    }

    #[test]
    fn scenario_b_thirteen_blocks_land_148_on_tick_63() {
        let mut level = FakeLevel::with(&[(13, Cell::Pool)]);
        assert_eq!(fly(&mut level), (63, landed(13, 148)));
        assert_eq!(hit_tick(12.5), 63);
        assert_eq!(delivered(63), Some(148));
    }

    #[test]
    fn scenario_c_twenty_blocks_land_8_on_tick_98() {
        let mut level = FakeLevel::with(&[(20, Cell::Pool)]);
        assert_eq!(fly(&mut level), (98, landed(20, 8)));
        assert_eq!(hit_tick(19.5), 98);
        assert_eq!(delivered(98), Some(8));
        assert_eq!(trace(&mut level).receiver, Some([20, 64, 0]));
    }

    #[test]
    fn scenario_d_twenty_one_blocks_are_out_of_reach() {
        let mut level = FakeLevel::with(&[(21, Cell::Pool)]);
        assert_eq!(fly(&mut level), (99, BurstStep::Spent));
        assert_eq!(delivered(hit_tick(20.5)), None);
        let trace = trace(&mut level);
        assert_eq!(trace.receiver, None);
        assert!(trace.valid);
    }

    #[test]
    fn a_burst_keeps_160_for_59_ticks_then_loses_4_a_tick_and_dies_after_99() {
        let mut level = FakeLevel::with(&[]);
        let mut pos = burst_origin(SOURCE);
        let mut state = burst(&plain());
        let mut mana = Vec::new();
        loop {
            let step = burst_step(&mut level, &mut pos, &mut state);
            mana.push(state.mana);
            if step == BurstStep::Spent {
                break;
            }
        }
        assert_eq!(mana.len(), 99);
        assert_eq!(mana[58], 160);
        assert_eq!(mana[59], 156);
        assert_eq!(mana[97], 4);
        assert_eq!(mana[98], 0);
        assert!((pos[0] - (0.5 + 99.0 * BURST_SPEED)).abs() < 1e-9);
    }

    #[test]
    fn the_burst_flies_at_the_widened_float_speed_from_just_below_half_height() {
        assert_eq!(BURST_SPEED, 0.200_000_002_980_232_24);
        assert_eq!(burst_origin([3, 64, -7]), [3.5, 64.499_023_437_5, -6.5]);
        const { assert!(BURST_ORIGIN[1] < 0.5) };
        for aim in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let [yaw, pitch] = burst_rotation(aim);
            assert_eq!(aim_away_from(yaw, pitch), aim, "aim {aim:?}");
        }
    }

    #[test]
    fn a_wall_stops_the_burst_and_the_trace_finds_no_receiver() {
        let mut level = FakeLevel::with(&[(3, Cell::Solid), (6, Cell::Pool)]);
        let (_, step) = fly(&mut level);
        assert_eq!(
            step,
            BurstStep::Landed {
                at: [3, 64, 0],
                target: None,
                mana: 160
            }
        );
        assert_eq!(trace(&mut level).receiver, None);
    }

    #[test]
    fn leaves_flowers_and_the_source_spreader_let_the_burst_through() {
        let mut level = FakeLevel::with(&[(2, Cell::Leaves), (3, Cell::Leaves), (6, Cell::Pool)]);
        assert_eq!(fly(&mut level), (28, landed(6, 160)));
        assert_eq!(trace(&mut level).receiver, Some([6, 64, 0]));
    }

    #[test]
    fn a_mob_in_front_of_the_pool_does_not_stop_the_burst() {
        let mut level = FakeLevel::with(&[(4, Cell::Pool)]);
        level.mobs.push([2.9, 63.7, -0.6, 4.1, 66.25, 0.6]);
        assert_eq!(fly(&mut level), (18, landed(4, 160)));
    }

    #[test]
    fn an_entity_hit_defers_the_block_hit_by_one_tick() {
        let mut level = FakeLevel::with(&[(5, Cell::Solid)]);
        level.mobs.push([4.95, 63.7, -0.6, 4.99, 66.25, 0.6]);
        let stone = BurstStep::Landed {
            at: [5, 64, 0],
            target: None,
            mana: 160,
        };
        assert_eq!(fly(&mut level), (24, stone));
        level.mobs.clear();
        assert_eq!(fly(&mut level), (23, stone));
    }

    #[test]
    fn a_spreader_in_the_path_receives_the_burst() {
        let mut level = FakeLevel::with(&[(5, Cell::Spreader), (8, Cell::Pool)]);
        assert_eq!(fly(&mut level), (23, landed(5, 160)));
        assert_eq!(trace(&mut level).receiver, Some([5, 64, 0]));
    }

    #[test]
    fn an_unloaded_column_holds_the_burst_and_voids_the_trace() {
        let mut level = FakeLevel::with(&[(12, Cell::Pool)]);
        level.unloaded_from_x = Some(10);
        let mut pos = burst_origin(SOURCE);
        let mut state = burst(&plain());
        let mut step = BurstStep::Flying;
        while step == BurstStep::Flying {
            step = burst_step(&mut level, &mut pos, &mut state);
        }
        assert_eq!(step, BurstStep::Held);
        let (held_at, held) = (pos, state);
        assert_eq!(
            burst_step(&mut level, &mut pos, &mut state),
            BurstStep::Held
        );
        assert_eq!((pos, state), (held_at, held));
        // The column loads: the frozen burst resumes and delivers once.
        level.unloaded_from_x = None;
        let mut ticks = held.ticks_existed;
        loop {
            ticks += 1;
            match burst_step(&mut level, &mut pos, &mut state) {
                BurstStep::Flying => {}
                other => {
                    assert_eq!(other, landed(12, 160));
                    break;
                }
            }
        }
        assert_eq!(ticks, 58);
        level.unloaded_from_x = Some(10);
        let trace = trace(&mut level);
        assert!(!trace.valid);
        assert_eq!(trace.receiver, None);
    }

    #[test]
    fn a_held_trace_records_the_unloaded_cell_it_stopped_at() {
        let mut level = FakeLevel::with(&[(12, Cell::Pool)]);
        level.unloaded_from_x = Some(10);
        let trace = trace(&mut level);
        assert!(!trace.valid);
        assert_eq!(trace.cells.last(), Some(&[10, 64, 0]));
    }

    #[test]
    fn the_firing_lock_answers_only_its_own_burst() {
        let mut spreader = Spreader {
            mana: 400,
            ..Spreader::new()
        };
        let mut lock = BurstLock::default();
        assert!(spreader.ready_to_fire(160, true));
        assert!(!spreader.ready_to_fire(160, false));
        spreader.fire(&mut lock, 7, [0.5, 64.5, 0.5], 160);
        assert_eq!(spreader.mana, 240);
        assert!(!spreader.can_shoot);
        assert!(!spreader.ready_to_fire(160, true));
        assert_eq!(lock.pingback_ticks, PINGBACK_TICKS);
        // Another spreader's burst neither pings nor frees this one.
        assert!(!spreader.pingback(&mut lock, 8, [9.0; 3]));
        assert!(!spreader.release(&lock, 8));
        assert!(!spreader.can_shoot);
        assert_eq!(lock.last_pingback, [0.5, 64.5, 0.5]);
        assert!(spreader.pingback(&mut lock, 7, [3.5, 64.5, 0.5]));
        assert!(spreader.release(&lock, 7));
        assert!(spreader.can_shoot);
    }

    #[test]
    fn the_watchdog_waits_twenty_ticks_then_frees_a_spreader_whose_burst_is_gone() {
        let mut spreader = Spreader {
            mana: 160,
            ..Spreader::new()
        };
        let mut lock = BurstLock::default();
        spreader.fire(&mut lock, 7, [0.5, 64.5, 0.5], 160);
        for _ in 0..PINGBACK_TICKS {
            assert_eq!(spreader.watchdog(&mut lock), Watchdog::Idle);
        }
        assert_eq!(
            spreader.watchdog(&mut lock),
            Watchdog::Search([0.5, 64.5, 0.5])
        );
        // Still there (frozen in a loaded chunk): re-armed at its position.
        spreader.watchdog_found(&mut lock, Some([1.5, 64.5, 0.5]));
        assert!(!spreader.can_shoot);
        assert_eq!(lock.pingback_ticks, PINGBACK_TICKS);
        assert_eq!(lock.last_pingback, [1.5, 64.5, 0.5]);
        // Gone (killed, or its chunk unloaded): free.
        spreader.watchdog_found(&mut lock, None);
        assert!(spreader.can_shoot);
        assert_eq!(spreader.watchdog(&mut lock), Watchdog::Idle);
    }

    #[test]
    fn a_burst_with_gravity_sinks_by_the_vanilla_rule_after_each_move() {
        let props = BurstProps {
            gravity: 0.0015,
            ..plain()
        };
        let mut level = FakeLevel::with(&[]);
        let mut pos = burst_origin(SOURCE);
        let mut state = burst(&props);
        for _ in 0..10 {
            burst_step(&mut level, &mut pos, &mut state);
        }
        // The first move has no fall yet: 0 + 1 + .. + 9 gravity steps.
        let fallen = 45.0 * f64::from(0.0015_f32);
        assert!(
            (burst_origin(SOURCE)[1] - pos[1] - fallen).abs() < 1e-12,
            "{pos:?}"
        );
        assert!((state.velocity[1] + 10.0 * f64::from(0.0015_f32)).abs() < 1e-12);
        assert_eq!(state.velocity[0], BURST_SPEED);
    }

    #[test]
    fn a_gravity_burst_lands_where_the_trace_says_it_does() {
        let props = BurstProps {
            gravity: 0.0015,
            ..plain()
        };
        let mut level = FakeLevel::with(&[]);
        for y in 56..=64 {
            level.cells.insert([10, y, 0], Cell::Spreader);
        }
        let live = fly_with(&mut level, &props, false);
        level.traced = true;
        let traced = trace_burst(&mut level, SOURCE, EAST, &props, None);
        let BurstStep::Landed { at, .. } = live.1 else {
            panic!("{live:?}");
        };
        assert_eq!(traced.receiver, Some(at));
        assert_eq!(at[0], 10);
        assert!(at[1] < 64, "{at:?}");
        assert_eq!(live.1, landed_at(at, 160));
    }

    fn landed_at(at: [i32; 3], mana: i32) -> BurstStep {
        BurstStep::Landed {
            at,
            target: Some(Target::Open),
            mana,
        }
    }

    #[test]
    fn a_lens_scales_the_launch_velocity() {
        let props = BurstProps {
            motion: 2.0,
            ..plain()
        };
        assert_eq!(burst(&props).velocity, [BURST_SPEED * 2.0, 0.0, 0.0]);
        assert_eq!(
            launch_velocity([0, -1, 0], 0.85),
            [0.0, -BURST_SPEED * f64::from(0.85_f32), 0.0]
        );
    }

    #[test]
    fn a_bounce_reflects_off_the_face_and_flies_on_from_where_it_was() {
        let mut level = FakeLevel::with(&[(3, Cell::Solid)]);
        let mut pos = burst_origin(SOURCE);
        let mut state = burst(&plain());
        let mut last = pos;
        let mut step = BurstStep::Flying;
        while step == BurstStep::Flying && state.velocity[0] > 0.0 {
            last = pos;
            step = advance(&mut level, &mut pos, &mut state, true);
        }
        assert_eq!(step, BurstStep::Flying);
        assert_eq!(state.velocity, [-BURST_SPEED, 0.0, 0.0]);
        assert_eq!(state.mana, 160);
        assert_eq!(state.last_collision, Some([3, 64, 0]));
        // It did not move to the wall: the reflected move starts where the hit tick began.
        assert!(
            (pos[0] - (last[0] - BURST_SPEED)).abs() < 1e-9,
            "{pos:?} {last:?}"
        );
    }

    #[test]
    fn a_bounced_burst_returns_to_the_spreader_that_fired_it() {
        let mut level = FakeLevel::with(&[(3, Cell::Solid)]);
        let (tick, step) = fly_with(&mut level, &plain(), true);
        assert_eq!(step, landed_at(SOURCE, 160));
        // Out 2.5 blocks to the wall at 0.2 a tick, then 2 back to the spreader's own cell.
        assert_eq!(tick, 22);
    }

    #[test]
    fn a_bounce_lets_a_receiver_that_takes_bursts_land_it() {
        let mut level = FakeLevel::with(&[(3, Cell::Pool)]);
        assert_eq!(fly_with(&mut level, &plain(), true), (13, landed(3, 160)));
    }

    #[test]
    fn a_bounce_reflects_off_an_idle_receiver() {
        let mut level = FakeLevel::with(&[(3, Cell::IdleAltar)]);
        let (_, step) = fly_with(&mut level, &plain(), true);
        assert_eq!(step, landed_at(SOURCE, 160));
        // Without the lens the idle altar stops it, and is the receiver it lands in.
        let (_, step) = fly(&mut level);
        assert_eq!(
            step,
            BurstStep::Landed {
                at: [3, 64, 0],
                target: Some(Target::Idle),
                mana: 160
            }
        );
    }

    #[test]
    fn the_trace_records_an_idle_receiver_so_a_spreader_can_fire_once_it_wakes() {
        let mut level = FakeLevel::with(&[(5, Cell::IdleAltar)]);
        let trace = trace(&mut level);
        assert_eq!(trace.receiver, Some([5, 64, 0]));
        assert!(trace.valid);
    }

    #[test]
    fn the_fire_gate_reads_the_lens_burst_mana() {
        let spreader = Spreader {
            mana: 120,
            ..Spreader::new()
        };
        assert!(spreader.ready_to_fire(120, true));
        assert!(!spreader.ready_to_fire(160, true));
        assert!(!spreader.ready_to_fire(120, false));
    }
}

//! Ring of Loki cursor and origin wireframes (docs/slices/s10.md §5.3, §8; lane s10-loki).
use std::sync::atomic::{AtomicUsize, Ordering};

use mod_api::{ClientHost, ClientTickPostEvent, CrosshairTarget};

use crate::content::particles::{WISP, WispData, math_random};
use crate::content::relics::loki_ring::{self, LokiData};
use crate::module::BotaniaModule;

/// Cubes outlined per tick; a ring with more cursors is drawn in rotating windows.
const MAX_CELLS_PER_TICK: usize = 64;
const POINTS_PER_CELL: usize = 2;
const WISP_SIZE: f32 = 0.08;
const WISP_LIFETIME: f32 = 0.2;
/// How far outside the block the outline sits, so it is not hidden by the block's faces.
const MARGIN: f64 = 0.002;
const CURSOR_COLOUR: [f32; 3] = [1.0, 1.0, 1.0];
const ORIGIN_COLOUR: [f32; 3] = [1.0, 0.25, 0.25];

static WINDOW: AtomicUsize = AtomicUsize::new(0);

/// A cube's twelve edges as pairs of corner indices; corner `i` has x = bit 0, y = bit 1, z = bit 2.
const EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

fn corner(index: usize) -> [f64; 3] {
    [0, 1, 2].map(|bit| f64::from(u8::from(index >> bit & 1 == 1)))
}

/// The point `t` (0..1) along edge `edge` (mod 12) of the unit cube at `cell`, pushed out by [`MARGIN`].
#[must_use]
pub fn edge_point(cell: [i32; 3], edge: usize, t: f64) -> [f64; 3] {
    let (from, to) = EDGES[edge % EDGES.len()];
    let (from, to) = (corner(from), corner(to));
    [0, 1, 2].map(|axis| {
        let along = from[axis] + (to[axis] - from[axis]) * t;
        f64::from(cell[axis]) + along * (1.0 + 2.0 * MARGIN) - MARGIN
    })
}

/// What one frame draws: the origin (when set) and the cursor cubes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub origin: Option<[i32; 3]>,
    pub cursors: Vec<[i32; 3]>,
}

/// `getWireframesToDraw`: nothing unless the crosshair is on a block; then the cursors and the bound origin.
#[must_use]
pub fn frame(data: &LokiData, looked_at: Option<[i32; 3]>) -> Option<Frame> {
    let looked_at = looked_at?;
    Some(Frame {
        origin: data.origin,
        cursors: loki_ring::wireframes(data, looked_at),
    })
}

/// The window of at most [`MAX_CELLS_PER_TICK`] cells to outline on window number `window`.
#[must_use]
pub fn window_of(cells: &[[i32; 3]], window: usize) -> Vec<[i32; 3]> {
    if cells.len() <= MAX_CELLS_PER_TICK {
        return cells.to_vec();
    }
    let start = window.wrapping_mul(MAX_CELLS_PER_TICK) % cells.len();
    (0..MAX_CELLS_PER_TICK)
        .map(|offset| cells[(start + offset) % cells.len()])
        .collect()
}

/// The edge and fraction a random pair `(a, b)` in `[0, 1)` picks.
#[must_use]
pub fn pick(a: f64, b: f64) -> (usize, f64) {
    (((a * 12.0) as usize).min(11), b.clamp(0.0, 1.0))
}

fn client_frame(host: &dyn ClientHost) -> Option<Frame> {
    let player = host.local_player()?;
    let (_, data) = loki_ring::ring_of(host, player)?;
    let looked_at = match host.crosshair_target()? {
        CrosshairTarget::Block { pos, .. } => Some([pos.x, pos.y, pos.z]),
        _ => None,
    };
    frame(&data, looked_at)
}

fn outline(host: &mut dyn ClientHost, cell: [i32; 3], colour: [f32; 3]) {
    let Some(wisp) = WISP.get() else {
        return;
    };
    for _ in 0..POINTS_PER_CELL {
        let (edge, t) = pick(math_random(), math_random());
        let mut data = WispData::new(WISP_SIZE, colour[0], colour[1], colour[2]);
        data.max_age_mul = WISP_LIFETIME;
        let _ = host.add_particle(&wisp.options(data), edge_point(cell, edge, t), [0.0; 3]);
    }
}

pub struct LokiRenderModule;

impl BotaniaModule for LokiRenderModule {
    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let Some(frame) = client_frame(&*host) else {
            return;
        };
        if let Some(origin) = frame.origin {
            outline(host, origin, ORIGIN_COLOUR);
        }
        let window = WINDOW.fetch_add(1, Ordering::Relaxed);
        for cell in window_of(&frame.cursors, window) {
            outline(host, cell, CURSOR_COLOUR);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(origin: Option<[i32; 3]>, cursors: &[[i32; 3]]) -> LokiData {
        LokiData {
            cursors: cursors.to_vec(),
            origin,
        }
    }

    #[test]
    fn corners_are_the_eight_unit_cube_vertices() {
        let mut seen: Vec<[i32; 3]> = (0..8).map(|i| corner(i).map(|c| c as i32)).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 8);
        assert_eq!(corner(0), [0.0; 3]);
        assert_eq!(corner(7), [1.0; 3]);
        assert_eq!(corner(1), [1.0, 0.0, 0.0]);
        assert_eq!(corner(2), [0.0, 1.0, 0.0]);
        assert_eq!(corner(4), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn every_edge_joins_corners_one_axis_apart() {
        for (from, to) in EDGES {
            let differing = (from ^ to).count_ones();
            assert_eq!(differing, 1, "edge {from}-{to}");
        }
        let mut edges: Vec<_> = EDGES.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
        edges.sort_unstable();
        edges.dedup();
        assert_eq!(edges.len(), 12);
    }

    #[test]
    fn each_corner_is_on_three_edges() {
        for corner in 0..8 {
            let degree = EDGES
                .iter()
                .filter(|&&(a, b)| a == corner || b == corner)
                .count();
            assert_eq!(degree, 3, "corner {corner}");
        }
    }

    #[test]
    fn edge_points_start_and_end_just_outside_the_corners() {
        let start = edge_point([10, 20, 30], 0, 0.0);
        let end = edge_point([10, 20, 30], 0, 1.0);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(start[0], 10.0 - MARGIN));
        assert!(close(end[0], 11.0 + MARGIN));
        assert!(close(start[1], 20.0 - MARGIN) && close(start[2], 30.0 - MARGIN));
        assert!(close(end[1], 20.0 - MARGIN) && close(end[2], 30.0 - MARGIN));
    }

    #[test]
    fn edge_points_stay_within_the_margin_of_their_block() {
        for edge in 0..12 {
            for step in 0..=10 {
                let point = edge_point([-3, 0, 7], edge, f64::from(step) / 10.0);
                for (axis, base) in [-3.0, 0.0, 7.0].into_iter().enumerate() {
                    assert!(point[axis] >= base - MARGIN - 1e-9);
                    assert!(point[axis] <= base + 1.0 + MARGIN + 1e-9);
                }
            }
        }
    }

    #[test]
    fn edge_points_lie_on_exactly_two_outer_planes_per_axis_pair() {
        let outer = |value: f64, base: f64| {
            (value - (base - MARGIN)).abs() < 1e-9 || (value - (base + 1.0 + MARGIN)).abs() < 1e-9
        };
        for edge in 0..12 {
            let point = edge_point([0, 0, 0], edge, 0.37);
            let on_outer = (0..3).filter(|&axis| outer(point[axis], 0.0)).count();
            assert_eq!(on_outer, 2, "edge {edge}");
        }
    }

    #[test]
    fn the_midpoint_is_the_middle_of_the_edge() {
        let mid = edge_point([0, 0, 0], 0, 0.5);
        assert!((mid[0] - 0.5).abs() < 1e-9);
    }

    #[test]
    fn edge_numbers_wrap_around_twelve() {
        assert_eq!(
            edge_point([1, 2, 3], 13, 0.25),
            edge_point([1, 2, 3], 1, 0.25)
        );
    }

    #[test]
    fn nothing_is_drawn_unless_the_crosshair_is_on_a_block() {
        let ring = data(Some([1, 2, 3]), &[[1, 0, 0]]);
        assert_eq!(frame(&ring, None), None);
    }

    #[test]
    fn cursors_are_drawn_around_the_origin_when_it_is_set() {
        let ring = data(Some([100, 64, 100]), &[[1, 0, 0], [0, 0, 2]]);
        let drawn = frame(&ring, Some([0, 0, 0])).expect("frame");
        assert_eq!(drawn.origin, Some([100, 64, 100]));
        assert_eq!(drawn.cursors, vec![[101, 64, 100], [100, 64, 102]]);
    }

    #[test]
    fn cursors_are_drawn_around_the_looked_at_block_without_an_origin() {
        let ring = data(None, &[[1, 0, 0], [0, 0, 2]]);
        let drawn = frame(&ring, Some([5, 6, 7])).expect("frame");
        assert_eq!(drawn.origin, None);
        assert_eq!(drawn.cursors, vec![[6, 6, 7], [5, 6, 9]]);
    }

    #[test]
    fn a_ring_without_cursors_draws_no_cursor_cubes() {
        let drawn = frame(&data(Some([1, 1, 1]), &[]), Some([0, 0, 0])).expect("frame");
        assert!(drawn.cursors.is_empty());
        assert_eq!(drawn.origin, Some([1, 1, 1]));
    }

    #[test]
    fn a_small_cursor_list_is_drawn_whole_every_tick() {
        let cells: Vec<[i32; 3]> = (0..MAX_CELLS_PER_TICK as i32).map(|x| [x, 0, 0]).collect();
        for window in [0, 1, 7] {
            assert_eq!(window_of(&cells, window), cells);
        }
        assert!(window_of(&[], 3).is_empty());
    }

    #[test]
    fn a_large_cursor_list_is_drawn_in_rotating_windows() {
        let cells: Vec<[i32; 3]> = (0..200).map(|x| [x, 0, 0]).collect();
        let first = window_of(&cells, 0);
        assert_eq!(first.len(), MAX_CELLS_PER_TICK);
        assert_eq!(first[0], [0, 0, 0]);
        let second = window_of(&cells, 1);
        assert_eq!(second[0], [MAX_CELLS_PER_TICK as i32, 0, 0]);
    }

    #[test]
    fn rotating_windows_cover_every_cell_and_wrap() {
        let cells: Vec<[i32; 3]> = (0..1023).map(|x| [x, 0, 0]).collect();
        let mut seen = std::collections::HashSet::new();
        for window in 0..1023 {
            seen.extend(window_of(&cells, window));
        }
        assert_eq!(seen.len(), cells.len());
        assert_eq!(window_of(&cells, usize::MAX).len(), MAX_CELLS_PER_TICK);
    }

    #[test]
    fn a_random_pick_stays_on_a_real_edge_and_inside_it() {
        assert_eq!(pick(0.0, 0.0), (0, 0.0));
        assert_eq!(pick(0.999_999, 1.0), (11, 1.0));
        assert_eq!(pick(1.0, 2.0), (11, 1.0));
        assert_eq!(pick(0.5, -1.0), (6, 0.0));
        for step in 0..100 {
            let (edge, t) = pick(f64::from(step) / 100.0, f64::from(step) / 100.0);
            assert!(edge < 12 && (0.0..=1.0).contains(&t));
        }
    }

    #[test]
    fn the_origin_and_cursor_colours_differ() {
        assert_ne!(ORIGIN_COLOUR, CURSOR_COLOUR);
        for channel in ORIGIN_COLOUR.into_iter().chain(CURSOR_COLOUR) {
            assert!((0.0..=1.0).contains(&channel));
        }
    }
}

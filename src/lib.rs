//! Botania for Sunrise: slice 1, the mana loop (endoflame -> mana spreader -> mana pool).
//!
//! A port of AdLf0208's Horizon port (github.com/AdLf0208/botania, 0e2c4b6) of Botania 1.20.1-456 by Vazkii
//! (Botania License). This project is an alteration of Botania, not Botania itself. See NOTICE.
//!
//! Scaffold state: the pure arithmetic (`runtime`) is carried over unchanged; the game glue (block entity types,
//! Parts, commands) is ported from docs/horizon/lib.rs.horizon in the slice-1 Rust lane.
use mod_api::{self, Hooks};

pub mod runtime;

#[derive(Default)]
struct Botania;

#[mod_api::sunrise_mod]
impl Hooks for Botania {}

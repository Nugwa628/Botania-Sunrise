//! The blocks and entities, one module each; the coordinator adds each new module's `mod` line and `MODULES` entry.
pub mod apothecary;
pub mod burst;
pub mod endoflame;
pub mod flowers;
pub mod lexicon;
pub mod living;
pub mod materials;
pub mod particles;
pub mod petals;
pub mod pool;
pub mod pure_daisy;
pub mod spreader;
pub mod wand;

use crate::module::BotaniaModule;

pub const MODULES: &[&dyn BotaniaModule] = &[
    &burst::BurstModule,
    &endoflame::EndoflameModule,
    &pool::PoolModule,
    &spreader::SpreaderModule,
    &petals::PetalsModule,
    &apothecary::ApothecaryModule,
    &pure_daisy::PureDaisyModule,
    &living::LivingModule,
    &materials::MaterialsModule,
    &particles::ParticlesModule,
    &wand::WandModule,
    &lexicon::LexiconModule,
];

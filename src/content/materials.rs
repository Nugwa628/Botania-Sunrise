//! Mana infusion outputs: manasteel, mana pearl, mana diamond, mana powder and their blocks (s3.md §4.2; lane s3-infusion).
//! They are plain items and blocks with no behaviour of their own, so `content/s3-infusion.toml` defines them as data.
use crate::module::BotaniaModule;

pub struct MaterialsModule;

impl BotaniaModule for MaterialsModule {}

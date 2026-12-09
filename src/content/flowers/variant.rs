//! Special flower variant ids and helpers (s9.md §1.2).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Variant {
    Normal,
    Petite,
    Floating,
    FloatingPetite,
}

impl Variant {
    #[must_use]
    pub const fn is_floating(self) -> bool {
        matches!(self, Self::Floating | Self::FloatingPetite)
    }

    #[must_use]
    pub const fn is_petite(self) -> bool {
        matches!(self, Self::Petite | Self::FloatingPetite)
    }
}

/// The flower id a variant id stands for: "floating_bellethorn_chibi" -> ("bellethorn", FloatingPetite).
#[must_use]
pub fn variant_of(id: &str) -> Option<(&str, Variant)> {
    let path = match id.split_once(':') {
        Some(("botania", rest)) => rest,
        Some(_) => return None,
        None => id,
    };
    let (floating, rest) = match path.strip_prefix("floating_") {
        Some(rest) => (true, rest),
        None => (false, path),
    };
    let (petite, base) = match rest.strip_suffix("_chibi") {
        Some(base) => (true, base),
        None => (false, rest),
    };
    if base.is_empty() {
        return None;
    }
    let variant = match (floating, petite) {
        (false, false) => Variant::Normal,
        (false, true) => Variant::Petite,
        (true, false) => Variant::Floating,
        (true, true) => Variant::FloatingPetite,
    };
    Some((base, variant))
}

macro_rules! flower_ids_table {
    (
        petite: [$($p:literal),* $(,)?],
        normal: [$($n:literal),* $(,)?],
    ) => {
        /// Every block id one flower registers: `[id, floating_id]` plus `[chibi, floating_chibi]` when `petite`.
        #[must_use]
        pub fn ids(flower: &'static str, petite: bool) -> &'static [&'static str] {
            let name = flower.strip_prefix("botania:").unwrap_or(flower);
            match name {
                $(
                    $p => {
                        const ALL: &[&str] = &[
                            concat!("botania:", $p),
                            concat!("botania:floating_", $p),
                            concat!("botania:", $p, "_chibi"),
                            concat!("botania:floating_", $p, "_chibi"),
                        ];
                        if petite { ALL } else { &ALL[..2] }
                    }
                )*
                $(
                    $n => {
                        const BASE: &[&str] = &[
                            concat!("botania:", $n),
                            concat!("botania:floating_", $n),
                        ];
                        let _ = petite;
                        BASE
                    }
                )*
                _ => &[],
            }
        }
    };
}

flower_ids_table! {
    petite: [
        "agricarnation",
        "bellethorn",
        "bubbell",
        "clayconia",
        "hopperhock",
        "jiyuulia",
        "marimorphosis",
        "rannuncarpus",
        "solegnolia",
        "tangleberrie",
    ],
    normal: [
        "bergamute",
        "daffomill",
        "dandelifeon",
        "dreadthorn",
        "endoflame",
        "entropinnyum",
        "exoflame",
        "fallen_kanade",
        "gourmaryllis",
        "heisei_dream",
        "hyacidus",
        "hydroangeas",
        "jaded_amaranthus",
        "kekimurus",
        "labellia",
        "loonium",
        "manastar",
        "medumone",
        "munchdew",
        "narslimmus",
        "orechid",
        "orechid_ignem",
        "pollidisiac",
        "pure_daisy",
        "rafflowsia",
        "rosa_arcana",
        "shulk_me_not",
        "spectranthemum",
        "spectrolus",
        "thermalily",
        "tigerseye",
        "vinculotus",
    ],
}

/// The Y offset the flower's work area takes from its own block (upstream `getEffectivePos`: floating = same block).
#[must_use]
pub const fn effective_pos(pos: [i32; 3], _v: Variant) -> [i32; 3] {
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variant_of_parses_all_four_forms_with_or_without_namespace() {
        assert_eq!(
            variant_of("bellethorn"),
            Some(("bellethorn", Variant::Normal))
        );
        assert_eq!(
            variant_of("bellethorn_chibi"),
            Some(("bellethorn", Variant::Petite))
        );
        assert_eq!(
            variant_of("floating_bellethorn"),
            Some(("bellethorn", Variant::Floating))
        );
        assert_eq!(
            variant_of("floating_bellethorn_chibi"),
            Some(("bellethorn", Variant::FloatingPetite))
        );
        assert_eq!(
            variant_of("botania:floating_bellethorn_chibi"),
            Some(("bellethorn", Variant::FloatingPetite))
        );
        assert_eq!(
            variant_of("botania:entropinnyum"),
            Some(("entropinnyum", Variant::Normal))
        );
        assert_eq!(variant_of("minecraft:poppy"), None);
        assert_eq!(variant_of(""), None);
        assert_eq!(variant_of("botania:"), None);
        assert_eq!(variant_of("floating_"), None);
        assert_eq!(variant_of("_chibi"), None);
        assert_eq!(variant_of("floating__chibi"), None);
    }

    #[test]
    fn variant_predicates_match_flags() {
        assert!(!Variant::Normal.is_floating() && !Variant::Normal.is_petite());
        assert!(!Variant::Petite.is_floating() && Variant::Petite.is_petite());
        assert!(Variant::Floating.is_floating() && !Variant::Floating.is_petite());
        assert!(Variant::FloatingPetite.is_floating() && Variant::FloatingPetite.is_petite());
    }

    #[test]
    fn ids_lists_ground_floating_and_petite_forms() {
        assert_eq!(
            ids("entropinnyum", false),
            &["botania:entropinnyum", "botania:floating_entropinnyum"]
        );
        assert_eq!(
            ids("botania:entropinnyum", false),
            &["botania:entropinnyum", "botania:floating_entropinnyum"]
        );
        assert_eq!(
            ids("bellethorn", true),
            &[
                "botania:bellethorn",
                "botania:floating_bellethorn",
                "botania:bellethorn_chibi",
                "botania:floating_bellethorn_chibi",
            ]
        );
        assert_eq!(
            ids("bellethorn", false),
            &["botania:bellethorn", "botania:floating_bellethorn"]
        );
        assert!(ids("unknown_flower", false).is_empty());
    }

    #[test]
    fn all_special_and_petite_ids_round_trip_through_variant_of() {
        let petites = [
            "agricarnation",
            "bellethorn",
            "bubbell",
            "clayconia",
            "hopperhock",
            "jiyuulia",
            "marimorphosis",
            "rannuncarpus",
            "solegnolia",
            "tangleberrie",
        ];
        for flower in petites {
            let list = ids(flower, true);
            assert_eq!(list.len(), 4, "{flower}");
            assert_eq!(variant_of(list[0]), Some((flower, Variant::Normal)));
            assert_eq!(variant_of(list[1]), Some((flower, Variant::Floating)));
            assert_eq!(variant_of(list[2]), Some((flower, Variant::Petite)));
            assert_eq!(variant_of(list[3]), Some((flower, Variant::FloatingPetite)));
        }
        let normals = [
            "bergamute",
            "daffomill",
            "dandelifeon",
            "dreadthorn",
            "endoflame",
            "entropinnyum",
            "exoflame",
            "fallen_kanade",
            "gourmaryllis",
            "heisei_dream",
            "hyacidus",
            "hydroangeas",
            "jaded_amaranthus",
            "kekimurus",
            "labellia",
            "loonium",
            "manastar",
            "medumone",
            "munchdew",
            "narslimmus",
            "orechid",
            "orechid_ignem",
            "pollidisiac",
            "pure_daisy",
            "rafflowsia",
            "rosa_arcana",
            "shulk_me_not",
            "spectranthemum",
            "spectrolus",
            "thermalily",
            "tigerseye",
            "vinculotus",
        ];
        assert_eq!(petites.len() + normals.len(), 42);
        for flower in normals {
            let list = ids(flower, false);
            assert_eq!(list.len(), 2, "{flower}");
            assert_eq!(variant_of(list[0]), Some((flower, Variant::Normal)));
            assert_eq!(variant_of(list[1]), Some((flower, Variant::Floating)));
        }
    }

    #[test]
    fn effective_pos_is_the_flowers_own_block() {
        let pos = [12, 64, -7];
        for v in [
            Variant::Normal,
            Variant::Petite,
            Variant::Floating,
            Variant::FloatingPetite,
        ] {
            assert_eq!(effective_pos(pos, v), pos);
        }
    }
}

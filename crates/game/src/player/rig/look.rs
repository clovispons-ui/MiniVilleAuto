//! Apparence des personnages : carrure, peau, coiffure et vêtements, tirés d'une graine.
//! Des données pures ; le maillage est bâti par `mesh`.

use super::skeleton::Build;

/// Couleur sRGB.
pub type Rgb = [f32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HairStyle {
    Bald,
    /// Très court, tondu.
    Buzz,
    /// Court, avec du volume sur le dessus.
    Short,
    /// Carré à hauteur de mâchoire.
    Bob,
    /// Long, dans le dos.
    Long,
    /// Chignon.
    Bun,
    Ponytail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopStyle {
    TShirt,
    /// Chemise ou pull à manches longues.
    Shirt,
    Hoodie,
    /// Veste ouverte sur un haut de couleur `accent`.
    Jacket,
    /// Manteau jusqu'à mi-cuisse, ouvert sur `accent`.
    Coat,
    /// Robe : le haut et la jupe d'une seule couleur.
    Dress,
    /// Uniforme : chemise à poches, écusson et insigne de couleur `accent`.
    Uniform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomStyle {
    Trousers,
    Shorts,
    Skirt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shoes {
    Sneakers,
    Leather,
    Boots,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Headwear {
    None,
    /// Casquette à visière.
    Cap(Rgb),
    Beanie(Rgb),
    /// Casquette plate d'agent, avec visière noire et insigne.
    Police(Rgb),
    /// Casque d'intervention.
    Helmet(Rgb),
}

/// Ce qu'est la personne dans le jeu : décide de son modèle importé (voir `avatar::cast`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Le joueur et sa tenue (indice dans `interior::shop::OUTFITS`).
    Player(usize),
    Civilian,
    Officer,
    /// Unité d'intervention.
    Elite,
    Soldier,
    Thug,
    Staff,
    Shopkeeper,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub role: Role,
    /// Graine : choisit entre plusieurs modèles importés du même rôle.
    pub seed: u64,
    pub build: Build,
    pub skin: Rgb,
    pub hair: HairStyle,
    pub hair_color: Rgb,
    pub beard: bool,
    pub glasses: bool,
    pub top: TopStyle,
    pub top_color: Rgb,
    pub accent: Rgb,
    pub bottom: BottomStyle,
    pub bottom_color: Rgb,
    pub shoes: Shoes,
    pub shoe_color: Rgb,
    pub headwear: Headwear,
    /// Gilet pare-balles par-dessus le haut.
    pub vest: Option<Rgb>,
    /// Ceinturon d'agent (étui, chargeurs).
    pub duty_belt: bool,
    /// Tablier de commerçant.
    pub apron: Option<Rgb>,
    /// Sac porté en bandoulière.
    pub bag: Option<Rgb>,
}

const SKINS: [Rgb; 7] = [
    [0.93, 0.76, 0.66],
    [0.89, 0.70, 0.58],
    [0.83, 0.63, 0.50],
    [0.74, 0.53, 0.39],
    [0.58, 0.39, 0.27],
    [0.42, 0.27, 0.18],
    [0.30, 0.19, 0.13],
];
const HAIRS: [Rgb; 7] = [
    [0.06, 0.05, 0.045],
    [0.13, 0.085, 0.06],
    [0.22, 0.14, 0.09],
    [0.34, 0.22, 0.13],
    [0.42, 0.20, 0.10],
    [0.66, 0.51, 0.30],
    [0.55, 0.54, 0.52],
];
const TOPS: [Rgb; 14] = [
    [0.86, 0.85, 0.82],
    [0.14, 0.17, 0.26],
    [0.10, 0.10, 0.11],
    [0.44, 0.46, 0.49],
    [0.42, 0.13, 0.15],
    [0.20, 0.31, 0.24],
    [0.70, 0.60, 0.44],
    [0.33, 0.45, 0.60],
    [0.72, 0.52, 0.22],
    [0.56, 0.36, 0.30],
    [0.76, 0.66, 0.66],
    [0.27, 0.23, 0.34],
    [0.62, 0.68, 0.70],
    [0.30, 0.22, 0.17],
];
const OUTERS: [Rgb; 9] = [
    [0.11, 0.12, 0.15],
    [0.15, 0.19, 0.29],
    [0.64, 0.54, 0.39],
    [0.28, 0.29, 0.31],
    [0.27, 0.30, 0.20],
    [0.13, 0.26, 0.26],
    [0.42, 0.12, 0.14],
    [0.52, 0.52, 0.50],
    [0.22, 0.30, 0.42],
];
const BOTTOMS: [Rgb; 9] = [
    [0.17, 0.22, 0.32],
    [0.26, 0.34, 0.47],
    [0.10, 0.10, 0.12],
    [0.22, 0.22, 0.24],
    [0.52, 0.45, 0.34],
    [0.36, 0.37, 0.39],
    [0.28, 0.25, 0.20],
    [0.13, 0.15, 0.21],
    [0.40, 0.48, 0.58],
];
const SHOE_COLORS: [Rgb; 6] = [
    [0.82, 0.82, 0.80],
    [0.08, 0.08, 0.085],
    [0.25, 0.15, 0.09],
    [0.35, 0.36, 0.38],
    [0.46, 0.30, 0.18],
    [0.16, 0.20, 0.32],
];

/// Petit générateur (splitmix) : une graine donne toujours le même personnage.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn chance(&mut self, p: f32) -> bool {
        self.next() < p
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }

    fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[((self.next() * list.len() as f32) as usize).min(list.len() - 1)]
    }
}

impl Look {
    /// Passant : homme ou femme, de tous âges, habillé pour la ville.
    pub fn civilian(seed: u64) -> Self {
        let mut d = Dice(seed ^ 0x51ED_270B);
        let female = d.chance(0.5);
        let stature = if female {
            d.range(1.57, 1.76)
        } else {
            d.range(1.69, 1.90)
        };
        let girth = 0.92 + 0.30 * d.next().powi(2);
        let skin = d.pick(&SKINS);
        let dark = skin[0] < 0.62;
        let hair_color = if dark {
            d.pick(&HAIRS[..2])
        } else {
            d.pick(&HAIRS)
        };
        let hair = if female {
            d.pick(&[
                HairStyle::Long,
                HairStyle::Bob,
                HairStyle::Bun,
                HairStyle::Ponytail,
                HairStyle::Long,
            ])
        } else {
            d.pick(&[
                HairStyle::Short,
                HairStyle::Short,
                HairStyle::Buzz,
                HairStyle::Short,
                HairStyle::Bald,
            ])
        };
        let top = if female {
            d.pick(&[
                TopStyle::Shirt,
                TopStyle::Coat,
                TopStyle::Jacket,
                TopStyle::Dress,
                TopStyle::TShirt,
                TopStyle::Hoodie,
            ])
        } else {
            d.pick(&[
                TopStyle::Shirt,
                TopStyle::Jacket,
                TopStyle::Hoodie,
                TopStyle::Coat,
                TopStyle::TShirt,
                TopStyle::Jacket,
            ])
        };
        let top_color = if matches!(top, TopStyle::Jacket | TopStyle::Coat) {
            d.pick(&OUTERS)
        } else {
            d.pick(&TOPS)
        };
        let accent = d.pick(&TOPS);
        let bottom = match top {
            TopStyle::Dress => BottomStyle::Skirt,
            TopStyle::TShirt if d.chance(0.3) => BottomStyle::Shorts,
            _ if female && d.chance(0.25) => BottomStyle::Skirt,
            _ => BottomStyle::Trousers,
        };
        let bottom_color = if top == TopStyle::Dress {
            top_color
        } else {
            d.pick(&BOTTOMS)
        };
        let shoes = d.pick(&[
            Shoes::Sneakers,
            Shoes::Leather,
            Shoes::Sneakers,
            Shoes::Boots,
        ]);
        let shoe_color = if shoes == Shoes::Sneakers {
            d.pick(&SHOE_COLORS)
        } else {
            d.pick(&SHOE_COLORS[1..3])
        };
        let headwear = if d.chance(0.12) {
            Headwear::Cap(d.pick(&TOPS))
        } else if d.chance(0.10) {
            Headwear::Beanie(d.pick(&TOPS))
        } else {
            Headwear::None
        };
        Self {
            role: Role::Civilian,
            seed,
            build: Build {
                stature,
                female,
                girth,
            },
            skin,
            hair,
            hair_color,
            beard: !female && d.chance(0.38),
            glasses: d.chance(0.2),
            top,
            top_color,
            accent,
            bottom,
            bottom_color,
            shoes,
            shoe_color,
            headwear,
            vest: None,
            duty_belt: false,
            apron: None,
            bag: d
                .chance(if female { 0.45 } else { 0.22 })
                .then(|| d.pick(&OUTERS)),
        }
    }

    /// Le joueur, selon la tenue portée (indice dans `interior::shop::OUTFITS`).
    pub fn player(outfit: usize) -> Self {
        let base = Self {
            role: Role::Player(outfit),
            seed: 0,
            build: Build {
                stature: 1.80,
                female: false,
                girth: 1.0,
            },
            skin: [0.84, 0.64, 0.51],
            hair: HairStyle::Short,
            hair_color: [0.13, 0.085, 0.06],
            beard: true,
            glasses: false,
            top: TopStyle::Jacket,
            top_color: [0.33, 0.22, 0.15],
            accent: [0.84, 0.83, 0.80],
            bottom: BottomStyle::Trousers,
            bottom_color: [0.17, 0.22, 0.32],
            shoes: Shoes::Sneakers,
            shoe_color: [0.82, 0.82, 0.80],
            headwear: Headwear::None,
            vest: None,
            duty_belt: false,
            apron: None,
            bag: None,
        };
        match outfit {
            1 => Self {
                top: TopStyle::Coat,
                top_color: [0.10, 0.14, 0.27],
                accent: [0.60, 0.66, 0.74],
                bottom_color: [0.12, 0.14, 0.20],
                shoes: Shoes::Leather,
                shoe_color: [0.08, 0.08, 0.085],
                ..base
            },
            2 => Self {
                top_color: [0.56, 0.08, 0.08],
                accent: [0.10, 0.10, 0.11],
                bottom_color: [0.10, 0.10, 0.12],
                ..base
            },
            3 => Self {
                top: TopStyle::Hoodie,
                top_color: [0.055, 0.055, 0.065],
                accent: [0.055, 0.055, 0.065],
                bottom_color: [0.06, 0.06, 0.07],
                shoes: Shoes::Boots,
                shoe_color: [0.05, 0.05, 0.055],
                headwear: Headwear::Beanie([0.05, 0.05, 0.055]),
                ..base
            },
            4 => Self {
                top_color: [0.68, 0.50, 0.16],
                accent: [0.92, 0.90, 0.86],
                bottom_color: [0.62, 0.45, 0.14],
                shoes: Shoes::Leather,
                shoe_color: [0.08, 0.08, 0.085],
                glasses: true,
                ..base
            },
            _ => base,
        }
    }

    /// Agent de police ; `elite` : unité d'intervention, casque et gilet lourds.
    pub fn officer(elite: bool, seed: u64) -> Self {
        let civil = Self::civilian(seed);
        let navy = [0.075, 0.10, 0.19];
        let black = [0.045, 0.047, 0.055];
        let cloth = if elite { black } else { navy };
        Self {
            role: if elite { Role::Elite } else { Role::Officer },
            hair: if civil.build.female {
                HairStyle::Bun
            } else {
                HairStyle::Buzz
            },
            beard: false,
            glasses: false,
            top: TopStyle::Uniform,
            top_color: cloth,
            accent: [0.78, 0.80, 0.83],
            bottom: BottomStyle::Trousers,
            bottom_color: [cloth[0] * 0.8, cloth[1] * 0.8, cloth[2] * 0.8],
            shoes: Shoes::Boots,
            shoe_color: [0.04, 0.04, 0.045],
            headwear: if elite {
                Headwear::Helmet([0.05, 0.052, 0.06])
            } else {
                Headwear::Police(navy)
            },
            vest: Some(if elite {
                [0.07, 0.075, 0.08]
            } else {
                [0.05, 0.06, 0.09]
            }),
            duty_belt: true,
            apron: None,
            bag: None,
            build: Build {
                girth: civil.build.girth.min(1.08),
                ..civil.build
            },
            ..civil
        }
    }

    /// Voyou : capuche ou blouson sombre.
    pub fn thug(seed: u64) -> Self {
        let mut d = Dice(seed ^ 0x7A7A);
        let civil = Self::civilian(seed);
        Self {
            role: Role::Thug,
            top: if d.chance(0.6) {
                TopStyle::Hoodie
            } else {
                TopStyle::Jacket
            },
            top_color: d.pick(&[[0.10, 0.10, 0.11], [0.28, 0.07, 0.07], [0.18, 0.20, 0.15]]),
            accent: [0.60, 0.60, 0.58],
            bottom: BottomStyle::Trousers,
            bottom_color: d.pick(&BOTTOMS[..4]),
            shoes: Shoes::Sneakers,
            headwear: d.pick(&[
                Headwear::None,
                Headwear::Beanie([0.08, 0.08, 0.09]),
                Headwear::Cap([0.30, 0.06, 0.07]),
            ]),
            bag: None,
            ..civil
        }
    }

    /// Employé en veste de service `color` (aérogare).
    pub fn staff(seed: u64, color: Rgb) -> Self {
        let civil = Self::civilian(seed);
        Self {
            role: Role::Staff,
            top: TopStyle::Jacket,
            top_color: color,
            accent: [0.86, 0.86, 0.84],
            bottom: BottomStyle::Trousers,
            bottom_color: [0.09, 0.10, 0.13],
            shoes: Shoes::Leather,
            shoe_color: [0.05, 0.05, 0.055],
            headwear: Headwear::None,
            bag: None,
            ..civil
        }
    }

    /// Commerçant, tablier de la couleur de l'enseigne.
    pub fn shopkeeper(seed: u64, apron: Rgb) -> Self {
        let civil = Self::civilian(seed);
        Self {
            role: Role::Shopkeeper,
            top: TopStyle::Shirt,
            top_color: [0.84, 0.83, 0.80],
            bottom: BottomStyle::Trousers,
            headwear: Headwear::None,
            apron: Some(apron),
            bag: None,
            ..civil
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_always_gives_the_same_person() {
        assert_eq!(Look::civilian(42), Look::civilian(42));
        assert_ne!(Look::civilian(42), Look::civilian(43));
    }

    /// Aucun passant n'a le blouson marron du joueur : on ne doit pas se confondre avec un autre.
    #[test]
    fn nobody_wears_the_player_jacket() {
        let me = Look::player(0);
        let close = |c: Rgb| (0..3).all(|i| (c[i] - me.top_color[i]).abs() < 0.06);
        let outer = |l: &Look| matches!(l.top, TopStyle::Jacket | TopStyle::Coat);
        assert!(
            !(0..2000)
                .map(Look::civilian)
                .any(|l| outer(&l) && close(l.top_color))
        );
    }

    #[test]
    fn crowds_are_varied() {
        let crowd: Vec<_> = (0..200).map(Look::civilian).collect();
        let women = crowd.iter().filter(|l| l.build.female).count();
        assert!((70..130).contains(&women), "{women} femmes sur 200");
        for style in [
            TopStyle::Jacket,
            TopStyle::Coat,
            TopStyle::Hoodie,
            TopStyle::Shirt,
        ] {
            assert!(crowd.iter().any(|l| l.top == style), "{style:?} absent");
        }
        assert!(crowd.iter().all(|l| (1.5..2.0).contains(&l.build.stature)));
    }

    /// P87 : dans une foule de 200 passants, pas de sosies (même peau, même coiffure, même
    /// couvre-chef, même haut, même bas, mêmes couleurs), et de nombreuses silhouettes.
    #[test]
    fn no_twins_in_a_crowd() {
        let crowd: Vec<_> = (0..200).map(Look::civilian).collect();
        let same = |a: &Look, b: &Look| {
            a.skin == b.skin
                && a.headwear == b.headwear
                && a.hair == b.hair
                && a.hair_color == b.hair_color
                && a.top == b.top
                && a.top_color == b.top_color
                && a.bottom == b.bottom
                && a.bottom_color == b.bottom_color
        };
        let mut twins = 0;
        for (i, a) in crowd.iter().enumerate() {
            twins += crowd[i + 1..].iter().filter(|b| same(a, b)).count();
        }
        let mut shapes: Vec<_> = crowd.iter().map(|l| (l.hair, l.top, l.bottom)).collect();
        shapes.dedup();
        shapes.sort_by_key(|s| format!("{s:?}"));
        shapes.dedup();
        println!(
            "200 passants : {twins} paires de sosies, {} silhouettes",
            shapes.len()
        );
        assert_eq!(twins, 0, "{twins} paires de sosies");
        assert!(shapes.len() >= 40, "{} silhouettes seulement", shapes.len());
    }
}

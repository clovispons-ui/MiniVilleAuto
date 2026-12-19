//! Voitures générées par le code (P58, P59) : fiche de proportions (`spec`), coque (`loft`),
//! outils de maillage (`mesh`), roues (`wheel`), détails et habitacle (`details`), et le mode
//! `--showroom` pour les regarder (`showroom`).

pub mod details;
pub mod loft;
pub mod mesh;
pub mod showroom;
pub mod spec;
#[cfg(test)]
mod tests;
pub mod wheel;

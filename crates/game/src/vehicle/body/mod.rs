//! Voitures générées par le code (P58, P59) : fiche de proportions (`spec`), coque (`loft`),
//! outils de maillage (`mesh`), faces avant et arrière (`face`), flancs et toit (`trim`), roues
//! (`wheel`), plaques (`plate`), habitacle et équipement (`details`), et le mode `--showroom`
//! pour les regarder (`showroom`).

pub mod details;
mod face;
pub mod loft;
pub mod mesh;
pub mod plate;
pub mod showroom;
pub mod spec;
#[cfg(test)]
mod tests;
mod trim;
pub mod wheel;

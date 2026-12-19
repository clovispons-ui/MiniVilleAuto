//! Projection équirectangulaire locale : (lon, lat) en degrés → (x, z) en mètres.
//!
//! X vers l'est, Z vers le sud, origine au centre de la zone jouable.
//! Sur 1,5 km, l'erreur due à `cos(lat0)` fixe reste sous 0,1 m.

use std::sync::OnceLock;

/// Origine `(lon, lat)` en degrés : celle du profil de ville (`assets/cities/<id>.json`).
/// `mapgen` la fixe au démarrage avec `set_origin` ; sans cela (tests), c'est celle de la ville
/// par défaut.
static ORIGIN: OnceLock<(f64, f64)> = OnceLock::new();

/// Fixe l'origine. Doit être appelé avant tout `project`. Refuse un second appel différent.
pub fn set_origin(lon: f64, lat: f64) {
    let kept = *ORIGIN.get_or_init(|| (lon, lat));
    assert_eq!(kept, (lon, lat), "origine déjà fixée à une autre valeur");
}

/// L'origine `(lon, lat)` en cours.
pub fn origin() -> (f64, f64) {
    *ORIGIN.get_or_init(|| {
        let p = crate::city::load_from_repo(crate::city::DEFAULT_CITY)
            .expect("profil de la ville par défaut");
        (p.origin.lon, p.origin.lat)
    })
}

/// Rayon terrestre moyen (m).
pub const EARTH_RADIUS: f64 = 6_371_000.0;

/// Projette un point (lon, lat) en degrés vers `[x, z]` en mètres.
pub fn project(lon: f64, lat: f64) -> [f64; 2] {
    let (lon0, lat0) = origin();
    let x = EARTH_RADIUS * (lon - lon0).to_radians() * lat0.to_radians().cos();
    // La latitude croît vers le nord, Z vers le sud : d'où le signe moins.
    let z = -EARTH_RADIUS * (lat - lat0).to_radians();
    [x, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_is_zero() {
        let (lon, lat) = origin();
        assert_eq!(project(lon, lat), [0.0, 0.0]);
    }

    #[test]
    fn north_is_negative_z() {
        let (lon, lat) = origin();
        let [x, z] = project(lon, lat + 0.001);
        assert!(x.abs() < 1e-9);
        assert!((z + 111.2).abs() < 0.5, "z = {z}");
    }

    #[test]
    fn east_is_positive_x() {
        let (lon, lat) = origin();
        let [x, _] = project(lon + 0.001, lat);
        // 111,2 m × cos(lat) : environ 78,7 m aux latitudes du profil par défaut (45° N).
        assert!((x - 111.2 * lat.to_radians().cos()).abs() < 0.5, "x = {x}");
    }
}

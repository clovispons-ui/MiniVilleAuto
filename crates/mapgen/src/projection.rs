//! Projection équirectangulaire locale : (lon, lat) en degrés → (x, z) en mètres.
//!
//! X vers l'est, Z vers le sud, origine au centre de la zone jouable.
//! Sur 1,5 km, l'erreur due à `cos(lat0)` fixe reste sous 0,1 m.

/// Longitude de l'origine (degrés).
pub const ORIGIN_LON: f64 = -0.2430;
/// Latitude de l'origine (degrés).
pub const ORIGIN_LAT: f64 = 44.9150;
/// Rayon terrestre moyen (m).
pub const EARTH_RADIUS: f64 = 6_371_000.0;

/// Projette un point (lon, lat) en degrés vers `[x, z]` en mètres.
pub fn project(lon: f64, lat: f64) -> [f64; 2] {
    let x = EARTH_RADIUS * (lon - ORIGIN_LON).to_radians() * ORIGIN_LAT.to_radians().cos();
    // La latitude croît vers le nord, Z vers le sud : d'où le signe moins.
    let z = -EARTH_RADIUS * (lat - ORIGIN_LAT).to_radians();
    [x, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_is_zero() {
        assert_eq!(project(ORIGIN_LON, ORIGIN_LAT), [0.0, 0.0]);
    }

    #[test]
    fn north_is_negative_z() {
        let [x, z] = project(ORIGIN_LON, ORIGIN_LAT + 0.001);
        assert!(x.abs() < 1e-9);
        assert!((z + 111.2).abs() < 0.5, "z = {z}");
    }

    #[test]
    fn east_is_positive_x() {
        let [x, _] = project(ORIGIN_LON + 0.001, ORIGIN_LAT);
        // 111,2 m × cos(44,915°) ≈ 78,7 m
        assert!((x - 78.7).abs() < 0.5, "x = {x}");
    }
}

// Braquage à l'inclinaison : le téléphone tenu à l'horizontale à deux mains, comme un volant.
// Baisser la main droite braque à droite.
//
// Port de phone/tilt.js du dépôt pattssun/GTA-Times-Square (commit 46247fd, licence MIT,
// © 2026 Patrick Sun ; notice dans assets/CREDITS.md). Commentaires réécrits en français.
//
// Méthode :
// 1. La gravité dans le repère du téléphone, tirée de beta et gamma. Alpha (le cap) n'entre jamais
//    en jeu : pas de dérive, rien à calibrer, pas de boussole.
// 2. Quel bout du téléphone est la main droite du joueur : décidé quand l'écran est tenu sur la
//    tranche, gardé quand il est à plat, changé seulement si on le retourne franchement.
// 3. L'angle de braquage est l'écart de hauteur entre les deux bouts, en degrés.
// 4. Zone morte contre les tremblements, angle de repos réappris doucement (on tient rarement un
//    téléphone parfaitement droit), puis braquage complet à FULL_LOCK degrés.
//
// Axes (DeviceOrientation du W3C) : x vers le bord droit, y vers le bord haut, z hors de l'écran.

const DEG = Math.PI / 180;
const clamp = (v, a, b) => (v < a ? a : v > b ? b : v);

// Gravité en vecteur unitaire dans le repère du téléphone, pointant vers le bas.
export function gravityFromEuler(beta, gamma) {
  const b = beta * DEG, g = gamma * DEG;
  return { x: Math.cos(b) * Math.sin(g), y: -Math.sin(b), z: -Math.cos(b) * Math.cos(g) };
}

export const TILT = {
  DEAD: 2.5,                 // degrés de tremblement ignorés
  FULL_LOCK: [34, 25, 17],   // degrés pour le braquage complet : Calme, Normal, Vif
  SIDE_ON: 0.2,              // gravité sur la tranche courte au-delà de ça : le côté est connu
  SIDE_SWAP: 0.45,           // ... et il en faut autant dans l'autre sens pour le changer
  HEAL_BAND: 4.5,            // l'angle de repos n'est réappris que dans cette bande (degrés)
  HEAL_TAU: 6,               // ... lentement (secondes)
  SETTLE_S: 2, SETTLE_TAU: 0.6,  // ... plus vite pendant les deux premières secondes
  STALE_MS: 450,             // sans mesure depuis ce délai, le braquage retombe à zéro
};

export function makeTilt() {
  const T = {
    side: 0,       // +1 : le haut du téléphone est à droite du joueur ; -1 : à gauche ; 0 : inconnu
    bank: 0,       // degrés, + = main droite plus basse, avant zone morte
    steer: 0,      // -1 (tout à gauche) .. 1 (tout à droite)
    live: false,   // des mesures arrivent et le côté est connu
    flip: false,   // réglage « braquage inversé »
    level: 1,      // index dans FULL_LOCK
    bias: 0, age: 0, at: -Infinity, n: 0, raw: 0,
    g: { x: 0, y: 0, z: -1 },
    sample(g, now) {  // une mesure ; now en millisecondes
      if (!g || !Number.isFinite(g.x) || !Number.isFinite(g.y) || !Number.isFinite(g.z)) return;
      const dt = T.n ? clamp((now - T.at) / 1000, 0, 0.1) : 0;
      T.at = now; T.n++; T.g = g;
      if (Math.abs(g.x) > (T.side ? TILT.SIDE_SWAP : TILT.SIDE_ON)) {
        const s = g.x > 0 ? 1 : -1;
        if (s !== T.side) { T.side = s; T.bias = 0; T.age = 0; }
      }
      if (!T.side) { T.bank = 0; T.steer = 0; return; }
      const raw = T.raw = Math.asin(clamp(T.side * g.y, -1, 1)) / DEG;
      T.age += dt;
      const corrected = raw - T.bias;
      if (Math.abs(corrected) < TILT.HEAL_BAND) {
        T.bias += Math.min(1, dt / (T.age < TILT.SETTLE_S ? TILT.SETTLE_TAU : TILT.HEAL_TAU)) * (raw - T.bias);
      }
      T.bank = corrected;
      const a = Math.abs(corrected), full = TILT.FULL_LOCK[T.level] ?? TILT.FULL_LOCK[1];
      const v = a <= TILT.DEAD ? 0 : Math.sign(corrected) * Math.min(1, (a - TILT.DEAD) / (full - TILT.DEAD));
      T.steer = T.flip ? -v : v;
    },
    // À lire à chaque envoi : retombe à zéro si le capteur se tait.
    read(now) {
      T.live = T.side !== 0 && now - T.at < TILT.STALE_MS;
      return T.live ? T.steer : 0;
    },
    // Dans quel sens tourner la page pour qu'elle soit droite quand le navigateur reste en portrait
    // (rotation verrouillée) : +90 ou -90 ; 0 si on ne sait pas.
    uprightTurn() { return T.side > 0 ? -90 : T.side < 0 ? 90 : 0; },
    // « C'est tout droit » : l'angle tenu maintenant devient l'angle de repos.
    recentre() { T.bias = T.raw || 0; T.age = 0; },
  };
  return T;
}

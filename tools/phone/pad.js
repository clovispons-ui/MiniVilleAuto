// Règles pures de la page manette (pas de DOM) : testées par node --test tools/phone/pad.test.mjs.

const clamp = (v, a, b) => (v < a ? a : v > b ? b : v);

// Modes envoyés par le jeu (feedback.rs, `mode_name`) et leur nom sur la pastille.
export const MODES = [
  ['foot', 'À pied'], ['car', 'Voiture'], ['boat', 'Bateau'], ['air', 'Vol'], ['map', 'Carte'],
  ['shop', 'Comptoir'], ['menu', 'Menu'], ['title', 'Titre'], ['dead', 'Mort'],
];

// Textes des boutons qui changent de rôle selon le mode.
export function labels(mode, heli) {
  if (mode === 'air') {
    return heli
      ? { gas: 'Monter', brake: 'Descendre', up: '▲ Avancer', down: '▼ Reculer' }
      : { gas: 'Gaz', brake: 'Frein<br><small>ralentir</small>', up: '▲ Monter', down: '▼ Piquer' };
  }
  if (mode === 'boat') return { gas: 'Gaz', brake: 'Arrière', up: '', down: '' };
  return { gas: 'Gaz', brake: 'Frein<br><small>puis marche arrière</small>', up: '', down: '' };
}

export function okLabels(mode) {
  if (mode === 'shop') return { ok: 'Acheter', back: 'Fermer' };
  return { ok: 'Valider', back: 'Retour' };
}

// Avant / arrière du stick gauche envoyé au jeu en vol (`my`, -1 à 1). Le jeu lit une manette :
// en avion, stick tiré vers soi = monter ; en hélicoptère, stick poussé = avancer.
export function airStick(heli, up, down) {
  return heli ? up - down : down - up;
}

// Le plus grand cadre de proportions `aspect` (largeur / hauteur) qui tient dans w × h.
export function fitMap(w, h, aspect) {
  const a = aspect > 0.2 && aspect < 5 ? aspect : 16 / 9;
  const width = Math.max(0, Math.min(w, h * a));
  return { w: Math.round(width), h: Math.round(width / a) };
}

// Point touché dans le cadre de la carte, de 0 à 1 (origine en haut à gauche), arrondi à 1/10 000.
export function mapPoint(x, y, left, top, w, h) {
  const r4 = (v) => Math.round(v * 10000) / 10000;
  if (!(w > 0 && h > 0)) return [0.5, 0.5];
  return [r4(clamp((x - left) / w, 0, 1)), r4(clamp((y - top) / h, 0, 1))];
}

// Les boutons proposés ou les choix, comparés en texte : on ne redessine que s'ils changent.
export const pairsKey = (pairs) => JSON.stringify(Array.isArray(pairs) ? pairs : []);

// Ce qu'il faut envoyer en plus de ce qui est tenu : les touches brèves, une seule fois.
export function buttonsToSend(held, once) {
  return [...new Set([...held, ...once])];
}

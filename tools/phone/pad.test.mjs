// Tests de pad.js : node --test tools/phone/pad.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { MODES, labels, okLabels, airStick, fitMap, mapPoint, pairsKey, buttonsToSend } from './pad.js';

test('tous les modes du jeu ont un nom', () => {
  const names = MODES.map((m) => m[0]);
  for (const m of ['title', 'menu', 'shop', 'map', 'foot', 'car', 'boat', 'air', 'dead']) assert.ok(names.includes(m), m);
});

test('en vol, les boutons changent de sens entre avion et hélicoptère', () => {
  assert.equal(airStick(false, 1, 0), -1, 'avion : Monter = stick tiré vers soi');
  assert.equal(airStick(true, 1, 0), 1, 'hélicoptère : Avancer = stick poussé');
  assert.equal(airStick(true, 1, 1), 0);
  assert.equal(labels('air', true).gas, 'Monter');
  assert.equal(labels('air', false).up, '▲ Monter');
  assert.equal(labels('car', false).gas, 'Gaz');
  assert.equal(okLabels('shop').ok, 'Acheter');
  assert.equal(okLabels('menu').back, 'Retour');
});

test('le cadre de la carte garde les proportions du PC', () => {
  assert.deepEqual(fitMap(400, 100, 2), { w: 200, h: 100 });
  assert.deepEqual(fitMap(100, 400, 2), { w: 100, h: 50 });
  assert.deepEqual(fitMap(160, 900, 99), { w: 160, h: 90 }, 'proportions absurdes : 16/9');
});

test('le point touché reste dans la carte', () => {
  assert.deepEqual(mapPoint(150, 60, 100, 50, 100, 40), [0.5, 0.25]);
  assert.deepEqual(mapPoint(0, 999, 100, 50, 100, 40), [0, 1]);
  assert.deepEqual(mapPoint(1, 1, 0, 0, 0, 0), [0.5, 0.5], 'cadre pas encore mesuré');
});

test('touches brèves envoyées en plus de celles tenues, sans doublon', () => {
  assert.deepEqual(buttonsToSend(new Set(['fire']), new Set(['pick', 'fire'])), ['fire', 'pick']);
  assert.equal(pairsKey(undefined), '[]');
  assert.notEqual(pairsKey([['interact', 'Entrer']]), pairsKey([['interact', 'Sortir']]));
});

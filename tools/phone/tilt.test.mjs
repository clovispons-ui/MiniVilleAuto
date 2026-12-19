// Tests de tilt.js : node --test tools/phone/tilt.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { makeTilt, gravityFromEuler, TILT } from './tilt.js';

// Téléphone tenu sur la tranche (paysage) et incliné de `deg` degrés : gravité dans son repère.
const held = (deg) => ({ x: 0.9, y: -Math.sin(deg * Math.PI / 180), z: -0.2 });
const run = (t, g, ms = 3000) => { for (let i = 0; i <= ms; i += 16) t.sample(g, i); };

test('zone morte : un léger tremblement ne braque pas', () => {
  const t = makeTilt(); run(t, held(0)); t.sample(held(TILT.DEAD - 0.5), 4000);
  assert.equal(t.read(4000), 0);
});

test('braquage complet selon Calme, Normal, Vif', () => {
  for (const [level, lock] of TILT.FULL_LOCK.entries()) {
    const t = makeTilt(); t.level = level; run(t, held(0));
    t.sample(held(lock + 5), 3100);
    assert.ok(Math.abs(Math.abs(t.read(3100)) - 1) < 1e-9, `niveau ${level}`);
  }
});

test('braquage inversé et sens opposé', () => {
  const a = makeTilt(), b = makeTilt(); b.flip = true;
  for (const t of [a, b]) { run(t, held(0)); t.sample(held(20), 3100); }
  assert.ok(a.read(3100) !== 0 && a.read(3100) === -b.read(3100));
});

test('capteur muet : retombe à zéro après 450 ms', () => {
  const t = makeTilt(); run(t, held(0)); t.sample(held(30), 3100);
  assert.ok(t.read(3100) !== 0);
  assert.equal(t.read(3100 + TILT.STALE_MS + 1), 0);
});

test("angle de repos réappris : un téléphone tenu à 3° devient « droit »", () => {
  const t = makeTilt(); run(t, held(3), 6000);
  assert.equal(t.read(6000), 0);
});

test('gravité : à plat, rien sur la tranche', () => {
  const g = gravityFromEuler(0, 0);
  assert.ok(Math.abs(g.x) < 1e-9 && Math.abs(g.z + 1) < 1e-9);
});

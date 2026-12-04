// Загиб в плоскости (flipFolds): переворот ребра и «шатёр» нулевой высоты.
// JS = Rust бит в бит, загибов после ремонта нет
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {loadGeom} = require('./load.js');

const G = loadGeom();
const cases = {
  flip: [0,0,0, 10,0,0, 5,5,0,   10,0,0, 0,0,0, 5,4,0],
  tent: [0,0,0, 4,10,0, 0.5,-1,0,   4,10,0, 0,0,0, 0.5,-3,0,   0.5,-3,0, 0,0,0, 0.5,-1,0]
};
for(const [name, pos] of Object.entries(cases)) test('flipFolds: ' + name + ', Rust = JS', () => {
  const out = {};
  for(const rust of [false, true]){
    G.ev('GEOM_RUST = ' + rust);
    const r = G.ctx.flipFolds(Float32Array.from(pos));
    assert.ok(r, 'repaired');
    out[rust] = Array.from(r);
    assert.equal(G.ctx.foldKinds(r)[0], 0);
    assert.equal(G.ctx.flipFolds(r), null);
  }
  G.ev('GEOM_RUST = false');
  assert.deepEqual(out[true], out[false]);
  if(name === 'tent') assert.equal(out[false].length, 9);
});

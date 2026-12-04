// «Плавник» из двух игл, сложенных друг на друга (dropNeedleFins): JS = Rust
// бит в бит, обе иглы выпадают, обычные треугольники остаются
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {loadGeom} = require('./load.js');

const G = loadGeom();
test('needle fin: dropped, Rust = JS', () => {
  const fin = [0,0,10, 8,0,10, 3,0.0002,10,   8,0,10, 0,0,10, 5,0.0001,10,   0,0,0, 8,0,0, 4,5,0];
  const out = {};
  for(const rust of [false, true]){
    G.ev('GEOM_RUST = ' + rust);
    const r = G.ctx.dropNeedleFins(Float32Array.from(fin));
    out[rust] = Array.from(r);
    assert.equal(G.ctx.dropNeedleFins(r), null);
  }
  G.ev('GEOM_RUST = false');
  assert.deepEqual(out[false], fin.slice(18).map(x => Math.fround(x)));
  assert.deepEqual(out[true], out[false]);
});

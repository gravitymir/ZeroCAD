// earcut ядра на Rust (web/zc_core.wasm, core/src/earcut.rs) против
// THREE.ShapeUtils.triangulateShape из web/vendor: номера треугольников
// должны совпадать один в один — им пользуется meshBoolean на Rust, а
// сверка с JS идёт бит в бит. Случайные контуры: звёзды с дырами, точки на
// целых мм, повторы, коллинеарные точки, больше 80 вершин (z-порядок) и
// самопересекающиеся облака точек (проходы cureLocalIntersections/splitEarcut)
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('fs');
const path = require('path');
const {loadCore} = require('./load.js');

const {THREE} = loadCore([]);
const wasm = fs.readFileSync(path.join(__dirname, '..', '..', 'web', 'zc_core.wasm'));

function cases(seed, cloud){
  const rnd = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
  const ring = (cx, cy, r, n, cw, jag) => {
    const p = [];
    for(let i = 0; i < n; i++){
      const a = (cw ? -1 : 1) * 2 * Math.PI * i / n, rr = r * (1 - jag * rnd());
      let x = cx + rr * Math.cos(a), y = cy + rr * Math.sin(a);
      if(rnd() < 0.15){ x = Math.round(x); y = Math.round(y); }
      p.push([x, y]);
      if(rnd() < 0.05) p.push([x, y]);
      if(rnd() < 0.08 && p.length > 1){ const q = p[p.length - 2]; p.push([(x + q[0]) / 2, (y + q[1]) / 2]); }
    }
    if(rnd() < 0.1) p.push(p[0].slice());
    return p;
  };
  const out = [];
  for(let k = 0; k < 1500; k++){
    const n = 3 + Math.floor(rnd() * (rnd() < 0.3 ? 200 : 20));
    const outer = cloud
      ? Array.from({length: n}, () => [Math.round((rnd() - 0.5) * 20 * (rnd() < 0.3 ? 1 : 10)) / 10, Math.round((rnd() - 0.5) * 20) / (rnd() < 0.5 ? 1 : 3)])
      : ring(0, 0, 10, n, rnd() < 0.5, rnd() * 0.7);
    const holes = [], nh = rnd() < 0.5 ? 0 : 1 + Math.floor(rnd() * 4);
    for(let h = 0; h < nh; h++) holes.push(ring((rnd() - 0.5) * 8, (rnd() - 0.5) * 8, 0.5 + rnd() * 2, 3 + Math.floor(rnd() * 12), rnd() < 0.7, rnd() * 0.5));
    out.push([outer, holes]);
  }
  return out;
}

async function compare(seed, cloud){
  const {instance} = await WebAssembly.instantiate(wasm);
  const X = instance.exports;
  let bad = 0, first = null;
  for(const [outer, holes] of cases(seed, cloud)){
    const V2 = p => new THREE.Vector2(p[0], p[1]);
    let js;
    try{ js = THREE.ShapeUtils.triangulateShape(outer.map(V2), holes.map(h => h.map(V2))).flat().join(','); }
    catch(e){ js = 'THROW'; }
    const rings = [outer, ...holes], flat = [rings.length, ...rings.map(r => r.length), ...rings.flat(2)];
    const sp = X.zc_seg(flat.length); // сначала zc_seg: он может нарастить память
    new Float64Array(X.memory.buffer, sp, flat.length).set(flat);
    const len = X.zc_triangulate_shape();
    const rs = X.zc_stat() === 1 ? 'THROW' : Array.from(new Float32Array(X.memory.buffer, X.zc_out(), len)).join(',');
    if(js !== rs){ bad++; if(!first) first = {outer, holes, js, rs}; }
  }
  assert.equal(bad, 0, 'earcut differs from three: ' + JSON.stringify(first).slice(0, 400));
}

test('earcut on Rust = three: stars with holes', () => compare(4711, false));
test('earcut on Rust = three: self-intersecting point clouds', () => compare(99, true));

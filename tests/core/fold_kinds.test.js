// Загиб или клин (foldKinds): треугольник поверх соседа в той же плоскости
// — загиб (изъян сетки), те же нормали навстречу, но вершина на 0.5 мм выше
// — клин (честное лезвие). Те же случаи, что fold_and_wedge_are_told_apart
// в ядре; вкладка = документ сверяет get_state (headless_parity)
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {loadGeom} = require('./load.js');

const G = loadGeom();
test('fold vs thin wedge', () => {
  const fold = [0,0,0, 10,0,0, 5,5,0,   10,0,0, 0,0,0, 5,4,0];
  const wedge = [0,0,0, 10,0,0, 5,5,0,   10,0,0, 0,0,0, 5,4,0.5];
  assert.deepEqual(Array.from(G.ctx.foldKinds(Float32Array.from(fold))), [1, 0]);
  assert.deepEqual(Array.from(G.ctx.foldKinds(Float32Array.from(wedge))), [0, 1]);
  assert.equal(G.ctx.foldedEdgeCount(Float32Array.from(wedge)), 1);
});

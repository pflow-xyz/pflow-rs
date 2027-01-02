#!/usr/bin/env node
// shape-test.mjs: shape_cid and design_cid are the same under WASM as natively.
//
//   node crates/pflow-wasm/npm/shape-test.mjs <package dir>
//
// Runs shapeCid and designCid from the built package over pflow-canon's corpus and compares
// every answer with goldens.json and design-goldens.json in
// crates/pflow-canon/tests/fixtures, which the native build is held to (cargo
// test -p pflow-canon --test goldens --test design). Every
// file is passed as JSON text and, parsed, as an object.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const pkgDir = resolve(process.argv[2] ?? 'target/npm/pflow-wasm');
const here = dirname(fileURLToPath(import.meta.url));
const fixtures = join(here, '..', '..', 'pflow-canon', 'tests', 'fixtures');
const goldens = JSON.parse(readFileSync(join(fixtures, 'goldens.json'), 'utf8')).nets;
const designs = JSON.parse(readFileSync(join(fixtures, 'design-goldens.json'), 'utf8')).nets;

const { default: init, shapeCid, shape, designCid, design } = await import(pathToFileURL(join(pkgDir, 'pflow-wasm.inline.js')).href);
await init();

let n = 0;
let slowest = ['', 0];
for (const dir of ['corpus', 'edge']) {
  for (const f of readdirSync(join(fixtures, dir)).sort()) {
    if (!/\.jsonld?$/.test(f)) continue;
    const name = `${dir}/${f}`;
    const text = readFileSync(join(fixtures, dir, f), 'utf8');
    const want = goldens[name];
    assert.ok(want, `${name}: not in goldens.json`);
    for (const input of [text, JSON.parse(text)]) {
      const t0 = performance.now();
      let got;
      try {
        got = { shape_cid: shapeCid(input) };
      } catch (e) {
        got = { error: e.message };
      }
      const ms = performance.now() - t0;
      if (ms > slowest[1]) slowest = [name, ms];
      assert.deepEqual(got, want, name);
      try {
        got = { design_cid: designCid(input) };
      } catch (e) {
        got = { error: e.message };
      }
      assert.deepEqual(got, designs[name], `${name}: design`);
    }
    n++;
  }
}
assert.equal(n, Object.keys(goldens).length, 'every golden was checked');
const s = shape(readFileSync(join(fixtures, 'edge', 'roles.jsonld'), 'utf8'));
assert.equal(s.shape_cid, goldens['edge/roles.jsonld'].shape_cid);
assert.match(s.shape, /^\{"arcs":/);
assert.equal(n, Object.keys(designs).length, 'every design golden was checked');
const d = design(readFileSync(join(fixtures, 'edge', 'roles.jsonld'), 'utf8'));
assert.equal(d.design_cid, designs['edge/roles.jsonld'].design_cid);
assert.match(d.design, /^\{"arcs":/);
console.log(`ok   designCid under WASM matches design-goldens.json for ${n} documents`);
console.log(`ok   shapeCid under WASM matches goldens.json for ${n} documents (slowest ${slowest[0]}: ${slowest[1].toFixed(1)} ms)`);

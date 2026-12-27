// The learning tools and the provenance record, through the built server.
//   node crates/pflow-wasm/mcp/test-learn.mjs <built pflow-mcp dir>
//
// tour, bundle_parts and get replay what pflow.xyz/mcp's handlers answered
// (crates/pflow-hosted/tests/fixtures/native/tutorial_goldens.json). That the
// engine answers them so is pflow-hosted's tests/learn.rs; this is the package:
// the same call, over MCP, with the server's own argument handling in between.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const dir = resolve(process.argv[2] ?? 'target/npm/pflow-mcp');
const here = dirname(fileURLToPath(import.meta.url));
const need = createRequire(join(dir, 'package.json'));
const sdk = (p) => import(pathToFileURL(need.resolve(`@modelcontextprotocol/sdk/${p}`)).href);
const { Client } = await sdk('client/index.js');
const { StdioClientTransport } = await sdk('client/stdio.js');
const client = new Client({ name: 'test-learn', version: '0' });
await client.connect(new StdioClientTransport({ command: process.execPath, args: [join(dir, 'server.mjs')] }));

const golden = JSON.parse(readFileSync(join(here, '../../pflow-hosted/tests/fixtures/native/tutorial_goldens.json'), 'utf8'));
const words = JSON.parse(readFileSync(join(here, '../../pflow-hosted/vendor/pflow-xyz/tutorial_lessons.json'), 'utf8'));
const pkg = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));

/** Every ontology term an answer named. */
const named = new Set();

/** The answer without its record, and the record. */
const call = async (name, args = {}) => {
  const r = await client.callTool({ name, arguments: args });
  const text = r.content[0].text;
  if (!name.startsWith('ontology_')) for (const [iri] of text.matchAll(/https:\/\/ontology\.pflow\.xyz\/(?:term|part)\/[\w-]+/g)) named.add(iri);
  if (r.isError) { assert.ok(!text.includes('"provenance"')); return { error: text }; }
  const { provenance, ...value } = JSON.parse(text);
  assert.equal(provenance?.call?.name, name, `${name}: every answer carries its record`);
  assert.deepEqual(Object.keys(provenance).sort(), ['call', 'engine']);
  assert.deepEqual(Object.keys(provenance.engine).sort(), ['app', 'registry', 'seal_version']);
  assert.equal(provenance.engine.app, `pflow-mcp ${pkg.version}`);
  assert.equal(provenance.engine.seal_version, golden.seal_version);
  assert.ok(JSON.stringify(provenance).length <= 2048);
  return { value, provenance };
};
let passed = 0;
const step = (what) => { passed += 1; console.log(`ok  ${what}`); };

// Equal but for which engine ran, and a continuous run's numbers within 1e-9.
function same(got, want, path) {
  if (path.endsWith('.engine_version')) return assert.match(got, /^pflow-rs /, path);
  if (path.endsWith('result.engine')) return assert.equal(got.replace('pflow-rs', 'go-pflow'), want.replace('pflow-rs', 'go-pflow'), path);
  if (typeof want === 'number' && /\.(series|final)\./.test(path)) return assert.ok(Math.abs(got - want) <= 1e-9 * Math.max(1, Math.abs(want)), `${path}: ${got} vs ${want}`);
  if (want && typeof want === 'object') {
    assert.deepEqual(Object.keys(got ?? {}).sort(), Object.keys(want).sort(), path);
    for (const k of Object.keys(want)) same(got[k], want[k], `${path}.${k}`);
    return undefined;
  }
  return assert.strictEqual(got, want, path);
}

{
  let n = 0, skipped = 0;
  for (const c of golden.cases) {
    const name = c.tool.replace('pflow_', '');
    if (!['tour', 'bundle_parts', 'get'].includes(name)) { skipped += 1; continue; }
    // the SDK drops arguments a tool does not declare, and refuses a wrong type before the server sees it
    const known = { tour: ['tutorial'], bundle_parts: ['find', 'instances', 'links'], get: ['cid'] }[name];
    if (Object.keys(c.arguments).some((k) => !known.includes(k))) { skipped += 1; continue; }
    const r = await call(name, c.arguments);
    if (r.error && /Invalid arguments|-32602/.test(r.error)) { assert.ok(c.error, c.name); skipped += 1; continue; }
    if (c.error) assert.equal(r.error, c.error, c.name);
    else { assert.ok(r.value, `${c.name}: ${r.error}`); same(r.value, c.answer, c.name); }
    n += 1;
  }
  assert.ok(n > 160, `${n} cases replayed`);
  step(`${n} recorded answers and refusals of pflow.xyz/mcp come back the same (${skipped} are other tools', or refused earlier by the argument types)`);
}

// Every path from nothing, carrying progress; every engine call quoted re-runs here under its local name, with only
// the words added around it. ssa and lean are no tools of this package: their lessons run them inside.
const bare = ({ in_plain_words: _w, glossary: _g, ...value }) => value;
{
  const inside = [];
  for (const path of ['A', 'B', 'C', 'D', 'E', 'F']) {
    let progress;
    let again = 0;
    const lessons = words.lessons.filter((l) => l.paths.includes(path));
    for (const l of lessons) {
      const at = { path, lesson: l.id, ...(progress ? { progress } : {}) };
      const asked = (await call('tour', { tutorial: { op: 'lesson', ...at } })).value;
      assert.ok(!('engine' in asked) && !('tour' in asked) && !('answer' in asked), `${path} ${l.id}: the question carries no answer`);
      const prediction = l.ask.choices ? l.ask.choices.find((c) => c.value === l.ask.expect).id : 'a queue at the bakery';
      const { value: told, error } = await call('tour', { tutorial: { op: 'predict', ...at, prediction } });
      assert.ok(told, `${path} ${l.id}: ${error}`);
      assert.equal(told.outcome, l.ask.choices ? 'hit' : 'taught', l.id);
      if (asked.lesson.net) assert.deepEqual((await call('get', { cid: asked.lesson.net.cid })).value.net, asked.lesson.net.net, `${l.id}: its net's CID reads as the net`);
      for (const e of [told.engine, told.engine?.compared_with, told.engine?.replayed_with]) {
        if (!e) continue;
        const name = e.tool.replace('pflow_', '');
        if (['ssa', 'lean'].includes(name)) { inside.push(`${l.id} (${name})`); continue; }
        const { value, provenance, error: refused } = await call(name, e.args);
        assert.ok(value, `${l.id}: ${name}: ${refused}`);
        same(bare(value), e.result, `${l.id}.result`);
        if (e.args.net) assert.match(provenance.call.arguments.net.cid, /^z4EBG9j/, `${l.id}: the record names the net by its CID`);
        again += 1;
      }
      progress = told.tutorial.progress;
    }
    assert.ok((await call('tour', { tutorial: { path, progress } })).value.tutorial.levels.every((x) => x.reached), `${path}: every level is reached`);
    step(`path ${path} walks from nothing to its end (${lessons.length} lessons), and its ${again} engine calls re-run`);
  }
  console.log(`    run inside their lesson only: ${[...new Set(inside)].join(', ')}`);
}

// The record: hosted's own, call for call, for the tools both have. Before any net is
// loaded: a call without one is then the hosted call, and not one about the last net loaded.
{
  let n = 0;
  for (const p of golden.provenance) {
    const name = p.tool.replace('pflow_', '');
    const r = await call(name, p.arguments);
    if (r.error) continue;
    const net = p.arguments.net;
    const small = !net || (Object.keys(net.places ?? {}).length <= 50 && Object.keys(net.places ?? {}).length + Object.keys(net.transitions ?? {}).length + (net.arcs ?? []).length <= 250);
    if (small) { assert.deepEqual(r.provenance.call, { ...p.call, name }, p.name); n += 1; } else assert.equal(r.provenance.call.arguments.net.omitted, true, p.name);
  }
  assert.ok(n > 0);
  step(`${n} provenance records are the hosted ones`);
}

// Plain words and a caller's own names for the parts, on a net of either shape, loaded or given.
{
  const jar = { name: 'jar', places: [{ id: 'jar', initial: 2 }, { id: 'eaten' }], transitions: [{ id: 'eat' }], arcs: [{ from: 'jar', to: 'eat' }, { from: 'eat', to: 'eaten' }] };
  await call('load_net', { model: jar });
  const vocabulary = { places: { jar: 'kitchen/cookies' }, transitions: { eat: 'have one' } };
  const properties = [{ kind: 'deadlock-free' }, { kind: 'conserves' }];
  const said = async (name, args) => (await call(name, args)).value.in_plain_words.answers;
  assert.match((await said('verify', { properties, vocabulary }))[0], /have one/);
  assert.match((await said('invariants', { vocabulary }))[0], /eaten \+ cookies = 2/);
  const forms = [{}, { net: 'jar' }, { model: jar }, { model: JSON.stringify(jar) }, { net: (await call('export', {})).value.net }];
  const all = await Promise.all(forms.map((f) => said('reachability', f)));
  assert.match(all[0][0], /3 different situations/);
  for (const a of all) assert.deepEqual(a, all[0]);
  assert.equal((await call('invariants', { kind: 't' })).value.in_plain_words, undefined, 'runs that come back have no sentence');
  await call('fire', { transition: 'eat' });
  assert.equal((await call('reachability', { from: 'current' })).value.in_plain_words, undefined, 'the words are about the net as it starts');
  for (const name of ['verify', 'reachability', 'invariants', 'info']) {
    assert.match((await call(name, { vocabulary: { places: 3 }, ...(name === 'verify' ? { properties } : {}) })).error, /^vocabulary: places: an object/, name);
  }
  const info = (await call('info', { scenario: ['eat', 'eat', 'eat'], vocabulary })).value.read_back;
  assert.match(info.text, /The run you gave stops at step 3: "have one" cannot happen then, because it takes 1 from "cookies", which holds 0\./);
  assert.equal((await call('info')).value.read_back, undefined);
  const edited = (await call('edit', { net: 'jar', ops: [{ op: 'add_tokens', id: 'jar', delta: 1 }] })).value;
  assert.match(edited.read_back.text, /At the start, "jar" holds 3; "eaten" is empty\./);
  step('a finding is also said in plain words, in the names a vocabulary gives, and a net is read back');
}

{
  const page = await call('tour', { tutorial: { op: 'lesson', lesson: 'tokens', deliver: 'page' } });
  assert.match(page.error, /Leave deliver out.*https:\/\/pflow\.xyz\/mcp/);
  step('page delivery is refused with the next step');
}

{
  const { value } = await call('bundle_parts', { find: 'approval desk' });
  assert.equal(value.parts[0].part, 'approval');
  const cid = value.parts[0].net_cid;
  assert.equal((await call('cid', { net: cid })).value.cid, cid, 'a tool that takes net takes a catalog CID, and it seals to it');
  assert.match((await call('get', { cid: 'z4EBG9jNotHere' })).error, /pflow_get at https:\/\/pflow\.xyz\/mcp/);
  step('a part is found by its everyday name, and its CID reads as a net');
}

// A net given by name, or left out, is recorded by its CID; a model given to load_net by its size.
{
  const net = { '@context': 'https://pflow.xyz/schema', '@type': 'PetriNet', name: 'two', token: ['https://pflow.xyz/tokens/black'],
    places: { a: { '@type': 'Place', initial: [2], x: 0, y: 0 }, b: { '@type': 'Place', initial: [0], x: 90, y: 0 } }, transitions: { t: { '@type': 'Transition', x: 45, y: 0 } },
    arcs: [{ '@type': 'Arrow', source: 'a', target: 't', weight: [1] }, { '@type': 'Arrow', source: 't', target: 'b', weight: [1] }] };
  const loaded = await call('load_net', { model: net });
  const cid = loaded.value.cid;
  for (const [name, args] of [['info', {}], ['info', { net: 'two' }], ['info', { net }], ['state', {}], ['simulate', {}], ['reachability', {}], ['cid', {}], ['fire', { transition: 't' }]]) {
    assert.deepEqual((await call(name, args)).provenance.call.arguments.net, { cid }, `${name} ${JSON.stringify(args).slice(0, 40)}`);
  }
  assert.equal((await call('list_nets')).provenance.call.arguments.net, undefined);
  // the hosted arguments and the loaded net's are not mixed
  assert.deepEqual((await call('fire', { sequence: ['t', 't'] })).value.marking, { a: 0, b: 2 }, 'a sequence starts from the net\'s own marking');
  assert.equal((await call('state')).value.marking.a, 1, 'and does not move the loaded net');
  assert.ok((await call('fire', { sequence: ['t'], transition: 't' })).error);
  assert.ok((await call('simulate', { t_end: 2, tEnd: 2 })).error);
  assert.equal((await call('simulate', { t_end: 2, points: 3 })).value.t.length, 3);
  step('a loaded net is recorded by its CID, and the two forms of fire, simulate and reachability stay apart');
}

// A net too large to seal in passing is named by its size, at once.
{
  const n = 60;
  const places = Object.fromEntries(Array.from({ length: n }, (_, i) => [`p${i}`, { '@type': 'Place', initial: [1], x: i, y: 0 }]));
  const t0 = performance.now();
  const r = await call('info', { net: { '@context': 'https://pflow.xyz/schema', '@type': 'PetriNet', places, transitions: {}, arcs: [] } });
  assert.equal(r.provenance.call.arguments.net.omitted, true);
  assert.ok(r.provenance.call.arguments.net.bytes > 1000 && performance.now() - t0 < 2000);
  step('a large net is named by its size, not sealed for the record');
}

// The terms come from pflow-hosted's copy of the ontology's catalog, the lookups from the snapshot beside it: an older
// snapshot would have a lesson name a term this package then says it knows nothing about.
{
  const unknown = [];
  for (const iri of named) if ((await call('ontology_describe', { term: iri })).value?.label == null) unknown.push(iri);
  assert.ok(named.size > 30, `${named.size} terms`);
  assert.deepEqual(unknown, [], 'the ontology snapshot is older than the lessons: build from ontology 0.10.0 or newer');
  step(`the ${named.size} ontology terms the answers name are all in the bundled snapshot`);
}

{
  const listed = (await client.listPrompts()).prompts;
  assert.deepEqual(listed.map((p) => [p.name, p.title, p.description]), [[words.prompt.descriptor.name, words.prompt.descriptor.title, words.prompt.descriptor.description]]);
  const got = await client.getPrompt({ name: 'learn-pflow' });
  assert.equal(got.messages[0].content.text, words.prompt.messages[0].content.text.replaceAll('pflow_tour', 'tour'));
  const tools = (await client.listTools()).tools;
  for (const name of ['tour', 'bundle_parts', 'get']) assert.ok(!/pflow_(tour|bundle_parts|bundle_net)/.test(JSON.stringify(tools.find((t) => t.name === name))), `${name}: names are local`);
  step('learn-pflow is the one prompt, in the hosted words');
}

await client.close();
console.log(`test-learn: ${passed} passed`);

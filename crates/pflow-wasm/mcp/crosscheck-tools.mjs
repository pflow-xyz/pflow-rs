// Live cross-check: the built local server's ports of the pflow.xyz/mcp tools
// (hosted.mjs, crates/pflow-hosted) against the hosted ones, same arguments,
// on the nets in crates/pflow-hosted/tests/fixtures/nets. Needs the network, so
// it is not part of wasm-mcp-test; the offline guards are pflow-hosted's tests
// (cargo test -p pflow-hosted), which replay captured hosted answers and
// pflow-native's goldens.
//   node crates/pflow-wasm/mcp/crosscheck-tools.mjs <built pflow-mcp dir> [nets dir] [endpoint]
import { isDeepStrictEqual } from 'node:util';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';

const here = dirname(fileURLToPath(import.meta.url));
const dir = resolve(process.argv[2] ?? 'target/npm/pflow-mcp');
const netsDir = resolve(process.argv[3] ?? join(here, '..', '..', 'pflow-hosted', 'tests', 'fixtures', 'nets'));
const endpoint = process.argv[4] ?? 'https://pflow.xyz/mcp';

// Per tool: the arguments besides `net`, and the keys whose values legitimately
// differ (documented in crates/pflow-hosted). export's svg is pflow-rs's own
// drawing, so only its json form is compared.
const PROPERTIES = ['deadlock-free', 'bounded', 'live', 'l4-live', 'terminating', 'conserves'].map((kind) => ({ kind }));
const CALLS = {
  check: [{}],
  cid: [{}],
  info: [{}, { read_back: true }, { read_back: true, vocabulary: 'net' }, { scenario: 'first' }],
  incidence: [{}],
  invariants: [{}, { kind: 'p' }, { kind: 't' }, { vocabulary: 'net' }],
  reachability: [{}, { max_states: 3 }, { vocabulary: 'net' }, { vocabulary: { places: 3 } }],
  fire: [{ sequence: [] }, { sequence: 'first' }],
  edit: [{ ops: [{ op: 'set_label', id: 'first', label: 'the first step' }] }],
  validate: [{}, { reachability: true, max_states: 500 }],
  verify: [{ properties: PROPERTIES }, { properties: PROPERTIES, vocabulary: 'net' }, { properties: PROPERTIES, max_states: 3 }, { properties: [{ kind: 'nope' }] }],
  export: [{ format: 'json' }],
  sde: [{ runs: 3, seed: 5, points: 11 }],
  simulate: [{ t_end: 1, points: 5 }],
};

const client = new Client({ name: 'crosscheck', version: '0' });
await client.connect(new StdioClientTransport({ command: process.execPath, args: [join(dir, 'server.mjs')] }));

// The hosted validate lists its issues in an order that varies between calls,
// so its issue lists are compared as sets.
const stable = (x) => (x && typeof x === 'object' && !Array.isArray(x)
  ? `{${Object.keys(x).sort().map((k) => JSON.stringify(k) + ':' + stable(x[k])).join(',')}}`
  : Array.isArray(x) ? `[${x.map(stable).join(',')}]` : JSON.stringify(x));
const canon = (name, a) => {
  if (a.error) return a;
  if (name === 'invariants') { // Go writes an empty list as null
    const v = { ...a.value };
    for (const k of ['p_invariants', 't_invariants']) if (v[k] === null) v[k] = [];
    return { ...a, value: v };
  }
  // each engine names itself, and the two solvers' last digits differ
  if (name === 'simulate') return { ...a, value: JSON.parse(JSON.stringify(a.value, (_, x) => (typeof x === 'number' ? Number(x.toPrecision(9)) : x)).replace('ode (go-pflow', 'ode (pflow-rs')) };
  if (name === 'edit' && a.value.warning) return { ...a, value: { ...a.value, warning: a.value.warning.replace('go-pflow', 'pflow-rs') } };
  if (name !== 'validate') return a;
  const v = { ...a.value };
  for (const k of ['errors', 'warnings', 'info']) if (Array.isArray(v[k])) v[k] = v[k].map(stable).sort();
  return { ...a, value: v };
};
// Documented differences (crates/pflow-hosted): a composition's CID is not
// computed locally (cid refuses, export leaves cid out); and a net with a gate is
// refused by simulate, where the hosted tool switches engine.
const documented = (name, f, l) => (/^bundle-/.test(f) && (name === 'cid' || name === 'export'))
  || (name === 'simulate' && l.error && /this net has a gate/.test(l.value));
const answer = (r) => {
  if (r.isError) return { error: true, value: r.content[0].text };
  // the record names the server that answered, so it differs; its shape is test-learn.mjs's
  const { provenance: _, ...value } = JSON.parse(r.content[0].text);
  return { error: false, value };
};
const hosted = async (name, args) => {
  const res = await fetch(endpoint, {
    method: 'POST',
    headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: `pflow_${name}`, arguments: args } }),
  });
  const body = await res.json();
  if (body.error) throw new Error(`hosted: ${JSON.stringify(body.error)}`);
  return answer(body.result);
};
const local = async (name, args) => answer(await client.callTool({ name, arguments: args }));

// The arguments that depend on the net: 'net' names every part of it anew, 'first' is its first transition.
const forNet = (net, extra) => {
  const ids = (m) => (m && typeof m === 'object' && !Array.isArray(m) ? Object.keys(m).sort() : []);
  const [first] = ids(net.transitions);
  const args = { net, ...extra };
  if (extra.vocabulary === 'net') {
    const named = (m, w) => Object.fromEntries(ids(m).map((id, i) => [id, i % 2 ? `${w} ${i}` : [`group ${i}/${w}`, 'other']]));
    args.vocabulary = { places: named(net.places, 'thing'), transitions: named(net.transitions, 'step') };
  }
  for (const k of ['sequence', 'scenario']) if (extra[k] === 'first') args[k] = first ? [first, first] : [];
  if (extra.ops) args.ops = extra.ops.map((o) => (o.id === 'first' ? { ...o, id: first ?? 'none' } : o));
  return args;
};

// Where two answers part, one line a place.
const differs = (h, l, path = '') => {
  if (isDeepStrictEqual(h, l)) return [];
  if (h && l && typeof h === 'object' && typeof l === 'object') return [...new Set([...Object.keys(h), ...Object.keys(l)])].flatMap((k) => differs(h[k], l[k], `${path}.${k}`));
  return [`  ${path || 'answer'}\n    hosted: ${JSON.stringify(h)?.slice(0, 300)}\n    local:  ${JSON.stringify(l)?.slice(0, 300)}`];
};

let failed = 0, passed = 0;
// golden.json there is the CID contract, not a net; agreement/ has a weight of 0 and a guard.
const files = ['', 'agreement/'].flatMap((d) => (existsSync(join(netsDir, d)) ? readdirSync(join(netsDir, d)).map((f) => d + f) : []));
for (const f of files.filter((f) => /\.json(ld)?$/.test(f) && f !== 'golden.json').sort()) {
  const net = JSON.parse(readFileSync(join(netsDir, f), 'utf8'));
  for (const [name, variants] of Object.entries(CALLS)) {
    for (const extra of variants) {
      const args = forNet(net, extra);
      const [h, l] = await Promise.all([hosted(name, args), local(name, args)]);
      const label = `${name}${Object.keys(extra).length ? ' ' + JSON.stringify(extra) : ''} on ${f}`;
      // Refusals are not compared word for word, but for a guard's: its next step is the hosted text.
      if (h.error && l.error && /guard/.test(h.value) && h.value.replace('go-pflow', 'pflow-rs') !== l.value) {
        failed++; console.log(`DIFF ${label}\n${differs(h.value, l.value).join('\n')}`); continue;
      }
      if (h.error && l.error) { passed++; console.log(`ok   ${label}: both refuse`); continue; }
      if (documented(name, f, l)) { console.log(`skip ${label}: documented difference`); continue; }
      if (isDeepStrictEqual(canon(name, h), canon(name, l))) { passed++; console.log(`ok   ${label}`); continue; }
      failed++;
      console.log(`DIFF ${label}\n${differs(canon(name, h).value, canon(name, l).value).slice(0, 4).join('\n')}`);
    }
  }
}
await client.close();
console.log(`${passed} agree, ${failed} differ (${endpoint})`);
if (failed) process.exit(1);

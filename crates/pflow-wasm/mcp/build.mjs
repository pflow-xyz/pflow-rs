#!/usr/bin/env node
// Assemble @pflow-xyz/pflow-mcp: server.mjs + two builds of the wasm engine's
// inline entry: the browser package's (pflow-wasm.inline.js, embedded in
// artifact_html's pages) and the `hosted` one (pflow-wasm-hosted.inline.js, the
// pflow.xyz/mcp tools as well, which the server runs).
//   node crates/pflow-wasm/mcp/build.mjs <pflow-wasm package dir> <out dir> <hosted engine package dir>
// `make wasm-mcp` builds both first.
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const [wasmPkg, outDir, hostedPkg] = process.argv.slice(2);
if (!wasmPkg || !outDir || !hostedPkg) { console.error('usage: build.mjs <pflow-wasm package dir> <out dir> <hosted engine package dir>  (CHYP_PKG, ONTOLOGY_DIR override the sibling checkouts)'); process.exit(2); }
const here = dirname(fileURLToPath(import.meta.url));
// The package's own version, independent of the workspace (pflow-wasm's) one:
// the MCP surface changes on its own schedule. Bump it here; npm refuses a
// version it already has.
const version = '0.5.1';
const engineVersion = JSON.parse(readFileSync(join(wasmPkg, 'package.json'), 'utf8')).version;

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });
for (const f of ['server.mjs', 'ontology.mjs', 'chyp.mjs', 'hosted.mjs', 'learn.mjs', 'hosted-tools.json', 'compose-tools.json', 'compose.mjs', 'examples.mjs', 'pages.mjs']) copyFileSync(join(here, f), join(outDir, f));
// What clients are told about tour and bundle_parts, and the learn-pflow prompt: pflow.xyz/mcp's own words, picked out
// of the file pflow-hosted embeds (vendored and hash-locked, pflow-xyz-tutorial.lock), so there is no copy to edit here.
const { tour_tool, parts_tool, prompt } = JSON.parse(readFileSync(join(here, '..', '..', 'pflow-hosted', 'vendor', 'pflow-xyz', 'tutorial_lessons.json'), 'utf8'));
writeFileSync(join(outDir, 'learn-tools.json'), JSON.stringify({ tour_tool, parts_tool, prompt }, null, 1) + '\n');
cpSync(join(here, 'views'), join(outDir, 'views'), { recursive: true });
cpSync(join(here, 'examples'), join(outDir, 'examples'), { recursive: true });

// chyp-rs: `make wasm` in the chyp-rs checkout builds pkg/. Apache-2.0, so its
// LICENSE, NOTICE and THIRD-PARTY-NOTICES travel with it.
const chypPkg = process.env.CHYP_PKG ?? join(here, '..', '..', '..', '..', 'chyp-rs', 'pkg');
if (!existsSync(join(chypPkg, 'chyp_rs_bg.wasm'))) throw new Error(`no chyp-rs build at ${chypPkg}: run \`make wasm\` in chyp-rs`);
mkdirSync(join(outDir, 'chyp'));
for (const f of ['chyp_rs.js', 'chyp_rs_bg.wasm', 'LICENSE', 'NOTICE', 'THIRD-PARTY-NOTICES']) copyFileSync(join(chypPkg, f), join(outDir, 'chyp', f));

// The ontology snapshot (CC0), stamped: build/release.ttl, the graph
// ontology.pflow.xyz publishes. The ontology's Makefile says what is in a
// release and its audit holds that line; build/core.ttl is its authoring build,
// with modules it has not released (0.10.0's contract graph alone is 9 MB).
const onto = process.env.ONTOLOGY_DIR ?? join(here, '..', '..', '..', '..', 'ontology-pflow-xyz');
if (!existsSync(join(onto, 'build', 'release.ttl'))) throw new Error(`no ontology release at ${onto}: run \`make build/release.ttl\` in ontology-pflow-xyz (0.11.0 or newer: the lessons name terms older ones lack)`);
mkdirSync(join(outDir, 'ontology'));
copyFileSync(join(onto, 'build', 'release.ttl'), join(outDir, 'ontology', 'release.ttl'));
const git = (...a) => { try { return execFileSync('git', ['-C', onto, ...a], { encoding: 'utf8' }).trim(); } catch { return null; } };
if (git('status', '--porcelain', '--', 'build', 'generated') && process.env.ALLOW_DIRTY !== '1') {
  throw new Error(`${onto}: build/ or generated/ has uncommitted changes; commit them or set ALLOW_DIRTY=1 (the snapshot is then marked dirty)`);
}
writeFileSync(join(outDir, 'ontology', 'meta.json'), JSON.stringify({
  version: readFileSync(join(onto, 'VERSION'), 'utf8').trim(), commit: git('rev-parse', '--short', 'HEAD'),
  dirty: git('status', '--porcelain', '--', 'build', 'generated') ? true : undefined,
  license: 'CC0-1.0', source: 'https://ontology.pflow.xyz/ns#', snapshot: true,
}, null, 2) + '\n');
copyFileSync(join(wasmPkg, 'pflow-wasm.inline.js'), join(outDir, 'pflow-wasm.inline.js'));
copyFileSync(join(hostedPkg, 'pflow-wasm.inline.js'), join(outDir, 'pflow-wasm-hosted.inline.js'));
// The snap-together canvas, one file with the hosted engine inside (compose_canvas writes it out).
execFileSync(process.execPath, [join(here, '..', 'compose', 'build.mjs'), hostedPkg, join(outDir, 'compose-canvas.html')], { stdio: 'inherit' });
copyFileSync(join(wasmPkg, 'LICENSE'), join(outDir, 'LICENSE'));
copyFileSync(join(here, 'README.md'), join(outDir, 'README.md'));
copyFileSync(join(here, 'CHANGELOG.md'), join(outDir, 'CHANGELOG.md'));
writeFileSync(join(outDir, 'package.json'), JSON.stringify({
  name: '@pflow-xyz/pflow-mcp',
  version,
  description: 'pflow-rs Petri net engine as a local MCP server (WebAssembly, no native build)',
  license: 'MIT AND Apache-2.0 AND CC0-1.0', // engine / chyp-rs / ontology data
  repository: { type: 'git', url: 'git+https://github.com/pflow-xyz/pflow-rs.git', directory: 'crates/pflow-wasm/mcp' },
  type: 'module',
  bin: { 'pflow-mcp': 'server.mjs' },
  files: ['server.mjs', 'ontology.mjs', 'chyp.mjs', 'hosted.mjs', 'learn.mjs', 'hosted-tools.json', 'compose-tools.json', 'learn-tools.json', 'compose.mjs', 'examples.mjs', 'pages.mjs', 'views/', 'examples/', 'compose-canvas.html', 'pflow-wasm.inline.js', 'pflow-wasm-hosted.inline.js', 'chyp/', 'ontology/', 'LICENSE', 'README.md', 'CHANGELOG.md'],
  engines: { node: '>=18' },
  dependencies: { '@modelcontextprotocol/sdk': '^1.0.0', n3: '^1.17.0', zod: '^3.23.0' },
  publishConfig: { access: 'public' },
}, null, 2) + '\n');
console.log(`@pflow-xyz/pflow-mcp@${version} (engine pflow-wasm ${engineVersion}) in ${outDir}`);

// The learning tools: tour (hosted pflow_tour's `tutorial` argument), get
// (hosted pflow_get, over the nets this package carries) and bundle_parts with
// its `find`. pflow-hosted answers them (crates/pflow-hosted/src/learn); hosted.mjs
// registers them with the rest. learn-tools.json holds pflow.xyz/mcp's own
// descriptions and schemas, written by build.mjs from the vendored tutorial file.
import { readFileSync } from 'node:fs';

const told = JSON.parse(readFileSync(new URL('./learn-tools.json', import.meta.url), 'utf8'));
// tool names made local, as in hosted-tools.json
const local = (v) => JSON.parse(JSON.stringify(v).replace(/\bpflow_(?=[a-z])/g, ''));

const tour = local(told.tour_tool);
const parts = local(told.parts_tool);

/** Same shape as the entries of hosted-tools.json. */
export const learnTools = [
  { name: 'tour', hosted: 'pflow_tour', description: `${tour.description} Offline there is no linked page: deliver "page" is refused, and every answer comes back as data. In an answer, engine.tool names the hosted tool; the same call here is that name without pflow_.`,
    inputSchema: { type: 'object', properties: { tutorial: tour.tutorial } } },
  { name: 'bundle_parts', hosted: 'pflow_bundle_parts', description: parts.description, inputSchema: parts.inputSchema },
  { name: 'get', hosted: 'pflow_get', description: 'A net by its content ID (CID), offline: the catalog\'s nets (net_cid in bundle_parts), the nets the lessons use and the syllabus of each tutorial path. Any other CID is refused; pflow_get at https://pflow.xyz/mcp reads the nets stored there. Tools that take net also take one of these CIDs in its place.',
    inputSchema: { type: 'object', properties: { cid: { type: 'string', description: 'the net\'s CID' } }, required: ['cid'] } },
];

/** The learn-pflow prompt, as pflow.xyz/mcp lists and answers it. */
export const prompt = local(told.prompt);

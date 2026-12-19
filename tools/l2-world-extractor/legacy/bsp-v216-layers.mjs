// Counterfactual only. No edit of CSG or the original geometry.
import {bspFixture} from './bsp-research-path.mjs';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {directFaces} from './bsp-direct-compare.mjs';
import {compareFace,layerAreas} from './bsp-coverage.mjs';
import {indexReplay,opposedLayers,widthsMM} from './bsp-opposed.mjs';
import {replayAll} from './bsp-history.mjs';

const widths = [...widthsMM,8,16];

// A deletion acts on the projected union of the current owner. Measure both
// removed excess and newly missing original coverage, including exact matches.
export function trial(index,key,z,v,model) {
  const {onlyZ,onlyV198,common} = compareFace(model,v,z);
  const layers = v.length ? opposedLayers(index,key,{z,v},model,widths.at(-1)) : null;
  const changes = widths.map(width=>{
    if (!layers) return {removed:0,lost:0};
    const {a,b,near} = layers;
    const own = [], peer = [];
    for (const t of near) if (t.mm<=width) (t.own?own:peer).push(t.tri);
    if (!own.length || !peer.length) return {removed:0,lost:0};
    const masks = layerAreas([a,b,own,peer]);
    const removed = masks[14], lost = masks[15];
    if (![removed,lost].every(Number.isFinite) || removed>onlyV198+1e-8 || lost>common+1e-8)
      throw Error('Inconsistent clipping '+key);
    return {removed,lost};
  });
  return {key,onlyModel:onlyZ,onlyV198,common,changes};
}

// Check both sides independently in native coordinates. Require complete
// groups and a single exact height per side, in opposite orientations.
export function retainedPair(report,byKey,incomplete,replay) {
  const base = '323/4', peers = ['137/5','176/5','212/5','153/5'];
  function side(keys,sign) {
    const nodes = report.nodes.filter(n=>{
      const s = report.surfaces[n.surface];
      return keys.includes(s.ref+'/'+s.face);
    });
    const heights = new Set(nodes.flatMap(n=>n.ids.map(i=>report.positions[i][2])));
    const [z] = heights;
    if (heights.size!==1 || nodes.some(n=>n.p[2]!==sign || n.p[3]!==sign*z) ||
        keys.some(k=>incomplete.has(k) || !byKey.has(k) || !replay.has(k)))
      throw Error('Incomplete parallel control');
    const project = mesh=>keys.flatMap(k=>mesh.get(k).map(t=>t.map(([x,,y])=>[x,y])));
    return {z,model:project(byKey),v:project(replay)};
  }
  const a = side([base],1), b = side(peers,-1);
  const masks = layerAreas([a.model,b.model,a.v,b.v]);
  return {base,peers,zUE:[a.z,b.z],gapMM:(b.z-a.z)*10,
    bothNative:masks[3]+masks[7]+masks[11]+masks[15],allFour:masks[15]};
}

export function inspectLayers(preview) {
  const bytes = readFileSync(bspFixture('bsp-v198-verified/roles.candidate.json'));
  if (createHash('sha256').update(bytes).digest('hex')!==
      '0b6757c4082974879f821b0e802ead0b688f983540bbf676c6c542fe72c92ee8')
    throw Error('Unexpected V198 roles');
  const roles = new Map(JSON.parse(bytes).brushes.map(b=>[b.ref,b.role]));
  const {byKey,fans,incomplete,groupsByBrush,report} = directFaces();
  const replay = replayAll(preview);
  const index = indexReplay([...replay].map(([key,v])=>[key,{v}]));
  const rows = [];
  for (const key of new Set([...byKey.keys(),...replay.keys()])) {
    const ref = Number(key.split('/')[0]);
    if (!roles.has(ref)) throw Error('Missing role '+key);
    if (roles.get(ref)!=='solid' || ref===125 || incomplete.has(key) ||
        groupsByBrush.get(ref)!=='other') continue;
    rows.push(trial(index,key,fans.get(key)??[],replay.get(key)??[],byKey.get(key)??[]));
  }
  const sum = f=>rows.reduce((s,r)=>s+f(r),0);
  const onlyModel = sum(r=>r.onlyModel), onlyV198 = sum(r=>r.onlyV198);
  const results = widths.map((widthMM,i)=>{
    const removed = sum(r=>r.changes[i].removed), lost = sum(r=>r.changes[i].lost);
    const losses = rows.filter(r=>r.changes[i].lost>1e-8)
      .map(r=>({key:r.key,...r.changes[i]})).sort((a,b)=>b.lost-a.lost);
    return {widthMM,removed,lost,onlyV198:onlyV198-removed,onlyModel:onlyModel+lost,
      difference:onlyV198-removed+onlyModel+lost,affected:losses.length,worst:losses[0]??null};
  });
  if (rows.length!==1122 || Math.abs(results.find(r=>r.widthMM===4).removed-230.349622)>1e-6)
    throw Error('V207 regression '+JSON.stringify({keys:rows.length,results}));
  return {unit:'m2',keys:rows.length,onlyModel,onlyV198,common:sum(r=>r.common),results,
    control:retainedPair(report,byKey,incomplete,replay),
    changes:rows.filter(r=>r.changes.some(c=>c.removed || c.lost))};
}

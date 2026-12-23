// Inputs for a private perspective comparison. Keep the V202 fan topology.
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {extract} from './bsp-direct.mjs';
import {encodePreview} from './bsp-zone-preview.mjs';
import {locate} from './bsp-zone-audit.mjs';
import {readReplayMesh} from './bsp-history.mjs';

import {local,world,sub,offset,center,sightline,candidates} from './bsp-visibility-math.mjs';
export {compareFrames} from './bsp-visibility-math.mjs';

export function buildScene(preview) {
  let tree;
  const {report:r} = extract('17_22',undefined,(_,tables)=>{tree=tables;});
  const encoded = encodePreview(tree,r.portals.map(id=>({id})));
  if (!encoded.equals(readFileSync('assets/world/bsp/visual-preview/zones.bzp1')))
    throw Error('Installed V202 geometry differs');
  const replay=readReplayMesh(preview);
  const solid = readFileSync(join(preview,'diagnostic-collision.bci1'));
  const data = [], nodes = [];
  for (const n of r.nodes) {
    const {ref} = r.surfaces[n.surface];
    if (ref===125 || n.group==='sky') continue;
    const vertices = n.ids.map(i=>local(r.positions[i]));
    const mask = n.pair.reduce((s,i)=>s|(1<<i),0)&~1;
    const portal = r.portals.includes(n.id);
    nodes.push({id:n.id,mask,portal,vertices});
    for (let i=2;i<vertices.length;i++)
      data.push(mask,Number(portal),...vertices[0],...vertices[i-1],...vertices[i]);
  }
  const routes = [], frames = [];
  function view(name,eye,target,near,modes) {
    const position = world(eye);
    const {zone,leaf} = locate(r.nodes,position,true);
    const back = locate(r.nodes,position,false);
    const ray = sightline(eye,target,nodes);
    const wall = ray.wall===null?null:r.nodes[ray.wall].pair;
    const solidCandidates=candidates(replay,eye,target,near);
    routes.push({name,eye,target,near,zone,leaf,back,...ray,wallZones:wall,solidCandidates});
    for (const mode of modes) {
      const code = mode==='back'?1:['open','neighbors','opaque','selected','single','split'].indexOf(mode);
      const id = mode==='back' ? back.zone : zone;
      const filter = code===1?Number(r.zones[id].adjacency):code===3?1<<id:0;
      if (code<0 || filter && !id) throw Error('Invalid mode or camera zone');
      frames.push({name:name+'-'+mode,values:[...eye,...target,near,code,filter],
        outside:code>=4 && solidCandidates===0});
    }
  }
  const mid = id=>center(nodes.find(n=>n.id===id && n.portal).vertices);
  const solids = ['single','split','single'];
  for (const [a,b] of [[0,190],[1247,2023],[588,1865]]) {
    const p = mid(a), q = mid(b), eye = offset(p,sub(p,q),0.02);
    view('portal'+a,eye,q,0.01,['open','neighbors','selected','opaque','open',...solids]);
    const last = routes.at(-1);
    if (last.portals[0]!==a || last.portals[1]!==b || last.wall===null)
      throw Error('Unverified sightline '+JSON.stringify(last));
  }
  view('plane',mid(0),mid(190),0.01,['open','neighbors','back','opaque','open']);
  view('near',[65,-15,135],[40,-36,172],0.1,['open',...solids]);
  view('contact151',[24,-29.4,23.95995],[24,-28.91,23.96],0.001,['open',...solids]);
  view('contact272',[12.25,-30.2597,78.8601],[12.25,-30.26,78.85984375],0.00001,['open',...solids]);
  return {routes,frames,triangles:data.length/11,zones:new Float32Array(data),solid};
}

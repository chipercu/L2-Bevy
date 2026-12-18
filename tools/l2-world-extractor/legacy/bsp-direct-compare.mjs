import {extract} from './bsp-direct.mjs';
import {compareFace} from './bsp-coverage.mjs';
import {indexReplay,measureOpposed,summarizeOpposed} from './bsp-opposed.mjs';

// Use the same f64 vertices, roles and verified V198 owners as V203. Only the
// triangulation changes. Exclude whole source keys touched by a rejected loop.
export function compareDirect(faces,origin,operations) {
  const direct = new Map(), incomplete = new Map(), groupsByBrush = new Map();
  const {report} = extract('17_22',(id,indices)=>direct.set(id,indices));
  if (!origin.every((x,i)=>x===report.origin[i])) throw Error('Origin mismatch');
  const byKey = new Map();
  for (const node of report.nodes) {
    const {ref,face} = report.surfaces[node.surface];
    const key = ref+'/'+face;
    if (!faces.has(key)) throw Error('Unknown source '+key);
    if (groupsByBrush.has(ref) && groupsByBrush.get(ref)!==node.group)
      throw Error('Mixed sky and other nodes on brush '+ref);
    groupsByBrush.set(ref,node.group);
    if (!node.draw) {
      if (!incomplete.has(key)) incomplete.set(key,[]);
      incomplete.get(key).push(node.id);
      continue;
    }
    const points = node.ids.map(i=>{
      const [x,y,z] = report.positions[i].map((v,k)=>(v-origin[k])/100);
      return [x,z,y];
    });
    if (!byKey.has(key)) byKey.set(key,[]);
    const indices = direct.get(node.id);
    for (let i=0;i<indices.length;i+=3)
      byKey.get(key).push(indices.slice(i,i+3).map(k=>points[k]));
  }
  const groups = {};
  const replay = operations ? indexReplay(faces) : null, rows = [];
  for (const [key,{role,ref,z,v}] of faces) {
    if (role!=='solid' || ref===125 || incomplete.has(key)) continue;
    const tris = byKey.get(key) ?? [];
    if (tris.length!==z.length) throw Error('Incomplete direct face '+key);
    // V198 also contains faces without native nodes, including the added cap.
    const name = groupsByBrush.get(ref) ?? 'unmatched';
    const row = groups[name] ??= {keys:0,original:0,v198:0,fan:{},direct:{}};
    row.keys++;
    row.original+=tris.length;
    row.v198+=v.length;
    for (const [mode,input] of [['fan',z],['direct',tris]]) {
      const {common,onlyZ,onlyV198} = compareFace(input,v,z);
      if (operations && name==='other' && mode==='direct' && onlyV198>0)
        rows.push(measureOpposed(replay,key,{z,v},tris,onlyV198,report));
      for (const [metric,x] of Object.entries({common,onlyOriginal:onlyZ,onlyV198}))
        row[mode][metric] = (row[mode][metric]??0)+x;
    }
  }
  const excluded = [...incomplete].map(([key,nodes])=>{
    const {ref,role,z,v} = faces.get(key);
    return {key,nodes,role:ref===125?'shell':role,fan:z.length,v198:v.length};
  });
  const localization = operations ? summarizeOpposed(rows,operations) : undefined;
  return {groups,excluded,localization};
}

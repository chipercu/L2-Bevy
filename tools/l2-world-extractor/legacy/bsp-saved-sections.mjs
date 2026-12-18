// Compare the native corner pool against the separate 40-byte vertex records.
// These two layouts are only for the packages pinned by bsp-direct.
import {writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {readIndex} from './bsp-model400.mjs';
import {extract} from './bsp-direct.mjs';

export function verifySections(model,{data,nodes,surfaces,positions,polygons,ranges}) {
  const layout = new Map([['Model400',[610910,59,1120687]],['Model5',[12906,7,21599]]]).get(model);
  if (!layout) throw Error('Unsupported section layout');
  const [offset,count,end] = layout, cursor = {offset};
  const index = ()=>readIndex(data,cursor);
  const word = ()=>{
    cursor.offset+=4;
    return data.readInt32LE(cursor.offset-4);
  };
  if (index()!==count) throw Error('Unexpected section count');
  const sections = Array.from({length:count},(_,section)=>{
    const size = index(), start = cursor.offset;
    if (size<=0 || start+40*size>end) throw Error('Invalid vertex range');
    cursor.offset+=40*size;
    // Retain the first word separately. It differs from the node count in section 38.
    const firstWord = word(), material = index(), nodeCount = word();
    cursor.offset+=8;
    return {section,start,size,firstWord,material,nodeCount,nodes:0,used:0};
  });
  if (cursor.offset!==end || end>data.length) throw Error('Unexpected section end');
  let corners=0;
  for (const [id,node] of nodes.entries()) {
    const {section,start} = ranges[id], row = sections[section];
    if (!row || start!==row.used || start+node.size>row.size ||
        surfaces[node.surface].material!==row.material) throw Error('Section binding at node '+id);
    for (const [j,point] of polygons[id].ids.entries()) {
      const at = row.start+40*(start+j);
      for (let k=0;k<3;k++) {
        if (data.readFloatLE(at+4*k)!==positions[point][k] ||
            data.readFloatLE(at+28+4*k)!==node.p[k]) throw Error('Vertex mismatch at node '+id);
      }
      corners++;
    }
    row.nodes++;
    row.used+=node.size;
  }
  if (sections.some(s=>s.nodes!==s.nodeCount || s.used!==s.size))
    throw Error('Incomplete section coverage');
  return {model,corners,sections};
}

export function inspectSaved(region) {
  let saved, bindings;
  const {report} = extract(region,undefined,(model,tree)=>{
    saved = verifySections(model,tree);
    bindings = tree.ranges;
  });
  const exceptions = report.rejected.map(issue=>{
    const {section,start} = bindings[issue.id], node = report.nodes[issue.id];
    const offset = saved.sections[section].start+40*start;
    return {...issue,section,start,offset,pointIds:node.ids};
  });
  return {...saved,nodes:report.nodes.length,exceptions};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [out,...extra] = process.argv.slice(2);
  if (!out || extra.length) throw Error('Expected a new private JSON path');
  const result = ['17_22','17_23'].map(inspectSaved);
  writeFileSync(out,JSON.stringify(result,null,2),{flag:'wx'});
  for (const r of result) console.log(r.model,r.sections.length,r.nodes,r.corners,
    r.exceptions.reduce((n,e)=>n+e.pointIds.length,0));
}

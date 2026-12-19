import {clientFile} from "../../../scripts/client-sources.mjs";
// Diagnostic only, tied to the V199 and V209 fingerprints.
import {bspFixture} from './bsp-research-path.mjs';
import {readFileSync,writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {openPackage} from './unreal-package.mjs';
import {readIndex} from './bsp-model400.mjs';
import {checkedLevel} from './bsp-v209.mjs';
import {inspectZones,locate,samples,table} from './bsp-zone-audit.mjs';
import {coordinateMethods} from './bsp-coordinate-audit.mjs';
import {possibleLeaves} from './bsp-v216-controls.mjs';

const uniq = a=>[...new Set(a)].sort((a,b)=>a-b);

// Only the observed Emitter and L2FogInfo frame and two tagged structures.
// Cross-check both fields against Level.t3d before using the object reference.
export function pointRegion(data,names,objectName) {
  const c={offset:0};
  const index=()=>readIndex(data,c);
  const byte=()=>data.readUInt8(c.offset++);
  const field=(name,info)=>{
    if (names[index()]!==name || byte()!==info) throw Error('Unexpected PointRegion '+name);
  };
  field('Zone',5);
  const ref=index();
  if (ref<=0 || ref>=64 || !objectName(ref)) throw Error('Bad Zone reference');
  field('iLeaf',34);
  const leaf=data.readInt32LE(c.offset);
  c.offset+=4;
  field('ZoneNumber',1);
  const zone=byte();
  if (names[index()]!=='None' || c.offset!==data.length) throw Error('Unexpected PointRegion end');
  return {zone,leaf,object:objectName(ref)};
}

function readEffect(pkg,e) {
  const data=pkg.data.subarray(e.dataOffset,e.dataOffset+e.size),c={offset:0};
  const index=()=>readIndex(data,c),byte=()=>data.readUInt8(c.offset++);
  index();index();c.offset+=12;index();
  let region,position;
  for (;;) {
    const name=pkg.names[index()];
    if (!name) throw Error('Bad effect property name');
    if (name==='None') break;
    const info=byte(),type=info&15,code=(info>>4)&7;
    const kind=type===10?pkg.names[index()]:null;
    let size=[1,2,4,12,16][code];
    if (code>=5) {
      const width=1<<(code-5);
      size=data.readUIntLE(c.offset,width);
      c.offset+=width;
    }
    if (type===3) continue;
    if (info&128 && byte()>=128) throw Error('Unverified array index');
    const end=c.offset+size;
    if (end>data.length) throw Error('Truncated effect tag');
    if (name==='Location') {
      if (kind!=='Vector' || size!==12 || position) throw Error('Invalid Location');
      position=[0,4,8].map(k=>data.readFloatLE(c.offset+k));
    }
    if (name==='Region') {
      if (kind!=='PointRegion' || region) throw Error('Invalid Region');
      region=pointRegion(data.subarray(c.offset,end),pkg.names,ref=>pkg.objectName(ref));
    }
    c.offset=end;
  }
  if (!region || !position || c.offset!==data.length) throw Error('Incomplete effect');
  return {...region,position};
}

function effects(pkg,nodes,rows,leaves) {
  const source=readFileSync(bspFixture('v199/out/myLevel.t3d'));
  const list=samples(source).filter(a=>['Emitter','L2FogInfo'].includes(a.type));
  const exports=new Map(pkg.exports.map(e=>[pkg.names[e.name],e]));
  const groups={};
  const records=list.map(a=>{
    const e=exports.get(a.name);
    if (!e || !pkg.objectName(e.classRef).endsWith('.'+a.type)) throw Error('Wrong effect class');
    const {object,zone,leaf,position}=readEffect(pkg,e);
    if (zone!==a.zone || leaf!==a.leaf || !a.position ||
        !position.every((v,i)=>v===Math.fround(a.position[i])) ||
        a.zoneObject!==object) throw Error('Effect export mismatch '+a.name);
    const hit=locate(nodes,position,true),back=locate(nodes,position,false);
    const stored=leaves.get(leaf)??null;
    const reference=rows.findIndex(z=>z.name===object);
    const key=[a.type,object,zone,stored,hit.zone].join('/');
    const g=groups[key]??={count:0,leafMismatch:0,ties:0,reference:reference<0?null:reference};
    g.count++;
    if (leaf>=0 && leaf!==hit.leaf) g.leafMismatch++;
    if (back.zone!==hit.zone || back.leaf!==hit.leaf) g.ties++;
    return {name:a.name,object,zone,leaf,stored,hit};
  });
  return {count:list.length,groups,mismatches:records.filter(a=>a.zone!==a.hit.zone ||
    (a.leaf>=0 && a.leaf!==a.hit.leaf))};
}

export function modelBounds(nodes,brush) {
  const {location,prePivot,rotation,mainScale,postScale}=brush.sourceProperties;
  if (rotation || [mainScale,postScale].some(s=>s.shearRate || s.scale.some(v=>v!==1)))
    throw Error('Unsupported brush transform');
  const points=brush.polygons.flatMap(p=>p.vertices.map(v=>
    v.map((x,i)=>coordinateMethods.candidate(x,location[i],prePivot[i]))));
  const axes=[0,1,2].map(i=>{
    const a=points.map(p=>p[i]);
    return [Math.min(...a),Math.max(...a)];
  });
  const box=axes.reduce((ps,a)=>ps.flatMap(p=>a.map(v=>[...p,v])),[[]]);
  const possible=uniq(possibleLeaves(nodes,box,0).map(h=>h.zone));
  const anchor=locate(nodes,location,true).zone;
  const zones=uniq(points.map(p=>locate(nodes,p,true).zone));
  const stable=uniq(points.flatMap(p=>{
    const a=locate(nodes,p,true).zone;
    return a===locate(nodes,p,false).zone && a>0?[a]:[];
  }));
  if (zones.some(z=>!possible.includes(z))) throw Error('Box omitted a sampled zone');
  return {ref:brush.ref,anchor,zones,stable,possible};
}

export function inspectBounds() {
  const {tree,brushes}=checkedLevel();
  const pkg=openPackage(clientFile("Maps/17_22.unr")),rows=table(tree.data,pkg);
  const {leaves}=inspectZones(tree.nodes,tree.surfaces,rows);
  const models=brushes.map(b=>modelBounds(tree.nodes,b));
  return {effects:effects(pkg,tree.nodes,rows,leaves),
    counts:{models:models.length,possibleMultiple:models.filter(m=>m.possible.filter(Boolean).length>1).length,
      sampledMultiple:models.filter(m=>m.stable.length>1).length,
      outsideAnchor:models.filter(m=>m.stable.some(z=>z!==m.anchor)).length},models};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [out,...extra]=process.argv.slice(2);
  if (!out || extra.length) throw Error('Expected new private report path');
  const result=inspectBounds();
  writeFileSync(out,JSON.stringify(result,null,2),{flag:'wx'});
  console.log(result.counts,result.effects.groups);
}

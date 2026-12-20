import {boundary,editorMesh,replay} from "./bsp-selection.mjs";

export const revision="17_22-v1-bf618e63c3ab2c7d";
export const kinds={solid:"Твёрдые",sheet:"Стены и листы",water:"Вода",portal:"Порталы",anti:"Антипорталы",waterAnti:"Антипорталы воды",sky:"Облака"};
const service=new Set(["portal","anti","waterAnti"]);
const surfaceKinds={"-118":"portal","-93":"anti","-261":"waterAnti","-316":"water","-368":"sky","-129":"sheet"};

export async function loadScene(buffer,sheets,catalog={}) {
  const mesh=await editorMesh(buffer,revision);
  const digest=await crypto.subtle.digest("SHA-256",sheets);
  if(Array.from(new Uint8Array(digest),v=>v.toString(16).padStart(2,"0")).join("")!==
    "7572b63953383cd04d418c4ed93c00302771c73c3f7473c6afb1dc379a639cff")
    throw Error("Другая версия открытых поверхностей");
  const {faces,points,brushes,polygons}=mesh;
  for(const face of faces)Object.assign(face,catalog[face.key],{kind:"solid"});
  const verticesByBrush=new Map();
  for(const row of new TextDecoder().decode(sheets).trim().split(/\r?\n/).slice(1)){
    const [b,p,m,f,...xyz]=row.split(",");
    const brush=+b,polygon=+p,material=+m,key=b+"/"+p;
    // Model400 marks 392/0 as an invisible portal (0x04000109) even
    // though its uncompiled sheet has a wall texture and flags 0x108.
    const compiled=catalog[key]?.compiledFlags??(key==="392/0"?0x04000109:parseInt(f,16));
    const kind=(compiled&0x04000001)===0x04000001?"portal":surfaceKinds[m];
    if(!kind)throw Error("Неизвестный тип поверхности");
    const vertices=[0,3,6].map(i=>{
      const point=xyz.slice(i,i+3).map(Number);
      const id=brush+"/"+point.join(",");
      if(!verticesByBrush.has(id))verticesByBrush.set(id,points.push(point)-1);
      return verticesByBrush.get(id);
    });
    if(!brushes.has(brush))brushes.set(brush,[]);
    if(!polygons.has(key))polygons.set(key,[]);
    brushes.get(brush).push(faces.length);
    polygons.get(key).push(faces.length);
    faces.push({...catalog[key],brush,polygon,key,kind,vertices,material,flags:parseInt(f,16)});
  }
  installWalls(mesh,catalog);
  return mesh;
}

// Append compiled walls after the immutable solid and sheet IDs. Old drafts
// still address exactly the same triangles and vertices. Keep retired records
// for replay, but exclude them from selection, rendering and collision.
export function installWalls(mesh,catalog){
  const {faces,points,polygons,brushes}=mesh;
  const added=new Map();
  for(const [key,ids] of polygons){
    const wall=catalog[key]?.wall;
    if(!wall)continue;
    const source=faces[ids[0]];
    for(const id of ids)faces[id].retired=true;
    const replacements=[];
    for(const triangle of wall){
      const vertices=triangle.map(point=>{
        const k=point.join(",");
        if(!added.has(k))added.set(k,points.push(point)-1);
        return added.get(k);
      });
      replacements.push(faces.push({...source,vertices,retired:false})-1);
    }
    polygons.set(key,replacements);
    brushes.get(source.brush).push(...replacements);
  }
  if(added.size){
    mesh.walls=true;
    for(const [brush,ids] of brushes)brushes.set(brush,ids.filter(i=>!faces[i].retired));
  }
}

export function visible(face,id,{game=false,disabled,hidden,only}={}) {
  if(face.retired)return false;
  if(game)return !service.has(face.kind);
  return !disabled?.has(face.kind)&&!hidden?.has(id)&&(!only||only.has(id));
}

// Texture lock. Evaluate source axes at the unmodified corner in UE units.
function uv(face,[x,y,z],offset){
  if(!face.size)return [0,0];
  const d=[100*x-81920,100*z+147456,100*y].map((v,k)=>v-face.origin[k]);
  return face.axes.map((axis,i)=>(axis.reduce((sum,v,k)=>sum+v*d[k],0)+(offset?.[i]??0))/face.size[i]);
}

// A shared indexed edge, equal projections and the same material make the
// phase difference constant. Only translate the selected polygon, never weld it.
export function uvNeighbors(mesh,face,offsets,bindings={}){
  const matches=[];
  if(!face.size||face.kind!=="solid")return matches;
  const edges=boundary(mesh,mesh.polygons.get(face.key));
  const current=offsets.get(face.key)??[0,0];
  const seen=new Set();
  for(const other of mesh.faces){
    if(other.retired||other.key===face.key||seen.has(other.key)||other.kind!=="solid"||
       other.material!==face.material||!other.size||
       bindings["b:"+other.key]?.ref!==bindings["b:"+face.key]?.ref||
       !edges.some(([a,b])=>other.vertices.includes(a)&&other.vertices.includes(b)))continue;
    seen.add(other.key);
    if(!face.size.every((v,k)=>v===other.size[k]&&
       face.axes[k].every((c,i)=>c===other.axes[k][i])))continue;
    const offset=face.axes.map((axis,k)=>{
      const delta=axis.reduce((sum,v,i)=>sum+v*(face.origin[i]-other.origin[i]),0)
        +(offsets.get(other.key)?.[k]??0)-current[k];
      // Choose the nearest repeat without wrapping individual vertices.
      return current[k]+(delta-Math.round(delta/face.size[k])*face.size[k]);
    });
    matches.push({key:other.key,offset});
  }
  return matches;
}

function normal([a,b,c]){
  const u=b.map((v,i)=>v-a[i]),v=c.map((x,i)=>x-a[i]);
  return [u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];
}

// BSPED252 inserts a bounded table after the f64 positions. BSPED228
// remains byte-for-byte identical when there are no compiled effects.
const profiles=["wavePreview","tintAlpha","staticPanPreview","panAlpha"];
function effectTable(mesh){
  const table=new Map();
  for(const {material,program,size} of mesh.faces){
    if(!program)continue;
    if(program.profile){
      const p=program.profile;
      if(p.length!==28||!p.every(Number.isFinite)||material<0x10000000||material>=0x20000000)throw Error("Профиль материала");
      const clip=program.animation;
      const record=[5,...Array(10).fill(0),...p];
      if(program.layers)record.splice(1,4,...program.layers);
      else if(clip)record.splice(1,3,clip.fps,clip.loopStart,clip.count);
      if(table.has(material)&&table.get(material).some((v,i)=>v!==record[i]))throw Error("Конфликт профилей BSP");
      table.set(material,record);
      if(table.size>256)throw Error("Слишком много профилей BSP");
      continue;
    }
    const {kind,tint,motion}=program;
    const mode=profiles.indexOf(kind)+1;
    if(!size||!Number.isInteger(material)||material!==(material|0)||!mode||
       (mode===1)!==(material===-316)||tint?.length!==4||motion?.length!==6||
       !tint.every(x=>Number.isFinite(x)&&x>=0&&x<=1)||
       !motion.every(x=>Number.isFinite(x)&&Math.abs(x)<=64))throw Error("Некорректный профиль BSP");
    const fields=[mode,...tint,...motion];
    const previous=table.get(material);
    if(previous&&previous.some((v,i)=>v!==fields[i]))throw Error("Конфликт профилей BSP");
    table.set(material,fields);
    if(table.size>256)throw Error("Слишком много профилей BSP");
  }
  return table;
}

export function recordOffset(cells){
  const view=new DataView(cells.buffer,cells.byteOffset,cells.byteLength);
  const end=12+view.getUint32(8,true)*24;
  const magic=new TextDecoder().decode(cells.subarray(0,8));
  if(magic==="BSPED228")return end;
  if(magic!=="BSPED252"&&magic!=="BSPED254"&&magic!=="BSPED277")throw Error("Неизвестная версия BSP");
  const count=view.getUint32(end,true);
  const offset=end+4+(magic==="BSPED252"?48:160)*count;
  if((!count&&magic!=="BSPED277")||count>256||offset>cells.length||(cells.length-offset)%56)throw Error("Размер таблицы BSP");
  return offset;
}

// Header and shared f64 table followed by fixed 56-byte records, in any order.
// Partition by XZ centroid, as in bsp::spatial. Never clip or weld contacts.
export function compileScene(mesh,draft,view={}) {
  if(draft?.base!==mesh.base)throw Error("Файл от другой версии BSP");
  const offsets=new Map();
  const points=replay(mesh,draft.moves,offsets);
  // Override only the draw key. Collision and picking keep the source material.
  const faces=view.bindings?mesh.faces.map(face=>{
    const binding=view.bindings["b:"+face.key];
    if(face.retired||!binding||service.has(face.kind)||!face.axes||!face.origin)return face;
    const {ref,alpha,size}=binding;
    if(!Number.isInteger(ref)||ref<0x10000000||ref>=0x20000000)throw Error("Неверная привязка BSP");
    return {...face,material:ref,source:face.material,custom:true,size:face.size??[size,size],
      program:binding.profile?{profile:binding.profile,animation:binding.animation,layers:binding.layers}:alpha?{kind:"tintAlpha",tint:[1,1,1,1],motion:[0,0,0,0,0,0]}:undefined};
  }):mesh.faces;
  const effects=effectTable({faces}),end=12+points.length*24;
  const stride=mesh.walls||[...effects.values()].some(row=>row[0]===5)?160:48;
  const offset=end+(mesh.walls||effects.size?4+stride*effects.size:0);
  const bytes=new Uint8Array(offset+mesh.faces.length*56);
  const out=new DataView(bytes.buffer);
  bytes.set(new TextEncoder().encode(mesh.walls?"BSPED277":stride===160?"BSPED254":effects.size?"BSPED252":"BSPED228"));
  if(effects.size){
    out.setUint32(end,effects.size,true);
    let cursor=end+4;
    for(const [id,[mode,...params]] of effects){
      out.setInt32(cursor,id,true);
      out.setUint32(cursor+4,mode,true);
      params.forEach((v,i)=>out.setFloat32(cursor+8+4*i,v,true));
      cursor+=stride;
    }
  }
  out.setUint32(8,points.length,true);
  const decoded=points.map((p,i)=>p.map((v,k)=>{
    if(!Number.isFinite(v)||Math.abs(v)>100000)throw Error("Координата вне региона");
    out.setFloat64(12+i*24+k*8,v,true);
    return Math.fround(v)+Math.fround(v-Math.fround(v));
  }));
  const cells=new Map();
  let shown=0,textured=0;
  faces.forEach((face,id)=>{
    const corners=face.vertices.map(i=>points[i]);
    const n=normal(corners),split=normal(face.vertices.map(i=>decoded[i]));
    if(!(n.reduce((sum,v,k)=>sum+v*split[k],0)>0))throw Error("Вырождение треугольника "+id);
    const style=!visible(face,id,view)?0:face.custom?face.material:face.kind==="water"?(face.size?6:3):service.has(face.kind)?5:
      face.size?4:face.kind==="solid"?1:2;
    if(style)shown++;
    if(style===4||style===6||style>=0x10000000)textured++;
    const pos=offset+56*id;
    [id,(face.custom?face.source:face.material)??0,face.flags??0,face.retired?7:style,...face.vertices].forEach((v,k)=>out.setUint32(pos+4*k,v,true));
    face.vertices.forEach((i,j)=>uv(face,mesh.points[i],offsets.get(face.key)).forEach((v,k)=>{
      if(!Number.isFinite(Math.fround(v)))throw Error("Неверные UV грани "+face.key);
      out.setFloat32(pos+28+j*8+k*4,v,true);
    }));
    const cell=[0,2].map(k=>view.game?Math.floor((corners[0][k]+corners[1][k]+corners[2][k])/3/64):0);
    cell.forEach((v,k)=>out.setInt16(pos+52+2*k,v,true));
    const key=cell.join("_");
    if(!cells.has(key))cells.set(key,[]);
    cells.get(key).push(bytes.subarray(pos,pos+56));
  });
  return {points,offsets,bytes,header:bytes.subarray(0,offset),cells,shown,textured};
}

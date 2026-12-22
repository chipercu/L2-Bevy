import {zstdDecompressSync} from "node:zlib";
import {config,terrainSlots,worldIndex} from "./world-content.mjs";
import {textureArray,diffuseChain,maskChain} from "./texture-levels.mjs";

export const palette="textures/terrain/diffuse.ktx2";
const slotPath=region=>"world/regions/"+region+"/terrain/";
const identity=[0,0,0,0, 1,1,0,0, 0,0,0,0, 1,1,1,0, 1,1,1,0, .8,0,0,0, 0,0,0,.5];
const limit=128;
export function terrainProfile(b){
  const p=b.profile??identity;
  const a=b.animation;
  const clip=b.layers??(a?[a.fps,a.loopStart,a.count,0]:[0,0,1,0]);
  if(b.uvChannel||b.secondaryUV!=null||b.maskUV!=null||b.normal||p[23]||p[3]||p[21]||
    b.layers&&(![-12,-13,-20,-21].includes(clip[0])||clip[2]!==([-12,-13].includes(clip[0])?1:2)))
    throw Error("Террейн поддерживает цвет, UV0 и анимацию без отражений, металла, нормалей и цвета вершин");
  if(p.length!==28||clip.length!==4||![...p,...clip].every(Number.isFinite)||
    !Number.isInteger(clip[2])||clip[2]<1||clip[2]>limit)throw Error("Неверный профиль террейна");
  return [...clip,...p];
}

// Read only the desired mip of a compiled graph. Small tiles repeat at
// the authored scale, independently of their editor preview resolution.
export function tileFrames(bytes,count){
  if(!bytes||bytes.length<172||bytes.readUInt32LE(12)!==43||bytes.readUInt32LE(44)!==2||
     bytes.readUInt32LE(32)!==(count===1?0:count))throw Error("Проверьте KTX2 материала слоя");
  const size=bytes.readUInt32LE(20);
  if(size<1||size>2048||size!==bytes.readUInt32LE(24)||!Number.isInteger(Math.log2(size)))throw Error("Размер материала слоя");
  const mip=Math.max(0,Math.log2(size)-8),side=size>>mip,at=80+24*mip;
  const start=Number(bytes.readBigUInt64LE(at)),end=start+Number(bytes.readBigUInt64LE(at+8));
  const frame=4*side*side;
  if(end>bytes.length||start>=end||bytes.readBigUInt64LE(at+16)!==BigInt(frame*count))throw Error("Размер кадров слоя");
  const data=zstdDecompressSync(bytes.subarray(start,end),{maxOutputLength:frame*count});
  if(data.length!==frame*count)throw Error("Повреждены кадры слоя");
  return Array.from({length:count},(_,i)=>{
    const src=data.subarray(i*frame,(i+1)*frame);
    let pixels=src;
    if(side<256){
      pixels=Buffer.alloc(256*256*4);
      for(let y=0;y<256;y++)for(let x=0;x<256;x++){
        const p=(Math.floor(y*side/256)*side+Math.floor(x*side/256))*4;
        pixels.writeUInt32LE(src.readUInt32LE(p),4*(y*256+x));
      }
    }
    return diffuseChain([{w:256,h:256,pixels}]);
  });
}

export function descriptor(region,rows,depth){
  const extended=rows.some(r=>r.fx);
  const stride=extended?148:20;
  const out=Buffer.alloc(20+stride*rows.length);
  out.write(extended?"L2T2":"L2T1");
  region.split("_").forEach((x,i)=>out.writeInt32LE(+x,4+4*i));
  out.writeUInt32LE(depth,12);out.writeUInt32LE(rows.length,16);
  rows.forEach(({u,v,slice,fx},i)=>{
    if(u.length!==4||v.length!==4||u[1]||u[2]||v[0]||v[2])throw Error("Неподдерживаемая матрица террейна");
    const at=20+i*stride;
    out.writeUInt32LE(slice,at);
    const data=[u[0],v[1],u[3],v[3]];
    if(extended)data.push(...(fx??terrainProfile({})));
    data.forEach((x,k)=>{
      if(!Number.isFinite(Math.fround(x)))throw Error("Недопустимый параметр слоя");
      out.writeFloatLE(x,at+4+k*4);
    });
  });
  return out;
}

export function terrainFiles(world,bindings,read,weights=false){
  const files=new Map(),chains=[],slices=new Map(),layers=new Map();
  function levels(name){
    const a=world.names.get(name.toLowerCase());
    if(!a?.surface)throw Error("Не импортирован слой Content · "+name);
    return world.image(a).levels.slice(0,a.surface.levels);
  }
  for(const [region,list] of Object.entries(config)){
    const masks=[],rows=[];
    for(const [i,c] of list.entries()){
      const key="t:"+region+":"+i,b=bindings[key];
      const fx=b?terrainProfile(b):null;
      const id=b?b.digest:c.ref;
      if(!slices.has(id)){
        if(chains.length+(fx?.[2]??1)>limit)throw Error("Массив террейна превышает 128 карт");
        slices.set(id,chains.length);
        if(b)chains.push(...tileFrames(read(b.digest),fx[2]));
        else{
          const mips=levels(c.ref);
          if(mips[0].w!==256||mips[0].h!==256)throw Error("Размер исходной карты · "+c.ref);
          chains.push(diffuseChain(mips));
        }
      }
      rows.push({...c,slice:slices.get(id),fx});
      if(weights)masks.push(levels(c.mask));
    }
    layers.set(region,rows);
    if(weights)files.set(slotPath(region)+"weights.ktx2",textureArray(1024,
      [maskChain(masks.slice(0,4),1024),maskChain(masks.slice(4),1024)],false));
  }
  // A texture_2d_array needs more than one slice even when all slots share a tile.
  if(chains.length===1)chains.push(chains[0]);
  for(const [region,rows] of layers)files.set(slotPath(region)+"layers.l2t",descriptor(region,rows,chains.length));
  files.set(palette,textureArray(256,chains,true));
  return files;
}

let cached;
export function terrainBuild(root,bindings,read){
  const world=worldIndex(root);
  if(!world)return;
  const key=JSON.stringify([world.current,terrainSlots.map(s=>bindings[s.key])]);
  if(root!==cached?.root||key!==cached.key){
    const files=terrainFiles(world,bindings,read);
    cached={root,key,files};
  }
  return cached.files;
}

export function terrainPacket(files){
  if(!files)throw Error("Нет реестра Content");
  const parts=[Buffer.from("L2TP")];
  for(const name of [...Object.keys(config).map(r=>slotPath(r)+"layers.l2t"),palette]){
    const body=files.get(name),size=Buffer.alloc(4);
    size.writeUInt32LE(body.length);parts.push(size,body);
  }
  return Buffer.concat(parts);
}

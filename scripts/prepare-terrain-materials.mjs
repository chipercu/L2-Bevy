import { readLevels, diffuseChain, maskChain, textureArray } from './terrain-mips.mjs';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import {fileURLToPath} from 'node:url';
const project=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
const data=path.resolve(process.argv[2]||path.join(project,'data'));
const out=path.resolve(process.argv[3]||path.join(project,'assets/terrain/materials'));
const configs=JSON.parse(fs.readFileSync(new URL('./terrain-reference.json',import.meta.url)));
function readPng(file){const b=fs.readFileSync(file);if(b.subarray(0,8).toString('hex')!=='89504e470d0a1a0a')throw Error('PNG signature '+file);let w,h,parts=[];for(let p=8;p+12<=b.length;){const n=b.readUInt32BE(p),t=b.toString('ascii',p+4,p+8),d=b.subarray(p+8,p+8+n);if(t==='IHDR'){w=d.readUInt32BE(0);h=d.readUInt32BE(4);if(d[8]!==8||d[9]!==6||d[12]!==0||w>4096||h>4096||!w||!h)throw Error('Expected RGBA8 '+file);}if(t==='IDAT')parts.push(d);p+=n+12;}const raw=zlib.inflateSync(Buffer.concat(parts),{maxOutputLength:(w*4+1)*h});if(raw.length!==(w*4+1)*h)throw Error('PNG length');for(let y=0;y<h;y++)if(raw[y*(w*4+1)]!==0)throw Error('Expected exporter filter 0 '+file);return {w,h,raw};}
const jobs=new Map();
const diffuse = new Map(), packedMasks = [];
for(const [i,region] of ['17_22','17_23'].entries()){
 const dir=path.join(data,'source/Maps',region);const layers=JSON.parse(fs.readFileSync(path.join(dir,'terrain-layers.json')))[0].layers.filter(x=>x?.Texture);const bindings=new Map(JSON.parse(fs.readFileSync(path.join(dir,'texture-bindings.json'))).map(x=>[x.ref,x.texture]));
 const config=configs[i];if(layers.length!==config.length)throw Error('Layer count changed '+region);
 function resolve(ref){const t=bindings.get(ref);if(!t?.preview||t.error)throw Error('Missing texture '+ref);const f=path.resolve(data,t.preview);if(!f.startsWith(path.resolve(data,'source')+path.sep))throw Error('Invalid source path');return f;}
 const alphaChains = [];
 function levels(ref) {
   const preview = resolve(ref), meta = bindings.get(ref);
   const archive = preview.slice(0,-4) + (meta.format === 0 ? '.mip0.bin' : '.dds');
   if (fs.existsSync(archive)) return readLevels(preview, meta);
   const {w,h,raw} = readPng(preview);
   const pixels = Buffer.alloc(w*h*4);
   for (let y=0; y<h; y++) raw.copy(pixels, y*w*4, y*(w*4+1)+1, (y+1)*(w*4+1));
   console.warn('Using mip 0 from PNG preview: ' + ref);
   return [{w,h,pixels}];
 }
 for (const [j,layer] of layers.entries()) {
   const c = config[j];
   if (layer.Texture !== c.ref || layer.AlphaMap !== c.mask) throw Error('Layer order changed '+region);
   for (const [key,axis] of [['u','X'],['v','Y']]) {
     const planes = ['XPlane','YPlane','ZPlane','WPlane'];
     if (c[key].some((v,n)=>Math.abs(v-layer.TerrainMatrix[planes[n]][axis])>1e-8))
       throw Error('Matrix changed '+region);
   }
   if (!diffuse.has(c.ref)) diffuse.set(c.ref, diffuseChain(levels(c.ref)));
   alphaChains.push(levels(c.mask));
 }
 for (let group=0; group<2; group++) {
   packedMasks.push(maskChain(alphaChains.slice(group*4,group*4+4), 1024));
 }
 console.log(`${region}: ${layers.length} layers validated`);
}
jobs.set('diffuse.ktx2', textureArray(256, [...diffuse.values()], true));
jobs.set('weights.ktx2', textureArray(1024, packedMasks, false));
for(const [rel,bytes] of jobs){const f=path.join(out,rel);fs.mkdirSync(path.dirname(f),{recursive:true});fs.writeFileSync(f,bytes);}
console.log(`${jobs.size} runtime files prepared in ${out}`);

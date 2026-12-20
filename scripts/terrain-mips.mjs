import fs from 'node:fs';
import { zstdCompressSync } from 'node:zlib';
import { rgba } from '../tools/l2-world-extractor/textures.mjs';

// The reference exports use BC1/2/3 DDS and one indexed AlphaMap.
export function readLevels(preview, meta) {
  const base = preview.slice(0, -4);
  const indexed = meta.format === 0;
  const palette = indexed && fs.readFileSync(base + '.palette.bin');
  const dds = !indexed && fs.readFileSync(base + '.dds');
  const fourCC = {3: 'DXT1', 7: 'DXT3', 8: 'DXT5'}[meta.format];
  if (!indexed && (!fourCC || dds.toString('ascii', 0, 4) !== 'DDS ' ||
      dds.toString('ascii', 84, 88) !== fourCC || dds.readUInt32LE(28) !== meta.mips.length ||
      dds.readUInt32LE(16) !== meta.mips[0].w || dds.readUInt32LE(12) !== meta.mips[0].h)) {
    throw Error('DDS disagrees with texture bindings: ' + base);
  }
  let offset = 128;
  const levels = meta.mips.map(({w, h, bytes}, i) => {
    const size = indexed ? w*h : Math.ceil(w/4)*Math.ceil(h/4)*(meta.format === 3 ? 8 : 16);
    const data = indexed ? fs.readFileSync(base + '.mip' + i + '.bin') : dds.subarray(offset, offset + bytes);
    if (w !== Math.max(1, meta.mips[0].w >> i) || h !== Math.max(1, meta.mips[0].h >> i) ||
        size !== bytes || data.length !== size) throw Error('Invalid mip: ' + base);
    offset += bytes;
    return {w, h, pixels: rgba({w, h, data}, meta.format, palette)};
  });
  if (!indexed && offset !== dds.length) throw Error('Unexpected DDS length: ' + base);
  return levels;
}

function packChannel(dst, side, channel, level) {
  const {w, h, pixels} = level;
  for (let y = 0; y < side; y++) {
    const sy = Math.max(0, Math.min(h-1, (y+0.5)*h/side-0.5));
    const top = Math.floor(sy), bottom = Math.min(top+1, h-1), fy = sy-top;
    for (let x = 0; x < side; x++) {
      const sx = Math.max(0, Math.min(w-1, (x+0.5)*w/side-0.5));
      const left = Math.floor(sx), right = Math.min(left+1, w-1), fx = sx-left;
      const a = pixels[4*(top*w+left)+3]*(1-fx) + pixels[4*(top*w+right)+3]*fx;
      const b = pixels[4*(bottom*w+left)+3]*(1-fx) + pixels[4*(bottom*w+right)+3]*fx;
      dst[4*(y*side+x)+channel] = Math.round(a*(1-fy)+b*fy);
    }
  }
}

export function maskChain(channels, side) {
  const chain = [];
  for (let size = side; size >= 1; size >>= 1) {
    const packed = Buffer.alloc(size*size*4);
    for (const [c, mips] of channels.entries()) {
      const index = Math.max(0, Math.log2(mips[0].w / size));
      if (mips[index]) {
        packChannel(packed, size, c, mips[index]);
      } else {
        const previous = chain.at(-1);
        for (let y=0; y<size; y++) for (let x=0; x<size; x++) {
          const i = (2*y*2*size+2*x)*4+c;
          packed[(y*size+x)*4+c] = Math.round((previous[i]+previous[i+4]+previous[i+8*size]+previous[i+8*size+4])/4);
        }
      }
    }
    chain.push(packed);
  }
  return chain;
}

// KTX2 RGBA8 D2 array. Store the smallest level first for streaming readers.
export function textureArray(side, chains, srgb) {
  return encodeTexture(side,side,chains,srgb,chains.length);
}

export function animationArray(frames){
  if(frames.length<2||frames.length>256)throw Error("Invalid animation length");
  const {w,h}=frames[0][0];
  if(frames.some(chain=>chain[0].w!==w||chain[0].h!==h))throw Error("Размеры кадров различаются");
  return encodeTexture(w,h,frames.map(diffuseChain),true,frames.length);
}

export function texture2D(levels) {
  const {w,h}=levels[0];
  return encodeTexture(w,h,[diffuseChain(levels)],true,0);
}

export function textureSource(width,height,pixels) {
  return encodeTexture(width,height,[[pixels]],true,0,true);
}
// Keep unsigned 16-bit samples and only the authored levels of data maps.
export function textureG16(levels) {
  const {w,h}=levels[0];
  return encodeTexture(w,h,[levels.map(m=>m.pixels)],false,0,false,true);
}
function encodeTexture(width,height,chains,srgb,layersCount,single=false,g16=false) {
  if (!single && ![width,height].every(n=>Number.isInteger(Math.log2(n)))) throw Error("Invalid texture size");
  const maxLevels=Math.log2(Math.max(width,height))+1;
  const count = single ? 1 : g16 ? chains[0].length : maxLevels;
  if(count<1||count>maxLevels)throw Error("Invalid mip count");
  if (!Number.isInteger(count) || chains.some(chain => chain.length !== count))
    throw Error('Expected complete power-of-two mip chains');
  const header = Buffer.alloc(80+24*count);
  Buffer.from('ab4b5458203230bb0d0a1a0a','hex').copy(header);
  const dfd = Buffer.alloc(g16?44:92);
  dfd.writeUInt32LE(dfd.length);
  dfd.writeUInt16LE(2,8);
  dfd.writeUInt16LE(dfd.length-4,10);
  dfd.set([1,1,srgb ? 2 : 1,0],12);
  dfd[20] = g16?2:4;
  for (let c=0; c<(g16?1:4); c++) {
    const i=28+16*c;
    dfd.writeUInt16LE(c*8,i);
    dfd[i+2]=g16?15:7;
    dfd[i+3]=c===3 ? (srgb ? 31 : 15) : c;
    dfd.writeUInt32LE(g16?65535:255,i+12);
  }
  [g16 ? 70 : srgb ? 43 : 37,g16?2:1,width,height,0,layersCount,1,count,2,header.length,dfd.length]
    .forEach((value,i)=>header.writeUInt32LE(value,12+4*i));
  const parts=[header,dfd];
  let offset=header.length+dfd.length;
  for (let i=count-1; i>=0; i--) {
    const layers=chains.map(chain=>chain[i]);
    if (layers.some(buffer=>buffer.length !== Math.max(1,width>>i)*Math.max(1,height>>i)*dfd[20])) throw Error('Incorrect layer size');
    const raw=Buffer.concat(layers), compressed=zstdCompressSync(raw);
    [offset,compressed.length,raw.length].forEach((v,j)=>header.writeBigUInt64LE(BigInt(v),80+24*i+8*j));
    parts.push(compressed);
    offset+=compressed.length;
  }
  return Buffer.concat(parts);
}
export function diffuseChain(levels) {
  const buffers = levels.map(m=>m.pixels);
  const last = levels.at(-1);
  if (![last.w,last.h].every(n=>Number.isInteger(Math.log2(n)))) throw Error('Expected power-of-two diffuse');
  const linear = value => value <= 0.04045 ? value/12.92 : ((value+0.055)/1.055)**2.4;
  const srgb = value => value <= 0.0031308 ? value*12.92 : 1.055*value**(1/2.4)-0.055;
  let {w,h}=last;
  while (w>1||h>1) {
    const dx=w>1?4:0,dy=h>1?4*w:0,stride=w;
    w=Math.max(1,w/2); h=Math.max(1,h/2);
    const src=buffers.at(-1), dst=Buffer.alloc(w*h*4);
    for (let y=0; y<h; y++) for (let x=0; x<w; x++) for (let c=0; c<4; c++) {
      const first=4*(2*y*stride+2*x)+c;
      let sum=0;
      for (const offset of [0,dx,dy,dy+dx]) {
        const value=src[first+offset]/255;
        sum += c===3 ? value : linear(value);
      }
      dst[4*(y*w+x)+c]=Math.round(255*(c===3 ? sum/4 : srgb(sum/4)));
    }
    buffers.push(dst);
  }
  return buffers;
}

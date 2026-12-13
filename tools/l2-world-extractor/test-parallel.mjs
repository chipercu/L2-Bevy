import {parallelRun} from './parallel.mjs';
import assert from 'node:assert/strict';
const [client,output]=process.argv.slice(2);for(const map of ['17_22.unr','17_23.unr']){const r=await parallelRun({client,output,map,modes:['textures','terrain','raw']},p=>console.log(p.phase,p.activeWorkers,p.completed));assert.equal(r.textures.total,254);assert.equal(r.textures.success,253);assert.equal(r.height.width,256);console.log(map,r.textures.total,r.height.width);}

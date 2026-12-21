import {parentPort,workerData} from 'node:worker_threads';
import {run} from './extract.mjs';
import {exportTextures} from './textures.mjs';
function texture(a){
  const profile=a.textureProfile==='standard'?'standard':'archive';
  const records=exportTextures([a.file],a.output,{writeRegistry:false,profile});
  return {records,cached:false};
}
function execute(a){try{parentPort.postMessage({state:'done',report:a.kind==='texture'?texture(a):run(a)});}catch(e){parentPort.postMessage({state:'error',error:e.message});}}
if(workerData)execute(workerData);else parentPort.on('message',execute);

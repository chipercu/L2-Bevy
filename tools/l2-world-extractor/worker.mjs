import {parentPort,workerData} from 'node:worker_threads';
import {run} from './extract.mjs';
import {exportTextures} from './textures.mjs';
function texture(a){
  const profile=a.textureProfile==='standard'?'standard':'archive';
  const records=exportTextures([a.file],a.output,{writeRegistry:false,profile});
  return {records,cached:false};
}
function execute(a){try{parentPort.postMessage({state:'done',report:a.kind==='texture'?texture(a):run(a)});}catch(e){parentPort.postMessage({state:'error',error:e.message});}}
if(parentPort){
  if(workerData)execute(workerData);else parentPort.on('message',execute);
}else{
  const send=row=>process.stdout.write(JSON.stringify(row)+'\n');
  try{
    const a=JSON.parse((await import('node:fs')).readFileSync(0,'utf8'));
    const route=process.argv[2];
    let report;
    if(route==='/run'){
      const {parallelRun}=await import('./parallel.mjs');
      report=await parallelRun(a,send);
    }else throw Error('Unknown job');
    send({report});
  }catch(e){send({error:e.message});process.exitCode=1}
}

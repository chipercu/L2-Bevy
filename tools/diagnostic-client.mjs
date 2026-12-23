// Transitional transport for offline scripts. No browser imports.
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

export const diagnostic=fileURLToPath(new URL('../.local/editor-tools/l2-diagnostics'+(process.platform==='win32'?'.exe':''),import.meta.url));
export function diagnosticJson(args,value,blocks=[]){
  const line=JSON.stringify(value)+'\n';
  const input=blocks.length?Buffer.concat([Buffer.from(line),...blocks]):line;
  return JSON.parse(execFileSync(diagnostic,args,{
    windowsHide:true,input,maxBuffer:512*1024*1024,stdio:['pipe','pipe','pipe']
  }));
}

const frames=(operation,value,blocks)=>diagnosticJson(['bsp-frames',operation],value,blocks);
export function runOptions(args){
  const {samples,...options}=frameOptions(args);
  return options;
}
export function benchmarkFrames(views){
  return frames('plan',views).map(i=>views[i]);
}
export function statistics(ticks,count){
  return frames('statistics',{ticks,count});
}
export function summarizeRun(views,shots,telemetry){
  const pixels=views.map((_,i)=>shots.get(i)??Buffer.alloc(0));
  return frames('summary',views.map(({name},i)=>({
    name,meta:telemetry.get(i),bytes:pixels[i].length
  })),pixels);
}
export function frameOptions(args){return frames('options',args)}

export function validateBspContents({editable,geometry,reviewed,operations,manifest=null}){
  const files=[editable,geometry,reviewed,operations];
  if(!files.every(Buffer.isBuffer))throw Error('Missing or empty BSP member');
  return diagnosticJson(['bsp-validate'],[manifest,files.map(f=>f.length)],files);
}

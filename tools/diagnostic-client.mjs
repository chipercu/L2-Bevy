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

import path from "node:path";
// Historical replay scripts exchange files with the same offline compiler as PowerShell.
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';

function replay(action){
    const dir=mkdtempSync(path.join(tmpdir(),'l2-bsp-replay-'));
    const file=name=>path.join(dir,name);
    const run=(...args)=>execFileSync(diagnostic,args,{windowsHide:true});
    try{return action(file,run);}finally{rmSync(dir,{recursive:true,force:true});}
}
export function prepareReplay(input,policy){
    return replay((file,run)=>{
        writeFileSync(file('policy'),JSON.stringify(policy));
        run('bsp-prepare',input,file('policy'),file('bundle'),'--experimental');
        const read=name=>readFileSync(file('bundle/'+name));
        return {report:JSON.parse(read('editable.json')),audit:JSON.parse(read('audit.json')),
            review:JSON.parse(read('candidate.json')),geometry:read('geometry.bsp1'),
            overlay:read('reviewed.bse1'),ops:read('operations.bin')};
    });
}
export function replayRoles(report,geometry){
    return replay((file,run)=>{
        writeFileSync(file('report'),JSON.stringify(report));
        writeFileSync(file('geometry'),geometry);
        run('bsp-role-candidate',file('report'),file('geometry'),file('review'),'--experimental');
        run('bsp-roles',file('report'),file('geometry'),file('review'),file('roles'));
        return {policy:JSON.parse(readFileSync(file('review'))),roleBytes:readFileSync(file('roles'))};
    });
}

export function replayDecisions(report,geometry,review){
    return replay((file,run)=>{
        writeFileSync(file('report'),JSON.stringify(report));
        writeFileSync(file('geometry'),geometry);
        writeFileSync(file('review'),JSON.stringify(review));
        run('bsp-resolve',file('report'),file('geometry'),file('review'),file('resolved'),'--experimental');
        return {overlay:readFileSync(file('resolved/reviewed.bse1')),ops:readFileSync(file('resolved/operations.bin'))};
    });
}

import {spawn} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {createHash} from 'node:crypto';
import {validateBspContents} from '../diagnostic-client.mjs';

const root=fileURLToPath(new URL('../../',import.meta.url));

const digest=bytes=>createHash('sha256').update(bytes).digest('hex');
const isWithin=(base,target)=>{
    const rel=path.relative(base,target);
    return !rel||(!rel.startsWith('..'+path.sep)&&rel!=='..'&&!path.isAbsolute(rel));
};
async function exclusiveTarget(target){
    const parent=await fs.realpath(path.dirname(path.resolve(target)));
    const full=path.join(parent,path.basename(path.resolve(target)));
    try{await fs.lstat(full);throw Error('Destination already exists: '+full);}catch(e){if(e.code!=='ENOENT')throw e;}
    return full;
}
async function runProcess(command,args,phase,progress){
    const {code,tail}=await new Promise((resolve,reject)=>{
        const child=spawn(command,args,{cwd:root,windowsHide:true,shell:false});
        let tail='';
        const consume=chunk=>{const data=chunk.toString();tail=(tail+data).slice(-16000);progress({phase,tail,chunk:data});};
        child.stdout.on('data',consume);child.stderr.on('data',consume);
        child.once('error',reject);child.once('close',code=>resolve({code,tail}));
    });
    if(code===null)throw Error(phase+' terminated unexpectedly');
    return {code,tail};
}
export async function prepareBsp(a,progress=()=>{}){
    if(a.mode!=='experimental')throw Error('Production BSP export is disabled');
    if(typeof a.source!=='string'||!a.source.trim())throw Error('Missing selected UNR source');
    if(typeof a.output!=='string'||!a.output.trim())throw Error('Missing BSP output');
    const source=await fs.realpath(a.source);
    if(!/\.unr$/i.test(source)||!(await fs.stat(source)).isFile())throw Error('BSP source must be a regular UNR file');
    const bundle=await exclusiveTarget(a.bundle||a.output+'.bundle');
    const output=await exclusiveTarget(a.output);
    if(isWithin(bundle,output)||isWithin(output,bundle))throw Error('Bundle and compiler output must be separate, non-nested directories');
    const clientRoot=await fs.realpath(path.dirname(path.dirname(source)));
    if(isWithin(clientRoot,bundle)||isWithin(clientRoot,output))throw Error('BSP outputs must be outside original client directory');
    let policy;
    if(a.policyFile){
        policy=await fs.realpath(a.policyFile);
    }else if(path.parse(source).name.toLowerCase()==='17_22'){
        policy=path.join(root,'tools/l2-world-extractor/legacy/bsp-policy-17_22.experimental.json');
    }else{
        throw Error('This map needs an explicit experimental CSG policy and per-region origin');
    }
    const policyJson=JSON.parse(await fs.readFile(policy,'utf8'));
    if(!policyJson||typeof policyJson!=='object')throw Error('Invalid BSP policy');
    if(!Array.isArray(policyJson.origin)||policyJson.origin.length!==3||!policyJson.origin.every(Number.isFinite))throw Error('Automatic BSP requires an explicit finite policy.origin [x,y,z]');
    progress({phase:'bsp-prepare',tail:'Preparing selected UNR: '+path.basename(source)});
    const result=await runProcess(path.join(root,'.local/editor-tools/l2-diagnostics.exe'),['bsp-prepare',source,policy,bundle,'--experimental'],'bsp-prepare',progress);
    if(result.code!==0)throw Error('BSP preparation failed; inspect incomplete destination '+bundle+': '+result.tail);
    const manifest=JSON.parse(await fs.readFile(path.join(bundle,'manifest.json'),'utf8'));
    if(manifest.experimental!==true||manifest.sourceSha256!==digest(await fs.readFile(source)))throw Error('BSP preparation source binding mismatch');
    for(const name of ['editable.json','geometry.bsp1','reviewed.bse1','operations.bin']){
        const bytes=await fs.readFile(path.join(bundle,name));
        const meta=manifest.files?.[name];
        if(!bytes.length||meta?.bytes!==bytes.length||meta?.sha256!==digest(bytes))throw Error('BSP preparation manifest mismatch: '+name);
    }
    progress({phase:'bsp-prepared',tail:'Prepared '+bundle});
    return bundle;
}

export function validateDiagnosticOutcome({code,missing,compileTail='',processTail='',compileLog='compile.log'}){
    const precisionFailure=/contact collision precision loss/i.test(compileTail+'\n'+processTail);
    const tail=[compileTail,processTail].filter(Boolean).join('\n').slice(-10000);
    if(code===null)throw Error('BSP compiler terminated; '+compileLog+'\n'+tail);
    if(missing.length||code!==0&&!precisionFailure){
        const reason=code!==0?'BSP experimental compiler exit '+code:'BSP compiler returned success without required diagnostic package';
        throw Error(reason+'. '+(missing.length?'Missing: '+missing.join(', ')+'. ':'')+'See '+compileLog+'\n'+tail);
    }
    return {strictCompilePass:code===0,diagnosticOnly:true};
}

export function defaultReviewedCapFor(a){
    if(a?.auto!==true||a.reviewedCap||typeof a.source!=='string')return null;
    return path.parse(a.source).name.toLowerCase()==='17_22'
        ?path.join(root,'docs/diagnostics/17_22-brush78-cap.txt'):null;
}

export async function runBsp(a,progress=()=>{}){
    if(process.platform!=='win32')throw Error('Experimental BSP adapter currently requires Windows PowerShell');
    if(a.mode!=='experimental')throw Error('Production BSP export is disabled');
    if(a.auto===true)a={...a,bundle:await prepareBsp(a,progress)};
    for(const key of ['bundle','output']){
        if(typeof a[key]!=='string'||!a[key].trim())throw Error('Missing '+key);
    }
    const bundle=await fs.realpath(a.bundle);
    const output=path.resolve(a.output);
    const autoCap=defaultReviewedCapFor(a);
    const cap=a.reviewedCap?await fs.realpath(a.reviewedCap):autoCap;
    if(autoCap)progress({phase:'bsp-cap',tail:'Using reviewed Brush78 cap only for 17_22; experimental diagnostic budget 100000000'});
    for(const name of ['geometry.bsp1','editable.json','reviewed.bse1','operations.bin']){
        const stat=await fs.stat(path.join(bundle,name));
        if(!stat.isFile()||!stat.size)throw Error('Invalid bundle member: '+name);
    }
    const [editable,geometry,reviewed,operations]=await Promise.all(['editable.json','geometry.bsp1','reviewed.bse1','operations.bin'].map(name=>fs.readFile(path.join(bundle,name))));
    let manifest=null;
    try{manifest=JSON.parse(await fs.readFile(path.join(bundle,'manifest.json'),'utf8'));}catch(e){if(e.code!=='ENOENT')throw e;}
    if(manifest!==null){
        if(!manifest.files||typeof manifest.files!=='object'||Array.isArray(manifest.files))throw Error('Invalid BSP manifest files');
        for(const [name,meta] of Object.entries(manifest.files)){
            if(!/^[A-Za-z0-9._-]+$/.test(name)||name==='manifest.json')throw Error('Invalid BSP manifest member name: '+name);
            const bytes=await fs.readFile(path.join(bundle,name));
            if(!bytes.length||meta?.bytes!==bytes.length||meta?.sha256!==digest(bytes))throw Error('BSP manifest content mismatch: '+name);
        }
    }
    const checked=validateBspContents({editable,geometry,reviewed,operations,manifest});
    progress({phase:'bsp-validated',tail:'Validated '+checked.brushes+' brushes / '+checked.geometrySha256});
    const parent=await fs.realpath(path.dirname(output));
    const target=path.join(parent,path.basename(output));
    try{await fs.lstat(target);throw Error('Output already exists');}catch(e){if(e.code!=='ENOENT')throw e;}

    const relative=path.relative(bundle,target);
    if(!relative||(!relative.startsWith('..'+path.sep)&&relative!=='..'&&!path.isAbsolute(relative)))throw Error('Output must be outside source bundle');
    const args=['-NoProfile','-NonInteractive','-File',path.join(root,'scripts/bsp-compile-diagnostic.ps1'),'-Bundle',bundle,'-Output',target,'-VisualPreview'];
    if(cap)args.push('-ReviewedCap',cap,'-Budget','100000000');
    if(a.surfacePolicy)args.push('-SurfacePolicy',await fs.realpath(a.surfacePolicy));
    const result=await new Promise((resolve,reject)=>{
        const child=spawn('powershell.exe',args,{cwd:root,windowsHide:true,shell:false});
        let tail='';
        const consume=chunk=>{const data=chunk.toString();tail=(tail+data).slice(-16000);progress({phase:'bsp-compile',tail,chunk:data});};
        child.stdout.on('data',consume);child.stderr.on('data',consume);
        child.once('error',reject);child.once('close',code=>resolve({code,tail}));
    });
    const packageDir=path.join(target,'visual-preview','diagnostic-chunks');
    const compileLog=path.join(target,'compile.log');
    let compileTail='';
    try{
        const file=await fs.open(compileLog,'r');
        try{
            const size=(await file.stat()).size;
            const length=Math.min(size,16000),buf=Buffer.alloc(length);
            await file.read(buf,0,length,size-length);
            compileTail=buf.toString('utf8');
        }finally{await file.close();}
    }catch(e){if(e.code!=='ENOENT')throw e;}
    const missing=[];
    for(const name of ['DIAGNOSTIC_ONLY.txt','index.bsi1']){
        try{
            const stat=await fs.stat(path.join(packageDir,name));
            if(!stat.isFile()||!stat.size)missing.push(name+' (empty/invalid)');
        }catch(e){if(e.code==='ENOENT')missing.push(name+' (not generated)');else throw e;}
    }
    // Validate compiler status and emitted files together; no secondary ENOENT.
    const outcome=validateDiagnosticOutcome({code:result.code,missing,compileTail,processTail:result.tail,compileLog});
    return {packageDir,bundle,source:a.auto?a.source:null,compileLog,reviewedCap:cap,compileExit:result.code,...outcome,tail:result.tail};
}

export async function installBsp(packageDir){
    if(process.platform!=='win32')throw Error('Windows PowerShell required');
    return new Promise((resolve,reject)=>{
        const child=spawn('powershell.exe',['-NoProfile','-NonInteractive','-File',path.join(root,'scripts/bsp-install-diagnostic.ps1'),'-Package',packageDir,'-Install'],{cwd:root,windowsHide:true,shell:false});
        let tail='';const consume=c=>{tail=(tail+c.toString()).slice(-16000);};
        child.stdout.on('data',consume);child.stderr.on('data',consume);
        child.once('error',reject);child.once('close',code=>code===0?resolve({tail}):reject(Error(tail||'Installation failed')));
    });
}

// Historical replay scripts exchange files with the same offline compiler as PowerShell.
import {execFileSync} from 'node:child_process';
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';

function replay(action){
    const dir=mkdtempSync(path.join(tmpdir(),'l2-bsp-replay-'));
    const file=name=>path.join(dir,name);
    const run=(...args)=>execFileSync(path.join(root,'.local/editor-tools/l2-diagnostics.exe'),args,{windowsHide:true});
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

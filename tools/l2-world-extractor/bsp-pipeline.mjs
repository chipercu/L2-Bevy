import {spawn} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const root=fileURLToPath(new URL('../../',import.meta.url));
export async function runBsp(a,progress=()=>{}){
    if(process.platform!=='win32')throw Error('Experimental BSP adapter currently requires Windows PowerShell');
    if(a.mode!=='experimental')throw Error('Production BSP export is disabled');
    for(const key of ['bundle','output','reviewedCap']){
        if(typeof a[key]!=='string'||!a[key].trim())throw Error('Missing '+key);
    }
    const bundle=await fs.realpath(a.bundle);
    const output=path.resolve(a.output);
    const cap=await fs.realpath(a.reviewedCap);
    const relative=path.relative(bundle,output);
    if(!relative||(!relative.startsWith('..'+path.sep)&&relative!=='..'&&!path.isAbsolute(relative)))throw Error('Output must be outside source bundle');
    const args=['-NoProfile','-NonInteractive','-File',path.join(root,'scripts/bsp-compile-diagnostic.ps1'),'-Bundle',bundle,'-Output',output,'-ReviewedCap',cap,'-Budget','100000000','-VisualPreview'];
    if(a.surfacePolicy)args.push('-SurfacePolicy',await fs.realpath(a.surfacePolicy));
    const result=await new Promise((resolve,reject)=>{
        const child=spawn('powershell.exe',args,{cwd:root,windowsHide:true,shell:false});
        let tail='';
        const consume=chunk=>{tail=(tail+chunk.toString()).slice(-16000);progress({phase:'bsp-compile',tail});};
        child.stdout.on('data',consume);child.stderr.on('data',consume);
        child.once('error',reject);child.once('close',code=>resolve({code,tail}));
    });
    const packageDir=path.join(output,'visual-preview','diagnostic-chunks');
    await fs.access(path.join(packageDir,'DIAGNOSTIC_ONLY.txt'));
    await fs.access(path.join(packageDir,'index.bsi1'));
    if(result.code!==0&&!result.tail.includes('contact collision precision loss'))throw Error('BSP compiler failed: '+result.tail);
    return {packageDir,compileExit:result.code,diagnosticOnly:true,tail:result.tail};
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

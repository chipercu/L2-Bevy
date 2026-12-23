import {run} from './harness.js';
try{
 for(const name of ['syntax','materials','texture-path','content-browser','editor-material','selection','scene','static-mesh',
   'asset-cache','l2pack','l2pack-cache','l2pack-fetch','l2pack-index',
   'bsp-diagnostics','bsp-edit','bsp-webgpu-precision','editor-layout','mesh-gizmo','overlay-store']){
   await import('./'+name+'.js');
 }
 postMessage(await run());
}catch(e){postMessage({failures:[String(e.stack||e)]})}

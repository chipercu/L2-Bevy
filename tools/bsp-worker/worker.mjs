// Development-only worker; not part of the signed production release.
import init,{rebuild} from './pkg/l2_bsp_worker.js';
const ready=init();
self.onmessage=async({data})=>{
 const {revision,geometry,overlay,operations,budget,repairBudget}=data;
 try{
 await ready;
 const bytes=rebuild(new Uint8Array(geometry),new Uint8Array(overlay),new Uint8Array(operations),budget,repairBudget);
 self.postMessage({revision,bytes},[bytes.buffer]);
 }catch(error){self.postMessage({revision,error:String(error)});}
};

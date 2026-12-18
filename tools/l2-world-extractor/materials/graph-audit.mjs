// Inspect actual instance graphs without interpreting original shader code or defaults.
import { readMaterialProperties } from "./properties.mjs";
import { createHash } from "node:crypto";
import { createResolver } from "./resolver.mjs";
import { createClassIndex,auditPropertyDeclarations,auditMaterialImports } from "./classes.mjs";
import { buildDefaultEvidence } from "./defaults.mjs";
import { scanPackage } from "./package-tables.mjs";
import { collectEngineEvidence, collectMaterialEvidence, inspectMatrixFields, readPaletteEvidence, annotateEnumTags, inspectClassLayout, inspectObjectBindings,auditObjectTypes } from "./class-evidence.mjs";
export function inspectGraphs(report,packages,readSource){
  const classIndex=createClassIndex(packages);
  const resolve=createResolver(packages,classIndex);
  const summary={objects:0,decoded:0,errors:0,unsupportedTags:0,unsupportedByTag:{},referenceStatus:{},errorsByReason:{},byClass:{}};
  const bump=(m,k)=>{if(!Object.hasOwn(m,k))Object.defineProperty(m,k,{value:0,writable:true,enumerable:true});m[k]++;};
  let engineEvidence=[], classLayout=[], objectBindings=[], engineSource=null, matrixFields=null;
  for(const p of report.packages){
    if(!p.materials.length)continue;
    const refs=new Map(p.materials.map(m=>[m.ref,m]));
    const parsed=new Map(),palettes=new Map(),objectHashes=new Map();
    try{
      const second=scanPackage(readSource(p.file),p.file,{textureMetadata:false,onPackage({data,names,exports,imports}){
        if(p.package.toLowerCase()==="engine"){
          engineEvidence=collectEngineEvidence({data,names,exports});
          classLayout=inspectClassLayout({data,names,exports},classIndex);
          objectBindings=inspectObjectBindings({data,names,exports,imports},classIndex);
        }
        for(const e of exports){
          if(!refs.has(e.ref))continue;
          try{const result=readMaterialProperties(data,names,e);parsed.set(e.ref,result);
            objectHashes.set(e.ref,createHash("sha256").update(data.subarray(e.offset,e.offset+e.size)).digest("hex"));
            if(refs.get(e.ref)?.texture?.format===null){
              try{const tag=result.tags.find(t=>t.name==="Palette"&&t.decoded.kind==="object");
                const target=tag?.decoded.ref>0?exports[tag.decoded.ref-1]:null;
                palettes.set(e.ref,readPaletteEvidence(data,names,target));
              }catch(error){palettes.set(e.ref,{error:error.message});}
            }
            if(!matrixFields){const tag=result.tags.find(t=>t.name==="M"&&t.structName==="Matrix");if(tag)try{matrixFields=inspectMatrixFields(Buffer.from(tag.rawHex,"hex"),names);}catch(error){matrixFields={error:error.message};}}
          }
          catch(error){parsed.set(e.ref,{error:error.message});}
        }
      }});
      if(second.sha256!==p.sha256){palettes.clear();objectHashes.clear();throw Error("source changed between inventory passes");}
      if(p.package.toLowerCase()==="engine")engineSource={file:p.file,sha256:p.sha256};
    }catch(error){if(p.package.toLowerCase()==="engine"){engineEvidence=[];classLayout=[];objectBindings=[];engineSource=null;}
      for(const m of p.materials)parsed.set(m.ref,{error:error.message});}
    for(const m of p.materials){
      summary.objects++;
      const cls=m.classPath;
      if(!Object.hasOwn(summary.byClass,cls))Object.defineProperty(summary.byClass,cls,{value:{decoded:0,errors:0},enumerable:true});
      const result=parsed.get(m.ref)||{error:"material export missing on second pass"};
      if(result.error){summary.errors++;summary.byClass[cls].errors++;bump(summary.errorsByReason,result.error);m.properties=result;continue;}
      summary.decoded++;summary.byClass[cls].decoded++;
      for(const tag of result.tags){
        if(tag.decoded.kind==="unsupported"){
          summary.unsupportedTags++;
          bump(summary.unsupportedByTag,cls+"."+tag.name+" (type "+tag.type+(tag.structName?", "+tag.structName:"")+")");
        }
        if(tag.decoded.kind==="object"){
          tag.reference=resolve(p.file,tag.decoded.ref);bump(summary.referenceStatus,tag.reference.status);
        }
      }
      m.properties=result;
      if(palettes.has(m.ref))m.paletteEvidence=palettes.get(m.ref);
      if(objectHashes.has(m.ref))m.objectSha256=objectHashes.get(m.ref);
    }
  }
  report.summary.materialProperties=summary;
  report.summary.propertyDeclarations=auditPropertyDeclarations(report,classIndex);
  report.summary.materialImports=auditMaterialImports(report,classIndex,resolve);
  report.summary.objectTypes=auditObjectTypes(report,objectBindings,classIndex);
  report.summary.defaultEvidence=engineSource?buildDefaultEvidence(report,classLayout,engineSource,classIndex,resolve):{status:"engine-unavailable"};
  const enumTags=annotateEnumTags(report,engineEvidence,packages);
  report.summary.classEvidence={...collectMaterialEvidence(report),engine:engineEvidence,matrixFields,enumTags,classLayout:classLayout.map(r=>({...r,tags:r.tags?.map(t=>({name:t.name,value:t.decoded}))})),objectBindingErrors:objectBindings.filter(b=>b.error)};
  return report;
}

// Read-only comparison with the saved BSP. Never changes the scene or lighting overrides.
import fs from "node:fs";
import path from "node:path";
import {execFileSync} from "node:child_process";
import {readSource} from "../tools/l2-world-extractor/legacy/bsp-direct.mjs";
import {verifySections} from "../tools/l2-world-extractor/legacy/bsp-saved-sections.mjs";
import {origin} from "../tools/l2-world-extractor/legacy/bsp-direct-geometry.mjs";
import {png,rgba} from "../tools/l2-world-extractor/textures.mjs";
import {replay} from "../web/bsp-selection.mjs";
import {visible} from "../web/bsp-scene.mjs";
import {readExportObject} from "../tools/l2-world-extractor/legacy/unreal-props.mjs";
import {readLevelActors} from "../tools/l2-world-extractor/legacy/bsp-level.mjs";

export function lamps(pkg,names=[]){
  const level=pkg.exports.findIndex(a=>pkg.objectName(a.classRef)==="Engine.Level")+1;
  const actors=readLevelActors(pkg,level).actorRefs.map(r=>pkg.exports[r-1])
    .filter(a=>["Engine.ZoneInfo","Engine.Light"].includes(pkg.objectName(a.classRef)))
    .map(a=>readExportObject(pkg,a));
  if(actors.some(a=>a.error))throw Error("Некорректные свойства освещения");
  const zones=new Map(actors.filter(a=>a.shortClass==="ZoneInfo").map(a=>[a.name,a.props]));
  return actors.filter(a=>a.shortClass==="Light").map(({props:p,name})=>{
    names.push(name);
    const z=zones.get(p.Region?.Zone);
    if(!z||z.Region?.ZoneNumber!==p.Region?.ZoneNumber)throw Error("Неизвестная зона источника света");
    const {x,y,z:height}=p.Location;
    // Light.uc defaults. Preserve LT_None, backdrop and corona metadata.
    return [x,y,height,p.LightRadius??64,p.LightBrightness??64,p.LightHue??0,
      p.LightSaturation??255,p.LightType??1,p.Region.ZoneNumber,z.AmbientBrightness??0,+!!p.bCorona].join(" ");
  });
}

export function projectChart({matrix:m,rect},p){
  return [0,1].map(k=>rect[k]+m[12+k]+p[0]*m[k]+p[1]*m[k+4]+p[2]*m[k+8]);
}

// Conservative test. A new triangle may cross multiple original node boundaries.
// Only count it when one convex source fragment contains all three corners.
export function containsTriangle(node,loop,points){
  const n=node.p;
  const tolerance=0.02; // UE units, 0.2 mm. Only used to measure agreement.
  if(loop.length<3||points.some(p=>Math.abs(n[0]*p[0]+n[1]*p[1]+n[2]*p[2]-n[3])>tolerance))return false;
  const axis=[0,1,2].sort((a,b)=>Math.abs(n[b])-Math.abs(n[a]))[0];
  const x=(axis+1)%3,y=(axis+2)%3;
  let sign=0;
  for(const [i,a] of loop.entries()){
    const b=loop[(i+1)%loop.length],dx=b[x]-a[x],dy=b[y]-a[y];
    const length=Math.hypot(dx,dy);
    if(!length)return false;
    const side=p=>(dx*(p[y]-a[y])-dy*(p[x]-a[x]))/length;
    for(const p of loop){
      const d=side(p);
      if(Math.abs(d)<=1e-7)continue;
      sign||=Math.sign(d);
      if(sign*d<0)return false;
    }
    if(!sign||points.some(p=>sign*side(p)<-tolerance))return false;
  }
  return true;
}

function matchScene({mesh,moves},fragments){
  const points=replay(mesh,moves).map(([x,y,z])=>[100*x+origin[0],100*z+origin[1],100*y+origin[2]]);
  let total=0,withoutChart=0,matched=0,uncertain=0;
  for(const [id,face] of mesh.faces.entries()){
    if(!visible(face,id,{game:true}))continue;
    total++;
    const group=fragments.get(face.key);
    if(!group){withoutChart++;continue}
    const triangle=face.vertices.map(i=>points[i]);
    const hits=new Set(group.filter(({node,loop})=>containsTriangle(node,loop,triangle)).map(f=>f.chart));
    if(hits.size!==1){uncertain++;continue}
    const [chart]=hits;
    chart.triangles++;
    matched++;
  }
  return {total,matched,withoutChart,uncertain};
}

export function inspectLightmaps(root,region,scene){
  let result;
  readSource(region,(model,tree,pkg)=>{
    const {sections}=verifySections(model,tree);
    const exe=path.join(root,".local/editor-tools/asset-index.exe");
    const run=(args,input)=>execFileSync(exe,args,{input,windowsHide:true,maxBuffer:4*1024*1024});
    const {charts,variants}=JSON.parse(run(["--bsp-lightmaps",region],pkg.data));
    const bySurface=new Map(),fragments=new Map(),names=[];
    const rows=lamps(pkg,names);
    const installed=path.join(root,"assets/world/environment/lights.l2e");
    const linked=region==="17_22"&&fs.existsSync(installed)&&
      run(["--environment"],rows.join("\n")).equals(fs.readFileSync(installed));
    let sun=0,local=0;
    for(const chart of charts){
      const {surface,lamps:sources}=chart;
      const s=tree.surfaces[surface];
      chart.key=s.ref+"/"+s.face;
      chart.triangles=0;
      chart.nodes=0;
      sun+=chart.sun;
      chart.sources=sources.map(([ref,count])=>{
        local+=count;
        const name=pkg.objectName(ref);
        const id=names.indexOf(name);
        if(id<0||names.lastIndexOf(name)!==id)throw Error("Неизвестный источник "+name);
        return [id,count];
      });
      if(!bySurface.has(surface))bySurface.set(surface,[]);
      bySurface.get(surface).push(chart);
    }
    let nodes=0,corners=0,error=0;
    for(const [i,node] of tree.nodes.entries()){
      const candidates=bySurface.get(node.surface);
      if(!candidates)continue; // Other UV slots can contain NaNs or unrelated data.
      const matches=candidates.filter(c=>node.pair.includes(c.zone));
      if(matches.length!==1)throw Error("Неоднозначная зона BSP");
      const [chart]=matches;
      chart.nodes++;
      nodes++;
      const r=tree.ranges[i],section=sections[r.section];
      const loop=tree.polygons[i].ids.map(id=>tree.positions[id]);
      for(const [k,p] of loop.entries()){
        const offset=section.start+40*(r.start+k)+20;
        const uv=projectChart(chart,p);
        for(const axis of [0,1]){
          const saved=tree.data.readFloatLE(offset+4*axis)*512;
          const delta=Math.abs(uv[axis]-saved);
          if(!(delta<=0.0001&&saved>=chart.rect[axis]&&saved<=chart.rect[axis]+chart.rect[axis+2]))
            throw Error("UV карты освещения за границей участка");
          error=Math.max(error,delta);
        }
        corners++;
      }
      if(!fragments.has(chart.key))fragments.set(chart.key,[]);
      fragments.get(chart.key).push({node,loop,chart});
    }
    if(charts.some(c=>!c.nodes))throw Error("Нет привязки к узлам BSP");
    const comparison=scene?matchScene(scene,fragments):undefined;
    const height=Math.max(...charts.map(c=>c.rect[1]+c.rect[3]));
    const images=variants.map(([start])=>{
      const data=pkg.data.subarray(start,start+131072);
      const pixels=rgba({w:512,h:512,data},3);
      return png(512,height,pixels.subarray(0,512*height*4)).toString("base64");
    });
    result={model,nodes,corners,error,local,sun,linked,names,images,height,comparison,
      charts:charts.map(({key,rect,zone,sources,sun,triangles})=>({key,rect,zone,sources,sun,triangles}))};
  });
  return result;
}

import {triangulate} from "../tools/l2-world-extractor/legacy/bsp-direct-geometry.mjs";

const local=([x,y,z])=>[(x+81920)/100,z/100,(y-147456)/100];
function normal(a,b,c){
  const [x,y,z]=b.map((v,i)=>v-a[i]),[u,v,w]=c.map((v,i)=>v-a[i]);
  return [y*w-z*v,z*u-x*w,x*v-y*u];
}
function area(points){
  let sum=0;
  for(let i=2;i<points.length;i++)sum+=Math.hypot(...normal(points[0],points[i-1],points[i]))/2;
  return sum;
}

// Only called for the hash-checked 17_22 and installed V188 pair. Compare entire source
// polygons, not individual BCI1 triangles or the bounds of a portal sheet.
// An empty array is an internal partition absent from the compiled model.
export function gludinWalls(mesh,{nodes,polygons,positions}){
  const loops=new Map();
  polygons.forEach(({ref,face,ids},i)=>{
    if(ids.length<3)return;
    const key=ref+"/"+face;
    if(!loops.has(key))loops.set(key,[]);
    loops.get(key).push({points:ids.map(id=>positions[id]),plane:nodes[i].p});
  });
  const walls=new Map();
  for(const [key,ids] of mesh.polygons){
    if(mesh.faces[ids[0]].kind!=="solid")continue;
    const source=ids.map(i=>mesh.faces[i].vertices.map(v=>mesh.points[v]));
    const [x,,z]=source[0][0];
    if(x<=-80.8||x>=49.2||z<=5.44||z>=85.44)continue;
    // Include the sloping soffit across the two rooms of the guild.
    const n=normal(...source[0]);
    const compiled=loops.get(key)??[];
    const originalArea=source.reduce((s,t)=>s+area(t),0);
    if(Math.abs(n[1])>=0.999*Math.hypot(...n)){
      // At ceiling seams V188 leaves long, hairline closing triangles.
      // A capsule still hits these even when every eye-level ray is clear.
      // Only remove residuals with no compiled loop at all.
      if(!compiled.length&&originalArea<0.002)walls.set(key,[]);
      continue;
    }
    const excess=originalArea-compiled.reduce((s,f)=>s+area(f.points)/10000,0);
    // Small differences in compiler rounding alone are outside this repair.
    if(excess<=0.025)continue;
    const triangles=[];
    for(const {points,plane} of compiled){
      const {indices}=triangulate(points,plane);
      if(!indices)throw Error("Не удалось восстановить стену "+key);
      for(let i=0;i<indices.length;i+=3)
        triangles.push(indices.slice(i,i+3).map(j=>local(points[j])));
    }
    walls.set(key,triangles);
  }
  if(walls.size!==141||[...walls.values()].flat().length!==381)
    throw Error("Изменилась выборка стен Глудина");
  return walls;
}

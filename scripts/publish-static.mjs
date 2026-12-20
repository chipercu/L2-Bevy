// Local release builds consume only the validated snapshot and referenced blobs.
// The runtime reads flat section packets, never the editor registry or graphs.
import {colors as vertexColors} from "./material-attributes.mjs";
import fs from "node:fs";
import path from "node:path";
import {createHash} from "node:crypto";
import {treeInfo,textureReader} from "./content-tree.mjs";
import {placementSnapshot} from "./mesh-placements.mjs";
import {withMeshMaterials} from "./mesh-materials.mjs";
import {overrideImage} from "./material-store.mjs";
import {preparedPacket} from "../web/static-glb.mjs";
import {placementPacket} from "../web/static-world.mjs";

export async function* staticAssets(project){
  const local=textureReader(project,treeInfo(project));
  const snapshot=await withMeshMaterials(project,placementSnapshot(project));
  const rows=placementPacket(1,snapshot).subarray(8);
  if(!rows.length)return;
  yield ["world/static.l2s",rows];
  const ids=new Set(snapshot.regions.flatMap(r=>r.chunks.flatMap(c=>c.instances.map(a=>a.assetId))));
  const maps=new Set(),normals=new Set(),colors=new Set();
  const read=file=>{
    if(!/^(?:meshes\/[a-f0-9]{64}\.l2m|materials\/[a-f0-9]{64}\.json|textures\/[a-f0-9]{64}\.ktx2)$/.test(file))
      throw Error("Недопустимый ресурс модели");
    const bytes=fs.readFileSync(path.join(project,"assets",file));
    return bytes;
  };
  const descriptor=url=>url.startsWith("/asset-compiler/colors/")?
    new Response(vertexColors(project,url.split("/").at(-1))):new Response(read(url.replace(/^\.\/assets\//,"")));
  for(const m of snapshot.models){
    if(!ids.delete(m.assetId))continue;
    const data=read("meshes/"+m.game.digest+".l2m");
    const {bytes}=await preparedPacket(Uint8Array.from(data).buffer,m,[0,0,0],descriptor);
    yield ["world/meshes/"+m.assetId+".l2s",bytes];
    for(const s of m.game.surfaces??[])if(!s.empty&&!m.overrides?.[s.slot]){maps.add(s.digest);colors.add(s.digest);}
    for(const [slot,b] of Object.entries(m.overrides??{})){
      if(Number(slot)>=data.readUInt32LE(20)||!data.readUInt32LE(56+Number(slot)*24))continue;
      maps.add(b.digest);colors.add(b.digest);
      if(b.profile?.[23]>0){maps.add(b.normal);normals.add(b.normal);}
    }
  }
  if(ids.size)throw Error("Не все модели подготовлены");
  for(const digest of [...maps].sort()){
    const file="textures/"+digest+".ktx2";
    const bytes=overrideImage(project,digest)??local(digest)??read(file);
    if(createHash("sha256").update(bytes).digest("hex")!==digest)throw Error("Изменилась текстура "+file);
    yield [file,bytes,normals.has(digest)&&!colors.has(digest)?"normal":"color"];
  }
}

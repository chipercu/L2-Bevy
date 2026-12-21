import {clientRoot,clientFile} from "../../scripts/client-sources.mjs";
// Private editor export. The only output is a self-contained glTF 2.0 binary.
import {readFileSync, mkdirSync} from "node:fs";
import {pathToFileURL} from "node:url";
import {scanPackage} from "./materials/package-tables.mjs";
import {Reader, mesh, animation, auditMotion, compareBones} from "./character-audit.mjs";
import {decodeLevels} from "../../scripts/texture-levels.mjs";
import {exportFile} from "../../scripts/export-temp.mjs";
import {png} from "./textures.mjs";

const check=(ok,message)=>{if(!ok)throw Error(message);};
const add=(a,b)=>a.map((x,i)=>x+b[i]);
const mul=([x,y,z,w],[a,b,c,d])=>[
  w*a+x*d+y*c-z*b, w*b+y*d+z*a-x*c, w*c+z*d+x*b-y*a, w*d-x*a-y*b-z*c
];
const inv=([x,y,z,w])=>[-x,-y,-z,w];
const rot=(q,v)=>mul(mul(q,[...v,0]),inv(q)).slice(0,3);
const unit=q=>q.map(v=>v/Math.hypot(...q));
export function worldPose(nodes,parents){
  const joints=[];
  for(const [i,{translation,rotation}] of nodes.entries()){
    const parent=joints[parents[i]];
    joints.push(i===0?{translation,rotation}:{
      translation:add(parent.translation,rot(parent.rotation,translation)),
      rotation:unit(mul(parent.rotation,rotation))
    });
  }
  return joints;
}

// Original +Y goes to character forward (-Z), +Z goes up. Reflect X to keep left on the left.
const basis=([x,y,z])=>[-x,z,-y];
const translate=([x,y,z],scale,sole=0)=>basis([x,y,z-sole]).map(n=>n*scale);
// Same scene units as terrain::reference::UNITS_PER_METER. The controller places
// the actor by its feet, so the common master origin cancels in relative positions.
export function fighterScale({scale,origin,rotation}){
  check(scale.length===3 && scale[0]>0 && scale.every(n=>n===scale[0]&&Number.isFinite(n)),
    "unsupported master scale");
  check(origin[0]===0 && origin[1]===0 && Number.isFinite(origin[2]) &&
    rotation.join(",")==="0,49152,0","unsupported master basis");
  return scale[0]/100;
}
export function orientation(q,index){
  const [x,y,z]=basis(q);
  return unit(index?[x,y,z,q[3]]:[-x,-y,-z,q[3]]);
}
export function inverseBind({translation,rotation}){
  const q=inv(rotation);
  return [[1,0,0],[0,1,0],[0,0,1]].flatMap(v=>[...rot(q,v),0])
    .concat(rot(q,translation.map(x=>-x)),1);
}

export class Binary {
  json={asset:{version:"2.0",generator:"l2-bevy editor"},accessors:[],bufferViews:[]};
  chunks=[];
  size=0;
  view(bytes){
    const index=this.json.bufferViews.push({buffer:0,byteOffset:this.size,byteLength:bytes.length})-1;
    const padding=(-bytes.length)&3;
    this.chunks.push(bytes,Buffer.alloc(padding));
    this.size+=bytes.length+padding;
    return index;
  }
  accessor(rows,type,short=false,bounds=false){
    const width={SCALAR:1,VEC2:2,VEC3:3,VEC4:4,MAT4:16}[type];
    const flat=rows.flat();
    check(rows.length && flat.length===width*rows.length && flat.every(Number.isFinite),"bad accessor");
    if(short)check(flat.every(x=>Number.isInteger(x)&&x>=0&&x<=65535),"index overflow");
    const array=short?new Uint16Array(flat):new Float32Array(flat);
    const item={type,count:rows.length,componentType:short?5123:5126,bufferView:this.view(Buffer.from(array.buffer))};
    if(bounds){
      item.min=Array(width).fill(Infinity);
      item.max=Array(width).fill(-Infinity);
      array.forEach((v,i)=>{
        const k=i%width;
        item.min[k]=Math.min(item.min[k],v);
        item.max[k]=Math.max(item.max[k],v);
      });
    }
    return this.json.accessors.push(item)-1;
  }
  finish(){
    this.json.buffers=[{byteLength:this.size}];
    const json=Buffer.from(JSON.stringify(this.json)),size=(json.length+3)&~3;
    const header=Buffer.alloc(20+size+8,32);
    header.write("glTF");
    header.writeUInt32LE(2,4);
    header.writeUInt32LE(header.length+this.size,8);
    header.writeUInt32LE(size,12);
    header.write("JSON",16);
    json.copy(header,20);
    header.writeUInt32LE(this.size,20+size);
    header.writeUInt32LE(0x004e4942,24+size);
    return Buffer.concat([header,...this.chunks]);
  }
}

const parts=[
  ["m007_b","MFighter/Boots/MFighter_m007_t90_b_ori"],
  ["m007_l","MFighter/LowBody/MFighter_m007_t90_l_ori"],
  ["m007_u","MFighter/UpBody/MFighter_m007_t90_u_ori"],
  ["m007_g","MFighter/glove/MFighter_m007_t90_g_ori"],
  ["m000_f","LineageFaceTex/MFighter/MFighter_m000_t00_f"],
  ["m000_m00_ah","MFighter/Hair/MFighter_m000_t00_m00_ah_ori"],
  ["m000_m00_bh","MFighter/Hair/MFighter_m000_t00_m00_bh"]
];
const actions=["wait_Hand","walk_Hand","run_Hand","Atk01_Hand","CastMid"];

function texture(path){
  // Follow the exported shader/final-blend references for this specific outfit.
  // Face and back hair are direct texture slots.
  let cutoff;
  if(path.endsWith("_ori")){
    const material=key=>JSON.parse(readFileSync("content/Materials/"+key+".material.json","utf8"));
    const base=path.slice(0,-4);
    const surface=material(base);
    const ref=surface.links.find(l=>l.property==="Material")?.path;
    const shader=ref===base.replaceAll("/",".")+"_sh"?material(base+"_sh"):surface;
    const diffuse=shader.links.find(l=>l.property==="Diffuse")?.path??ref;
    check(diffuse===path.replaceAll("/","."),"unexpected diffuse link "+path);
    const alpha=surface.ir.tags.find(t=>t.name==="AlphaRef");
    if(alpha)cutoff=alpha.value/255;
  }
  const bytes=readFileSync("content/Textures/"+path+".ktx2");
  const [level]=decodeLevels(bytes,{width:bytes.readUInt32LE(20),height:bytes.readUInt32LE(24)},true);
  const {w,h,pixels}=level;
  let transparent=false;
  for(let i=3;i<pixels.length;i+=4)if(pixels[i]<128){transparent=true;break;}
  return {image:png(w,h,pixels),transparent,cutoff};
}

// Resolve by full path. Only bridge the two mismatched finger names when a second
// mesh has animation naming and the same parent indices and local bind transforms.
export function mapping(bones,anim,reference){
  const {moved,unresolved}=compareBones(bones,anim);
  check(bones.length===anim.length && !compareBones(reference,anim).unresolved.length &&
    !compareBones(reference,anim).moved.length,"reference hierarchy");
  const map=bones.map((_,i)=>i);
  for(const {index,target} of moved)map[index]=target;
  for(const {index:i,name} of unresolved){
    check((i===27 && name==="Bip01_R_Finger01" || i===28 && name==="Bip01_R_Finger0Nub") &&
      reference[i].parent===bones[i].parent &&
      reference[i].pose.every((v,k)=>Math.abs(v-bones[i].pose[k])<1e-5),"unresolved joint "+name);
  }
  check(new Set(map).size===bones.length && map.every((j,i)=>anim[j].parent===map[bones[i].parent]),"non-bijective skeleton");
  return map;
}

function primitive(bin,part,scale,sole,material){
  const {vertices,indices}=part;
  const attr=(start,n)=>vertices.map(v=>v.attributes.slice(start,start+n));
  const positions=attr(0,3).map(v=>translate(v,scale,sole));
  const normals=attr(3,3).map(v=>unit(basis(v)));
  // Verify winding against supplied normals after the change of basis.
  let score=0;
  for(let i=0;i<indices.length;i+=3){
    const [a,b,c]=indices.slice(i,i+3);
    const delta=j=>positions[j].map((x,k)=>x-positions[a][k]);
    const [x,y,z]=delta(b),[u,v,w]=delta(c);
    score+=[y*w-z*v,z*u-x*w,x*v-y*u].reduce((s,n,k)=>s+n*normals[a][k],0);
  }
  check(Number.isFinite(score)&&Math.abs(score)>1e-8,"degenerate surface");
  const faces=indices.slice();
  if(score<0)for(let i=0;i<faces.length;i+=3)[faces[i+1],faces[i+2]]=[faces[i+2],faces[i+1]];
  return {material,indices:bin.accessor(faces,"SCALAR",true),attributes:{
    POSITION:bin.accessor(positions,"VEC3",false,true),
    NORMAL:bin.accessor(normals,"VEC3"),
    TEXCOORD_0:bin.accessor(attr(6,2),"VEC2"),
    JOINTS_0:bin.accessor(vertices.map(v=>v.joints),"VEC4",true),
    WEIGHTS_0:bin.accessor(vertices.map(v=>v.weights),"VEC4")
  }};
}

function clip(bin,name,seq,tracks,map,scale,sole,loop){
  const samplers=[],channels=[];
  for(const [node,index] of map.entries()){
    const {times,positions,rotations}=tracks[index];
    const seconds=times.map(t=>t/seq.rate).concat(seq.frames/seq.rate);
    const input=bin.accessor(seconds,"SCALAR",false,true);
    for(const path of ["translation","rotation"]){
      const values=path==="rotation"?rotations.map(q=>orientation(q,node)):
        times.map((_,k)=>translate(positions.length===1?positions[0]:positions[k],scale,node===0?sole:0));
      values.push(loop?values[0]:values.at(-1));
      const output=bin.accessor(values,path==="rotation"?"VEC4":"VEC3");
      const sampler=samplers.push({input,output,interpolation:"LINEAR"})-1;
      channels.push({sampler,target:{node,path}});
    }
  }
  return {name,samplers,channels};
}

export function build(file){
  let pkg;
  const meta=scanPackage(readFileSync(file),file,{textureMetadata:false,onPackage:p=>{pkg=p;}});
  check(meta.version===132 && meta.license===40 && !meta.issues.length,"unsupported Fighter package");
  const reader=e=>new Reader(pkg.data,e,pkg.names);
  function entry(name,type="Engine.SkeletalMesh"){
    const rows=pkg.exports.filter(e=>e.name===name&&e.classPath===type);
    check(rows.length===1,"missing or ambiguous "+name);
    return rows[0];
  }
  const animEntry=entry("MFighter_anim","Engine.MeshAnimation");
  const anim=animation(reader(animEntry));
  const geometry=parts.map(([suffix])=>{
    const g={},part=mesh(reader(entry("MFighter_"+suffix)),g);
    check(!part.ref||part.ref===animEntry.ref,"unexpected animation");
    return {...g,bones:part.bones,transform:part.transform};
  });
  const bones=geometry[0].bones;
  for(const g of geometry)check(g.bones.length===bones.length && g.bones.every((b,i)=>
    b.name===bones[i].name&&b.parent===bones[i].parent&&b.pose.every((x,j)=>Math.abs(x-bones[i].pose[j])<0.02)),
    "incompatible part");
  const map=mapping(bones,anim.bones,mesh(reader(entry("MFighter_m000_h"))).bones);
  const master=geometry[parts.findIndex(([name])=>name==="m007_u")].transform;
  const scale=fighterScale(master);
  const boots=geometry[parts.findIndex(([name])=>name==="m007_b")];
  const sole=Math.min(...boots.vertices.map(v=>v.attributes[2]));
  const bin=new Binary(),d=bin.json;
  d.asset.extras={master:"MFighter_m007_u",...master,unitsPerSceneUnit:100,soleZ:sole};
  const joints=bones.map((_,i)=>i);
  d.nodes=bones.map(({name,pose},i)=>({
    name,translation:translate(pose.slice(4),scale,i===0?sole:0),rotation:orientation(pose,i)
  }));
  bones.forEach(({parent},i)=>{if(i)(d.nodes[parent].children??=[]).push(i);});
  const bind=worldPose(d.nodes,bones.map(b=>b.parent));
  d.skins=[{joints,skeleton:0,inverseBindMatrices:bin.accessor(bind.map(inverseBind),"MAT4")}];
  d.images=[];d.textures=[];
  d.materials=parts.map(([name,path],index)=>{
    const {image,transparent,cutoff}=texture(path);
    d.images.push({mimeType:"image/png",bufferView:bin.view(image)});
    d.textures.push({source:index});
    return {name,doubleSided:true,alphaMode:transparent?"MASK":"OPAQUE",alphaCutoff:cutoff,
      pbrMetallicRoughness:{baseColorTexture:{index},metallicFactor:0,roughnessFactor:0.85}};
  });
  d.meshes=[{name:"MFighter",primitives:geometry.map((g,i)=>primitive(bin,g,scale,sole,i))}];
  const body=d.nodes.push({name:"Body",skin:0,mesh:0})-1;
  d.scenes=[{nodes:[0,body]}]; d.scene=0;
  d.animations=actions.map((action,i)=>{
    const name=action+"_MFighter";
    const index=anim.clips.findIndex(c=>c.name===name);
    const seq=anim.clips[index];
    check(seq?.rate>0&&seq.start===0,"unsupported clip "+name);
    let tracks;
    auditMotion(reader(anim.motions[index]),seq.frames,bones.length,value=>{tracks=value;});
    return clip(bin,name,seq,tracks,map,scale,sole,i<3);
  });
  return bin.finish();
}

if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href){
  const source=process.argv[2]??clientFile("Animations/Fighter.ukx",clientRoot());
  check(source,"Выберите оригинальный клиент в настройках редактора");
  const bytes=build(source);
  const dir="content/characters",file=dir+"/MFighter.glb";
  mkdirSync(dir,{recursive:true});
  exportFile(".",file,bytes);
  console.log(file,bytes.length);
}

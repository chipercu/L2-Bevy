// Private localhost editor. No request can supply a filesystem path.
import fs from "node:fs";
import path from "node:path";
import {randomUUID,createHash} from "node:crypto";
import {loadScene,compileScene,revision} from "../web/bsp-scene.mjs";
import {materials} from "./bsp-materials.mjs";

const hash=data=>createHash("sha256").update(data).digest("hex");
const read=file=>Uint8Array.from(fs.readFileSync(file)).buffer;

export async function openProject(root,dir=path.join(root,"data","bsp-project","17_22")){
  const source=path.join(root,"assets/world/bsp/visual-preview");
  const mesh=await loadScene(read(path.join(source,"diagnostic-collision.bci1")),read(path.join(source,"surface-triangles.bscsv")));
  let catalog={},textures=new Map();
  try {
    ({catalog,textures}=materials(root,mesh));
    for(const face of mesh.faces)Object.assign(face,catalog[face.key],{flags:face.flags??catalog[face.key].flags});
  }catch(err){console.warn("BSP materials unavailable",err.message);}
  const current=path.join(dir,"current.json");
  function get(){
    if(!fs.existsSync(current))return {version:null,draft:{base:revision,moves:[]}};
    const {version}=JSON.parse(fs.readFileSync(current,"utf8"));
    if(!/^[a-f0-9-]{36}$/.test(version))throw Error("Неверная версия проекта");
    const data=path.join(dir,version);
    const manifest=JSON.parse(fs.readFileSync(path.join(data,"manifest.json"),"utf8"));
    const json=fs.readFileSync(path.join(data,"edits.json"));
    if(hash(json)!==manifest.edits)throw Error("Файл правок повреждён");
    return {version,draft:JSON.parse(json),manifest};
  }
  const scratch=path.join(dir,"draft.json");
  function recover(state=get()){
    if(!fs.existsSync(scratch))return {token:null};
    const bytes=fs.readFileSync(scratch);
    const data=JSON.parse(bytes);
    return data.version===state.version?{token:hash(bytes),draft:data.draft}:{token:null};
  }
  function autosave({draft,previous,token}){
    const state=get();
    if(state.version!==previous||recover(state).token!==token)
      throw Error("Черновик изменён в другом окне. Загрузите проект.");
    compileScene(mesh,draft);
    const bytes=JSON.stringify({version:previous,draft:{base:revision,moves:draft.moves}});
    fs.mkdirSync(dir,{recursive:true});
    const temp=path.join(dir,randomUUID()+".tmp");
    fs.writeFileSync(temp,bytes,{flag:"wx"});
    fs.renameSync(temp,scratch);
    return {token:hash(bytes)};
  }
  function save(draft,previous,token=null){
    if(recover().token!==token)throw Error("Черновик изменён. Загрузите проект.");
    if(previous!==get().version)throw Error("Проект изменился. Загрузите сохранённую версию");
    const {header,cells,textured,shown}=compileScene(mesh,draft,{game:true});
    const json=JSON.stringify({base:revision,moves:draft.moves});
    const version=randomUUID(),data=path.join(dir,version);
    fs.mkdirSync(data,{recursive:true});
    fs.writeFileSync(path.join(data,"edits.json"),json);
    const files={};
    function write(name,bytes){
      fs.writeFileSync(path.join(data,name),bytes);
      files[name]=hash(bytes);
    }
    write("vertices.bin",header);
    for(const [cell,records] of cells)write(cell+".bin",Buffer.concat(records));
    const manifest={edits:hash(json),files,shown,textured,chunks:cells.size};
    fs.writeFileSync(path.join(data,"manifest.json"),JSON.stringify(manifest,null,2));
    const temp=path.join(dir,version+".tmp");
    fs.writeFileSync(temp,JSON.stringify({version}));
    fs.renameSync(temp,current);
    return {version,manifest};
  }
  function build(version){
    const state=get();
    if(!version||version!==state.version)throw Error("Сначала сохраните актуальный проект");
    const {files}=state.manifest;
    if(Object.keys(files)[0]!=="vertices.bin")throw Error("Нет таблицы вершин");
    const chunks=Object.entries(files).map(([name,digest])=>{
      if(!/^(vertices|-?\d+_-?\d+)\.bin$/.test(name))throw Error("Неверный чанк");
      const bytes=fs.readFileSync(path.join(dir,version,name));
      if(hash(bytes)!==digest)throw Error("Повреждён чанк "+name);
      return bytes;
    });
    return Buffer.concat(chunks);
  }
  return {catalog,textures,get,save,build,autosave,recover};
}

export function localBsp(root,port,dir) {
  let project;
  return async (req,res)=>{
    const reply=(status,data,type="application/json; charset=utf-8")=>{
      res.writeHead(status,{"Content-Type":type,"Cache-Control":"no-store"});
      res.end(Buffer.isBuffer(data)?data:JSON.stringify(data));
    };
    const url=new URL(req.url,"http://127.0.0.1");
    const route=url.pathname;
    if(req.method!=="GET"&&!(req.method==="POST"&&["/bsp-project","/bsp-local/draft"].includes(route)&&
       req.headers.origin==="http://127.0.0.1:"+port&&req.headers["content-type"]==="application/json"))
      return reply(403,{});
    try {
      const p=await (project??=openProject(root,dir));
      if(req.method==="POST"){
        let bytes=0;
        const chunks=[];
        for await(const chunk of req){
          if((bytes+=chunk.length)>3*1024*1024)return reply(413,{});
          chunks.push(chunk);
        }
        const data=JSON.parse(Buffer.concat(chunks));
        if(route==="/bsp-local/draft")return reply(200,p.autosave(data));
        return reply(200,p.save(data.draft,data.previous,data.token));
      }
      if(route==="/bsp-project")return reply(200,{...p.get(),recovery:p.recover()});
      if(route==="/bsp-local/catalog")return reply(200,p.catalog);
      if(route==="/bsp-local/game")return reply(200,p.build(url.searchParams.get("version")),"application/octet-stream");
      const match=/^\/assets\/bsp-local\/(-?\d+)\.png$/.exec(route);
      if(match&&p.textures.has(+match[1]))return reply(200,p.textures.get(+match[1]).bytes,"image/png");
      return reply(404,{});
    }catch(err){
      console.warn("BSP project",err.message);
      return reply(400,{error:err.code?"Проверьте файлы локального проекта":err.message});
    }
  };
}

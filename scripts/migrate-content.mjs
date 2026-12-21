// One-time V258 -> V259 migration. Keep the complete previous tree for recovery.
import fs from "node:fs";
import path from "node:path";
import {randomUUID,createHash} from "node:crypto";
import {pathToFileURL} from "node:url";
import {syncTree} from "./content-tree.mjs";
import {libraryCatalog} from "./asset-library.mjs";
import {library} from "./material-store.mjs";
import assert from "node:assert/strict";

function inventory(dir){
  const files=new Map();
  function visit(p){
    const stat=fs.lstatSync(p);
    if(stat.isDirectory()){
      for(const child of fs.readdirSync(p))visit(path.join(p,child));
    }else{
      assert(stat.isFile(),"Unsupported file or link");
      files.set(path.relative(dir,p),createHash("sha256").update(fs.readFileSync(p)).digest("hex"));
    }
  }
  visit(dir);
  return files;
}

export function migrateContent(root){
  const content=path.join(root,"content");
  if(fs.existsSync(path.join(content,".registry")))return {migrated:false};
  const before=inventory(content);
  const data=path.join(root,".local/backups");
  fs.mkdirSync(data,{recursive:true});
  assert(fs.lstatSync(data).isDirectory());
  const stage=fs.mkdtempSync(path.join(data,"content-next-"));
  const dest=path.join(stage,"content");
  const backup=path.join(data,"content-backup-"+randomUUID());
  const moved=new Map(["registry.json","versions","material-editor","textures","meshes"].map(n=>[n,".registry/"+n]));
  moved.set("world/regions/17_22/bsp","Maps/17_22/BSP");
  function convert(rel){
    const key=rel.split(path.sep).join("/");
    for(const [from,to] of moved)if(key===from||key.startsWith(from+"/"))return path.normalize(to+key.slice(from.length));
    return rel;
  }
  const expected=new Map();
  for(const [src,digest] of before){
    const rel=convert(src),file=path.join(dest,rel);
    fs.mkdirSync(path.dirname(file),{recursive:true});
    fs.copyFileSync(path.join(content,src),file,fs.constants.COPYFILE_EXCL|fs.constants.COPYFILE_FICLONE);
    expected.set(rel,digest);
  }
  assert.deepEqual(inventory(dest),expected);
  const doc=syncTree(stage);
  const scratch=path.join(stage,"temp");
  if(fs.existsSync(scratch))fs.rmdirSync(scratch);
  assert.deepEqual(inventory(content),before,"Content changed during migration");
  fs.renameSync(content,backup);
  try{
    fs.renameSync(dest,content);
    const saved=inventory(content);
    for(const [rel,digest] of expected)assert.equal(saved.get(rel),digest,rel);
    const catalog=libraryCatalog(root,undefined,{textures:true});
    const items=catalog.registry?.assets??[];
    assert.equal(doc?.rows.length??0,items.length+library(root).materials.length);
    assert.equal(doc?.current??null,catalog.current??null);
    fs.rmdirSync(stage);
    return {migrated:true,backup,current:catalog.current,assets:items.length,models:catalog.models.length,
      packages:new Set(items.map(a=>a.file)).size,files:before.size,
      namedBytes:(doc?.rows??[]).reduce((n,r)=>n+fs.statSync(path.join(content,r.dir,r.name+r.ext)).size,0)};
  }catch(e){
    if(fs.existsSync(content))fs.renameSync(content,dest);
    fs.renameSync(backup,content);
    throw e;
  }
}
if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url)
  console.log(migrateContent(process.cwd()));

import fs from "node:fs";
import path from "node:path";

export function bspBase(root){
  const base=path.join(root,"content/Maps/17_22/BSP/base");
  return fs.existsSync(base)?base:path.join(root,"assets/world/bsp/visual-preview");
}

// Preserve Bevy asset URLs without exposing drafts, backups or the content tree.
export function bspLocalFile(root,url){
  const name=url.split("?")[0];
  if(name==="/assets/characters/MFighter.glb"){
    const base=path.join(root,fs.existsSync(path.join(root,"content/characters/MFighter.glb"))?
      "content/characters":"data/characters");
    return {base,file:path.join(base,"MFighter.glb")};
  }
  const match=/^\/assets\/world\/bsp\/(?:visual-preview\/(visual-(?:solids|surfaces)\.bsv1|diagnostic-collision\.bci1|surface-triangles\.bscsv|zones\.bzp1)|chunks\/(index\.bsi1|-?\d+_-?\d+\.(?:bsm1|bcol)))$/.exec(name);
  if(!match)return null;
  const diagnostics=path.join(root,"target/diagnostics/bsp/17_22/chunks");
  const base=match[1]?bspBase(root):fs.existsSync(diagnostics)?diagnostics:path.join(root,"assets/world/bsp/chunks");
  return {base,file:path.join(base,match[1]||match[2])};
}

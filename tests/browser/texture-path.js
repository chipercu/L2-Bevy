import {test,assert} from './harness.js';
import {texturePath} from "../../web/asset-manager.mjs";

test("GPU profiles prefer enabled formats and always retain a verified fallback",()=>{
  const file="textures/demo.ktx2",index=new Set([file,"desktop/bc/"+file,"mobile/astc/"+file,"mobile/etc2/"+file]);
  assert.equal(texturePath(index,file,7),"desktop/bc/"+file);
  assert.equal(texturePath(index,file,6),"mobile/astc/"+file);
  assert.equal(texturePath(index,file,4),"mobile/etc2/"+file);
  assert.equal(texturePath(index,file,0),file);
  assert.equal(texturePath(new Set([file]),file,7),file);
  assert.equal(texturePath(index,"world/static.l2s",7),"world/static.l2s");
});

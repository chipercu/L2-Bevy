// Private test input. Use a new temporary project and leave user edits untouched.
import {mkdtempSync,writeFileSync,rmSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {openProject} from "../scripts/bsp-project.mjs";
import {revision} from "../web/bsp-scene.mjs";

const root=mkdtempSync(join(tmpdir(),"bsp-game-"));
try {
  const project=await openProject(".",root);
  const {version}=project.save({base:revision,moves:[[9540,3,0,0.01,0]]},null);
  writeFileSync(process.argv[2],project.build(version),{flag:"wx"});
}finally{
  rmSync(root,{recursive:true,force:true});
}

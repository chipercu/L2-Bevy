import {importAnimations} from "./texture-animations.mjs";
try{
  const report=await importAnimations(process.cwd(),process.argv[2],process.env.L2_EDITOR_IMPORT_ROOT,console.log);
  if(report.issues.length)process.exitCode=2;
}catch(error){console.error(error.message);process.exitCode=1;}

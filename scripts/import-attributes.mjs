import {importAttributes} from "./material-attributes.mjs";
try{
  const {cubes,meshes,missing,billboards}=await importAttributes(process.cwd(),process.argv[2],process.env.L2_EDITOR_IMPORT_ROOT,console.log);
  console.log("Цвет вершин · "+meshes+" моделей, билбордов · "+billboards+", Cubemap · "+cubes+", неполных карт · "+missing.length);
  if(missing.length)process.exitCode=2;
}catch(error){console.error(error.message);process.exitCode=1;}

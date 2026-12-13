import { readLevelOrder } from "./bsp-level.mjs";
import { resolveShortModel } from "./bsp-links.mjs";
import { readExportObject } from "./unreal-props.mjs";

export function collectBrushes(pkg, levelRef) {
  const order = readLevelOrder(pkg, levelRef);
  const models = new Map();
  for (const [i, exp] of pkg.exports.entries()) {
    if (pkg.objectName(exp.classRef).split(".").pop() !== "Model") continue;
    const name = pkg.objectName(i+1);
    const refs = models.get(name) ?? [];
    refs.push(i+1);
    models.set(name, refs);
  }
  const brushes=[], errors=[];
  for (const [orderIndex, ref] of order.brushRefs.entries()) {
    try {
      const exp=pkg.exports[ref-1];
      if (!Number.isSafeInteger(exp.dataOffset) || !Number.isSafeInteger(exp.size) || exp.dataOffset<0 || exp.size<=0 || exp.dataOffset+exp.size>pkg.data.length) throw new Error("Invalid Brush range");
      const actor=readExportObject(pkg,exp);
      if(actor.error) throw new Error(actor.error);
      const props=actor.props;
      const candidates=models.get(props.Brush) ?? [];
      if(candidates.length!==1) throw new Error("Missing or ambiguous Brush Model path");
      const geometry=resolveShortModel(pkg,candidates[0]);
      const csgOper=props.CsgOper ?? null;
      if(csgOper!==null && !Number.isInteger(csgOper)) throw new Error("Invalid CsgOper");
      brushes.push({ref,orderIndex,name:pkg.objectName(ref),csgOper,sourceProperties:props,...geometry});
    } catch(error) {
      errors.push({ref,orderIndex,error:error.message});
    }
  }
  return {schemaVersion:1,experimental:true,packageVersion:pkg.version,license:pkg.license,levelRef,brushes,errors,complete:errors.length===0 && brushes.length===order.brushRefs.length};
}

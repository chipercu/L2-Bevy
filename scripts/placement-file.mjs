import fs from "node:fs";
import path from "node:path";

// Older checkouts may still have the only copy under diagnostics.
export function placementFile(root){
  const current=path.join(root,"content/Maps/placements.json");
  const legacy=path.join(root,"data/diagnostics/static-mesh/placements.json");
  return fs.existsSync(current)||!fs.existsSync(legacy)?current:legacy;
}

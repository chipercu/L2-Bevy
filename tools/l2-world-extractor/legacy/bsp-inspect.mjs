import { pathToFileURL } from "node:url";
import { openPackage } from "./unreal-package.mjs";
import { decodePolys } from "./bsp-polys.mjs";

export function inspectBsp(pkg) {
  const result = { version: pkg.version, license: pkg.license, objects: [], errors: [], polygons: 0, vertices: 0 };
  for (const [index, exp] of pkg.exports.entries()) {
    if (pkg.objectName(exp.classRef).split(".").pop() !== "Polys") continue;
    const ref = index + 1;
    const name = pkg.objectName(ref);
    try {
      const polygons = decodePolys(pkg, exp);
      const vertices = polygons.reduce((sum, p) => sum + p.vertices.length, 0);
      result.objects.push({ ref, name, polygons: polygons.length, vertices });
      result.polygons += polygons.length;
      result.vertices += vertices;
    } catch (error) {
      result.errors.push({ ref, name, error: error.message });
    }
  }
  return result;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (!process.argv[2]) throw new Error("Usage: node legacy/bsp-inspect.mjs map.unr");
  const report = inspectBsp(openPackage(process.argv[2]));
  console.log(JSON.stringify(report, null, 2));
  if (report.errors.length || !report.objects.length) process.exitCode = 1;
}

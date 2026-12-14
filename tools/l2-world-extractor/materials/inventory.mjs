// Offline material inventory CLI. No original data is written or copied to runtime.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { scanPackage, key } from "./package-tables.mjs";

const ROOTS = ["original_system", "original_utx", "original_usx", "original_ukx", "original_unr"];
const EXT = /\.(u|utx|usx|ukx|unr|uix)$/i;
const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;
function add(map, id, item) {
  const values = map.get(key(id)) || [];
  values.push(item); map.set(key(id), values);
}

export function buildInventory(packages, failures = [], missingRoots = []) {
  const byPackage = new Map(), byObject = new Map(), classes = new Map();
  for (const p of packages) {
    add(byPackage, p.package, p);
    for (const e of p.exports) if (e.path) {
      add(byObject, e.path, { package: p.file, ref: e.ref, classPath: e.classPath });
      if (e.classRef === 0) add(classes, e.path, e);
    }
  }
  function materialClass(id, seen = new Set()) {
    if (!id) return "unknown";
    const k = key(id);
    if (k === "engine.material") return "material";
    if (k === "core.object" || k === "core.class") return "other";
    if (seen.has(k) || seen.size >= 64) return "unknown";
    const found = classes.get(k);
    if (!found || found.length !== 1) return "unknown";
    seen.add(k);
    return found[0].superPath ? materialClass(found[0].superPath, seen) : "unknown";
  }
  const classCounts = new Map(), importStatus = {}, materialCounts = {}, missingPackages = new Map(), textureErrors = new Map();
  const textures = { total: 0, metadataRead: 0, formatSizeChecked: 0, errors: 0, mipLevels: 0, mipBytes: 0 };
  const bump = (m,k) => m.set(k,(m.get(k)||0)+1);
  const records = packages.map(p => {
    const imports = p.imports.map(i => {
      const candidates = !i.path ? [] : i.outer === 0 && key(i.className) === "package"
        ? (byPackage.get(key(i.path)) || []).map(x => ({ package: x.file }))
        : byObject.get(key(i.path)) || [];
      let status = !i.path ? "invalid-path" : candidates.length === 0 ? "missing" : candidates.length > 1 ? "ambiguous" : "candidate";
      // Candidate means identity matched; property resolver and class validation are later stages.
      importStatus[status] = (importStatus[status] || 0) + 1;
      if (status === "missing") bump(missingPackages, i.path.split(".")[0]);
      return { ...i, status, candidates };
    });
    const materials = [];
    for (const e of p.exports) {
      const id = e.classPath || "(unresolved)";
      const kind = materialClass(e.classPath);
      const entry = classCounts.get(id) || { class: id, kind, count: 0 };
      entry.count++; classCounts.set(id, entry);
      if (e.texture) {
        textures.total++;
        if (e.texture.error) { textures.errors++; bump(textureErrors,e.texture.error); }
        else {
          textures.metadataRead++;
          if (e.texture.formatSizeChecked) textures.formatSizeChecked++;
          textures.mipLevels += e.texture.mips.length;
          textures.mipBytes += e.texture.mips.reduce((n,m)=>n+m.bytes,0);
        }
      }
      if (kind === "material") {
        materials.push(e);
        materialCounts[id] = (materialCounts[id] || 0) + 1;
      }
    }
    const { exports, ...meta } = p;
    return { ...meta, exportCount: exports.length, importCount: imports.length, imports, materials };
  });
  const collisions = map => [...map].filter(([, values]) => values.length > 1)
    .map(([id, values]) => ({ id, count: values.length })).sort((a,b) => compare(a.id,b.id));
  const classList = [...classCounts.values()].sort((a,b) => compare(a.class,b.class));
  const ranked = m => [...m].map(([name,count])=>({name,count})).sort((a,b)=>b.count-a.count||compare(a.name,b.name));
  return { schemaVersion: 1, scope: "available packages only; table and texture metadata, not property graphs",
    summary: { packages: packages.length, failures: failures.length, missingRoots,
      exports: packages.reduce((n,p) => n+p.exports.length,0), imports: packages.reduce((n,p) => n+p.imports.length,0),
      materialObjects: records.reduce((n,p) => n+p.materials.length,0),
      unknownClassObjects: classList.filter(c=>c.kind==="unknown").reduce((n,c)=>n+c.count,0),
      packageIssues: packages.reduce((n,p)=>n+p.issues.length,0), importStatus, materialCounts,
      textureMetadata: { ...textures, errorReasons: ranked(textureErrors) },
      missingImportRoots: ranked(missingPackages),
      topUnknownClasses: classList.filter(c=>c.kind==="unknown").sort((a,b)=>b.count-a.count||compare(a.class,b.class)).slice(0,20),
      packageCollisions: collisions(byPackage), objectCollisions: collisions(byObject) },
    failures, classes: classList, packages: records };
}

export function inventory(root) {
  const files = [], missingRoots = [];
  function walk(dir) {
    for (const e of fs.readdirSync(path.join(root,dir), { withFileTypes: true }).sort((a,b)=>compare(a.name,b.name))) {
      const rel = dir + "/" + e.name;
      if (e.isDirectory()) walk(rel);
      else if (e.isFile() && EXT.test(e.name)) files.push(rel);
    }
  }
  for (const dir of ROOTS) {
    const full = path.join(root,dir);
    if (!fs.existsSync(full) || !fs.lstatSync(full).isDirectory()) missingRoots.push(dir);
    else walk(dir);
  }
  const packages = [], failures = [];
  for (const rel of files.sort(compare)) {
    try {
      const full = path.join(root,rel);
      if (fs.statSync(full).size > 256*1024*1024) throw Error("package size limit");
      packages.push(scanPackage(fs.readFileSync(full),rel));
    } catch (error) { failures.push({ file: rel, error: error.message }); }
  }
  return buildInventory(packages, failures, missingRoots);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const summary = args.includes("--summary");
  const positional = args.filter(a=>a!=="--summary");
  if (positional.length > 1 || positional.some(a=>a.startsWith("-"))) {
    console.error("Usage: node inventory.mjs [repository-root] [--summary]"); process.exitCode = 2;
  } else {
    const report = inventory(path.resolve(positional[0] || "."));
    console.log(JSON.stringify(summary ? { summary: report.summary, failures: report.failures } : report, null, 2));
    if (report.summary.failures || report.summary.missingRoots.length || !report.summary.packages || report.summary.packageIssues) process.exitCode = 1;
  }
}

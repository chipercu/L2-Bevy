import {clientRoot} from "../../../scripts/client-sources.mjs";
// Offline material inventory CLI. No original data is written or copied to runtime.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { scanPackage, key } from "./package-tables.mjs";
import { inspectGraphs } from "./graph-audit.mjs";

import { createClassIndex } from "./classes.mjs";

import { execFileSync } from "node:child_process";

const diagnostic = fileURLToPath(new URL("../../../.local/editor-tools/l2-diagnostics"+(process.platform==="win32"?".exe":""),import.meta.url));
export function materialGraphs(input, ...options) {
  return JSON.parse(execFileSync(diagnostic, ["material-graphs", ...options], {
    windowsHide: true, input: JSON.stringify(input), maxBuffer: 512 * 1024 * 1024,
    stdio: ["pipe","pipe","pipe"]
  }));
}
export function buildMaterialCatalog({packages}, includeCatalog=true) {
  // Table imports are already resolved. Forward only provenance and graph inputs.
  const data=packages.map(({file,package:name,sha256,version,license,materials}) =>
    ({file,package:name,sha256,version,license,materials}));
  return materialGraphs({packages:data}, ...includeCatalog ? [] : ["--summary"]);
}

const ROOTS = ["System-ru", "Textures", "StaticMeshes", "Animations", "Maps"];
const EXT = /\.(u|utx|usx|ukx|unr|uix)$/i;
const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;
function add(map, id, item) {
  const values = map.get(key(id)) || [];
  values.push(item); map.set(key(id), values);
}

export function buildInventory(packages, failures = [], missingRoots = []) {
  const byPackage = new Map(), byObject = new Map(), classIndex=createClassIndex(packages);
  for (const p of packages) {
    add(byPackage, p.package, p);
    for (const e of p.exports) if (e.path) {
      add(byObject, e.path, { package: p.file, ref: e.ref, classPath: e.classPath });
    }
  }
  const classCounts = new Map(), importStatus = {}, materialCounts = {}, missingPackages = new Map(), textureErrors = new Map();
  const textures = { total: 0, metadataRead: 0, formatSizeChecked: 0, errors: 0, mipLevels: 0, mipBytes: 0 };
  const formats = new Map();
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
      const classification=classIndex.materialClass(e.classPath);
      const kind=classification.kind;
      const entry = classCounts.get(id) || { class: id, kind, reason:classification.status, at:classification.at??null, count: 0 };
      entry.count++; classCounts.set(id, entry);
      if (e.texture) {
        textures.total++;
        if (e.texture.error) { textures.errors++; bump(textureErrors,e.texture.error); }
        else {
          textures.metadataRead++;
          bump(formats,e.texture.format===null?"absent":String(e.texture.format));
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
  const unknownReasons=new Map();
  for(const c of classList.filter(c=>c.kind==="unknown"))unknownReasons.set(c.reason,(unknownReasons.get(c.reason)||0)+c.count);
  const ranked = m => [...m].map(([name,count])=>({name,count})).sort((a,b)=>b.count-a.count||compare(a.name,b.name));
  return { schemaVersion: 1, scope: "available packages only; table and texture metadata, not property graphs",
    summary: { packages: packages.length, failures: failures.length, missingRoots,
      exports: packages.reduce((n,p) => n+p.exports.length,0), imports: packages.reduce((n,p) => n+p.imports.length,0),
      materialObjects: records.reduce((n,p) => n+p.materials.length,0),
      unknownClassObjects: classList.filter(c=>c.kind==="unknown").reduce((n,c)=>n+c.count,0),
      packageIssues: packages.reduce((n,p)=>n+p.issues.length,0), importStatus, materialCounts,
      textureMetadata: { ...textures, formats: ranked(formats), errorReasons: ranked(textureErrors) },
      missingImportRoots: ranked(missingPackages),
      unknownClassReasons:ranked(unknownReasons),
      topUnknownClasses: classList.filter(c=>c.kind==="unknown").sort((a,b)=>b.count-a.count||compare(a.class,b.class)).slice(0,20),
      packageCollisions: collisions(byPackage), objectCollisions: collisions(byObject) },
    failures, classes: classList, packages: records };
}

export function inventory(root,{includeCatalog=false,only=null}={}) {
  if(!root)throw Error("Выберите клиент в настройках редактора или укажите его папку");
  const files = [], missingRoots = [];
  function walk(dir) {
    for (const e of fs.readdirSync(path.join(root,dir), { withFileTypes: true }).sort((a,b)=>compare(a.name,b.name))) {
      const rel = dir + "/" + e.name;
      if (e.isDirectory()) walk(rel);
      else if (e.isFile() && EXT.test(e.name) && (!only||only.has(rel.toLowerCase()))) files.push(rel);
    }
  }
  for (const dir of ROOTS) {
    const full = path.join(root,dir);
    if (!fs.existsSync(full) || !fs.lstatSync(full).isDirectory()||fs.lstatSync(full).isSymbolicLink()) missingRoots.push(dir);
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
  const report=buildInventory(packages, failures, missingRoots);
  report.scope="available packages; table, texture and explicit instance-tag audit; defaults/native graph semantics not decoded";
  inspectGraphs(report,packages,file=>fs.readFileSync(path.join(root,file)));
  const catalog=buildMaterialCatalog(report,includeCatalog);
  report.summary.materialCatalog=catalog.summary;
  report.summary.materialDependencies={...catalog.dependencyDiagnostics,cycles:catalog.dependencyDiagnostics.cycles.slice(0,10)};
  if(includeCatalog)report.materialCatalog=catalog;
  return report;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const summary = args.includes("--summary");
  const graphs = args.includes("--graphs");
  const positional = args.filter(a=>a!=="--summary"&&a!=="--graphs");
  if ((summary&&graphs)||positional.length > 1 || positional.some(a=>a.startsWith("-"))) {
    console.error("Usage: node inventory.mjs [client-root] [--summary | --graphs]"); process.exitCode = 2;
  } else {
    const report = inventory(positional[0]?path.resolve(positional[0]):clientRoot(),{includeCatalog:graphs});
    console.log(JSON.stringify(graphs ? report.materialCatalog : summary ? { summary: report.summary, failures: report.failures } : report, null, 2));
    if (report.summary.failures || report.summary.missingRoots.length || !report.summary.packages || report.summary.packageIssues || report.summary.materialProperties.errors || report.summary.materialCatalog.identityConflicts || report.summary.materialDependencies.brokenTargets) process.exitCode = 1;
  }
}

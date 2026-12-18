// Compare independent editor declarations and UCC actor lists. No default inference.
import {readFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {scanPackage} from '../materials/package-tables.mjs';
import {parseLevel} from './bsp-t3d-audit.mjs';

export function sheetDeclaration(file) {
  let matches = 0;
  const pkg = scanPackage(readFileSync(file),'Editor.u',{textureMetadata:false,onPackage({data,exports}) {
    for (const e of exports) {
      if (e.path !== 'Editor.SheetBuilder.ScriptText' || e.classPath !== 'Core.TextBuffer') continue;
      const text = data.subarray(e.offset,e.offset+e.size).toString('latin1');
      if (/Poly4i\([^\r\n]*'Sheet',\s*0x00000108\);\s*\/\/\s*PF_TwoSided\|PF_NotSolid\b/.test(text)) matches++;
    }
  }});
  if (matches !== 1) throw Error('Unrecognized SheetBuilder declaration');
  return {version:pkg.version,license:pkg.license,mask:'00000108',comment:['PF_TwoSided','PF_NotSolid']};
}

export function brushSlots(actors) {
  const brushes = actors.flatMap((actor,index) => actor.type === 'Brush' ? [{actor,index}] : []);
  if (!brushes.length) throw Error('No brushes');
  return {
    count:brushes.length,
    omitted:brushes.flatMap(({actor,index},order) => Object.hasOwn(actor.fields,'CsgOper') ? [] :
      [{index,order,name:actor.name,polygons:actor.polygons.length,item:actor.polygons[0]?.attrs.Item}]),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [client,editor,...maps] = process.argv.slice(2);
  if (!maps.length) throw Error('Expected client/Editor.u editor/Editor.u Level.t3d ...');
  console.log(JSON.stringify({client:sheetDeclaration(client),editor:sheetDeclaration(editor),
    maps:maps.map(file => ({file,...brushSlots(parseLevel(readFileSync(file,'latin1')))}))},null,2));
}

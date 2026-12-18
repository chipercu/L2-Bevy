import {writeFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {inspectControl,inspectRegion} from './bsp-v216-controls.mjs';
import {inspectLayers} from './bsp-v216-layers.mjs';

export function inspectCSG(dir,preview) {
  const controls = ['Entry','SkyLevel'].map(name=>inspectControl(dir,name));
  const region = inspectRegion();
  const sheet = controls[1].sheets[0];
  if (sheet.word!==region.sheet.word || sheet.byte!==region.sheet.byte ||
      region.sheet.sides.some(s=>s.zone!==1 || s.leaf<0)) throw Error('Sheet control mismatch');
  return {controls,region,layers:inspectLayers(preview)};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const [dir,preview,file,...extra] = process.argv.slice(2);
  if (!file || extra.length) throw Error('Expected control directory, replay preview and new report path');
  const {controls,region,layers} = inspectCSG(dir,preview);
  writeFileSync(file,JSON.stringify({controls,region,layers},null,2),{flag:'wx'});
  console.log({cells:controls.map(c=>c.grid),region,keys:layers.keys,control:layers.control});
}

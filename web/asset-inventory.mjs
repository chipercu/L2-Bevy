const digest=/^[0-9a-f]{64}$/;
export async function scanInventory(root) {
  const result={assets:null,engine:null,complete:true};
  for (const [key,name] of [['assets','l2-assets-v1'],['engine','l2-engine-v1']]) {
    const summary={files:0,bytes:0,errors:0};
    result[key]=summary;
    try {
      const dir=await root.getDirectoryHandle(name);
      for await (const [filename,handle] of dir.entries()) {
        if (handle.kind!=='file' || !digest.test(filename)) continue;
        try {
          const file=await handle.getFile();
          summary.files++;summary.bytes+=file.size;
        } catch {summary.errors++;result.complete=false;}
      }
    } catch(error) {
      if (error.name!=='NotFoundError') {summary.errors++;result.complete=false;}
    }
  }
  return result;
}
export async function readInventory() {
  return scanInventory(await navigator.storage.getDirectory());
}

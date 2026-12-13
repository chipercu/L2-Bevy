export function moduleIntegrity(files,engineUrl,baseUrl){
  const base=new URL(engineUrl,baseUrl);
  const integrity={};
  for(const file of files){
    if(!/\.(?:js|mjs)$/.test(file.name)) continue;
    if(!/^[0-9a-f]{64}$/.test(file.sha256)) throw Error('Invalid module digest');
    const bytes=Uint8Array.from(file.sha256.match(/../g),v=>parseInt(v,16));
    integrity[new URL(file.name,base).href]='sha256-'+btoa(String.fromCharCode(...bytes));
  }
  if(!integrity[base.href]) throw Error('Missing engine module integrity');
  return integrity;
}
export function installModuleIntegrity(files,engineUrl){
  const integrity=moduleIntegrity(files,engineUrl,location.href);
  const script=document.createElement('script');
  script.type='importmap';
  script.textContent=JSON.stringify({integrity});
  document.head.append(script);
}

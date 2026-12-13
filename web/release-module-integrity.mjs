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
  script.nonce=document.querySelector('script[type="module"][src$="bootstrap.mjs"]')?.nonce||'';
  script.textContent=JSON.stringify({integrity});
  document.head.append(script);
}

export async function requireModuleIntegritySupport(){
  const probe=new URL('./release-integrity-probe.mjs',import.meta.url);
  probe.searchParams.set('probe',crypto.randomUUID());
  const good=new URL(probe),bad=new URL(probe);
  good.searchParams.set('case','good');
  bad.searchParams.set('case','bad');
  const source='export const integrityProbe = true;\n';
  // Windows Git checkouts may use CRLF. Accept only the two known probe byte sequences.
  const sri=(await Promise.all([source,source.replace(/\n/g,'\r\n')].map(async text=>{
    const digest=new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(text)));
    return 'sha256-'+btoa(String.fromCharCode(...digest));
  }))).join(' ');
  const map=document.createElement('script');
  map.type='importmap';
  map.nonce=document.querySelector('script[type="module"][src$="bootstrap.mjs"]')?.nonce||'';
  map.textContent=JSON.stringify({integrity:{[good.href]:sri,[bad.href]:'sha256-'+btoa(String.fromCharCode(...new Uint8Array(32)))}});
  document.head.append(map);
  if((await import(good.href)).integrityProbe!==true) throw Error('Module integrity probe failed');
  let rejected=false;
  try{await import(bad.href);}catch{rejected=true;}
  if(!rejected) throw Error('Browser does not enforce module integrity');
}

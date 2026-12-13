export function startupPolicy(search,publicKey,production=false){
  if(production && !publicKey) throw Error('Production release trust key missing');
  if(production || publicKey!==null) return {launcher:true,release:true,cache:false,editor:!production};
  const params=new URLSearchParams(search);
  const launcher=params.get('launcher')==='1';
  return {launcher,release:launcher&&params.get('release')==='1',cache:!launcher&&params.get('asset-cache')==='1',editor:true};
}

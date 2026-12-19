export function startupPolicy(search,publicKey,production=false,localMode){
  if(production && !publicKey) throw Error('Production release trust key missing');
  if(production || publicKey!==null) return {launcher:true,release:true,cache:false,editor:!production};
  if(localMode==="editor")return {launcher:false,release:false,cache:false,editor:true};
  if(localMode==="release")return {launcher:true,release:true,cache:false,editor:false};
  const params=new URLSearchParams(search);
  const launcher=params.get('launcher')==='1';
  return {launcher,release:launcher&&params.get('release')==='1',cache:!launcher&&params.get('asset-cache')==='1',editor:true};
}

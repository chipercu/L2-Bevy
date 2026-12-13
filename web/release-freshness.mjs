export function validateReleaseFreshness(release,{now=Date.now(),minimumSequence=1}={}){
  const {sequence,issuedAt,expiresAt}=release;
  if(!Number.isSafeInteger(sequence)||sequence<minimumSequence||
     !Number.isSafeInteger(issuedAt)||!Number.isSafeInteger(expiresAt)||
     expiresAt<=issuedAt||expiresAt-issuedAt>30*86400000)
    throw Error('Invalid signed release freshness metadata');
  if(issuedAt>now+300000) throw Error('Signed release is not yet valid');
  if(expiresAt<=now) throw Error('Signed release expired');
}
export async function rememberRelease(release,{storage=globalThis.localStorage,locks=globalThis.navigator?.locks}={}){
  if(!storage||!locks) throw Error('Release rollback storage unavailable');
  await locks.request('l2-signed-release-floor-v1',{mode:'exclusive'},()=>{
    const raw=storage.getItem('l2-signed-release-floor-v1');
    const old=raw===null?null:JSON.parse(raw);
    if(old&&(!Number.isSafeInteger(old.sequence)||typeof old.releaseVersion!=='string')) throw Error('Invalid release rollback state');
    if(old&&(release.sequence<old.sequence||(release.sequence===old.sequence&&release.releaseVersion!==old.releaseVersion)))
      throw Error('Signed release rollback detected');
    storage.setItem('l2-signed-release-floor-v1',JSON.stringify({sequence:release.sequence,releaseVersion:release.releaseVersion}));
  });
}

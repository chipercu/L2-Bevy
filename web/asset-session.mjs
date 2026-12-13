// All cooperating sessions share this lock. Maintenance must acquire it exclusively.
export const storageLockName='l2-client-storage-v1';
export async function acquireStorageSession(locks=globalThis.navigator?.locks) {
  if (!locks) return {protected:false,release(){}};
  let release, acquired, reject;
  const ready=new Promise((resolve,fail)=>{acquired=resolve;reject=fail;});
  const hold=new Promise(resolve=>{release=resolve;});
  const request=locks.request(storageLockName,{mode:'shared'},async()=>{
    acquired();
    await hold;
  });
  request.catch(reject);
  await ready;
  return {protected:true,release};
}

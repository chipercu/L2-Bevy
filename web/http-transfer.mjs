// Deadline includes response headers and body consumption.
export async function readHttp(url,{fetcher=globalThis.fetch.bind(globalThis),timeoutMs=45000,kind='HTTP',json=false}={}) {
  const controller=new AbortController();
  const timer=setTimeout(()=>controller.abort(),timeoutMs);
  try {
    const response=await fetcher(url,{cache:'no-store',signal:controller.signal});
    if (!response.ok) throw Error(kind+' HTTP '+response.status);
    return await (json?response.json():response.arrayBuffer());
  } catch(error) {
    if (controller.signal.aborted) throw Error(kind+' HTTP timeout');
    throw error;
  } finally {clearTimeout(timer);}
}

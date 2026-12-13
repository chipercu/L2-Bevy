// Experimental adapter for Bevy's browser fetch transport.
// Only same-origin GET requests under /assets/ are intercepted.
export function installAssetFetch(manager, target = globalThis) {
  const original = target.fetch;
  const nativeFetch = original.bind(target);
  const origin = target.location.origin;
  const adapter = async (input, init) => {
    const request = new Request(input instanceof Request ? input : new URL(input, target.location.href), init);
    const url = new URL(request.url);
    const scope = /^\/client\/[1-9][0-9]*\//.exec(target.location.pathname || '');
    const prefix = scope && url.pathname.startsWith(scope[0]+'assets/') ? scope[0]+'assets/' : '/assets/';
    if (request.method !== 'GET' || url.origin !== origin ||
        !url.pathname.startsWith(prefix) || url.pathname.startsWith(prefix+'distribution/') ||
        url.search || request.headers.has('Range') || url.pathname.endsWith('.meta'))
      return nativeFetch(input, init);
    const path = decodeURIComponent(url.pathname.slice(prefix.length));
    if (request.signal.aborted) throw request.signal.reason;
    const bytes = await manager.read(path);
    if (request.signal.aborted) throw request.signal.reason;
    const type = path.endsWith('.wgsl') ? 'text/plain' :
      path.endsWith('.json') ? 'application/json' :
      path.endsWith('.png') ? 'image/png' : 'application/octet-stream';
    return new Response(bytes, {headers:{'Content-Type':type}});
  };
  target.fetch = adapter;
  return () => { if (target.fetch === adapter) target.fetch = original; };
}

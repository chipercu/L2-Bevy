// Runs in the isolated Chrome page only.
(function instrument() {
  const stats = window.l2Profile = {textures:0, destroyed:0, freedBufferBytes:0, errors:0, submits:0};
  addEventListener("l2-editor", ({detail}) => {
    if (detail.channel === "world-status") stats.world = detail.value;
  });
  for (const method of ["instantiate", "instantiateStreaming"]) {
    const original = WebAssembly[method];
    WebAssembly[method] = async function(...args) {
      const result = await original(...args);
      const memory = (result.instance ?? result).exports.memory;
      if (memory) window.l2MemorySize = () => memory.buffer.byteLength;
      return result;
    };
  }
  function watch(proto, name, count) {
    const original = proto[name];
    proto[name] = function(...args) {
      const result = original.apply(this, args);
      count(this, result);
      return result;
    };
  }
  watch(GPUDevice.prototype, "createTexture", () => stats.textures++);
  watch(GPUTexture.prototype, "destroy", () => stats.destroyed++);
  watch(GPUBuffer.prototype, "destroy", buffer => stats.freedBufferBytes += buffer.size);
  watch(GPUQueue.prototype, "submit", () => stats.submits++);
  watch(GPUAdapter.prototype, "requestDevice", (_, task) => task.then(device => {
    device.addEventListener("uncapturederror", event => {
      stats.errors++;
      stats.lastError = event.error.message;
    });
    device.lost.then(info => stats.lost = info.reason);
  }));
})();

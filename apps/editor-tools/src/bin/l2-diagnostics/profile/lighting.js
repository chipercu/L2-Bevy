// Runs in the isolated Chrome page only.
(function instrument() {
  const stats = window.l2Frames = {count:0, times:null};
  addEventListener("l2-editor", ({detail:{channel, value}}) => {
    if (["metrics", "world-status", "environment"].includes(channel)) stats[channel] = value;
  });
  const request = GPUAdapter.prototype.requestDevice;
  GPUAdapter.prototype.requestDevice = async function(...args) {
    const device = await request.apply(this, args);
    window.l2LightingDevice = device;
    device.addEventListener("uncapturederror", event => stats.error = event.error.message);
    device.lost.then(info => stats.error = "Device lost " + info.reason);
    return device;
  };
  const acquire = GPUCanvasContext.prototype.getCurrentTexture;
  GPUCanvasContext.prototype.getCurrentTexture = function() {
    const texture = acquire.call(this);
    if (this.canvas.id === "scene-canvas") {
      stats.count++;
      stats.times?.push(performance.now());
    }
    return texture;
  };
})();

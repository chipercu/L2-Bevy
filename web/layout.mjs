const defaults = {left: 216, right: 320, bottom: 230};
const key = "l2-editor-layout-v1";
const clamp = (n, min, max) => Math.min(max, Math.max(min, n));

export function layout(sizes, width, height) {
  const panel = (side, min, max) => {
    const n = sizes?.[side];
    if (n === 0 || max < min) return 0;
    return clamp(Number.isFinite(n) ? n : defaults[side], min, max);
  };
  const right = panel("right", 210, Math.min(width * 0.48, width - 260));
  const left = panel("left", 140, Math.min(width * 0.35, width - right - 270));
  const bottom = panel("bottom", 112, Math.min(height * 0.55, height - 220));
  return {left, right, bottom};
}

export function mountViewport(root, header, open) {
  let sizes;
  try { sizes = JSON.parse(localStorage.getItem(key)); } catch {}
  if (!sizes || typeof sizes !== "object" || Array.isArray(sizes)) sizes = {};
  const scene = document.createElement("main");
  scene.id = "scene";
  scene.innerHTML = '<canvas id="scene-canvas" tabindex="0" aria-label="Scene Viewport"></canvas>';
  root.append(scene);
  const canvas = scene.firstChild;
  canvas.addEventListener("pointerdown", () => canvas.focus());
  const controls = [];
  let current;
  const draw = () => {
    current = layout(sizes, innerWidth, innerHeight);
    for (const {side, button, grip, panel} of controls) {
      const px = current[side];
      root.style.setProperty("--" + side, px + "px");
      root.style.setProperty("--" + side + "-gap", px ? "6px" : "0px");
      panel.hidden = grip.hidden = !px;
      button.setAttribute("aria-expanded", String(Boolean(px)));
    }
  };
  const save = () => {
    try { localStorage.setItem(key, JSON.stringify(sizes)); } catch {}
  };
  for (const [side, selector, name] of [
    ["left", ".outliner", "Инструменты"], ["right", ".inspector", "Свойства"],
    ["bottom", ".editor-bottom", "Dock"]
  ]) {
    const button = document.createElement("button");
    button.textContent = name;
    button.onclick = () => {
      sizes[side] = current[side] ? 0 : defaults[side];
      draw(); save();
    };
    header.append(button);
    const grip = document.createElement("div");
    grip.className = "grip " + side;
    grip.tabIndex = 0;
    grip.setAttribute("role", "separator");
    grip.setAttribute("aria-label", name);
    grip.setAttribute("aria-orientation", side === "bottom" ? "horizontal" : "vertical");
    const coord = e => side === "bottom" ? -e.clientY : side === "left" ? e.clientX : -e.clientX;
    let start;
    grip.onpointerdown = e => {
      if (e.button !== 0) return;
      grip.setPointerCapture(e.pointerId);
      start = current[side] - coord(e);
    };
    grip.onpointermove = e => {
      if (!grip.hasPointerCapture(e.pointerId)) return;
      sizes[side] = Math.max(1, start + coord(e));
      draw();
    };
    grip.onlostpointercapture = () => { sizes[side] = current[side]; save(); };
    grip.onkeydown = e => {
      const delta = {ArrowLeft:-1, ArrowRight:1, ArrowUp:-1, ArrowDown:1}[e.key];
      if (!delta) return;
      e.preventDefault();
      sizes[side] = current[side] + (side === "left" ? 16 : -16) * delta;
      draw(); save();
    };
    root.append(grip);
    controls.push({side, button, grip, panel:root.querySelector(selector)});
  }
  const reset = document.createElement("button");
  reset.textContent = "Reset layout";
  reset.onclick = () => { sizes = {}; draw(); save(); };
  header.append(reset);
  const toggle = () => {
    open.hidden = !root.classList.toggle("game");
    canvas.focus();
  };
  root.querySelector("#editor-hide").onclick = open.onclick = toggle;
  window.addEventListener("keydown", e => {
    if (e.code === "F2") {
      e.preventDefault();
      if (!e.repeat) toggle();
    }
  });
  for (const type of ["pointerdown", "pointerup", "wheel", "contextmenu", "keydown"]) {
    root.addEventListener(type, e => {
      if (e.target === canvas || e.code === "F2") return;
      if (type === "contextmenu") e.preventDefault();
      e.stopPropagation();
    });
  }
  window.addEventListener("resize", draw);
  draw();
}

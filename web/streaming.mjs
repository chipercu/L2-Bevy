// One line per source window. Keep stable DOM nodes during camera movement.
export function streamingInspector(panel) {
  const tiles = new Map();
  let selected;
  const details = panel.querySelector("output");
  const groups = panel.querySelector(".chunk-maps");
  const show = () => {
    details.textContent = tiles.get(selected)?.title || "Select a tile to inspect its generation and mesh.";
  };
  return value => {
    const [summary, ...rows] = value.split("\n");
    panel.querySelector("pre").textContent = summary.replaceAll("|", "\n");
    const seen = new Set();
    for (const row of rows) {
      const [region,x,y,state,lod,desired,generation,triangles,kib] = row.split(",");
      const key = region + "/" + x + "/" + y;
      seen.add(key);
      let tile = tiles.get(key);
      if (!tile) {
        let grid = groups.querySelector('[data-region="' + region + '"]');
        if (!grid) {
          const label = document.createElement("h3");
          label.textContent = region;
          grid = document.createElement("div");
          grid.className = "chunk-grid";
          grid.dataset.region = region;
          groups.append(label, grid);
        }
        tile = document.createElement("button");
        tile.style.gridArea = (+y+1) + "/" + (+x+1);
        tile.onclick = () => {
          tiles.get(selected)?.removeAttribute("aria-pressed");
          selected = key;
          tile.setAttribute("aria-pressed", "true");
          show();
        };
        grid.append(tile);
        tiles.set(key,tile);
      }
      tile.dataset.state = state;
      tile.textContent = state === "Resident" ? "L"+lod : state === "Unloaded" ? "·" : state[0];
      tile.title = key + " · " + state + " · gen " + generation +
        "\nLOD " + lod + " → " + desired + " · " + triangles + " tris · " + kib + " KiB";
      tile.setAttribute("aria-label",tile.title);
    }
    for (const [key,tile] of tiles) if (!seen.has(key)) {
      tile.remove();
      tiles.delete(key);
    }
    show();
  };
}

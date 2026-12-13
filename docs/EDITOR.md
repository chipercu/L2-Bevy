# L2 World Editor

Owner direction: evolve the temporary floating diagnostics panel into a Unity/Unreal-inspired docked editor, following the previous project's general workspace layout.

## Workspace
- Top menu and toolbar: selection, transform tools, camera and play/editor modes.
- Left: World Outliner with region, chunk, terrain, static mesh, vegetation and environment hierarchy.
- Center: Bevy WebGPU scene viewport.
- Right: Inspector for selected entities, assets and streaming settings.
- Bottom: Content Browser with folders, search, asset thumbnails; tabs for Console and Performance/benchmarks.
- Resizable, collapsible panels; persist layout locally. Docking and drag/drop can follow later.
- F2 switches editor workspace and unobstructed game view. Keep input isolated from scene when interacting with panels.

## Implementation direction
Keep browser DOM shell separate from Rust editor logic and Bevy runtime. Reuse existing editor bridge and benchmark export. Do not load every asset for thumbnails; use lazy previews and virtualized lists. Editor UI is optional in game mode; original world data remains immutable, edits stored separately. Build workspace shell alongside M1.3, then integrate real streaming diagnostics and asset registry as available. Mobile game view must not depend on desktop editor layout.

This is a design target, not an implemented or accepted feature.

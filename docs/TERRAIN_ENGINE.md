# Terrain Engine

Reference backend first: exact source vertices, original visible quads and EdgeTurn at LOD0, normals, UV, Bevy Mesh. HeightProvider height_at/normal_at(world_x,z:f64) -> Option; triangle interpolation, independent of render LOD, missing data None. No erosion/noise/smoothing. Not equivalent to server geodata.

Modules terrain/{format,decoder,asset,loader,plugin}, geometry/{vertices,indices,normals,sampling,transform}, backend/bevy_mesh, lod/{selection,stitching}. AssetServer custom loader; chunk roots own terrain/static mesh children. Offline importer TerrainSource regions/read_region; SourceTerrain region,width,height,source_origin,sample_spacing,heights; CLI inspect/import/validate/report; deterministic output.

Chunked LOD/quadtree first, optional CDLOD/clipmaps later. Example 129/65/33/17/9 vertices per axis for a prepared 128-cell chunk; do not resize 256² source or fabricate missing border. Provisional distances 150/350/700/1200m; hysteresis, neighbor LOD delta <=1 or stitching, no cracks; preserve holes conservatively. GPU backend R16Uint height texture + reusable grid + WGSL textureLoad, exact topology near camera or reference fallback. Verify GPU bounds/culling, normals, visibility, seams. Third-party plugin only if compatible with Bevy/WebGPU and source geometry; no dependency selected.

PBR 4 initial layers grass/dirt/rock/sand; splatmap or slope, albedo/normal/roughness, texture arrays, detail and macro variation, fog, sky, directional shadows. ExtendedMaterial candidate, verify actual Bevy APIs. Advanced water, erosion and major displacement deferred.

## Целевая оптимизация после reference mesh
Quadtree CDLOD с offline HeightPyramid: уровни высот и min/max каждого узла для conservative bounds; хранить исходные samples отдельно, не менять канонический рельеф. Переиспользуемые GPU grids, screen-space error/distance, hysteresis, neighbor LOD constraint, shared borders и stitching; skirts как fallback после проверки отверстий. Никакого voxel editing/dirty remeshing. Mobile profile ограничивает resident chunks и upload work. Сравнить с reference на всех LOD и соседних регионах; near topology сохраняет Visibility/EdgeTurn.

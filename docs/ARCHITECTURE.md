# Архитектура

Offline UNR exporter → версионированные HTTP assets → AssetServer → World/Region/Chunk → streaming → terrain/static meshes/vegetation → Bevy PBR/WebGPU. Исходные данные независимы от render backend. Начать с существующего single crate; workspace l2-world (без Bevy), l2-runtime, l2-importer, apps/world-viewer — возможный следующий шаг.

Модули src/world, terrain, streaming, static_mesh, vegetation, viewer. Плагины L2AssetsPlugin, L2WorldPlugin, L2StreamingPlugin, L2TerrainPlugin, L2StaticMeshPlugin, L2VegetationPlugin, L2RenderPlugin, L2DebugPlugin. Общие чанки и бюджеты памяти.

Интерфейсы (проектные): L2Position {x,y,z:i32}; WorldPosition {x,y,z:f64}; WorldOrigin {position:WorldPosition}; CoordinateConfig {units_per_meter:f64, source_origin:[f64;3], axis_matrix:[[f64;3];3]}; CoordinateMapper: l2_to_world, world_to_l2, world_to_local -> [f32;3], local_to_world. Кандидат mapping (x,z,-y)/s не подтверждён. Floating origin: локальные f32, глобальные f64, один контролируемый shift в M1.

RegionId {x,y:i32}; ChunkId {region:RegionId,x,y:i32}; AssetId(u64). WorldManifest {schema_version:u32,content_version:String,world_id:String,coordinate_system:CoordinateMetadata,chunk_size_meters:f32,regions:Vec<RegionRef>}; RegionRef: id, manifest_path, bounds; WorldBounds min/max [f64;3]. AssetRecord: id,path,kind,content_hash,dependencies. JSON manifests + binary heightfield + GLB.

Streaming states: Unloaded, Requested, Loading, CpuReady, Spawning, Resident, Evicting, Failed. ChunkRegistry: state, desired/current LOD, root entity, request generation, last access, estimated CPU/GPU bytes. Generation rejects stale requests. UpdateObserver → UpdateDesiredChunks → RequestAssets → PollAssets → SpawnChunks → UpdateLod → EvictChunks → Diagnostics. Provisional defaults: load/unload radius 3/4 chunks, 4 concurrent loads, 1 spawn/frame, CPU 128 MiB, GPU estimate 256 MiB, interval 100ms. No blocking filesystem or mandatory threads in browser.

Future network: WSS↔TCP gateway if required by existing server; server authoritative; confirm protocol, heading, object/instance IDs and geodata. Not M1.

## Mobile-first / authentic world
L2RenderPlugin: capabilities, QualityManager, dynamic resolution, resource budgets. Общие streaming budgets для terrain/static/vegetation. Original Vegetation Database и Species Registry независимы от render quality; CPU chunk culling/direct fallback и optional GPU compute/indirect. Quadtree + offline HeightPyramid (min/max bounds и уровни высот) после reference mesh; CDLOD с проверкой исходных holes/diagonals/seams, skirts fallback. Не требуется voxel editing/dirty remeshing. См. MOBILE_RENDERING.md.

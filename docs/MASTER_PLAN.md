# l2-bevy — Master Plan / подробное техническое задание

Версия 2.1. Консолидация обсуждения, не отчёт о реализованном коде. Приоритет: браузер WebGPU/WASM, существующий L2 сервер, оригинальный мир Salvation, современная графика без копирования UE2 renderer. Все численные бюджеты предварительные. Не угадывать неизвестные параметры исходного формата.

## 1. Объём и этапы
M1 — автономный World Viewer: сначала один регион, затем соседние регионы, свободная камера, оригинальная геометрия, координаты, статические модели, растительность, PBR, streaming/LOD, диагностика. M2 — персонажи, skeleton/skin, анимации; M3 — существующий сервер; M4 — движение, NPC, бой; M5 — UI; M6 — расширенная графика; M7 — весь мир. Сеть, серверная geodata, полноценная вода/погода не входят в M1. Первоначальные 8–10 недель на одного опытного разработчика оценивались до расширения M1; пересчитать после аудита.

## 2. M1.0 — аудит и блокеры
Изучены main.rs (DefaultPlugins, WindowPlugin, FreeCameraPlugin, plane 64×64, cube 2×2×2, directional light, camera), Cargo.toml (edition 2024, Rust 1.95, Bevy 0.19/free_camera, webgpu = ["bevy/webgpu"], release thin LTO/codegen-units=1), height.bin, height-bin.mjs, grass.rs. Архив и Cargo.lock проверены (Bevy 0.19.1, wasm-bindgen 0.2.130); Rust-сборка не подтверждена. Запросить настоящий v2 height.bin, соседний регион, Babylon JS генератор вершин/индексов, UE→Babylon mapping, стыковку регионов, вызовы encodeHeightBin, пример GLB и placements, код генерации травы и вызовы write_instances/write_near_instances. Проверить права на ресурсы. Не публиковать игровые ассеты без разрешения.

## 3. Архитектура и интерфейсы
Offline exporter/importer → HTTP assets → Bevy AssetServer → World/Region/Chunk → Terrain/StaticMesh/Vegetation → render. Данные не зависят от backend. Начать с single crate; при росте выделить crates/l2-world (без Bevy), l2-runtime (Bevy), l2-importer (native CLI), apps/world-viewer. source-data/salvation локально, assets/world, assets/shaders, tests/fixtures, web/index.html и bootstrap.js, docs. Плагины L2AssetsPlugin, L2WorldPlugin, L2StreamingPlugin, L2TerrainPlugin, L2StaticMeshPlugin, L2VegetationPlugin, L2RenderPlugin, L2DebugPlugin; L2RuntimePlugin агрегирует их. L2ViewerPlugin отвечает за free camera и UI. Использовать Device/Queue Bevy, не создавать отдельное устройство.

Проектные Rust-интерфейсы (не готовый компилируемый модуль):
```rust
struct L2Position { x:i32, y:i32, z:i32 }
struct WorldPosition { x:f64, y:f64, z:f64 }
struct WorldOrigin { position:WorldPosition }
struct CoordinateConfig { units_per_meter:f64, source_origin:[f64;3], axis_matrix:[[f64;3];3] }
struct RegionId { x:i32, y:i32 }
struct ChunkId { region:RegionId, x:i32, y:i32 }
struct AssetId(u64);
struct WorldBounds { min:[f64;3], max:[f64;3] }
struct RegionRef { id:RegionId, manifest_path:String, bounds:WorldBounds }
struct WorldManifest { schema_version:u32, content_version:String, world_id:String, coordinate_system:CoordinateConfig, chunk_size_meters:f32, regions:Vec<RegionRef> }
struct AssetRecord { id:AssetId, path:String, kind:String, content_hash:String, dependencies:Vec<AssetId> }
trait HeightProvider {
 fn height_at(&self, world_x:f64, world_z:f64)->Option<f64>;
 fn normal_at(&self, world_x:f64, world_z:f64)->Option<[f32;3]>;
}
```
CoordinateMapper: l2_to_world(L2Position)->WorldPosition, world_to_l2(WorldPosition)->L2Position (оговорить округление и overflow), world_to_local(WorldPosition,WorldOrigin)->[f32;3], local_to_world обратное. Кандидат mapping (x,z,-y)/s; не подтверждён. 100 UU/м и чанк 128м — только примеры. Канонические L2 coords сохранять; глобальные f64, локальные f32. Floating origin: один контролируемый shift в M1, обновление камеры и всех локальных root без изменения канонических координат. Проверить отрицательные координаты, границы и roundtrip.

World manifest JSON, asset index, region manifests, chunk metadata, height/weights/placements, GLB и textures. Версионировать schema/content отдельно. AssetServer custom loaders, shared handles, async HTTP, без блокирующего fs/обязательных потоков. Ошибки 404/corrupt локализовать, не падать всем клиентом.

## 4. M1.1–M1.2 — форматы и reference terrain
### L2H1 v1 — фактический fixture
131100 байт, 28 header, 256×256 LE u16, min 16336 max 38196 first 16512. Header: magic L2H1, version=1, width/height=256, flags/reserved=0, четыре f32 (-81920,147456,161.65126037597656,76). Семантика этих float неизвестна. Экспортёр v2 отвергает v1. Не конвертировать автоматически, поддержка v1 только при подтверждённой необходимости и контракте.
### L2H1 v2 — контракт экспортёра
| offset | type | field |
|---:|---|---|
|0|u32|0x3148324c|
|4|u16|version=2|
|6|u16|width|
|8|u16|height|
|10|u16|flags|
|12/16/20|f32|origin XYZ|
|24/28/32|f32|scale XYZ|
|36|i32|yaw, 65536=360°|
Body: width*height u16 LE, затем visibility если flags&1, edgeTurn если flags&2; inverted flags&4. Каждый bitmap ceil((w-1)*(h-1)/8), LSB first, index=qy*(w-1)+qx. Visibility отсутствует → true, edgeTurn отсутствует → false. 256²: 131112 bytes без bitmap, каждый 8129, максимум 147370. Экспортёр опускает all-visible и all-false edgeTurn. Декодер должен проверять magic/version, размеры >=2, checked arithmetic, длину, finite floats, лимит аллокаций; определить политику неизвестных flags/trailing bytes. Не использовать transmute. Ошибки InvalidHeader, InvalidMagic, UnsupportedVersion, InvalidDimensions, InvalidFileSize, InvalidParameters. 
```rust
struct HeightfieldHeader { version:u16,width:u16,height:u16,flags:u16,origin:[f32;3],scale:[f32;3],yaw:i32 }
struct Heightfield { header:HeightfieldHeader,samples:Vec<u16>,visibility:Option<Vec<u8>>,edge_turn:Option<Vec<u8>> }
impl Heightfield {
 fn sample(&self,x:usize,y:usize)->Option<u16> {
  let w=self.header.width as usize; let h=self.header.height as usize;
  if x>=w || y>=h {return None;} self.samples.get(y*w+x).copied()
 }
 fn height_ue(&self,x:usize,y:usize)->Option<f64> {
  Some(self.header.origin[2] as f64 + (self.sample(x,y)? as f64-32768.0)*self.header.scale[2] as f64/256.0)
 }
}
```
Добавить decode(&[u8])->Result<Heightfield,HeightfieldError>, width/height, quads_x/y, inverted, quad_index, read_bit, quad_visible/quad_edge_turned с bounds. Реальный v2 fixture обязателен. Синтетические fixtures для flags, усечённых данных, malformed header, переполнений.

Горизонтальные вершины по комментарию экспортёра: u=(i-w/2)*scaleX, v=(j-h/2)*scaleY. Кандидат yaw theta=yaw*2π/65536, X=originX+u*cos−v*sin, Y=originY+u*sin+v*cos. Знак yaw и winding проверить по исходному renderer. Z формула выше подтверждена JS. Inverted не считать автоматически flip normals. EdgeTurn меняет диагональ каждого quad; соответствие битов диагоналям подтвердить. Невидимый quad не генерирует индексы. HeightProvider использует barycentric interpolation именно исходных треугольников, не bilinear, возвращает None в отверстиях/не загруженных регионах. Не подменяет серверную geodata.

MAP_TILE_SIZE=32768, default XY step=128, 256 samples имеют 255 интервалов=32640. Не добавлять 257-ю вершину без проверки соседей. Не применять erosion, smoothing, noise или крупный displacement. Reference backend Bevy Mesh: positions/normals/UV/U32 indices; 65536 verts, 130050 triangles, 390150 indices, около 3.49 MiB на регион без дополнительных атрибутов. Сравнить с исходным renderer, включая holes, diagonal, normals, yaw, boundaries.

Offline TerrainSource: regions()->Result<Vec<RegionId>>, read_region(RegionId)->Result<SourceTerrain>; SourceTerrain {region,width,height,source_origin:[f64;3],sample_spacing:[f64;2],heights:Vec<f64>} плюс topology metadata для сохранения holes/edgeTurn. CLI inspect, terrain import, objects import, validate, report; детерминированные output/hash, проверка missing assets, seams и bounds. Адаптировать готовые данные прежде чем писать UNR extractor.

## 5. M1.3 — streaming и LOD
```rust
enum ChunkState { Unloaded, Requested, Loading, CpuReady, Spawning, Resident, Evicting, Failed }
struct StreamingSettings { load_radius:u32, unload_radius:u32, max_concurrent_loads:u32, max_chunk_spawns_per_frame:u32, max_cpu_cache_bytes:u64, max_estimated_gpu_bytes:u64, update_interval_ms:u32 }
```
Defaults 3/4 chunks, 4 concurrent, 1 spawn/frame, CPU 128MiB, estimated GPU 256MiB, interval 100ms. ChunkRegistry HashMap<ChunkId,ChunkEntry>; entry state, desired_lod,current_lod,root_entity,request_generation,last_access_frame,estimated_cpu_bytes,estimated_gpu_bytes. Generation rejects stale async results after teleport/eviction. Приоритет ближних чанков, ограничение очередей, retry policy, release handles после выгрузки. ChunkRoot → TerrainRoot, StaticMeshRoot, VegetationRoot. ECS WorldSet chain UpdateObserver → UpdateDesiredChunks → RequestAssets → PollAssets → SpawnChunks → UpdateLod → EvictChunks → Diagnostics. Тесты load/evict/reload, teleport, stale, 404, corrupt, memory stability.

Chunked LOD/quadtree: пример 128 cells, 129/65/33/17/9 vertices; не ресемплировать исходный 256². Физический размер зависит от sample spacing. Пример thresholds 150/350/700/1200m. Hysteresis, geomorph где возможно, neighbor LOD delta<=1 или stitching, shared borders, skirts только как согласованный fallback, консервативная обработка holes. TerrainSettings {enabled,lod_distances,max_lod,skirts_enabled}; TerrainChunk{id}, TerrainLod(u8), TerrainChunkRoot. HeightProvider независим от LOD. Тесты seam всех сочетаний LOD, соседних регионов, negative coords, origin shift.

### Целевая оптимизация после reference mesh
Quadtree CDLOD с offline HeightPyramid: уровни высот и min/max каждого узла для conservative bounds; хранить исходные samples отдельно, не менять канонический рельеф. Переиспользуемые GPU grids, screen-space error/distance, hysteresis, neighbor LOD constraint, shared borders и stitching; skirts как fallback после проверки отверстий. Никакого voxel editing/dirty remeshing. Mobile profile ограничивает resident chunks и upload work. Сравнить с reference на всех LOD и соседних регионах; near topology сохраняет Visibility/EdgeTurn.

## 6. M1.4 — GPU terrain
Reference mesh — эталон. GPU backend: R16Uint height texture (128KiB на 256²), reusable grid, WGSL texture_2d<u32> + textureLoad; декодировать высоту без unsigned underflow. Пример `origin_z+(f32(sample)-32768.0)*scale_z/256.0`. 3.49MiB mesh vs 128KiB raw height ≈28× только для сравниваемого представления, не total memory/FPS. Учитывать bounds с displacement, normals, EdgeTurn, Visibility, seam, Y-up. Фиксированная сетка не воспроизводит произвольную диагональ/holes сама по себе: использовать подходящую topology или reference fallback. CDLOD/geometry clipmaps — поздние кандидаты. Внешний terrain plugin только после проверки Bevy 0.19/WebGPU и fidelity; зависимость не выбрана. GPU prototype принимается по сравнению с reference и профилю, не по обещанию FPS.

## 7. M1.5 — статические модели
```rust
struct StaticMeshInstance { instance_id:u64,asset_id:AssetId,local_position:[f32;3],rotation:[f32;4],scale:[f32;3],flags:u32 }
```
GLB, shared handles, локальная позиция относительно chunk; проверить handedness, quaternion order, scale и pivot. ECS StaticWorldObject, WorldChunkOwner, StaticMeshChunkRoot,ObjectLod. Standard Bevy instancing сначала, специализированный batching по профилю. Тест оригинальных placements, unload/reload, missing dependencies. Деревья/кусты — отдельные species с mesh LOD; базовые impostors в M1.6, расширенные в M6.

## 8. M1.6 — GPU Vegetation Engine (подробно)
### 8.1 Аудит grass.rs
GrassBatch/GrassLayer: общий mesh, texture, index/vertex buffers, base и near instance buffers, Mat4 64B, до двух indexed draws на слой, VertexStepMode::Instance. write_instances/write_near_instances сериализуют Mat4 и queue.write_buffer; capacity растёт pow2. Частота вызовов неизвестна. Uniform 128B: view_proj, eye/fade, time/bend/frequency/gust, near_boost/root_dark/tint, shade. WGSL wind в локальном Z-up, корень неподвижен; distance XY, fade smoothstep, alpha cutout, depth write, reversed depth Greater, blend None, mip filtering. Нет обнаруженного compute/indirect в этом файле. Не утверждать отсутствие CPU culling в других модулях. Проверить дублирование base/near и placement pipeline.
### 8.2 Data pipeline и Bevy backend
Экспорт original Grass Layers, meshes, textures, density maps, distribution rules. Сначала сохранить authored placement или воспроизвести оригинальные правила. Species описывает mesh/material/LOD/density/fade/wind; Chunk содержит id, bounds, species batches, seed, candidate instances или masks. Сериализацию версионировать после аудита. Не создавать ECS entity на пучок; entity на chunk/batch. Render World Extract → Prepare GPU resources → Queue/compute → render pass. Использовать Bevy camera/view, depth/color formats, lighting, MSAA, device/queue. Проверить API 0.19. Z-up → Y-up только через согласованный mapper. Сохранить direct instancing backend как эталон и fallback.
### 8.3 Persistent buffers и culling
CPU выбирает активные чанки и грубо отсекает их bounds. Статические instances загружать при residency, не каждый кадр. Обновлять camera/time/wind; динамические near данные только при изменениях. Mat4 100k=6.10MiB, 500k=30.52MiB, 1M=61.04MiB. При полной перезаписи 60FPS соответственно 366MiB/s, 1.79GiB/s, 3.58GiB/s (теоретически). Компактный вариант:
```rust
#[repr(C)]
struct GrassInstance { position:[f32;3],yaw:f32,scale:[f32;3],seed:u32 }
#[repr(C)]
struct DrawIndexedIndirectArgs { index_count:u32,instance_count:u32,first_index:u32,base_vertex:i32,first_instance:u32 }
```
32B вместо 64B при сохранении transform fidelity; 16B packed только после проверки диапазонов, precision, наклонов. Восстанавливать transform в shader. 1M: 30.52MiB/15.26MiB соответственно, без output buffers. Не считать экономию памяти ускорением FPS.

GPU compute: source STORAGE, visible STORAGE|VERTEX, indirect args STORAGE|INDIRECT с COPY_DST для reset при необходимости. Для каждого view/species/LOD: reset counters → dispatch ceil(N/64) → distance/frustum/density/LOD → compact visible → indirect draw. Bounds включают ветер и размер модели. Stable hash seed, не random per frame. Отдельные output buffers или диапазоны с проверенной поддержкой first_instance. Не требовать GPU→CPU readback. Проверить limits, storage alignment, buffer sizes, порядок compute/render и browser features. 
```wgsl
// Псевдокод, не самостоятельный компилируемый shader.
@compute @workgroup_size(64)
fn cull_grass(@builtin(global_invocation_id) id: vec3<u32>) {
 let i = id.x;
 if (i >= candidate_count) { return; }
 let instance = source[i];
 if (!is_visible(instance)) { return; }
 // При capacity >= candidate_count на bucket переполнение исключено.
 let dst = atomicAdd(&args.instance_count, 1u);
 visible[dst] = instance;
}
```
При меньшей capacity требуется безопасное резервирование/отдельный finalize с clamp счётчика; одной проверки записи недостаточно для indirect count. Indirect args index_count/first_index/base_vertex и first_instance инициализировать; first_instance=0 как базовый совместимый вариант. `pass.draw_indexed_indirect(&indirect_buffer,0)` вместо CPU count. Профилировать compute против CPU chunk culling + direct, не включать автоматически если медленнее.
### 8.4 LOD и качество
| LOD | Distance m | Density | Geometry |
|---|---|---|---|
|0|0–15|100%|detailed tuft|
|1|15–35|50%|3 crossed cards|
|2|35–70|25%|2 cards|
|3|70–120|6–12%|billboard|
|4|120+|0|terrain material|
Предварительно, после подтверждения units. Geometry LOD + density LOD + fade; stable seed nested selection, hysteresis/плавные переходы, избегать popping. Distance fade сохраняется после culling. Low/Medium/High/Ultra: density 25/50/75/100%, distance 25/50/80/120m, shadows off/off/near/extended, wind simple/simple/full/full. Advanced interaction не обязательна M1. Отдельные настройки от terrain.
### 8.5 Overdraw и ветер
Alpha discard не устраняет vertex work. Depth write и no blend сохранить где подходит. Проверить aa::multisample: shader возвращает alpha=1, поэтому A2C потенциально не сглаживает texture coverage; тестировать output coverage с MSAA, не заявлять дефект без проверки. Alpha coverage preserving mipmaps, tight-fitting cards вместо пустых прямоугольников, texture compression при поддержке, сравнить GPU time (больше triangles может уменьшить fragment cost). Ветер сейчас phase из local position; улучшить phase через world root и stable seed, сохранить неподвижный корень. Например dot(root.xy,vec2(0.015,0.021)) в Z-up, адаптировать к Y-up и единицам. Tint от stable seed вместо меняющегося world vertex hash — кандидат для проверки. PBR/lighting и shadows с учётом бюджета.
### 8.6 GPU scatter оригинальных слоёв (прототип M1.6, расширение M6)
Heightmap + density/biome maps + species + chunk seed → GPU scatter → height/slope/visibility/exclusion → candidates → culling/LOD → indirect. Height sampling по исходной триангуляции, не размещать в holes/roads/water/buildings. Authored — основной режим; GPU scatter только для воспроизведения оригинальных слоёв и правил. Произвольный Hybrid/Procedural исключён из основного плана. Генерировать детерминированно при загрузке чанка, не каждый кадр без причины. Global wind field, local gusts, interaction field или позиции ближайших персонажей, transmission/subsurface, contact shadows, advanced octahedral tree impostors, Hi-Z, dynamic density по frame time, seasons — M6. Не требовать физики каждого стебля.
### 8.7 Приёмка vegetation
100k baseline и 1M candidates stress (не миллион видимых). Измерять active/visible per LOD, draws, CPU upload bytes/frame, memory, compute/render GPU time, frame percentiles; одинаковая камера, scene, resolution, quality, GPU/browser. При отсутствии timestamp queries использовать доступные измерения и указать ограничения. Проверить стабильность seed, границы чанков, отсутствие травы в holes, culling с ветром, overflow, zero instances, teleport, unload/reload, multi-view при поддержке. Теоретический пример 300k*6=1.8M triangles, 35% visible*50% density=52500 instances/315k triangles (82.5% меньше геометрии, не FPS). Сравнить direct/compute, alpha/overdraw и compact/full transforms.

## Authentic GPU-driven Vegetation — обязательный контракт
Оригинальные данные Salvation — канонический источник видов, координат, ориентации, масштаба, зон, плотности и силуэтов. Улучшать модели, текстуры, PBR, ветер, светопропускание и тени, не менять состав мира. Original/Enhanced (default) используют одинаковые placements; Experimental отключён и вне основного scope. Не использовать Poisson-disc или procedural tree generator для канонического мира. Если точные позиции травы отсутствуют, восстановить исходные слои, параметры и алгоритм распределения; детерминированная генерация только внутри исходных зон, без произвольного заполнения. Неизвестные правила — блокер, не повод подменять биомы.

Importer → Original Vegetation Database → Species Registry → shared chunk streaming → CPU coarse culling → optional GPU compute/LOD → direct/indirect rendering. SpeciesId стабилен; registry хранит original asset, enhanced LOD0/1/2, impostor, wind/material profile, pivot/scale correction. Fallback на original при отсутствии enhanced. Сохранять full quaternion/nonuniform scale при необходимости; 16–32B packing только если точность доказана. Логическая запись position[3], rotation[4], scale[3], species_id, flags (48B при обычном repr(C)); GPU layout отдельно. Stable instance IDs и исходные координаты для проверки.

GrassSurfaceMap — ссылки на исходную height texture, density/species weights, visibility/exclusion, исходные параметры распределения и seed; не дублировать высоты без необходимости. Mesh Grass использует grass.rs/GLB; GPU scatter допустим только для воспроизведения оригинального распределения. Генерация геометрии травинок не обязательна; сравнить с оригинальным силуэтом и профилировать. Height sampling по исходной триангуляции. Не заселять новые области.

TreeRenderer/ShrubRenderer/GrassRenderer используют общие буферы и streaming. Базовые tree impostors обязательны в M1.6, octahedral advanced — M6. Пример мобильного LOD: 0–15м full, 15–40 simplified, 40–80 very low, 80+ billboard; уточнить по projected size, hysteresis и визуальным тестам. Impostor из конкретного вида дерева, не универсальная картинка. Не удалять деревья density LOD; траву прореживать стабильной выборкой с сохранением зон. Original/Enhanced debug toggle, сравнение одинаковых камер, species counts/positions/transforms, silhouettes, boundaries, LOD transitions и mobile overdraw. Отсутствие исходных данных фиксировать в отчёте.

## 9. M1.7 — PBR и освещение
**Уточнение 14.12.2026:** [M1.7 Material System + Material Editor](M1.7_MATERIAL_PLAN.md) — согласованный расширенный план; [аудит](M1.7_MATERIAL_AUDIT.md). Общая библиотека графов, Legacy/Enhanced, редактирование импортированных и новых материалов без изменения исходников, overrides/instances, hot reload и M1.SEC. Старые примеры слоёв ниже иллюстративны, не заменяют канонические слои Salvation.

4 стартовых слоя grass/dirt/rock/sand; splatmap или slope fallback, albedo/normal/roughness, texture arrays, detail normals, macro variation. Не менять исходную геометрию. ExtendedMaterial<StandardMaterial,TerrainExtension> кандидат; пример bindings 100 uniform Vec4, 101/102 weightmap/sampler, 103/104 albedo array/sampler, 105/106 normal array/sampler — проверить фактический API и конфликты. Directional shadows, basic sky, fog, optional SSAO/bloom только при бюджете. Advanced water/weather/GI вне M1.

## 10. M1.8 — браузер и диагностика
Проверить native cargo fmt/check/test, wasm32-unknown-unknown, `cargo build --target wasm32-unknown-unknown --release --features webgpu`; wasm-bindgen matching lockfile, `wasm-bindgen --target web --out-dir web/pkg target/wasm32-unknown-unknown/release/l2_bevy.wasm` (имя проверить). Bootstrap navigator.gpu/requestAdapter, затем init, meaningful error/device loss, localhost/HTTPS, application/wasm MIME, CORS. Не предполагать WebGL fallback. Main: сохранить WindowPlugin fit_canvas_to_parent/prevent_default_event_handling и FreeCameraPlugin; заменить plane/cube после успешного asset loading. Debug UI FPS/frame time, L2/world/local coords, region/chunk, streaming counts, LOD/verts/tris, handles, estimated memory, vegetation counters; F1–F8 и browser buttons. 

## 10A. Mobile-First WebGPU — требования и проектные бюджеты

Один браузерный клиент Rust/Bevy/WebGPU/WASM для Android, iOS и ПК; без отдельных нативных клиентов и без обязательного WebGL fallback. Проверять реальный adapter/device, features, limits и доступность форматов, а не только user agent. При отсутствии WebGPU — понятная диагностика. Совместимость конкретных браузеров и устройств проверяется, не предполагается.

### Профили (предварительные, не результаты замеров)
| Параметр | Low | Medium | High | Ultra |
|---|---:|---:|---:|---:|
| FPS | 30 | 60 | 60 | 120 |
| Render scale | 60% | 75% | 100% | 100% |
| Дальность мира/деревьев, м | 300 | 500 | 1000 | 2000 |
| Дальность травы, м | 25 | 50 | 80 | 120 |
| Доля травы | 25% | 50% | 75% | 100% |
| Текстуры | 512–1K | 1–2K | 2K | 2–4K |
| Тени | минимальные | ближние | полные | улучшенные |
| PBR | упрощённый | упрощённый | полный | полный |
| SSAO | нет | нет | по бюджету | да |
| Объёмный туман | нет | нет | опционально | да |

Все профили сохраняют канонические виды, позиции, масштаб и силуэты деревьев; не удалять случайно деревья ради FPS. Трава — стабильная вложенная выборка оригинальных экземпляров/слоёв, без изменения границ и состава биомов. CDLOD, instancing, базовые impostors во всех профилях. Compute culling включать по измерениям; CPU chunk culling + direct instancing — полноценный fallback. KTX2 с поддерживаемым форматом или fallback, alpha coverage mipmaps, tight cards, упрощённый ветер, ограниченные тени, контроль overdraw.

### Adaptive Quality / Dynamic Resolution
Проектные модули render/{capabilities,quality,dynamic_resolution,budgets,diagnostics}. CapabilityProfile: limits/features/formats; QualitySettings: target_fps, render_scale, terrain_error, vegetation_density/range, shadow_budget, texture_tier; FrameStats: CPU/GPU (если доступно), frame percentiles, upload bytes, estimated residency. QualityManager использует скользящие измерения и hysteresis/cooldown; снижать сначала разрешение 3D, дорогие эффекты и тени, затем детализацию/дальность; не менять канонические данные. UI в полном разрешении; ограничить DPR, проверить resize/orientation. 60% линейного масштаба = 36% пикселей, не гарантия роста FPS. Избегать частого realloc render targets; ручной профиль и авто-режим. Не предполагать доступность GPU timestamps.

### Бюджеты
| Резидентные ресурсы, МиБ | Mobile Low | Mobile Medium | Desktop |
|---|---:|---:|---:|
| Текстуры | 96 | 192 | 512 |
| Геометрия | 48 | 96 | 256 |
| Terrain GPU | 32 | 64 | 128 |
| Vegetation buffers | 16 | 32 | 128 |
| Сумма | 192 | 384 | 1024 |
Это программные стартовые лимиты, не доступная VRAM; отдельно учитывать render targets, WASM heap, staging, браузер и временные буферы. Общий streaming budget имеет приоритет над прежними desktop defaults. LRU, ограничение concurrent requests, upload bytes/frame и spawn work; освобождение handles и отмена stale requests. Не грузить весь мир.

60 FPS = 16.67 ms; предварительное распределение GPU: terrain 2.5, vegetation 3, static meshes 3, characters 2.5, lighting/shadows 2, post/UI 1.5, reserve 2.17 ms. Не суммировать CPU и GPU как последовательные этапы; измерять отдельно. Для 30 FPS бюджет 33.3 ms. Резерв для будущих городов, PvP, осад и эффектов.

### Приёмка и этапы
M1.0: WebGPU smoke test Android/iOS; M1.1 capabilities; M1.2 первый регион на реальном телефоне; M1.3 memory budgets; M1.4 CDLOD; M1.5 static LOD; M1.6 authentic vegetation, basic impostors, overdraw; M1.7 mobile PBR; M1.8 adaptive quality, dynamic resolution, device loss, background/resume; M1.9 обязательная мобильная приёмка. M2 animation budgets; M4 crowd/combat; M5 touch, responsive UI, PWA/cache; M3 reconnect к серверу.
Тестировать реальные Android и iOS устройства, согласовать модели/OS/browser/GPU, resolution, quality, network и сцены (лес, открытая местность, плотная застройка, переход регионов). Цель 30 FPS на поддерживаемом бюджетном устройстве, 60 FPS на современном; 30–60 минут с контролем thermal throttling, P50/P95/P99 frame time, memory trend, device loss, загрузок и визуального качества. Проверить поворот экрана, сворачивание/возврат, слабую сеть, повторный вход. Результаты не считать подтверждёнными до тестов; критерии для конкретных устройств уточнить до приёмки.

## 11. M1.9 — критерии приёмки
Один и соседние регионы, правильные coords/placements/holes/diagonals, без cracks, корректные height queries, camera, unload/reload, origin shift, deterministic importer, vegetation fidelity и стабильность. Unit tests координаты/decoder/sample/interpolation/negative/border/IDs; integration assets/streaming/stale/404/corrupt; browser 30min stress без устойчивого роста памяти. Предварительные цели на согласованном desktop GPU/network: 1080p 60FPS, P95<=25ms, ordinary streaming CPU<=2ms, spikes<=50ms, first load<=5s. Зафиксировать hardware/browser/scene/quality/network. Не считать цели выполненными без измерений. GPU terrain/vegetation fallback допускается, если оптимизированный backend не проходит проверку.

## 12. Будущий сервер и дальнейшие этапы
M2: оригинальные character meshes, skeleton, skin weights, animations, mapping bone/clip, viewer; M3: browser WSS↔TCP gateway если существующий Login/Game server требует raw TCP, проверить протокол/шифрование/heading/object ID/instance ID, server authority, geodata; M4 gameplay; M5 UI; M6 advanced graphics (см. vegetation); M7 full world. Не проектировать протокол на догадках.

## 13. Организация работы агента
Читать AGENTS.md и этот документ полностью; остальные docs — индекс и специализированные краткие справки. Сначала аудит репозитория и первый незавершённый task. На каждый этап: план, затронутые файлы, blockers, реализация небольшим diff, tests/native/WASM, фактический результат, update TASKS/ADR. Не менять dependencies, formats, units или архитектурные контракты без согласования. ADR 023–030 фиксируют согласованные направления аутентичности и mobile-first; численные параметры предварительные. ADR 001–003 исходные требования; включение vegetation согласовано; прочие ADR 004–022 предложены, не проверены. Этот документ расширяет предыдущие краткие MD, не является дословным экспортом всей переписки. Примеры кода проектные, не компилировались.

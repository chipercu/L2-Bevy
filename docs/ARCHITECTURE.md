# Архитектура

## Граница между редактором и инструментами · ADR 195

Rust отвечает за чтение пакетов, хранение Content, изменение данных, экспорт, сервер редактора и подготовку выпуска. Общая логика живёт в крейтах предметной области. Сервер и команды используют эти крейты. Сборка, сервер и автоматические проверки работают без Node.js.

В браузере остаются интерфейс редактора, загрузка WASM, клиентские хранилища, обработчики взаимодействия и диагностика WebGPU. Для операций над файлами проекта интерфейс вызывает HTTP API редактора. Браузерный код может проверять ввод и строить предварительный просмотр. Сервер самостоятельно проверяет данные перед записью. Возможная замена интерфейса на React обсуждается отдельно.

Offline UNR exporter → версионированные HTTP assets → AssetServer → World/Region/Chunk → streaming → terrain/static meshes/vegetation → Bevy PBR/WebGPU. Исходные данные независимы от render backend. Начать с существующего single crate; workspace l2-world (без Bevy), l2-runtime, l2-importer, apps/world-viewer — возможный следующий шаг.

Модули src/world, terrain, streaming, static_mesh, vegetation, viewer. Плагины L2AssetsPlugin, L2WorldPlugin, L2StreamingPlugin, L2TerrainPlugin, L2StaticMeshPlugin, L2VegetationPlugin, L2RenderPlugin, L2DebugPlugin. Общие чанки и бюджеты памяти.

Интерфейсы (проектные): L2Position {x,y,z:i32}; WorldPosition {x,y,z:f64}; WorldOrigin {position:WorldPosition}; CoordinateConfig {units_per_meter:f64, source_origin:[f64;3], axis_matrix:[[f64;3];3]}; CoordinateMapper: l2_to_world, world_to_l2, world_to_local -> [f32;3], local_to_world. Кандидат mapping (x,z,-y)/s не подтверждён. Floating origin: локальные f32, глобальные f64, один контролируемый shift в M1.

RegionId {x,y:i32}; ChunkId {region:RegionId,x,y:i32}; AssetId(u64). WorldManifest {schema_version:u32,content_version:String,world_id:String,coordinate_system:CoordinateMetadata,chunk_size_meters:f32,regions:Vec<RegionRef>}; RegionRef: id, manifest_path, bounds; WorldBounds min/max [f64;3]. AssetRecord: id,path,kind,content_hash,dependencies. JSON manifests + binary heightfield + GLB.

Streaming states: Unloaded, Requested, Loading, CpuReady, Spawning, Resident, Evicting, Failed. ChunkRegistry: state, desired/current LOD, root entity, request generation, last access, estimated CPU/GPU bytes. Generation rejects stale requests. UpdateObserver → UpdateDesiredChunks → RequestAssets → PollAssets → SpawnChunks → UpdateLod → EvictChunks → Diagnostics. Provisional defaults: load/unload radius 3/4 chunks, 4 concurrent loads, 1 spawn/frame, CPU 128 MiB, GPU estimate 256 MiB, interval 100ms. No blocking filesystem or mandatory threads in browser.

Future network: WSS↔TCP gateway if required by existing server; server authoritative; confirm protocol, heading, object/instance IDs and geodata. Not M1.

## Mobile-first / authentic world
L2RenderPlugin: capabilities, QualityManager, dynamic resolution, resource budgets. Общие streaming budgets для terrain/static/vegetation. Original Vegetation Database и Species Registry независимы от render quality; CPU chunk culling/direct fallback и optional GPU compute/indirect. Quadtree + offline HeightPyramid (min/max bounds и уровни высот) после reference mesh; CDLOD с проверкой исходных holes/diagonals/seams, skirts fallback. Не требуется voxel editing/dirty remeshing. См. MOBILE_RENDERING.md.

## Ресурсы клиента и редактора

[Импорт из оригинального клиента и сборка из Content](STORAGE.md) · ADR 137.

Локальный клиент и релиз загружают одинаковые готовые ресурсы. В редакторе можно дополнительно открыть исходники и сравнить их с результатом сборки. Проверка игровой сцены должна использовать результат сборки. Редактор читает локальные файлы через сервер проекта. В релизе нет API редактора и доступа к папкам исходных клиентов. Браузер получает манифест и данные по HTTP и использует OPFS по правилам установки и обновления.

| Где находятся данные | Содержание и срок хранения |
|---|---|
| Внешние каталоги из настроек | Исходные клиенты только для чтения. Для повторной работы с импортированными ресурсами в целевой схеме они больше не нужны |
| `content/` | Рабочие ресурсы редактора, свойства, история версий и авторские изменения. Нужна резервная копия |
| `.local/editor-settings.ini`, `.local/editor-tools/` | Настройки и локальное состояние рабочего места |
| `.local/backups/` | Резервные копии миграций. Не удалять при очистке кэша |
| `temp/` | Промежуточные файлы текущего импорта. Очистка при завершении |
| `assets/` | Подготовленные игровые ресурсы. Компилятор обновляет изменившиеся ресурсы и их зависимости |
| `target/release-web/`, `target/release-preview/` | Результат публикации и локальная проверка релиза. Физические имена файлов определяются хешами |

`content/`, `.local/` и `data/` исключены из Git. Для восстановления ресурсов активной версии передайте Content отдельно от кода. Настройки импортёра зависят от машины. Архивы, отчёты и резервные копии сохраняйте отдельно.

### Целевая раскладка

```text
content/ и assets/
├── world/
│   ├── world.json
│   └── regions/<x>_<y>/
│       ├── region.json
│       ├── terrain/       высоты, описание слоёв, маски, чанки и LOD
│       ├── bsp/           поверхности и зоны, геометрия и коллизии по ячейкам
│       ├── placements/    модели, растительность, свет, звуки и эффекты
│       └── environment/   вода и окружение
├── meshes/
├── textures/
├── materials/
├── skeletons/
├── animations/
├── sounds/
├── effects/
└── prefabs/
```

Дерево показывает логическую группировку. Форматы и состав двух директорий различаются. Например, в `content` для BSP хранятся редактируемые полигоны и правки. В `assets` для BSP нужны индекс, зоны и готовые чанки. В корне игровых данных предусмотрены манифест и общий реестр, в `assets/shaders/` находятся игровые шейдеры. Отдельные файлы регионов ссылаются на общую библиотеку через `AssetId`. Каждая модель, текстура и общий материал хранятся один раз для выбранного профиля сборки.

- **Terrain**. Хранить исходные высоты L2H1 и параметры геометрии. У региона свои маски и привязки слоёв к материалам, включая UV. Общие текстуры компонуются для GPU при сборке. Согласовать границы чанков и LOD без изменения исходного рельефа.
- **BSP**. Сохранять вершины, полигоны, UV, привязки материалов, зоны, коллизии и авторские правки отдельно от базового импорта. При изменении поверхности пересобирать затронутые ячейки, включая соседние при пересечении границы.
- **Модели и материалы**. Сохранять слоты секций и входы графа. Переопределения экземпляра хранить отдельно от материала модели. Отличать логический ID от ревизии файла по SHA-256, см. ADR 086. При переносе ассета в другую папку редактора сохранять исходный ключ импорта. Изменение самого пути объекта в исходном пакете требует явного сопоставления.
- **Форматы**. Рабочие GLB, DDS, PNG, JSON и исходное аудио допустимы в редакторе. Для клиента планируются KTX2 с mip-уровнями, готовые дескрипторы материалов, меши и анимации, сжатое аудио. Конкретные форматы мешей, анимаций, звука и профили BC, ASTC, ETC2 требуют проверки на целевых устройствах. Упаковка L2PACK остаётся отдельным транспортным слоем, см. [L2PACK](L2PACK.md).

### Переходное состояние V250

| Компонент | Что используется сейчас |
|---|---|
| Terrain | [Данные каждого региона](TERRAIN_ENGINE.md#региональные-ресурсы-v241) лежат в `world/regions/<region>/terrain/`. Назначения слоёв и UV загружаются из `layers.l2t`. Массив `textures/terrain/diffuse.ktx2` общий. Стартовая сцена пока рассчитана на пару соседних регионов |
| BSP | У региона `17_22` база хранится в `content/Maps/17_22/BSP/base/`, диагностика в `target/diagnostics/bsp/17_22/chunks/`. Игровой пакет [scene.l2b](DATA_FORMATS.md#l2bsp001) содержит ячейки, топологию коллизий, зоны и текстуры. Для подготовки материалов нужен источник в настройках редактора. На сопоставленных гранях редактор использует привязки Model400, а на остальных применяет перенос кисти. Оба режима используют KTX2 и Repeat. [Сохранения и восстановление](EDITOR.md#локальный-проект) |
| Static Mesh | Именованные модели доступны в `content/StaticMeshes/`. Рабочие GLB версий лежат в `content/.registry/meshes/`, указатель версий в `content/.registry/registry.json`. Сцена редактора читает [L2M1](DATA_FORMATS.md#l2m1) из `assets/meshes/` по соответствующему индексу в `assets/registry/`. Материалы импортируются для [выбранной модели](STATIC_MESH_IMPORT.md#материалы-модели-v244) или [всей локальной библиотеки](STATIC_MESH_IMPORT.md#пакетный-импорт-v245). В сцене используются KTX2, описание маски прозрачности и ограниченные [профили просмотра шейдеров](STATIC_MESH_IMPORT.md#просмотр-материалов-v250). [Поворот и масштаб](STATIC_MESH_IMPORT.md#поворот-и-масштаб-v246) применяются в Rust к каждому экземпляру. В [групповом просмотре](STATIC_MESH_IMPORT.md#соседние-модели-v247) экземпляры одной модели с одинаковым порядком обхода треугольников используют общие меши и материалы. [Окружение редактора](STATIC_MESH_IMPORT.md#окружение-в-редакторе-v249) автоматически загружается по чанкам из локального манифеста. Оно исключено из сборки game-client |
| Релиз | Правила `runtime` в [l2-build](../crates/l2-build/src/main.rs) ограничивают состав манифеста. Добавлять новые типы одновременно с загрузчиком и тестом. При наличии `world/regions/17_22/bsp/scene.l2b` манифест включает его в `starter-world`, а `shaders/bsp_split.wgsl` в `core`. Статические меши из размещений включаются только в локальный просмотр релиза |

Старые проекты могут хранить исходники, версии BSP и архивы в `data/`. Обычная сборка подготовленной библиотеки обходится без них. Автоматическое удаление старых данных не выполняется.

## Граф материалов в локальном редакторе · V251

`crates/l2-ue2/src/registry.rs` связывает объекты для моделей и для явных корней BSP. `crates/l2-ue2/src/material_ir.rs` проверяет зависимости, `crates/l2-ue2/src/texture/swatch.rs` рассчитывает диагностические образцы по запросу. Для BSP граф существует в памяти локального сервера, для моделей сохраняется в снимке библиотеки. В обоих случаях используется `web/material-graph.mjs`. Включение материала в сцену требует поддерживаемого профиля поверхности. См. ADR 098 и [охват классов](MATERIAL_TYPES_V251.md).

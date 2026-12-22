# Terrain Engine

Reference backend first: exact source vertices, original visible quads and EdgeTurn at LOD0, normals, UV, Bevy Mesh. HeightProvider height_at/normal_at(world_x,z:f64) -> Option; triangle interpolation, independent of render LOD, missing data None. No erosion/noise/smoothing. Not equivalent to server geodata.

Modules terrain/{format,decoder,asset,loader,plugin}, geometry/{vertices,indices,normals,sampling,transform}, backend/bevy_mesh, lod/{selection,stitching}. AssetServer custom loader; chunk roots own terrain/static mesh children. Offline importer TerrainSource regions/read_region; SourceTerrain region,width,height,source_origin,sample_spacing,heights; CLI inspect/import/validate/report; deterministic output.

Chunked LOD/quadtree first, optional CDLOD/clipmaps later. Example 129/65/33/17/9 vertices per axis for a prepared 128-cell chunk; do not resize 256² source or fabricate missing border. Provisional distances 150/350/700/1200m; hysteresis, neighbor LOD delta <=1 or stitching, no cracks; preserve holes conservatively. GPU backend R16Uint height texture + reusable grid + WGSL textureLoad, exact topology near camera or reference fallback. Verify GPU bounds/culling, normals, visibility, seams. Third-party plugin only if compatible with Bevy/WebGPU and source geometry; no dependency selected.

PBR 4 initial layers grass/dirt/rock/sand; splatmap or slope, albedo/normal/roughness, texture arrays, detail and macro variation, fog, sky, directional shadows. ExtendedMaterial candidate, verify actual Bevy APIs. Advanced water, erosion and major displacement deferred.

## Целевая оптимизация после reference mesh
Quadtree CDLOD с offline HeightPyramid: уровни высот и min/max каждого узла для conservative bounds; хранить исходные samples отдельно, не менять канонический рельеф. Переиспользуемые GPU grids, screen-space error/distance, hysteresis, neighbor LOD constraint, shared borders и stitching; skirts как fallback после проверки отверстий. Никакого voxel editing/dirty remeshing. Mobile profile ограничивает resident chunks и upload work. Сравнить с reference на всех LOD и соседних регионах; near topology сохраняет Visibility/EdgeTurn.

## Региональные ресурсы V241

В `assets/world/regions/<регион>/terrain/` находятся `height.bin` (L2H1), `layers.l2t` (L2T1), `weights.ktx2` и генерируемая папка `chunks/`. На регион приходятся две маски RGBA 1024×1024 с 11 уровнями. В `assets/textures/terrain/diffuse.ktx2` лежит массив из девяти общих текстур 256×256 с девятью уровнями. Число активных слоёв у 17_22 равно восьми, у 17_23 — шести.

- Обычный запуск использует готовые материалы из Git. Для подготовки чанков выберите **Импорт → Собрать чанки рельефа** или выполните `powershell -File scripts/prepare-chunks.ps1`. После перехода со старого каталога нужно один раз пересобрать чанки для стриминга. По умолчанию геометрия строится по высотам. При стриминге доступны четыре LOD и резервное построение из высот.
- Для повторного экспорта материалов из локальных данных выполните `.local/editor-tools/asset-index.exe --build-terrain`. Рабочие текстуры берутся из Content. Для дополнительной проверки укажите каталог с `source/Maps`. Первый необязательный аргумент указывает корень данных, второй — корень выходных ресурсов (по умолчанию `assets/`). Компилятор сверяет исходные матрицы и порядок слоёв с `scripts/terrain-reference.json`. После изменения привязок пересоберите все пять файлов одним запуском.
- При публикации высоты, маски и описания слоёв входят в стартовый мир. Общий массив текстур входит в обязательный пакет core. Индексы и чанки относятся к необязательному пакету streaming-content.

При переносе проверены 128 вариантов L2C1 и все уровни масок после распаковки. Байты высот и общего массива diffuse сохранились. На ПК сборки центральный участок 400×280 пикселей контрольной сцены совпал в Chrome до и после переноса. В отдельном профиле Chrome проверены установка через OPFS и запуск релиза без редактора. В проверенном манифесте 9 обязательных ресурсов и 130 ресурсов стриминга, включая два индекса. Проверки на телефонах остаются открытыми.

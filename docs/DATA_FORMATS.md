# Форматы

Источники аудита: height-bin.mjs, height.bin, Cargo.toml, grass.rs, main.rs. Вложенный height.bin — L2H1 v1, 131100 bytes, 256×256, header 28 bytes, 65536 LE u16, min 16336 max 38196 first 16512. Четыре f32: -81920,147456,161.65126037597656,76; семантика v1 не подтверждена. Не конвертировать автоматически.

L2H1 v2 (проверен на тестовых регионах 17_22 и 17_23): LE header 40 bytes. offsets: 0 magic u32 0x3148324c; 4 version u16=2; 6 width u16; 8 height u16; 10 flags u16; 12/16/20 origin XYZ f32; 24/28/32 scale XYZ f32; 36 yaw i32 (65536=360°). Body width*height u16 row-major; optional visibility then edgeTurn, each ceil((w-1)*(h-1)/8) bytes. flags 1 visibility, 2 edgeTurn, 4 inverted. Bit index qy*(w-1)+qx, LSB first. Missing visibility=all visible, missing edgeTurn=all false. For 256²: 131112–147370 bytes. Decoder validate magic/version/dimensions/finite parameters/checked lengths/flags; policy for trailing bytes and unknown flags to document. No transmute.

Z=originZ+(sample-32768)*scaleZ/256. Horizontal local u=(i-w/2)*scaleX, v=(j-h/2)*scaleY per exporter comment; yaw sign, exact EdgeTurn diagonal, Inverted and boundary rules require renderer verification. MAP_TILE_SIZE=32768, default XY step=128; 255 intervals span 32640, not 32768.

Rust HeightfieldHeader: version,width,height,flags u16; origin,scale [f32;3]; yaw i32. Heightfield: header,samples Vec<u16>,visibility/edge_turn Option<Vec<u8>>. API sample, height_ue, quad_visible, quad_edge_turned -> Option.

StaticMeshInstance: instance_id:u64, asset_id:AssetId, local_position:[f32;3], rotation:[f32;4], scale:[f32;3], flags:u32. GLB assets shared by handles; placement relative to chunk. Manifest schema and vegetation serialization remain to be finalized.

## Experimental prepared mesh transport L2C1
12-byte header: ASCII L2C1, LE u32 vertex count, LE u32 index count. Interleaved position3/normal3/UV2 f32 LE, followed by u32 LE triangle indices. Maximum 4225 vertices and 24576 indices; exact length, finite attributes, valid indices. Derived cache only, not canonical height data. Identity, content version, bounds and geometry options must be bound by the future manifest before runtime use.

## L2T1

Двоичный файл `world/regions/<x>_<y>/terrain/layers.l2t` использует little-endian. Заголовок занимает 20 байт.

| Смещение | Тип | Назначение |
|---|---|---|
| 0 | 4 байта | ASCII `L2T1` |
| 4, 8 | i32 × 2 | Координаты региона |
| 12 | u32 | Глубина массива diffuse |
| 16 | u32 | Количество слоёв от 1 до 8 |

Далее на каждый слой приходится 20 байт. Сначала идёт индекс среза diffuse типа u32, затем четыре f32 в порядке масштаб U, масштаб V, смещение U, смещение V. Для номера слоя i с нуля берётся срез масок floor(i / 4), канал RGBA по остатку i % 4. Компилятор отклоняет матрицы с ненулевыми коэффициентами Y для U, X для V или Z для любой из этих координат. Проверяются длина файла, диапазон срезов и конечность всех чисел.

Индекс `terrain/chunks/manifest.json` схемы 4 содержит пути относительно собственного каталога. Он перечисляет 64 варианта одного региона и отпечатки обеих карт высот, так как нормали у шва зависят от соседа. Формат L2C1 не менялся.

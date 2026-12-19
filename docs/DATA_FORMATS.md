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

## L2BSP001

`assets/world/regions/17_22/bsp/scene.l2b` хранит проверенную редакторскую базу региона 17_22 с применёнными правками. Все числа little-endian. Заголовок из восьми байт ASCII `L2BSP001`, затем три секции. Каждая секция начинается с длины полезных данных в байтах (u32).

1. Заголовок BSPIDX01 с числом вершин и треугольников твёрдой геометрии, за ним только индексы (три u32 на треугольник).
2. BSPED228 с общей таблицей позиций f64 и записями треугольников по ячейкам. Запись из 56 байт содержит ID, знаковую ссылку материала, флаги, стиль, три индекса, три пары UV f32 и пару координат ячейки i16. Стиль 0 исключается из отрисовки. При проверке топологии учитывается ID треугольника независимо от порядка ячеек. Первые 4 818 позиций задают 9 540 треугольников коллизии. Открытые поверхности коллизий не добавляют.
3. Исходное дерево зон BZP1 с проверкой версии Model400.

После секций идёт количество текстур u32. У каждой текстуры записаны ссылка материала i32 и секция KTX2 с префиксом длины u32. Профиль 2D RGBA8 sRGB, Zstd, уровни вплоть до 1×1. В пакет включаются только материалы стилей 4 и 6, каждая ссылка один раз. Неизвестные ссылки, дубликаты, пропуски и лишние байты отклоняются. SHA-256 пакета хранится в манифесте сохранённой версии и в манифесте релиза.

## L2M1

Промежуточный профиль геометрии Static Mesh. Файл содержит одну модель в локальных метрах без преобразования экземпляра. Все числа little-endian.

- Заголовок в 48 байт состоит из ASCII `L2M1`, AssetId u64, числа вершин, числа индексов и числа слотов (три u32), нижней и верхней границ XYZ (шесть f32).
- На каждый слот отведено 24 байта. Четыре u32 задают номер слота, первый индекс, число индексов и наличие ссылки на зависимость (0 или 1). Далее идёт AssetId u64. Слот с нулевым числом индексов сохраняется. Ссылка на материал может быть и у пустой секции.
- Далее идут массивы позиций XYZ f32, нормалей XYZ f32, UV f32 и индексов u16. Последний массив выровнен до четырёх байт. Непустые секции покрывают индексы без разрывов в порядке слотов. Конверсия осей и единиц уже выполнена при импорте в GLB.

В игровом индексе поле `dependencies` содержит уникальные идентификаторы. Ссылки и их порядок по секциям передаются непосредственно в L2M1. Статусы отсутствующих ссылок и исходные номера объектов доступны в снимке редактора.

### Текстуры и материал маски

Секция L2M1 сохраняет исходный AssetId цели. Прямая ссылка на непрозрачную текстуру ведёт к KTX2 RGBA8 sRGB с Zstd. Для материала маски запись игрового индекса ведёт к JSON схемы 1. Поля `type: "mask"`, `texture` (AssetId), `alphaRef` (целое 0–255) и `doubleSided: true` описывают проверенный шейдер с одной текстурой Diffuse и Opacity.

Рабочий файл RGBA содержит плотно упакованные массивы исходных уровней без заголовков, начиная с самого крупного. Размер следующей стороны равен половине предыдущей с округлением вниз, минимум один пиксель. Снимок хранит начальную ширину и высоту, число уровней, исходный формат и SHA-256. Игровой KTX2 содержит полную цепочку до 1×1.

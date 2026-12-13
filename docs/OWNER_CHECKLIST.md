# M1.3 · Проверки владельца

Ветка `dev`, исходная точка [aa1950f](https://github.com/chipercu/L2-Bevy/commit/aa1950f5980ca36e75965501c5b5799b134bd247). Галочки ставит владелец после проверки конкретной ревизии. Для воспроизведения записать SHA, браузер, GPU, DPR, размер canvas и профиль. Мобильная приёмка отложена.

## Scene Viewport

- [ ] Запустить L2 - Test, затем L2 - Run Client с пересборкой. В центре видна вся сцена без растяжения. В DevTools сверить физические размеры #scene-canvas с CSS × DPR.
- [ ] Потянуть все три границы, свернуть панели, обновить страницу, проверить Reset layout. Повторить с другим масштабом браузера.
- [ ] F2 разворачивает сцену и восстанавливает раскладку. Проверить RMB/WASD и прокрутку Inspector, исключить движение камеры при работе с панелями.
- [ ] Проверить B/N, Stop, экспорт JSON и прерывание прогона при смене разрешения.

Автопроверка в Chromium с заглушкой загрузчика WASM прошла для DOM, разделителей, F2, сохранения размеров и очереди команд. Рендеринг и физический размер буфера требуют отдельной проверки. Иерархия и Content Browser пока статические.

[Scene Viewport · fda2ec9](https://github.com/chipercu/L2-Bevy/commit/fda2ec9c8165f2bb40ba62f8263b0299a8467fad)

## Chunk Residency

- [ ] Сравнить стартовый ракурс и края обоих регионов при F3/F5/F6 с исходной версией. Особое внимание последним полосам по 63 клетки.
- [ ] F10, полёт далеко за границы мира и обратно. Проверить исчезновение и повторную загрузку мешей, отсутствие дубликатов, сохранение Ground и отсутствие дрожания на границе радиуса.

Прямой запуск тестов библиотеки Rust прошёл на двух исходных height.bin. Сравнение LOD0 охватывает индексы всех видимых треугольников, координаты, нормали и UV. Это проверка соответствия текущему reference. Семантика EdgeTurn в оригинальном движке остаётся открытой.

[Окна и политика резидентности · fba69fc](https://github.com/chipercu/L2-Bevy/commit/fba69fc9c2e966dfd47607cb4fbcee3e209be27a)

## Асинхронная подготовка мешей

- [ ] Сразу после загрузки переключить F10 и быстро перемещаться между регионами. Повторить F4/F5/F7 во время подготовки. Проверить возврат к исходной геометрии и отсутствие запоздавших мешей.
- [ ] Зафиксировать поведение на слабом CPU, в том числе первый запуск и смену диагностических флагов. При старте и F4/F5/F7 есть синхронное построение общих нормалей.
- [ ] Проверить B и N с F10 в обоих состояниях. Сбор замеров должен начинаться после стабилизации набора чанков.

Оба региональных height.bin загружаются целиком. В этом варианте асинхронна подготовка отдельных мешей. В WASM задачи используют основной поток, стартует до одной за кадр. До 4 задач с учётом готовых результатов, до 1 вставки и 256 КиБ данных меша за кадр, до 4 обычных выгрузок. Диагностическая пересборка сбрасывает весь набор. Лимиты не являются замером реальных операций GPU.

[Асинхронный runtime · 00d3302](https://github.com/chipercu/L2-Bevy/commit/00d33027332d2d9bf191f7440840e2a4827dcf9b)

## Streaming Inspector

- [ ] Выбрать Streaming, щёлкнуть ячейку, проверить ID, поколение, целевой и текущий LOD, треугольники и KiB. После полёта за пределы радиуса и возврата поколение должно измениться.
- [ ] Сверить Resident с картой при Stable. При F10 за пределами мира дождаться 0 мешей и 0 КиБ. Очередь должна опустеть. Повторить 20 раз, записать тренд памяти браузера.
- [ ] Сопоставить наблюдения с профилем GPU. Счётчики относятся к мешам рельефа. Общие текстуры, стык, исходные поля, нормали, временные буферы и накладные расходы драйвера учитываются отдельно. Last frame — выборка одного кадра с частотой HUD.

[Streaming Inspector · 96733e7](https://github.com/chipercu/L2-Bevy/commit/96733e72671019e77898b220a0ae57fe1161db5b)

## Quadtree и LOD

- [ ] Сначала выключить F10 и Auto LOD. Сравнить B/N с LOD0, затем включить L и повторить. Для сравнения сохранить одинаковый размер сцены, параметры материала и положение камеры.
- [ ] Проверить переходы вокруг 100/200/300 м от XZ-границы чанка, запас 12 м. Ground в одной точке должен совпадать при переключении L. Оценить скачки силуэта и освещения.
- [ ] Проверить отверстия при F5, стык при F7, последнюю строку/колонку и косой ракурс. При F4 существующая реконструкция стыка отключается. Смена LOD идёт без геоморфинга.

`cargo test --locked --test terrain_lod -- --nocapture` сравнивает периметр каждого уровня с LOD0, ориентацию и парность рёбер. На обоих регионах суммарно, без полосы между ними, при принудительном выборе одного уровня с сохранением LOD0 для отверстий получено следующее.

| Уровень | Треугольники | Байты атрибутов и U32-индексов |
|---|---:|---:|
| 0 | 255320 | 7357024 |
| 1 | 94656 | 2858432 |
| 2 | 50776 | 1629792 |
| 3 | 39128 | 1303648 |

Это подсчёт геометрии, он не измеряет FPS или VRAM.

[Quadtree и LOD · 96755a3](https://github.com/chipercu/L2-Bevy/commit/96755a31db54c149efef1f5c288d5405f69fe2e5)

## Стыковка и повторная загрузка

- [ ] При F10 перемещаться поперёк границы 17_22 / 17_23 и вдоль неё. Полоса должна появляться только в столбцах с двумя резидентными соседями. Не должно оставаться висящих фрагментов после выгрузки.
- [ ] Проверить разные комбинации LOD сверху и на уровне земли. Сравнить освещение вдоль границ, отверстия, видимость при F4/F5/F7. Поворот и произвольная топология регионов пока за пределами этого алгоритма стыка.

Автотест Bevy без окна прошёл отмену при скачке камеры, две загрузки и выгрузки, смену уровня с сохранением Entity и проверку наличия обоих соседей. Тест полосы проверяет атрибуты каждой вершины по исходным индексам с обоими значениями show_hidden.

[Привязка стыка и границы мешей · daeef57](https://github.com/chipercu/L2-Bevy/commit/daeef57036be4575a9eda176b8ccfa13c7ca8d36)

## M1.4 · эксперимент GPU height

- [ ] Выключить L, F10 и yaw. Снять одинаковые кадры до G, после G и снова после G. Проверить вершины на стыках, силуэты, отверстия, F3/F5/F7/F9, затем повторить с L и F10.
- [ ] Включить G, затем F4. Должно появиться GPU paused · yaw. Вернуть ориентацию и проверить восстановление GPU. При проблемах вернуться к CPU клавишей G.
- [ ] Сравнить B/N после прогрева с одинаковой камерой и разрешением. Приложить консоль, профиль, видеокарту и высоты контрольных точек.

G меняет источник высоты вершины на textureLoad из R16Uint. Топология, нормали и стык остаются эталонными на LOD0, дальние уровни используют CPU LOD. Текущий прототип сохраняет полные CPU-меши и добавляет 2 × 128 КиБ сырых высот для двух регионов. Переиспользуемые сетки и GPU CDLOD ещё не реализованы.

## Приёмка владельцем — 2026-12-13
Владелец сообщил: «прошелся по чек листу , все работает». Текущие desktop-функции M1.3 и эксперимент GPU height прошли пользовательскую проверку по его сообщению. Точная проверенная ревизия, подробные логи и численные результаты не предоставлены. Мобильная приёмка, независимый HTTP-стриминг, универсальная топология стыков и полноценный GPU CDLOD остаются открытыми.

## M1.3 · Prepared chunk transport foundation
- [ ] Run L2 - Test; new chunk_asset roundtrip/corruption test must pass for both reference regions.
Codec only: no HTTP requests or runtime switch yet. [Codec · b15b791](https://github.com/chipercu/L2-Bevy/commit/b15b79144c8c1b082189966141f9d062d48d99ed). Local compilation not executed by this agent.

## Editor polish / ordered blend default
- [ ] Restart client: Ordered blend active by default, O toggles both ways, GPU mode matches CPU.
- [ ] Performance graph sharp at browser zoom and after resizing dock; frame time guides 16.7/33.3 ms; benchmark/export still work.
- [ ] Inspector two-column controls and compact header usable at narrow panel widths.
Commits 9fc26e9, 97b38ca, 09e0045. Ordered is owner visual preference, not verified original engine semantics. Graph remains periodic frame samples, not full per-frame telemetry. Browser and Rust checks pending.

## M1.3 · Offline prepared chunks and loader
- [ ] Run `cargo run --locked --example prepare_chunks` from repository root; inspect assets/world/prepared-v1/manifest.json and generated L2C1 files.
- [ ] Run L2 - Test and verify existing viewer startup.
Exporter fe15cce; loader registration 0030d14. Exporter is limited to two reference regions, LOD0, yaw off, hidden off, stitch on. Files are derived and not yet generated by agent. Loader is registered but not requested by residency. Manifest lacks source content hashes; validate before switching runtime. No compilation or HTTP test performed here.

## M1.3 · Prepared asset residency pilot
- [ ] Generate prepared files with `cargo run --locked --example prepare_chunks`, run L2 - Test and client.
- [ ] Enable F10 streaming, disable auto LOD (L), keep seams on, yaw and hidden quads off. Inspect HTTP OK counters and browser Network .l2c requests.
- [ ] Temporarily rename generated prepared-v1 directory, reload, verify CPU fallback and no missing terrain. Restore directory afterwards.
- [ ] Fly away during requests, return and check no stale chunks; test LOD toggles and GPU mode.
Commits 3225e44, b3da285. Pilot verifies every downloaded mesh against CPU-generated canonical mesh; not a performance optimization yet. Missing assets may produce browser 404s; timeout uses Bevy elapsed time. Dropping handles does not guarantee transport cancellation. Counters track decoded payloads, not actual network transfer. Source heightfields remain resident. Compilation/browser checks pending.

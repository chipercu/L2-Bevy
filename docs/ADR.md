# ADR register

Accepted project direction: 001 WebGPU/WASM first; 002 existing L2 server; 003 original terrain geometry. User requested inclusion of GPU vegetation in plan. Other entries are proposed design decisions, not tested or individually approved.

004 GLB static assets; 005 offline pipeline; 006 independent world format; 007 chunk streaming; 008 floating origin; 009 terrain backend adapter; 010 future WSS gateway if needed; 011 canonical L2 coords; 012 workspace later, single crate initially; 013 vegetation subsystem; 014 reuse grass.rs; 015 no entity per tuft; 016 shared streaming; 017 compute culling/indirect with fallback; 018 geometry+density LOD; 019 deterministic scatter; 020 persistent instance buffers; 021 authored+procedural vegetation; 022 independent quality settings. L2H1 v2 preferred over v1 pending real fixture and semantics. Reference mesh before GPU optimization.

## Decoder validation policy (provisional)
L2H1 v2 only; reject unknown flags and trailing bytes, cap encoded region at 64 MiB, use checked arithmetic before allocation. Preserve raw Inverted and EdgeTurn semantics without guessing geometry. Synthetic fixtures generated with supplied JS exporter. Integration tests also exercise both real reference regions.

## ADR 023–030 — согласованные направления, реализация ожидается
023 Original World Visual Fidelity: исходные виды/placements/слои канонические; заменяет произвольный authored+procedural подход ADR-021.
024 Mobile-First WebGPU: Android/iOS/desktop обязательные цели.
025 Adaptive Rendering Quality: capability + profiling, direct fallback.
026 Dynamic Resolution Scaling: 3D отдельно от UI.
027 Explicit Resource Budgets: общие лимиты CPU/GPU/streaming.
028 Authentic Vegetation LOD: базовые impostors M1.6, без случайного удаления деревьев.
029 Single Cross-Platform Client: единая кодовая база, без обязательного WebGL backend.
030 Mandatory Mobile Performance Testing: реальные устройства с первого региона и M1.9.
Численные бюджеты, модели устройств и конкретные API предварительные; тестов нет.

## M1.2.5 — материал reference terrain

В рамках ADR 023–025 для двух тестовых регионов используем массивы KTX2 RGBA8 с Zstandard. Diffuse проходит sRGB-декодирование на GPU, маски содержат линейные коэффициенты. Оба профиля сохраняют все слои. Полоса стыка интерполирует два материала только между исходными граничными рядами. Нормализация M1.2.4 остаётся базовой формулой до сверки с Salvation. Переключатель O включает экспериментальное послойное наложение. Выбор формата для стриминга мира остаётся задачей последующих этапов.

## ADR 031 — UE to Bevy orientation (M1.2.6)
Canonical UE XYZ remains unchanged. Local Bevy meters use (X,Z,Y) relative to origin, determinant -1. Legacy ground.rs preserves UE axes and camera.rs uses LH view with a test that +UE.X appears left when looking along +UE.Y. Reverse triangle winding and update inverse mapping, UV, seam and cameras together. Visual acceptance pending. EdgeTurn differs between legacy ground.rs and current reference; investigate separately, no diagonal changes in this patch.

## ADR 032 — Scene Viewport
Keep one Bevy canvas throughout layout changes. CSS gives the scene its own grid cell and winit handles resolution. Panel preferences remain browser-local and independent of world assets.

## ADR 033 — Residency of terrain meshes
Keep immutable query sources and unified normals for the two reference regions. Build render meshes by source window through Bevy tasks. Cancel obsolete jobs by dropping tasks, gate results by generation and release mesh handles on despawn. F10 selects the working set using XZ distance to bounds, 300/380 m. Default requests all windows for comparisons. Budget estimates cover vertex and index payloads only.

## ADR 034 — Conservative CPU LOD
Use a region quadtree for XZ range search with full-resolution min/max bounds. L selects distance LOD with hysteresis. Keep chunks containing hidden cells at reference detail. Coarse blocks preserve each outer source edge using boundary fans so all four levels share a perimeter even during asynchronous swaps. Keep shared normals and query geometry independent of LOD. Thresholds are provisional. Screen-space error, morphing and GPU CDLOD remain open.

## ADR 035 — Isolated R16Uint vertex experiment
Use G to opt into a separate material on terrain chunks. Preserve the reference material, fragment shader, CPU topology, bounds, normals, UVs and seam renderer. Yaw diagnostics force the original material. Release experimental handles on disable. First compare fidelity before changing vertex layout or reusing grids. No claim of memory or speed improvement.

## ADR 036 — постоянный кеш ресурсов (согласовано)
Логический путь разрешается через неизменяемый снимок манифеста в SHA-256 содержимого. При старте проверяется корневой манифест, загрузка ресурсов ленивая. OPFS основной постоянный кеш, HTTP fallback обязателен. Проверять размер и SHA-256 перед публикацией записи, сохранять предыдущий рабочий снимок, не смешивать версии. Квоты, очистка и конкурентные вкладки требуют проверки. FNV остаётся диагностическим отпечатком террейна, не идентификатором распределения. SHA-256 не заменяет доверие к HTTPS и манифесту.
## ADR 037 — рабочие потоки браузера (согласовано)
Bevy и ECS остаются в основном потоке. Начать с независимых Web Workers, ограниченных очередей и transferable ArrayBuffer; shared memory/atomics исследовать отдельно. Сохранять однопоточный fallback, проверять возможности и мобильные бюджеты. Не считать async задачами на отдельных ядрах.

## ADR 038 — предварительная установка браузерного клиента
Требование владельца: при первом запуске игрок видит экран установки, обязательная часть подготовленного контента загружается до запуска сцены. Предлагаемая реализация: лёгкий HTML/JS Launcher до инициализации Bevy, логические пакеты в версионированном манифесте, обязательный набор с замыканием зависимостей, повторное использование SHA-256 в OPFS, возобновление по проверенным файлам, прогресс по байтам, проверка квоты, публикация признака готовности только после проверки полного обязательного набора. Один снимок на запуск; обновление не смешивает версии. Остальной контент стримится после запуска. WASM и JS должны иметь согласованную версию релиза; текущий манифест ассетов ещё не покрывает их. Конкретный состав пакетов, политика при отсутствии OPFS и интерфейс установки предварительные. Реализация и приёмка ожидаются.

## M1.SEC — согласованное направление
Браузер считается недоверенным. Хеши не заменяют подпись. Секреты остаются на сервере. Защита HTTP вводится поэтапно с проверкой совместимости WebGPU/WASM. Формат пакетов и управление ключами ещё проектируются.

## ADR 039 — разделение Dev и Release (согласовано владельцем)
Единая кодовая база, независимые процессы и каталоги сборки. Dev: dev.fuzzy-app.ru, внутренний порт 8030, редактор и локальный Asset Compiler, профиль web-dev. Release/Production: fuzzy-app.ru, внутренний порт 8032, профиль release, обязательный подписанный лаунчер, отдельный публичный каталог dist/production, без редактора и исходных ресурсов. Dev не должен останавливать Production или менять его опубликованные файлы. Раздельные origins и OPFS; доступ Dev ограничить владельцем. Конфигурации IntelliJ для сборки, публикации и запуска обоих режимов. DNS, TLS и маршрутизация требуют настройки и проверки. Ветка dev остаётся рабочей, master не изменять. L2PACK проектировать после изоляции, с измерением накладных расходов; шифрование браузерных ресурсов не гарантирует конфиденциальность.

### M1.SEC — Linux/Docker, актуализация 2026-12-13
Windows desktop, обязательная Strict CSP, локальный HTTPS и hot deployment приняты владельцем. Linux Docker CI 49159903924 (6fc69edc) успешен: импорт, отказ повреждённого stage и symlink, non-root, RO mounts, hot activation, restart, anti-rollback, Caddy HTTPS smoke. Windows ACL заменён целевой контейнерной изоляцией. Node base закреплён по digest из успешного CI; digest Caddy ещё требуется получить и проверить. Публичный TLS, реальная нагрузка, полноразмерный релиз на Linux и мобильная приёмка остаются открытыми. L2PACK и усиление WASM не считать реализованными. См. LINUX_DEPLOYMENT.md. M1.SEC не закрыт.

## ADR 040 — согласование вершин после сварки BSP (V189–190)

В локальной диагностике после разбиения швов разрешён возврат существующего угла исходного CSG-фрагмента в пределах epsilon, если он согласуется со всеми инцидентными плоскостями с точностью округления. Обновляются все вхождения общей вершины. При потере выпуклости допустимо разбиение на две проверенные выпуклые части с сохранением ориентации, внешних рёбер и Surface. При отказе проверок изменение откатывается. Исходные данные и пробы занятости остаются эталоном. Контакты четырёх граней и потери f32 блокируют строгий экспорт.

В V190 строгая проверка также требует положительного скалярного произведения геометрических нормалей до и после округления до f32. Ненулевая площадь сама по себе допускает переворот.

## ADR 041 — проверка точности WebGPU на канонической сетке BSP

В V196 ориентация после проекции оценивается отдельно от ориентации нормалей в пространстве модели. Субпиксельные размеры на одной камере не дают основания удалять треугольники или ослаблять проверку топологии.

В V192 вычислительный шейдер читает обе текстуры результата и канонические индексы. Округление до одной компоненты f32 выполняется после вычитания концов каждого ребра. Два наиболее коротких ребра берутся в циклическом порядке, что уменьшает потерю точности для узких треугольников. Нормали сравниваются с исходными в f64.

Диагностика V191 использует BSPIDX01 и общие индексы без повторной триангуляции. Каждая вершина выводится в отдельный пиксель с идентификатором в обоих буферах. Это позволяет различить потерю точности координат и отсутствие покрытия пикселя микротреугольником. Сложение пары f32 на CPU в f64 служит контрольным измерением. Оно не подтверждает точность позиции после проекции в WebGPU и не разрешает экспорт.

## ADR 042 — границы проверки исходных координат BSP

V195 разрешает сопоставлять узлы Model400 с исходными гранями для диагностики по явным ссылкам и материалам. Используются только адресуемые узлами участки пула вершин. Совпадение или расхождение с моделью не разрешает смещение углов точного CSG. Разбор ограничен проверенной контрольной суммой и границами массивов этой карты.

Сверка с Model400 ограничена одной версией 17_22 по SHA-256. Наличие точек не подтверждает связность, а порядок ссылок Level не устанавливает порядок CSG. Флаги проверки оставляем выключенными. При повторном чтении JSON применяем существующий geometryMatches только для эквивалентности знаков нулевых координат. Хешируем исходный бинарный файл без преобразований.

## ADR 043 — проверка частично совпадающих рёбер

После попарного сопоставления направлений проверять, нет ли вершины строго внутри другого ребра. У двух замкнутых оболочек границы могут частично совпасть без совпадения пар концов. Поиск ограничен наиболее узкой по числу вершин координатной полосой. В региональном диапазоне для наклонных рёбер проверяем коллинеарность через сумму произведений с сохранением остатков округления. Проверка не вводит радиус сварки, не двигает вершины и не заменяет проверку пересечения внутренностей граней.

## ADR 044 — диагностический вывод общей сетки BSP в Bevy

V198. Для сравнения с BSM1 по команде I используем те же байты BSPIDX01, которые прошли проверку загрузчика коллизий F2. Сохраняем исходные индексы и отдельные вершины контактов. Каждая координата передаётся как старшая f32 и округлённый остаток. Перед созданием сетки проверяем ориентацию всех треугольников по восстановленным в f64 позициям. При ошибке сохраняем обычный просмотр.

Шейдер использует единичное преобразование объекта, вычитает положение камеры с компенсацией и проецирует обе части отдельно. Итоговая позиция в пространстве отсечения имеет точность f32. Проверка на CPU не гарантирует сохранения ориентации после проекции или покрытия пикселей. Стандартные проходы теней и предварительной глубины отключены для этого материала, поскольку используют только старшую компоненту. BCI1 не содержит материалов и UV, поэтому режим ограничен диагностической окраской. Строгий экспорт, BSM1, коллизии и исходная геометрия сохраняют прежние правила.

## ADR 045 — конфигурации запуска IntelliJ IDEA

В общем списке оставлены три независимые задачи. `L2 - Run Client` собирает и запускает клиент с редактором, `L2 - Test` включает проверку WASM, `L2 - Build Release` готовит сборку без публикации. Подпись, активацию и запуск Production выполняют отдельными командами из [памятки](INTELLIJ_IDEA.md). Это исключает случайное переключение рабочей версии при запуске из списка IDEA.

## ADR 046 — независимая сверка BSP через T3D

V199. Выгрузку UCC используем локально для сверки исходных кистей. Пропущенные значения сохраняем как отсутствие поля. Сравнение десятичных чисел ограничено точностью экспорта. Для 17_22 независимо проверяем слово после ссылки на материал в Model400 по двум исходным маскам. Не переносим гипотезу на другие карты и не назначаем по ней коллизии. Сохраняем ограничения ADR 042 и строгий отказ 151/299. [Данные и ограничения](BSP_V199.md).

## M1.7 — согласованное направление системы материалов (14.12.2026)
Единая библиотека и версионированный IR для Terrain/BSP/Static Mesh/Vegetation и позже персонажей. Оригинальные графы и ассеты read-only; редактор изменяет overrides/instances/custom, поддерживает визуальный граф, live preview, undo/redo, сохранение и reset. Legacy для сверки, Enhanced PBR для улучшений. Runtime получает проверенные производные материалы, а не редактор и не исходные шейдеры. Изоляция Dev/Production и M1.SEC обязательны. Детали форматов, compiler/pipeline и приоритетов назначения предварительные; тесты и реализация впереди. [План](M1.7_MATERIAL_PLAN.md), [аудит](M1.7_MATERIAL_AUDIT.md). По уточнению владельца 14.12.2026 — непосредственно dev, без изменения master. Существующий BSP core не менять ради инвентаризации.

## M1.7.1 — безопасное чтение таблиц для инвентаризации
[733b8f4](https://github.com/chipercu/L2-Bevy/commit/733b8f4d26b8e64760153c8dc1bb396079161c3e): отдельный ограниченный reader метаданных использован потому, что legacy reader читает старые форматы и свойства без необходимых проверок границ, а изменение его поведения могло бы нарушить BSP. Общие форматы впоследствии сверить и объединять только после регрессионных тестов. Поддержка raw, Ver111, Ver121; остальные оболочки и неподдержанные версии выдаются как ошибки. Кандидат по нормализованному пути не считается разрешённой ссылкой. Отчёт offline, не runtime. Тесты и приёмка не подтверждены на момент записи.

[0725303](https://github.com/chipercu/L2-Bevy/commit/0725303a3e44a6312b7ea6477a3daa9f2d325944): метаданные текстур читаются ограниченным курсором в известных layout из существующего экспортёра. BoolProperty без payload; неподдержанные индексированные теги и layout — явный отказ. Неявный Format оставляем неизвестным; не выдавать структурную проверку mip за декодирование пикселей. [CI 49334654144](https://github.com/chipercu/L2-Bevy/actions/runs/49334654144) подтверждает только предыдущий reader таблиц.

Подтверждённое расширение reader: однобайтовый индекс InternalTime и явно нулевая длина BoolProperty (size code 5, length 0), с сохранением ограничений размера и проверок границ. Расширенные индексы не поддерживаются до подтверждения. Итог CI [49335794596](https://github.com/chipercu/L2-Bevy/actions/runs/49335794596), коммит [97e2706](https://github.com/chipercu/L2-Bevy/commit/97e2706b5f560804762c03f0d25e38385dc36202): 8/8 тестов, 61 пакет без ошибок таблиц, 846/846 Texture с прочитанными метаданными, 5988 mip-уровней (47214682 байта payload), 0 ошибок текстур. У 698 текстур размер mip проверен по явно заданному поддержанному формату, у 148 только структурная проверка — формат/defaults требуют уточнения. Это не декодирование пикселей и не приёмка рендера.

## M1.7 — диагностический каталог исходных материалов
Идентичность: нормализованный ключ пакета и полный путь объекта, процентное кодирование; при коллизии идентификатор не назначается. Отдельно исходный signed ref, путь файла, SHA-256 пакета и объекта. Ссылки на материал, объект вне каталога, явный null и неразрешённую ссылку сохранять раздельно. Каталог version 1 — только офлайн-аудит, runtimeReady=false; сортировка источников и узлов, хеш без временных меток. Matrix сохранять именованными компонентами, не объявлять порядок UV-трансформации. Enum ordinal связывать с прочитанным ByteProperty, не предполагать формулу GPU. Кандидаты defaults и формата P8 не подставлять в исходные поля. Точные значения наследования и полный IR пока открыты.

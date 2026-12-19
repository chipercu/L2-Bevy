# Задачи проекта

## Порядок работы

Порядок перехода к общей библиотеке ресурсов зафиксирован в ADR 087. Следующий этап — единая сборка BSP для локального клиента и релиза. [Инструменты и критерии сверки](TOOLS.md) · [Приёмка владельцем](OWNER_CHECKLIST.md). Проверки на реальных устройствах остаются открытыми.

## Среда разработки

- [x] Закрепить основную рабочую копию на ПК сборки и проверить доступ через SSH по Tailscale, GitHub и тесты редактора на локальных данных. См. [ADR 077](ADR.md#adr-077--основная-рабочая-копия-владельца).
- [x] V232. Уменьшить отладочные данные зависимостей, вынести архивы и инструменты из `target`, добавить автоматическую очистку старых записей и изолированные тесты. См. [ADR 079](ADR.md#adr-079--размещение-инструментов-и-обслуживание-кэша-cargo).

- [x] V235. Отделить архив отчётов от рабочих инструкций, сверить зависимости скриптов и определить порядок замены обработчиков импорта. См. ADR 082.

- [x] V236. Вынести рабочую копию BSP за пределы проекта и проверять вложенные конфигурации запуска в `L2 - Test`. См. ADR 083.

## Библиотека ресурсов

- [x] Подключить [каталог оригинального клиента](EDITOR.md) на Rust, разделить источники и примеры, убрать локальные копии из Git. Проверить каталог без привязки к картам и тесты без игровых пакетов. См. ADR 080.
- [x] V234. Добавить настройки нескольких клиентов в редактор. Перевести обработку USX, материалы BSP, диагностику и тесты на активный источник. Проверить работу без локальных копий. См. ADR 081.
- [x] V237. Показать объекты и ссылки пакета в редакторе через Rust. Сверить поля таблиц и переход из USX к объекту UTX. См. [руководство](EDITOR.md#просмотр-состава-пакета) и ADR 084.
- [x] V238. Декодировать BGRA8 и DXT1/3/5 на Rust, показать уровни текстуры, каналы и связи материала в [редакторе](EDITOR.md#текстуры-и-свойства-материалов). Проверить пиксели по действующему экспортёру. См. ADR 085.
- [x] V239. Закрепить ID ресурсов и граф зависимостей в Rust. Проверить повторный экспорт и [прямые и обратные связи](EDITOR.md#связи-импортированной-модели) на дереве. См. ADR 086.
- [x] V240. Закрепить [структуру ресурсов](ARCHITECTURE.md#ресурсы-клиента-и-редактора) и правила публикации. Разделить рабочий проект и кэш BSP, вынести резервные копии из игровых каталогов, прекратить выпуск вспомогательных PNG рельефа. См. ADR 087.
- [x] V241. Перенести [ресурсы Terrain](TERRAIN_ENGINE.md#региональные-ресурсы-v241) в каталоги регионов. Загрузить привязки слоёв и UV из данных. Сверить высоты, маски, LOD и швы на обеих картах. См. ADR 088.
- [x] V242. Перенести базу BSP и диагностику из `assets`. Проверить общий пакет 17_22 в редакторе и релизе через OPFS, геометрию, материалы, зоны и коллизии. Ограничения перечислены в ADR 089.
- [x] V243. Разделить [рабочие GLB и сборки L2M1](STATIC_MESH_IMPORT.md#библиотека-v243), сохранить AssetId и связи в общем версионном реестре. Проверить пересборку и просмотр модели в сцене. См. ADR 090.
- [x] V244. Проверить [материалы дерева Gludio_ge_tree05](STATIC_MESH_IMPORT.md#материалы-модели-v244) в сцене. Сверить геометрию, параметры шейдера и все 27 исходных уровней текстур с действующим экспортёром. См. ADR 091.
- [x] V245. Реализовать [пакетный импорт материалов через Rust](STATIC_MESH_IMPORT.md#пакетный-импорт-v245). Проверить повторный запуск, восстановление игровых текстур и пиковую память. Готовы 97 из 163 моделей, причины 66 пропусков записаны в отчёт. См. ADR 092.

## Редактор V231

- [x] Разделить три режима IDEA, проверить локальный запуск с файлами проекта и установку релизной сборки в OPFS.
- [x] Подключить [рабочее пространство](EDITOR.md) к сцене, иерархии, свойствам, импорту и каталогу. Загружать BSP автоматически и сохранять черновик на диске.
- [x] Проверить просмотр материалов и каналов текстур BSP, свет и открытие GLB из каталога. Добавить нативный индекс исходников на Rust.
- [ ] Проверить в рабочем окне владельца выбор мышью и гизмо, размеры панелей и восстановление проекта после перезапуска.
- [ ] Сверить будущий импорт USX на Rust с текущим экспортом по путям объектов, геометрии, UV и слотам материалов. Проверить размещения до автоматического показа всех моделей.
- [ ] Подключить сохранённые регионы к игровому выпуску. Для редакторов анимации и звука сначала подтвердить форматы и декодирование.

## M1.2.5 — оставшиеся проверки рельефа

- [x] Подготовить KTX2, исходные diffuse mips, линейные маски и профиль фильтрации.
- [x] Добавить сравнение полной/условной выборки, материала без текстур, масок и числа активных слоёв.
- [x] Соединить материалы 17_22 и 17_23 на геометрии стыка.
- [x] Проверить Rust, WASM, WGSL и кадры браузера на двух фиксированных камерах.
- [ ] Сверить дорогу, UV масок и режим наложения с тем же ракурсом Salvation.
- [ ] Провести приёмку на реальных Android/iOS и пользовательской тестовой сцене. После приёмки вернуться к M1.3.

## Базовые задачи

- [x] Inspect supplied Cargo.toml.
- [x] Inspect height.bin v1 header and samples.
- [x] Inspect height-bin.mjs v2 contract and height formula.
- [x] Inspect grass.rs instancing and shader.
- [x] Verify actual repo, Cargo.lock, toolchain and native/WASM build.
- [x] Obtain real v2 fixture and adjacent regions.
- [ ] Obtain original geometry/placement reference.
- [ ] Confirm yaw, Inverted, EdgeTurn, axis/units and region borders.
- [x] Implement v2 decoder and tests; no guessed v1 conversion.
- [x] Implement reference mapping, external asset loader, terrain meshes and height queries.
- [ ] Validate canonical coordinate conventions against Salvation.
- [x] Verify browser rendering of first region.
- [ ] Implement chunk streaming and LOD transitions.
- [ ] Prototype GPU terrain and compare reference.
- [ ] Implement GLB placement and validate original coordinates.
- [ ] Audit grass placement and instance upload callers; baseline profile.
- [ ] Port GrassBatch to Bevy, persistent chunk buffers and CPU culling.
- [ ] Implement GPU culling/indirect prototype, density/geometry LOD and fallback.
- [ ] Optimize alpha/overdraw and wind; profile.
- [ ] Expand reference terrain lighting to the M1.7 PBR profile.
- [ ] Run browser stress/acceptance tests and record results.

Открытые вопросы включают семантику исходной геометрии и материалов, размещение травы и мобильные замеры.

## Iteration 01
- [x] Inspect actual archive and lockfile (Bevy 0.19.1, wasm-bindgen 0.2.130).
- [x] Implement v2 decoder and exporter-generated synthetic fixtures.
- [x] Compile and run Rust tests including both real regions.

## Новые обязательные задачи (не реализованы)
- [ ] M1.0 Android/iOS WebGPU smoke test, согласовать устройства.
- [ ] M1.1 capability detection и понятная диагностика unsupported/device loss.
- [ ] M1.2 проверить первый оригинальный регион на смартфоне.
- [ ] M1.3 quadtree, offline HeightPyramid/min-max, seams/skirts и общие memory/upload budgets.
- [ ] M1.4 CDLOD с reference comparison и fallback.
- [ ] M1.5 static mesh LOD.
- [ ] M1.6 аудит оригинальных species/placements/grass layers; registry и fallback original.
- [ ] M1.6 GrassSurfaceMap только из оригинальных данных; scatter fidelity test.
- [ ] M1.6 basic tree impostors, hysteresis, Original/Enhanced toggle; no random tree removal.
- [ ] M1.6 mobile overdraw, KTX2, alpha coverage, direct vs compute benchmark.
- [ ] M1.7 mobile PBR/shadow profiles.
- [ ] M1.8 adaptive quality, dynamic resolution, background/resume/device loss.
- [ ] M1.9 Android/iOS/desktop 30–60 min stress, thermal/memory/frame percentiles, fidelity.
- [ ] M2 animation budgets; M3 reconnect; M4 crowd/combat; M5 touch/responsive UI/PWA.
Ближайшая приёмка описана в разделе M1.2.5.


## M1.2.6 — Coordinate & Terrain Fidelity
- [x] Correct handedness in reference geometry, seams, materials, HUD and benchmark cameras.
- [x] Add coordinate regression tests.
- [x] User confirmed the mirrored world orientation is corrected.
- [x] User reports successful L2 - Test and seam/material visual checks (console log not supplied).
- [ ] Investigate EdgeTurn convention difference against original UNR.
- [ ] Complete remaining M1.2.5 visual/mobile acceptance before M1.3.

## M1.3 — streaming foundation
- [x] Implement backend-independent registry, generation checks and admission budgets.
- [x] Implement lossless source-cell mesh partition and regression tests.
- [x] Compile/test foundation locally (owner reports L2 - Test passed).
- [ ] Integrate patches with viewer, bounded spawn/evict and camera selection.
- [ ] Implement HTTP chunk assets, LOD, neighbor stitching and diagnostics.
Mobile acceptance deferred by owner, not waived. EdgeTurn investigation remains open; retain current reference topology.

M1.3 viewer patch integration: 64-cell patches, shared per-region materials, preserve unified normals and separate seam. F10 optional horizontal AABB distance visibility (300m enter / 380m exit), disabled by default; HUD counts enabled patches, not actual GPU draws. All region data and meshes remain resident; no HTTP chunk streaming or LOD yet. Local compile and visual checks pending. Verify F3/F4/F5/F7/F9, B/N, F10 and height queries. Mobile acceptance deferred.

M1.3 follow-up: owner screenshot shows isolated seam during distance culling. Seam segmented for current two Z-adjacent regions; visibility follows enabled adjacent patches. Browser benchmark export retains latest completed B/N reports in localStorage, downloads benchmark-latest.json via button. Save/replace at docs/benchmarks/benchmark-latest.json and commit to dev; no append-only history. Browser console marker bridge and seam visibility require local runtime validation. No dependency changes.

### M1.3 · Desktop / dev
Scene Viewport and adjustable layout implemented. Browser DOM smoke check passed with a stub loader. WebGPU acceptance pending in [OWNER_CHECKLIST.md](OWNER_CHECKLIST.md). Mobile checks deferred at owner's request.

ChunkRegistry now drives asynchronous mesh preparation and residency. Streaming Inspector shows the actual runtime queue, allocations and tile states. See OWNER_CHECKLIST for open verification. Source heightfields and unified normals remain resident. Independent HTTP chunk transport is pending.

LOD and seam update. L toggles conservative CPU LOD0–3. Region trees prune by XZ distance and carry full source min/max. Two-region seam segments follow exact source column and residency on both sides. Pending visual acceptance, general multi-region adjacency, offline HeightPyramid, morphing and device profiling. No acceptance claimed.

### Prepared chunk transport
- [x] Add bounded L2C1 derived mesh codec and regression test source.
- [ ] Run tests, generate versioned chunk files and manifest, integrate AssetServer and fallback. Canonical heightfields unchanged.

## M1.3.1 — Аудит зависимостей и загрузки
- [x] Добавить измерения Cargo, wasm-bindgen, размера WASM и браузерных ресурсов.
- [ ] Получить исходные замеры web-dev и release, холодный и повторный запуск.
- [ ] Снять дерево активных возможностей Bevy для WASM (`cargo tree --locked --target wasm32-unknown-unknown --features webgpu -e features`).
- [ ] Проверить минимальный набор возможностей по одной группе за раз; сравнить сборку, размер и функциональность.
- [ ] Оценить сжатие, версионированное кеширование и wasm-opt отдельно от аудита возможностей.

## M1.3.2 — единый Asset Manager
- [x] Добавить издатель SHA-256 ресурсов и корневого манифеста (код, проверка ожидается).
- [ ] Проверить воспроизводимость публикации, изменение одного ресурса и отсутствие дубликатов.
- [ ] Реализовать проверку версии при старте и OPFS backend с HTTP fallback.
- [ ] Интегрировать Bevy AssetReader, квоты, очистку и безопасное переключение версий.
## M1.3.3 — многопоточность
- [ ] Пул Web Workers, приоритеты, отмена и ограничение памяти.
- [ ] OPFS I/O и вычислительные задачи, замеры, однопоточный fallback.
- [ ] Отдельный эксперимент WASM atomics/shared memory.

## M1.SEC
- [ ] Аудит публичных файлов и окружения развёртывания.
- [ ] Проверка усиленного HTTP-сервера и CSP.
- [ ] Подписи релизов и управление ключами.
- [ ] Контроль доступа и разделение инструментов.
- [ ] Проверка сборки и итоговая приёмка безопасности.

### M1.SEC — текущий статус реализации
Реализованы подписанные релизы, проверка файлов, изоляция production, атомарная активация, история и версионированный bootstrap. CI 694efb2b успешен. Экспериментальная обязательная CSP JavaScript доступна через L2_PRODUCTION_STRICT_CSP=1; браузерная приёмка и итоговый аудит открыты. См. PRODUCTION_ACCEPTANCE.md и OWNER_CHECKLIST.md. Не считать M1.SEC принятым.

### M1.SEC — готовность к desktop приёмке
CI b0965a97 успешен. Серверные и криптографические регрессии проверены в CI; реальный TLS, ACL, Windows, WebGPU и strict CSP остаются открытыми. Сценарий: PRODUCTION_ACCEPTANCE.md. Не переходить через обязательную приёмку без результата владельца.

### M1.SEC — Linux/Docker, актуализация 2026-12-13
Windows desktop, обязательная Strict CSP, локальный HTTPS и hot deployment приняты владельцем. Linux Docker CI 49159903924 (6fc69edc) успешен: импорт, отказ повреждённого stage и symlink, non-root, RO mounts, hot activation, restart, anti-rollback, Caddy HTTPS smoke. Windows ACL заменён целевой контейнерной изоляцией. Node base закреплён по digest из успешного CI; digest Caddy ещё требуется получить и проверить. Публичный TLS, реальная нагрузка, полноразмерный релиз на Linux и мобильная приёмка остаются открытыми. L2PACK и усиление WASM не считать реализованными. См. LINUX_DEPLOYMENT.md. M1.SEC не закрыт.

## IntelliJ IDEA

- [x] Сократить 17 общих конфигураций до трёх, сохранить скрипты дополнительных операций и [описать запуск](INTELLIJ_IDEA.md). Проверка XML и команд — `scripts/test-ide-configurations.ps1`.

## M1.5 BSP — V189–222

Работа с V215 сгруппирована по крупным этапам. Внутри этапа выполняем целевые проверки, в конце — комплексную проверку, обновление документации и один коммит в dev. При исправлениях повторяем затронутые проверки. Группировка не отменяет критерии приёмки и открытые задачи ниже.

- [ ] [V219](archive/bsp/BSP_V219.md). Итоговая приёмка BSP остаётся открытой.
  - [x] Повторить строгую компиляцию и проверить совпадение BCI1 и таблицы владельцев. Получен прежний отказ по точности.
  - [x] Сверить перспективные виды и измерить интервалы обновлений в диагностической сцене Bevy на двух настольных GPU.
  - [ ] Провести прогоны на физических Android и iOS, включая нагрев, память и восстановление после сворачивания.
  - [ ] Подтвердить исходное разбиение спорных узлов, сверить CSG и добиться строгой приёмки коллизий без снятия отказа 151/299. Затем повторить проверку в клиенте вместе с рельефом и потоковой загрузкой.

### Подробные проверки BSP

- [ ] Проверить визуально швы и маршруты 151/299 и 272/309 на рабочем ПК. Для 272/309 контрольные пробы начинаются в контакте. Подтвердить проход на реальном маршруте. Проверить недостающие материалы и мобильные устройства. Возвращаться к исследованию клина 272/0 и 375/2 при воспроизводимом дефекте.

- [ ] Подтвердить фактическое разбиение 16 узлов при отрисовке UE2. Экспорты UCC не дали индексов.
- [ ] Проверить на независимом примере UE2 выбор высоты в углах и порядок разрезов для промежуточных точек. Не подставлять варианты V215 вместо активных диапазонов.
- [ ] Пересобрать тестовую карту в UE2 с управляемым изменением роли, начального заполнения и зазора. Проверить, при каких условиях сохраняются обе стороны, как у 323/4. Не менять коллизии по одним признакам зоны.

- [ ] Проверить охват статических мешей и эффектов при наличии подтверждённых границ. Для отсечения через порталы нужны проверка нескольких переходов, учёт неба и безопасный режим при неоднозначной зоне.

- [ ] Проверить значение CsgOper по умолчанию и роль Brush357, экспериментально разделить свойства поверхности и коллизии. Повторить без замены отсутствующей зависимости при её появлении. Проверить параметры построения и контакты на отдельных копиях.

- [ ] Повторить проверку покрытия и швов на физических мобильных устройствах. Сверить другие ракурсы и разрешения с учётом материалов.
- [ ] Строгая приёмка заблокирована также тремя контактными рёбрами. Сохранить строгий отказ на контакте 151/299 по решению владельца. Проверить физическую семантику пар 151/299 и 272/309 независимо от лучей и зон.

Точка продолжения и команды в [BSP_PROGRESS.md](BSP_PROGRESS.md).

<details>
<summary>Завершённые проверки BSP по версиям</summary>

- [x] [V215](archive/bsp/BSP_V215.md). Проверить геометрию у 369/4, высоты, общие рёбра, 16 спорных контуров и округление.
- [x] [V216](archive/bsp/BSP_V216.md). Сверить реконструкцию CSG, обработку близких поверхностей, роли и начальное заполнение с данными UE2. Сохранённые карты Entry и SkyLevel проверены. Пересборка в редакторе остаётся отдельной задачей.
- [x] [V217](archive/bsp/BSP_V217.md). Проверить контакты, вырождения, ориентацию и точность коллизий при переходе к f32. Исправить пропуски лучей на узких треугольниках в CollisionMesh.
- [x] [V218](archive/bsp/BSP_V218.md). Проверить зоны, порталы, видимость и перспективные ракурсы с глубиной в Bevy. Сохранить полную отрисовку по умолчанию.
- [x] [V220](archive/bsp/BSP_V220.md). Сверить списки плоскостей четырёх карт с деревьями, проверить 202 контрольные точки и локализовать переходы заполнения на всех трёх контактах V198.
- [x] [V221](archive/bsp/BSP_V221.md). Сравнить углы, плоскости и разрезы 299/0 и 338/1 с Model400, операциями и готовой сеткой V198. Проверить влияние расстояния до грани 237/0 и замены констант. Строгий отказ сохранён.
- [x] [V222](archive/bsp/BSP_V222.md). Сопоставить наклоны и общие рёбра у 151/299 и 272/309. Проверить изменения на копиях кистей и сохранность зазора 323/4. Закрыть возможность экспорта замкнутой сетки с потерей ориентации при переходе к f32.
- [x] [V223](archive/bsp/BSP_V223.md). Локализовать остаток 0,971873 м² на 272/0 по операциям и соседним граням Model400. Проверить смену владельца, глубину и заполнение. Объяснить шесть новых расхождений опыта corner. Сохранить контроль 323/4 и строгий отказ.
- [x] [V224](archive/bsp/BSP_V224.md). Встроить в игровой редактор выбор и сдвиг вершин установленной сетки, обновление диагностических столкновений, отмену и сохранение исправлений отдельно от оригинала.
- [x] [Запуск BSP в IDEA](INTELLIJ_IDEA.md). Добавить конфигурацию для другого ПК без внешнего HTTPS, проверить наличие частных данных до сборки и подготовить отдельный архив для переноса.
- [x] [V225](archive/bsp/BSP_V225.md). Выбирать мышью целые исходные грани, кисти, рёбра, вершины и треугольники. Вынести инструменты влево, свойства вправо, добавить гизмо перемещения и приближение камеры.
- [x] [V226](archive/bsp/BSP_V228.md). Подключить открытые поверхности к выбору и правкам, добавить фильтры, изоляцию, поворот и масштаб. Проверить выбор антипортала и воды мышью.
- [x] [V227](archive/bsp/BSP_V228.md). Скрыть служебные поверхности в игровом виде, подключить доступные оригинальные текстуры и статическое отображение воды.
- [x] [V228](archive/bsp/BSP_V228.md). Сохранять версии проекта, собирать локальные чанки, проверять повторное открытие, геометрию, тестового персонажа и время кадров.
- [x] [V204](archive/bsp/BSP_V204.md). Сравнить три гипотезы заполнения по сохранённым деревьям двух карт, сверить SkyZoneInfo0 и обе стороны узлов Brush279.
- [x] [V205](archive/bsp/BSP_V205.md). Проверить Add/Subtract на конечном блоке в Rust, сравнить Solid и Surface для Brush279 на пробах двух карт. Штатный reviewed cap сохранён.
- [x] [V206](archive/bsp/BSP_V206.md). Проверить прямое извлечение поверхностей Model400 и Model5 с исходными привязками и отдельной проверкой неба. 16 контуров остаются без сетки.
- [x] [V207](archive/bsp/BSP_V207.md). Сверить 16 исключённых контуров со второй записью вершин UE2 и локализовать расхождения с V198 вне неба.
- [x] [V208](archive/bsp/BSP_V208.md). Проследить операции CSG у пар 169/5 и 369/4, 208/1 и 272/3. Проверить остаток у 132, 249 и 317.
- [x] [V209](archive/bsp/BSP_V209.md). Сопоставить исходные углы четырёх пар V208 с размещёнными точками, сохранёнными вершинами Model400 и данными редактора без изменения допусков.
- [x] [V210](archive/bsp/BSP_V210.md). Проверить 14 осевых узлов, плоскость которых не проходит через первую вершину, и происхождение дополнительных точек на плоскостях разделения.
- [x] [V211](archive/bsp/BSP_V211.md). Проверить повторные разрезы у точки 1281 на грани 265/0 и общие рёбра девяти коротких последовательностей с дефектами границы.
- [x] [V212](archive/bsp/BSP_V212.md). Сопоставить покрытие вариантов триангуляции 16 отклонённых контуров и проверить, какие варианты можно различить по данным редактора.
- [x] [V213](archive/bsp/BSP_V213.md). Измерить различия покрытия V212 и V198 по целым исходным граням с учётом всех узлов того же владельца.
- [x] [V214](archive/bsp/BSP_V214.md). Проследить происхождение встречных граней 304/5, 239/5 и 246/5 у 369/4 и локализовать остаток вне перекрытий V213.
- [x] [V215](archive/bsp/BSP_V215.md). Проверить боковые грани, общие рёбра и выбор Z на границах четырёх прямоугольников V214.
- [x] [V216](archive/bsp/BSP_V216.md). Проверить заполнение, общую стену и добавленный лист по независимым сохранённым картам UE2. Измерить потери общего покрытия при удалении встречных граней V198.
- [x] [V203](archive/bsp/BSP_V203.md). Проверить перенос и сверить происхождение, границы, проекции и контакты Model400 и V198.
- [x] [V203, трассировка](archive/bsp/BSP_V203_TRACE.md). Проверить локальный вход CSG 170/222, перекрытия у 369/4 и четыре ортогональные маски контактов V198 в WebGPU.
- [x] [V218](archive/bsp/BSP_V218.md). Проверить перспективные ракурсы с глубиной в Bevy для V203. Строгий отказ 151/299 сохранён.
- [x] V202. [Добавить инспектор зон](archive/bsp/BSP_V202.md), лист камеры, выделение порталов и сравнение фильтров на локальном наборе 17_22. Проверить переключение и выгрузку в Chrome.
- [x] V201. [Сверить таблицу зон, маски поддеревьев и переходы по порталам](archive/bsp/BSP_V201.md) с узлами и позициями акторов 17_22.
- [x] [V218](archive/bsp/BSP_V218.md). Проверить исключения Emitter и L2FogInfo, три пути через два портала и границы 292 моделей кистей. Прямые соседи недостаточны.
- [x] V200. Сопоставить SheetBuilder двух редакторских пакетов и первые кисти двух T3D, проверить поля узлов контактов, добавить [цвета материалов H](archive/bsp/BSP_V200.md) и проверить переключение в браузере.
- [x] V199. Дважды экспортировать Level через UCC и [сопоставить T3D с UNR](archive/bsp/BSP_V199.md). Проверить CsgOper по двум Engine.u и комбинацию флагов на всех поверхностях Model400.
- [x] Устранить расхождения ближайших проб центров граней 200/1 и 283/0 на 17_22, проверить топологию и атрибуты.
- [x] Выявлять перевёрнутые треугольники при преобразовании в f32 и выводить оба счётчика в сводке Studio.
- [x] V191. Проверить перенос камеры в WebGPU на сетке 17_22 с чтением пары f32 и сравнением на CPU.
- [x] V192. Проверить ориентацию нормалей, вычисленных непосредственно в WebGPU по общим индексам.
- [x] V193. Сверить длины и положение контактов 151/299 и 272/309 по исходным полигонам при преобразованиях candidate.json.
- [x] V194. Перепроверить экспорт из 17_22.unr, ссылки Level и совпадения координат с Model400.
- [x] V195. Сопоставить связность Model400 и владельцев поверхностей на обоих контактах с точной реконструкцией.
- [x] V196. Измерить потери при проекции в WebGPU с матрицами стартовой камеры Bevy, без растеризации.
- [x] V197. Отклонять частичные контакты замкнутых оболочек до разбиения рёбер, проверить зазоры на исходных и округлённых координатах.
- [x] V198. Вывести в Bevy общие позиции BCI1 парами f32 без отбрасывания треугольников. Проверить переключение F2 → I → I, выгрузку и повторную загрузку в браузере.
- [x] [V218](archive/bsp/BSP_V218.md). Проверить покрытие на настольном WebGPU с глубиной, включая близкие планы у обоих контактов. При обычном округлении до одной f32 остаются 294 вырождения и 11 нарушений ориентации.
- [x] [V217](archive/bsp/BSP_V217.md). Проверить все три ребра по индексам V198 и полным контурам Model400. Сравнить лучи и точечные пробы капсулой для f64 и декодированной пары f32.

</details>

## M1.5 Static Mesh

- [x] [V229](STATIC_MESH_IMPORT.md). Сверить списки уровня и экспорты StaticMeshActor обеих карт. Сохранить исходные свойства, раздельные ссылки на модели и экземпляры, причины отсутствия привязки. Добавить выбор меток в локальном редакторе.
- [x] [V230](STATIC_MESH_IMPORT.md). Проверить потоки отрисовки Engine.StaticMesh в 123/19, 123/23 и 123/37 на 62 моделях. Встроить экспорт GLB и сборку чанков в редактор. Показать выбранный GLB в Bevy. Остаток после потоков отрисовки не разобран.
- [ ] Проверить повороты, масштаб, PrePivot и отсутствующие свойства по исходным данным. Сравнить реальные размещения с оригиналом, затем выпустить проверенный манифест.
- [ ] Подключить общие меши к загрузке и выгрузке чанков, проверить повторное использование, LOD, коллизии и бюджеты на устройствах.

## M1.7 — система материалов и Material Editor (согласовано 14.12.2026)
[Подробный план M1.7.0–M1.7.22](M1.7_MATERIAL_PLAN.md), [аудит оригинала](M1.7_MATERIAL_AUDIT.md). Реализация M1.7.1 начата в dev, приёмка открыта.
- [ ] M1.7.0–3: закончить аудит, inventory, strict property decoder/resolver, graph export.
  - [x] M1.7.1: добавить CLI-инвентаризатор таблиц, диагностику и синтетические тесты ([733b8f4](https://github.com/chipercu/L2-Bevy/commit/733b8f4d26b8e64760153c8dc1bb396079161c3e)).
  - [x] M1.7.1: CI чтения таблиц всех 61 доступных пакетов и 4/4 теста ([CI 49334654144](https://github.com/chipercu/L2-Bevy/actions/runs/49334654144)).
  - [x] M1.7.1: добавлено чтение размеров и mip-уровней, группировка диагностики ([0725303](https://github.com/chipercu/L2-Bevy/commit/0725303a3e44a6312b7ea6477a3daa9f2d325944)); новый CI ещё не подтверждён.
  - [ ] M1.7.1: разобрать диагностику метаданных текстур, отсутствующих импортов, неизвестных классов и коллизий.
  - [ ] M1.7.2–3: строгий декодер свойств/defaults, проверенный resolver и графы.
- [ ] M1.7.4–8: IR, compiler, shared library, базовые материалы, combiner и UV.
- [ ] M1.7.9–15: библиотека, визуальный редактор, properties, preview, overrides/instances, история/сохранение и импорт текстур.
- [ ] M1.7.16–19: Legacy lightmaps, Enhanced PBR, Scene Viewport, интеграция BSP/Static Mesh после стабильного контракта.
- [ ] M1.7.20–22: Hot Reload, streaming/compression/L2PACK, измерения и приёмка.

- [x] M1.7.1: выявлен и подтверждён индекс InternalTime; CI прочитал 733/846 Texture. Остальные отказали на BoolProperty; проверка следующего исправления открыта.

- [x] M1.7.1: CI подтверждает чтение структуры всех 846 текстур и 5988 mip-уровней, 8/8 тестов. [CI](https://github.com/chipercu/L2-Bevy/actions/runs/49335794596).
- [ ] Уточнить формат/defaults 148 текстур, классификацию неизвестных объектов, отсутствующие импорты; приёмка M1.7.1 открыта.

## M1.7 — локальная итерация 14.12.2026
- [x] Повторная локальная инвентаризация всех доступных пакетов и тесты после обновления dev.
- [x] M1.7.2: прочитать все явные теги обнаруженных материалов, включая Matrix; проверка палитр 148 текстур и шести перечислений.
- [x] M1.7.3: диагностический каталог, уникальные идентификаторы, хеши, связи, тест повторяемости на реальных данных.
- [ ] M1.7.2/3: закрыть точный layout UClass/defaultproperties, неизвестные классы, полное замыкание зависимостей и семантику рендера; утвердить IR только после проверки контракта.
- [ ] Локальный коммит материалов и документации: доступ git_commit через Bridge отключён.

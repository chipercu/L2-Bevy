> Состояние по ADR 195. Ниже приведена история старого экстрактора. Команды Node.js удалены. Для текущей версии используйте [инструменты Rust](../../docs/TOOLS.md).

# L2 World Extractor

Запуск через `start-extractor.bat`. Сервер редактора на 127.0.0.1:8787 передаёт задание /run в l2-diagnostics archive-job. Подготовка карт, UTX и архивного покрытия выполняется на Rust. Сборка до четырёх пакетов одновременно. Файлы публикуются после подготовки всех карт, реестр обновляется последним. При ошибке во время переноса возможна частичная замена.

Подробности и команда проверки приведены в [плане миграции](../../docs/NATIVE_MIGRATION.md). Диагностический BSP требует Windows. Исходные игровые данные в репозиторий не входят.

## История прежнего экспортёра

Сведения ниже относятся к версии до 6451e21 включительно. Старые команды и ограничения приведены для воспроизведения этой версии из Git.

## L2 World Extractor v0.1 preview

Отдельный инструмент для воспроизведения прежних экспортов. Обычный импорт выполняется в [редакторе](../../docs/EDITOR.md). [Зависимости и перенос на Rust](../../docs/TOOLS.md).
Для Raw и обхода зависимостей сначала соберите l2-diagnostics по [инструкции](materials/README.md).

Windows: установите Node.js 22 LTS, запустите start-extractor.bat. Введите путь к корню клиента (с Maps, Textures, StaticMeshes, System), нажмите «Найти карты», выберите карту, отдельную папку вывода и режимы. Для остановки закройте окно сервера. На Linux запустите из корня cargo run --locked -p l2-editor-server -- --extractor. Для старого экспорта карт нужен Node.js 22, для экспериментальных операций BSP требуется Windows. Сервер только на 127.0.0.1:8787, без npm-зависимостей. Не публикуйте его в интернете.

Каждый запуск создаёт новый каталог. Raw содержит исходный UNR, декодированный пакет и таблицы со смещениями; отдельные файлы каждого объекта и копирование зависимостей пока не реализованы. Семантический разбор использует предоставленные legacy-модули без изменений, может молча не распознать свойства; отсутствие ошибок не означает полноту. Terrain использует прежний выбор одного TerrainInfo и T_<tile>.utx. Карты плотности, GLB, материалы, BSP, коллизии и точное размещение травы ещё не экспортируются в готовом виде. Dependencies ищет по имени в стандартных каталогах, неоднозначности не разрешает автоматически. Ввод путей вручную; один регион за запуск. Исходники клиента не перезаписываются.

Проверено Node 22 Linux на 17_22 и 17_23: высоты 256x256, таблицы 7461 и 2131 экспортов, 57 и 22 неразрешённых записей зависимостей соответственно. Ground legacy не собран из-за отсутствия предварительно конвертированных текстур. HTTP scan/run/status проверены. Windows BAT и визуальный интерфейс в браузере не тестировались.

### v0.2 Preview
Режим textures извлекает все Engine.Texture из найденных UTX в общий каталог output/source/Textures/<package>/<group>/<object>. PNG (DXT1 RGBA или G16 16-bit grayscale), DDS для DXT1 со всеми mip, отдельные исходные mip BIN, JSON и raw/Textures с сериализованным объектом. texture-registry.json содержит SHA256 и ошибки. Повторный запуск перезаписывает общие файлы, не создавая копий по регионам; инкрементального кеша пока нет. Используйте отдельную папку вывода вне оригинального клиента. Source/Maps содержит height.bin, terrain-layers.json и texture-bindings.json (лучше включать textures и terrain вместе). P8 пока не декодируется; исходный объект сохраняется. Runtime compiler, браузерный просмотр текстур, пакетный выбор карт и проверка точности смешивания слоев еще не реализованы. Legacy экспорт сохранен.

#### Настройки пользователя
Пути, последняя карта и режимы экспорта автоматически сохраняются в `%LOCALAPPDATA%\L2WorldExtractor\settings.json` (Linux: `~/.config/L2WorldExtractor/settings.json`). При первом запуске импортируются прежние пути из localStorage. При запуске выполняется поиск карт по сохранённому пути. Настройки не входят в архив обновления. Для сброса остановите сервер и удалите settings.json; прежние пути браузера могут быть импортированы повторно. Переменная L2_EXTRACTOR_CONFIG_DIR позволяет выбрать другой каталог настроек.

### v0.2.1 Parallel Preview
До 8 Worker Threads (ограничено os.availableParallelism()), один UTX на задачу, затем отдельная задача региона. Реестр записывается координатором после завершения всех UTX. Бюджет 12 GiB: проверка RSS перед запуском очередной задачи при 80% бюджета, V8 heap 768 MiB на worker; это не жесткий лимит общей памяти, Buffer/native allocations не ограничены V8. Потоки создаются на задачу, не переиспользуются. Отдельный лимит I/O, кеш, инкрементальный экспорт и пакетный выбор карт пока не реализованы. Настройки путей сохранены из предыдущего обновления. Проверка: node test-parallel.mjs <client> <output> (на предоставленных шести UTX и двух UNR). Используйте отдельную папку вывода для теста.

#### v0.2.2 — incremental UTX
Workers are reused within each export job and terminated afterwards. Maximum eight workers, 12 GiB soft RSS budget (admission threshold 80%). Successful UTX packages are skipped when the source SHA-256 and all generated file SHA-256 hashes match. Cache manifests live in output/.extractor-cache/v1; delete that directory to force re-export. Packages with unsupported textures are retried. Cache does not retain decoded packages in RAM. Do not run multiple exporter instances against the same output directory. Incremental validation still reads files from disk. P8 remains unsupported.

#### v0.2.3 P8 preview
Supports local 256-entry Engine.Palette objects for P8, preserving palette bytes and mip indices. Cache schema v2 invalidates older records. Palette channel order for non-grayscale palettes is not independently verified. Other texture formats and batch UI remain pending.
Regression: `node test-v023.mjs <client> <output>` (requires the six sample UTX and both UNR).

#### v0.2.6 cache hotfix
Packages with decoding errors are now cached too. Existing v2 cache entries are reused; old output hashes are verified once and subsequent checks use file sizes (same-size corruption is not detected). Both Textures and SysTextures are already included in inventory; duplicate package names are rejected. Failed formats are not fixed in this hotfix. To retry after a decoder update, invalidate affected package cache entries. Keep the data directory intact.

#### v0.2.7 — texture decoder preview
Adds candidate UE2 format mappings 5=BGRA8, 7=BC2/DXT3, 8=BC3/DXT5, with alpha decoding and DDS preservation for BC2/BC3. These mappings and the existing mip layout require validation against real Salvation packages containing these formats. Synthetic tests: `node test-formats.mjs`. Existing successful v2 cache entries are reused; entries with errors are retried once and marked decoder 3. Unsupported serialization remains an error. Gallery no longer displays broken image elements for records without previews. Both texture directories remain in inventory. No change to worker or memory limits.

#### v0.2.8 — dependency scope
World Maps defaults to transitive region UTX dependencies (package-level, not object-level). All UTX includes Textures and SysTextures. Cache policies: incremental, retry failed packages, full rebuild of selected packages. Registry merges selected packages into existing records; use a separate output per client. Missing/ambiguous dependencies appear in dependencyScan in the job report; dynamic references are not guaranteed. Mip serialization unchanged pending real failing UTX samples. Existing cache schema unchanged.

#### v0.2.9 Diagnostics hotfix
Status returns summaries instead of full reports. Error analyzer filters the latest completed job on the server, 50 rows per page. Original report.json remains on disk. Analyzer is session-only; restart clears its index. Texture serialization unchanged.

#### v0.2.10 Texture serialization
Observed layouts: version 123/license 0 has no service prefix; 123/37 has 36 bytes; 131–132/40 has 92 bytes before the existing variable service block. Unknown extended versions are rejected. Decoder cache revision 4 retries previously failed packages once; successful cached packages remain reusable. Run `node test-serialization.mjs <UTX paths...>` to validate all Engine.Texture mip chains and decode base pixels in memory. Original five new packages: 12,302 textures; six terrain packages: 254. Full Windows client and visual color fidelity remain unverified.

#### v0.2.11 Texture serialization hotfix
Validated package 125/38 (Magmell_Field_T.utx): 136 textures, 61 BC1 and 75 BC2. Decoder cache revision 5 retries older failed packages while retaining successful cache entries. Dashboard and other planned UI improvements are not included in this hotfix.

### v0.2.12 — Asset Storage (first increment)
Maps now publish to `source/Maps/<region>` via staging and backup rename. Existing random-suffix directories are untouched. A `.previous` directory after interruption requires manual recovery. Standard profile keeps original DDS mip chains for BC textures and a PNG preview from an existing mip; noncompressed formats retain full PNG and raw mip data for fidelity. Archive retains previous outputs. Switching profile rebuilds selected packages once; existing redundant files are NOT deleted. Task statistics are per selected package set, including cache hits, not newly written objects. Global registry remains cumulative. No automatic migration or garbage collection. Texture writes are not transactional. Test: `node test-storage.mjs <client> <empty-output>`.

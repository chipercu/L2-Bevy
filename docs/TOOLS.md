# Инструменты проекта

[К запуску](../README.md) · [Модули Rust](RUST_WORKSPACE.md) · [Настройки источников](EDITOR.md) · [Задачи](TASKS.md)

## Что запускает редактор

| Операция | Откуда начинается | Где выполняется работа |
|---|---|---|
| Запустить локальный клиент | [run-ide.ps1](../scripts/run-ide.ps1) | Сборка WASM и нативного каталога, [локальный сервер](../apps/editor-server/src/main.rs) |
| Собрать ресурсы и проверить дистрибутив | [Команды сборки](STORAGE.md) | [l2-build](../crates/l2-build/src/main.rs) и [публикация](../crates/l2-build/src/distribution/publish.rs) |
| Добавить источник или обновить список файлов | [Панель импорта](../web/asset-compiler.mjs) → [локальный API](../apps/editor-server/src/main.rs) | [Rust](../apps/editor-tools/src/bin/asset-index/main.rs) проверяет папку, сохраняет настройки и перечисляет файлы. [Модуль настроек](../apps/editor-tools/src/lib.rs) читает сохранённые источники |
| Посмотреть текстуру или свойства материала | [Предпросмотр](EDITOR.md#текстуры-и-свойства-материалов) → `/asset-compiler/preview` | [Декодер Rust](../crates/l2-ue2/src/texture/mod.rs) в составе `asset-index`, один выбранный уровень за запрос |
| Посмотреть объекты и ссылки | [Состав пакета](EDITOR.md#просмотр-состава-пакета) → `/asset-compiler/tables` | [Таблицы Rust](../crates/l2-ue2/src/lib.rs) внутри [asset-index](../apps/editor-tools/src/bin/asset-index/main.rs). Интерфейс работает по запросу, без записи результата на диск |
| Получить размещения | [Инспектор](../web/static-mesh.mjs) → `/static-mesh/inventory` | [Карты и ссылки USX](../crates/l2-export/src/catalog/maps.rs) |
| Экспортировать GLB | **Импорт → Экспорт USX → GLB** | [Чтение геометрии](../crates/l2-mesh/src/geometry.rs) → [рабочий GLB](../crates/l2-mesh/src/glb.rs) → [импорт пакетов](../crates/l2-export/src/catalog.rs) → [публикация](../crates/l2-export/src/catalog/publication.rs) → [сборка Rust](../crates/l2-mesh/src/runtime.rs) → [просмотр](../web/static-glb.mjs) |
| Открыть материалы BSP | [Подготовка](../apps/editor-tools/src/bin/asset-index/bsp/project.rs) · [компилятор](../apps/editor-tools/src/bin/asset-index/bsp.rs) · [хранение](../crates/l2-export/src/bsp.rs) | [Материалы BSP](../apps/editor-tools/src/bin/asset-index/bsp/materials.rs) используют графы из реестра Content и проверенные текстуры KTX2 |
| Подготовить рельеф | [Подготовка материалов](../prepare-terrain-materials.bat) · [чанки](../scripts/prepare-chunks.ps1) | [Материалы регионов](TERRAIN_ENGINE.md#региональные-ресурсы-v241) — общая `diffuse.ktx2`, отдельно `weights.ktx2` и `layers.l2t` для каждого региона. [Рабочие и игровые файлы](ARCHITECTURE.md#ресурсы-клиента-и-редактора) |
| Проверить выпуск | [Политика состава выпуска](../crates/l2-build/src/distribution/stage.rs) | Модули `web/` отвечают за браузерную загрузку и OPFS. Изменения импорта не должны открывать локальные API в релизе |

Индекс [привязки граней](../web/bsp-edit-index.mjs) формирует `asset-index --bsp-edit-index DIR DEST` из проверенной выгрузки V188. Его используют браузер и [нативный загрузчик](../apps/editor-tools/src/bin/asset-index/bsp/source.rs). В `tools/l2-world-extractor/legacy/` остались экспериментальная политика BSP и браузерные расчёты видимости.

## Проверка совместимости

Сравнивайте на одной выборке в разных выходных каталогах. Для пакетов проверяйте класс, путь, ссылки и отказы на неполных данных. Для текстур сверяйте уровни, цветовое пространство и альфу. Для USX сравнивайте координаты, индексы, UV, нормали и слоты материалов. Для выпуска проверяйте холодный и повторный запуск на ПК, Android и iOS.

### Контрольная сверка таблиц V237

На восстановленном клиенте поля таблиц совпали в 1 435 пакетах из 1 437 выбранных файлов. Сверены 308 USX, 675 UTX, 212 UNR, 86 UKX, 74 UAX и 80 U. Всего проверено 164 594 записи импорта и 1 540 957 записей экспорта. Два файла озвучки, `Npcdialog1_eu.uax` и `Npcdialog1_ru.uax`, превышают лимит 256 МиБ. Они в сверку не вошли. Числа относятся к содержимому этого клиента.

Для ручной проверки ссылки см. [переход к Stone004](EDITOR.md#просмотр-состава-пакета).

### Контрольная сверка текстур V238

Проверены 266 уровней 35 текстур восстановленного клиента. Все байты RGBA совпали с результатом экспортёра V238 (исторический файл textures.mjs, ревизия 97a309c). В `GL_sl_tx.utx` проверены 18 уровней BGRA8, в `GL_CV_LOD_T.utx` — 228 DXT1, 6 DXT3 и 6 BGRA8, в `Foliage.utx` — 8 DXT5 объекта № 1. У двух объектов `Engine.Shader` совпали ссылки `Diffuse`, `Opacity` и флаг `TwoSided`.

Проверки HTTP редактора выполняются тестами Cargo после подготовки l2-editor-server. Обычный запуск L2 - Test включает их автоматически.

## Что запускается отдельно

[Компиляция и диагностика BSP](../apps/editor-tools/BSP.md) включают проверку кистей, пересечения лучом, разбиение на ячейки и смешанную сборку.

Из корня проекта выполните `./scripts/build-asset-index.ps1`. Для запуска добавляйте перед именем программы путь `./.local/editor-tools/`. В одной строке таблицы сокращённые подкоманды относятся к той же программе. Например, для проверки UV выполните `./.local/editor-tools/l2-diagnostics.exe usx-uv-audit`.

| Задача | Команда | Условия |
| --- | --- | --- |
| Карта и экспериментальная политика | `l2-diagnostics bsp-prepare MAP POLICY DIR --experimental` | Новый каталог, без установки данных в редактор |
| Ручная проверка BSP | `l2-diagnostics bsp-review-template EDITABLE BSP1 OUT`, `bsp-resolve EDITABLE BSP1 REVIEW DIR [--experimental]`, `bsp-material-catalog REVIEW OUT` | Геометрия должна совпадать с кодированием JSON. Для файла со знаком минус у нулевой координаты сначала проверьте результат bsp-binary. Каталог BMT1 принимает PNG из world/bsp/textures |
| Роли поверхностей | `l2-diagnostics bsp-role-candidate EDITABLE BSP1 OUT --experimental [--surface=ID ...]`, затем `bsp-roles EDITABLE BSP1 REVIEW OUT` | Проверяется соответствие геометрии и порядка. Решение о ролях остаётся за проверяющим |
| Тестовый BSP | `l2-diagnostics bsp-fixture FILE`, `bsp-binary EDITABLE OUT.bsp1`, `bsp-grid DIR` | Синтетический BSP1, кодирование отчёта или сетка из 25 ячеек |
| Сцена и индекс выбора | `asset-index --bsp-game-fixture FILE`, `asset-index --bsp-edit-index DIR DEST` | Отдельный временный проект. Для индекса нужны проверенный V188 и совпадающий установленный BCI1 |
| Нормали, UV и материалы USX | `l2-diagnostics usx-audit [CLIENT]`, `usx-normal-audit [CLIENT]`, `usx-uv-audit [CLIENT]` | Оригинальные пакеты, текущий каталог Content. Вывод JSON |
| Персонажи | `l2-diagnostics character-audit [UKX]`, `character-glb [UKX [DEST]]` | Без пути к пакету используется Fighter.ukx активного клиента. Без DEST экспорт обновляет content/characters/MFighter.glb. Для сверки укажите новый файл |
| Проверка выпуска | `l2-build docker-fixture DIR`, `benchmark MANIFEST TRANSPORT [PREVIOUS]`, `benchmark-http [COUNT BYTES DELAY ROUNDS PARALLELISM]` | Синтетические выпуски с временными ключами. HTTP открывает отдельное соединение для запроса. Время прежнего теста напрямую не сопоставимо |
| Профилировщики | `l2-diagnostics profile-memory editor\|release [PORT] [ROUNDS]`, `profile-lighting [PORT] [SECONDS]` | Интерактивный сеанс Windows, локальный сервер, видимый Chrome. См. [память](CLIENT_MEMORY.md) и [освещение](CLIENT_LIGHTING.md) |

- [World Extractor](../tools/l2-world-extractor/README.md) запускается через `tools/l2-world-extractor/start-extractor.bat`. Порт 8787 обслуживает отдельный режим сервера с `l2-diagnostics archive-job`. Для обычного импорта используйте вкладку «Импорт».
- Для исследования контактов BSP сохранены [проверка Python](../tools/bsp_contact_audit.py) и [тест](../tools/test_bsp_contact_audit.py).

- [Подготовка данных Docker](../crates/l2-build/src/distribution/fixture.rs) вызывается [проверкой контейнера](../deploy/test-container.sh). Утилиты публикации и подписи относятся к выпуску.
- Старые команды HTTPS и отдельные проверки сборки описаны в [инструкции IDEA](INTELLIJ_IDEA.md). Изменения браузерного интерфейса, инфраструктуры и диагностики планируются отдельно от переноса импорта.

## Проверка изменений

Основная команда — **L2 - Test**. Для изменений парсера дополнительно выполните из корня в PowerShell.

```powershell
cargo test --locked -p l2-ue2 -p l2-export -p l2-mesh -p l2-materials
```

Без выбранного клиента часть тестов пропускается. При работе с реальными данными проверьте число пропущенных тестов и откройте результат в редакторе.

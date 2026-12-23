# Roadmap

| Этап | Результат |
|---|---|
| M1.0 | Аудит данных, форматов, toolchain и WebGPU |
| M1.1 | World Core, координаты, asset loading |
| M1.2 | Reference Terrain Engine |
| M1.3 | Terrain Streaming и LOD |
| M1.4 | GPU Terrain Rendering |
| M1.5 | Static Mesh Rendering |
| M1.6 | GPU Vegetation Engine |
| M1.7 | Общая система материалов, Material Editor, PBR и освещение |
| M1.8 | Оптимизация WebGPU/WASM |
| M1.9 | Приёмка World Viewer |
| M2 | Персонажи и скелетные анимации |
| M3 | Подключение существующего L2-сервера |
| M4 | Игровые механики |
| M5 | UI |
| M6 | Advanced Graphics |
| M7 | Полноценный открытый мир |

M1 охватывает автономный просмотр одного и нескольких соседних регионов. Сеть, бой, NPC, полноценная geodata, продвинутая вода и погода выходят за его границы. Применяются [критерии M1](MILESTONE_01.md) и [обязательные мобильные требования](MOBILE_RENDERING.md) на всех этапах. Канонические данные мира сохраняем.

Ход работ и открытые проверки собраны в [задачах](TASKS.md).

## Согласованное расширение перед M1.5
M1.3.2 — единый Asset Manager: SHA-256, версионированный манифест, OPFS, интеграция AssetReader, квоты и обновления. M1.3.3 — Web Workers, планировщик, I/O и вычислительные задачи, адаптивные бюджеты. Полноценная shared-memory сборка WASM — отдельный эксперимент, не обязательное условие запуска.

M1.3.4 — Client Launcher: экран установки до запуска Bevy и сцены, обязательный стартовый набор подготовленных ресурсов, проверка версии и места, возобновляемая установка в OPFS, обновление и проверка готовности. Остальной мир загружается лениво. Состав пакетов определяется зависимостями стартовой сцены; конкретные размеры и политика запуска без OPFS требуют проверки.

## M1.SEC · Изоляция редактора и выпуска

Раздельные сборки, серверы и origins, подпись, CSP, проверка HTTP и состава выпуска, интеграция OPFS и L2PACK, усиление WASM. Авторитетность сервера и аккаунты относятся к M3. Предусмотренная перед M1.5 итоговая [приёмка](PRODUCTION_ACCEPTANCE.md) остаётся открытой. Результаты отдельных проверок записаны в [чек-листе](OWNER_CHECKLIST.md).

## M1.5 / M1.7 — разделение геометрии и материалов
M1.5: BSP original geometry, explicit collision semantics, static mesh import and placement. BMT1/PNG is diagnostic only. M1.7: shared UTX/material audit, texture and material extraction, compiler, common material library for Terrain/BSP/Static Mesh (later characters), GPU texture compression and PBR. Do not build separate production BSP material system. Original formats and supported classes require evidence.

### M1.7 — согласованный план 14.12.2026
[Система материалов и Material Editor](M1.7_MATERIAL_PLAN.md) — обязательный план M1.7. [Аудит Salvation](M1.7_MATERIAL_AUDIT.md). Импорт графов, неизменяемые оригиналы, редактируемые overrides/instances/custom, Legacy/Enhanced, полноценный визуальный редактор и интеграция Asset Manager/L2PACK. Независимые задачи допускаются параллельно BSP; интеграцию согласовать после стабилизации геометрии. Реализованные операции описаны в [редакторе](EDITOR.md). Полная приёмка M1.7 открыта.

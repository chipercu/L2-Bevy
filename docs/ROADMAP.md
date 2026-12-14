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

M1 — автономный просмотр одного и нескольких соседних регионов. Сеть, бой, NPC, полноценная geodata, продвинутая вода и погода вне M1. Первоначальная оценка 8–10 недель была сделана до расширения растительности; требуется переоценка.

## Уточнение M1–M7 (обязательное)
M1.0 mobile WebGPU spike; M1.1 capabilities; M1.2 mobile reference terrain; M1.3 quadtree/HeightPyramid и memory budgets; M1.4 GPU CDLOD; M1.5 static LOD; M1.6 authentic vegetation + basic impostors; M1.7 mobile PBR; M1.8 adaptive quality/dynamic resolution; M1.9 Android/iOS acceptance. M2 animation budgets, M3 reconnect, M4 mass combat, M5 touch/UI/PWA, M6 advanced impostors/wind. См. MOBILE_RENDERING.md. Процедурное изменение оригинального мира вне scope.

## Согласованное расширение перед M1.5
M1.3.2 — единый Asset Manager: SHA-256, версионированный манифест, OPFS, интеграция AssetReader, квоты и обновления. M1.3.3 — Web Workers, планировщик, I/O и вычислительные задачи, адаптивные бюджеты. Полноценная shared-memory сборка WASM — отдельный эксперимент, не обязательное условие запуска.

M1.3.4 — Client Launcher: экран установки до запуска Bevy и сцены, обязательный стартовый набор подготовленных ресурсов, проверка версии и места, возобновляемая установка в OPFS, обновление и проверка готовности. Остальной мир загружается лениво. Состав пакетов определяется зависимостями стартовой сцены; конкретные размеры и политика запуска без OPFS требуют проверки.

## M1.SEC — согласованный этап перед M1.5
Аудит угроз, защита HTTP, подписи релизов, контроль публикации ресурсов, разделение публичного клиента и инструментов, усиление сборки и тестирование. Аккаунты и серверная авторитетность — совместно с M3. Не обещать невозможность извлечения ресурсов браузером.

### M1.SEC — согласованное разделение Dev / Release
Изолированные сборки и серверы, конфигурации IntelliJ, отдельные origins, обязательные подписи и CSP в Production; затем защищённые пакеты L2PACK, интеграция OPFS, усиление WASM, шлюз и итоговая приёмка перед M1.5. См. ADR 039.

### M1.SEC — Linux/Docker, актуализация 2026-12-13
Windows desktop, обязательная Strict CSP, локальный HTTPS и hot deployment приняты владельцем. Linux Docker CI 49159903924 (6fc69edc) успешен: импорт, отказ повреждённого stage и symlink, non-root, RO mounts, hot activation, restart, anti-rollback, Caddy HTTPS smoke. Windows ACL заменён целевой контейнерной изоляцией. Node base закреплён по digest из успешного CI; digest Caddy ещё требуется получить и проверить. Публичный TLS, реальная нагрузка, полноразмерный релиз на Linux и мобильная приёмка остаются открытыми. L2PACK и усиление WASM не считать реализованными. См. LINUX_DEPLOYMENT.md. M1.SEC не закрыт.

## M1.5 / M1.7 — разделение геометрии и материалов
M1.5: BSP original geometry, explicit collision semantics, static mesh import and placement. BMT1/PNG is diagnostic only. M1.7: shared UTX/material audit, texture and material extraction, compiler, common material library for Terrain/BSP/Static Mesh (later characters), GPU texture compression and PBR. Do not build separate production BSP material system. Original formats and supported classes require evidence.

### M1.7 — согласованный план 14.12.2026
[Система материалов и Material Editor](M1.7_MATERIAL_PLAN.md) — обязательный план M1.7. [Аудит Salvation](M1.7_MATERIAL_AUDIT.md). Импорт графов, неизменяемые оригиналы, редактируемые overrides/instances/custom, Legacy/Enhanced, полноценный визуальный редактор и интеграция Asset Manager/L2PACK. Независимые задачи допускаются параллельно BSP; интеграцию согласовать после стабилизации геометрии. Реализация не начата.

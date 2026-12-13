# Mobile-First WebGPU — требования и проектные бюджеты

Один браузерный клиент Rust/Bevy/WebGPU/WASM для Android, iOS и ПК; без отдельных нативных клиентов и без обязательного WebGL fallback. Проверять реальный adapter/device, features, limits и доступность форматов, а не только user agent. При отсутствии WebGPU — понятная диагностика. Совместимость конкретных браузеров и устройств проверяется, не предполагается.

## Профили (предварительные, не результаты замеров)
| Параметр | Low | Medium | High | Ultra |
|---|---:|---:|---:|---:|
| FPS | 30 | 60 | 60 | 120 |
| Render scale | 60% | 75% | 100% | 100% |
| Дальность мира/деревьев, м | 300 | 500 | 1000 | 2000 |
| Дальность травы, м | 25 | 50 | 80 | 120 |
| Доля травы | 25% | 50% | 75% | 100% |
| Текстуры | 512–1K | 1–2K | 2K | 2–4K |
| Тени | минимальные | ближние | полные | улучшенные |
| PBR | упрощённый | упрощённый | полный | полный |
| SSAO | нет | нет | по бюджету | да |
| Объёмный туман | нет | нет | опционально | да |

Все профили сохраняют канонические виды, позиции, масштаб и силуэты деревьев; не удалять случайно деревья ради FPS. Трава — стабильная вложенная выборка оригинальных экземпляров/слоёв, без изменения границ и состава биомов. CDLOD, instancing, базовые impostors во всех профилях. Compute culling включать по измерениям; CPU chunk culling + direct instancing — полноценный fallback. KTX2 с поддерживаемым форматом или fallback, alpha coverage mipmaps, tight cards, упрощённый ветер, ограниченные тени, контроль overdraw.

## Adaptive Quality / Dynamic Resolution
Проектные модули render/{capabilities,quality,dynamic_resolution,budgets,diagnostics}. CapabilityProfile: limits/features/formats; QualitySettings: target_fps, render_scale, terrain_error, vegetation_density/range, shadow_budget, texture_tier; FrameStats: CPU/GPU (если доступно), frame percentiles, upload bytes, estimated residency. QualityManager использует скользящие измерения и hysteresis/cooldown; снижать сначала разрешение 3D, дорогие эффекты и тени, затем детализацию/дальность; не менять канонические данные. UI в полном разрешении; ограничить DPR, проверить resize/orientation. 60% линейного масштаба = 36% пикселей, не гарантия роста FPS. Избегать частого realloc render targets; ручной профиль и авто-режим. Не предполагать доступность GPU timestamps.

## Бюджеты
| Резидентные ресурсы, МиБ | Mobile Low | Mobile Medium | Desktop |
|---|---:|---:|---:|
| Текстуры | 96 | 192 | 512 |
| Геометрия | 48 | 96 | 256 |
| Terrain GPU | 32 | 64 | 128 |
| Vegetation buffers | 16 | 32 | 128 |
| Сумма | 192 | 384 | 1024 |
Это программные стартовые лимиты, не доступная VRAM; отдельно учитывать render targets, WASM heap, staging, браузер и временные буферы. Общий streaming budget имеет приоритет над прежними desktop defaults. LRU, ограничение concurrent requests, upload bytes/frame и spawn work; освобождение handles и отмена stale requests. Не грузить весь мир.

60 FPS = 16.67 ms; предварительное распределение GPU: terrain 2.5, vegetation 3, static meshes 3, characters 2.5, lighting/shadows 2, post/UI 1.5, reserve 2.17 ms. Не суммировать CPU и GPU как последовательные этапы; измерять отдельно. Для 30 FPS бюджет 33.3 ms. Резерв для будущих городов, PvP, осад и эффектов.

## Приёмка и этапы
M1.0: WebGPU smoke test Android/iOS; M1.1 capabilities; M1.2 первый регион на реальном телефоне; M1.3 memory budgets; M1.4 CDLOD; M1.5 static LOD; M1.6 authentic vegetation, basic impostors, overdraw; M1.7 mobile PBR; M1.8 adaptive quality, dynamic resolution, device loss, background/resume; M1.9 обязательная мобильная приёмка. M2 animation budgets; M4 crowd/combat; M5 touch, responsive UI, PWA/cache; M3 reconnect к серверу.
Тестировать реальные Android и iOS устройства, согласовать модели/OS/browser/GPU, resolution, quality, network и сцены (лес, открытая местность, плотная застройка, переход регионов). Цель 30 FPS на поддерживаемом бюджетном устройстве, 60 FPS на современном; 30–60 минут с контролем thermal throttling, P50/P95/P99 frame time, memory trend, device loss, загрузок и визуального качества. Проверить поворот экрана, сворачивание/возврат, слабую сеть, повторный вход. Результаты не считать подтверждёнными до тестов; критерии для конкретных устройств уточнить до приёмки.

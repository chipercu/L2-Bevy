# L2 World Editor

**[Интерактивный макет 01](design/L2-Editor-01.html)** показывает шесть предлагаемых рабочих областей редактора. Откройте файл из локальной копии проекта в браузере. Сервер и сборка не требуются. Чтобы оставить замечание, нажмите `N` и укажите место на макете. Кнопка «Заметки» позволяет скопировать список. Заметки сохраняются в текущем браузере.

## Текущая версия редактора

В браузерном редакторе региона 17_22 доступна [правка сетки BSP](BSP_V225.md) через Инструменты → BSP. Слева расположены разделы и режимы выделения, справа — свойства и история. Для загрузки используйте кнопку в панели, так как сама клавиша F2 также переключает вид рабочего пространства.

Owner direction: evolve the temporary floating diagnostics panel into a Unity/Unreal-inspired docked editor, following the previous project's general workspace layout.

## Workspace
- Top menu and toolbar: selection, transform tools, camera and play/editor modes.
- Left: World Outliner with region, chunk, terrain, static mesh, vegetation and environment hierarchy.
- Center: Bevy WebGPU scene viewport.
- Right: Inspector for selected entities, assets and streaming settings.
- Bottom: Content Browser with folders, search, asset thumbnails; tabs for Console and Performance/benchmarks.
- Resizable, collapsible panels; persist layout locally. Docking and drag/drop can follow later.
- F2 switches editor workspace and unobstructed game view. Keep input isolated from scene when interacting with panels.

## Implementation direction
Keep browser DOM shell separate from Rust editor logic and Bevy runtime. Reuse existing editor bridge and benchmark export. Do not load every asset for thumbnails; use lazy previews and virtualized lists. Editor UI is optional in game mode; original world data remains immutable, edits stored separately. Build workspace shell alongside M1.3, then integrate real streaming diagnostics and asset registry as available. Mobile game view must not depend on desktop editor layout.

This is a design target, not an implemented or accepted feature.

## Workspace shell v1
Implemented fixed CSS grid overlay in web/editor.mjs: outliner, inspector, bottom content/performance tabs, top status, transparent center. Existing command and export bridge retained. Outliner and asset paths are static reference placeholders; no selection or asset registry yet. Canvas still renders full window behind panels; true viewport sizing, adjustable docking and persisted layout remain pending. Verify browser input, F2, tabs and benchmark export locally.

## Scene Viewport
The web window targets #scene-canvas inside the center grid cell. Winit owns backing resolution. F2 keeps the same canvas mounted. Resize using the three separators or arrow keys with a separator focused. Toolbar toggles collapse the panels. The browser stores panel sizes locally under l2-editor-layout-v1. Narrow windows temporarily suppress panels to keep room for the scene. See [owner checks](OWNER_CHECKLIST.md).

## Единый конвейер ресурсов
В **L2 - BSP Editor** вкладка **Asset Compiler** находится под сценой. Доступны [экспорт USX в GLB](STATIC_MESH_IMPORT.md), скачивание готовых моделей и сборка чанков рельефа. Вкладка показывает состояние и журнал последней задачи. Дождитесь окончания сборки перед остановкой IDEA. После пересборки рельефа перезагрузите страницу для проверки новых чанков.

Редактор и компилятор используют один локальный сервер на `127.0.0.1`. Запуск задач проверяет Host, Origin и случайный токен. Публичный HTTPS-сервер не подключает эти маршруты. Отмена задачи и гарантированная остановка дочерних процессов при выходе из IDE пока не реализованы.

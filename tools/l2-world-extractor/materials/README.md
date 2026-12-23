# M1.7 — офлайн-инвентаризация материалов

Запуск из корня проекта (Node.js 22 и Rust 1.95):

```powershell
# Windows
./scripts/build-asset-index.ps1
# Linux
# cargo build --locked -p l2-editor-tools --bin l2-diagnostics
# mkdir -p .local/editor-tools && cp target/debug/l2-diagnostics .local/editor-tools/
node --test tools/l2-world-extractor/materials/*.test.mjs
node tools/l2-world-extractor/materials/inventory.mjs --summary
node tools/l2-world-extractor/materials/inventory.mjs --graphs
```

Последняя команда выводит диагностический JSON-каталог в stdout. Для сохранения использовать локальный непубличный каталог вне assets и web. Вывод содержит исходные свойства и диагностические данные; его нельзя публиковать как ресурсы Production. Исходные пакеты открываются только для чтения.

Контракт каталога `schemaVersion: 1`, `kind: l2-original-material-audit`, `runtimeReady: false`. Это ещё не Material IR и не готовый к рендерингу граф. Узлы содержат нормализованный идентификатор package/full object path, исходные signed refs, SHA-256 пакета и объекта, класс, границы объекта, явные теги и исходные байты, диагностические связи. Отсутствие значения не заменяется default. Неоднозначные идентификаторы не назначаются. Ссылки на объекты вне каталога, явный null и неразрешённые ссылки различаются. Хеш каталога вычисляется по детерминированно отсортированным исходникам и узлам, без временных меток и без самого хеша.

Перечисления читаются из ограниченных сериализованных списков Engine.u и объявлений ByteProperty; ordinal и имя сохраняются как данные оригинала, а не формула рендера. Значения по умолчанию из кандидатов хвоста UClass не применяются. Matrix содержит четыре именованные Plane-структуры; порядок применения UV-преобразований не утверждён. Для текстур без Format сохранены данные о локальной палитре из 256 записей и возможных форматах по размерам mipmaps; исходный Format остаётся отсутствующим. Native payload не исполняется.

Открыто: точный UClass/defaultproperties, неизвестные классы и внешние пакеты, семантика графов и UV, проверка визуального рендера. Документация: docs/M1.7_MATERIAL_PLAN.md и docs/M1.7_MATERIAL_AUDIT.md.

# Переезд на другой компьютер перед V203

> Обновление V232. При работе на основной машине вместо префикса `target/` для сохранённых данных BSP используйте `data/local-archive/bsp-research/`. [Описание переноса](BSP_PROGRESS.md#v232--хранение-результатов-исследований). В тексте ниже оставлены пути на момент V203.

Ветка `dev`, последняя реализация V202 — `48157b6`. V203 согласован как следующая задача, реализация ещё не начата. Первым делом прочитать AGENTS.md и указанные там документы, затем [BSP_PROGRESS.md](BSP_PROGRESS.md) и отчёты [V199](BSP_V199.md), [V200](BSP_V200.md), [V201](BSP_V201.md), [V202](BSP_V202.md).

## Два источника данных

1. Получить актуальный `dev` из GitHub. В проверенной ревизии в Git уже отслеживаются original_unr/17_22.unr, original_unr/17_23.unr, original_system/Engine.u, original_system/Editor.u, высоты, материалы рельефа, инструменты, исходники и конфигурации .run. Не добавлять в Git новые игровые ресурсы или локальные выгрузки.
2. С исходного ПК забрать **один частный архив** `E:\L2-dev\l2-bevy\data\local-archive\L2-Bevy-V203-local.zip` (13 629 503 байта). Вторая копия всего target, data и внешнего клиента для этой сверки не нужна. Архив не хранится на GitHub. Держать отдельную резервную копию, поскольку часть данных после распаковки находится в target и удаляется при cargo clean.

Для нового рабочего каталога в PowerShell указать путь к перенесённому ZIP в первой строке. Распаковывать в корень свежего клона рядом с Cargo.toml. Не перезаписывать рабочую копию с локальными изменениями.

```powershell
$zip = 'D:\Transfer\L2-Bevy-V203-local.zip'
$ErrorActionPreference = 'Stop'
if ((Get-FileHash -LiteralPath $zip).Hash -ne '320f26a4a178a79c8ce4af1c25e3df2cd655aa33000c23bbf79eb75ece3a907f') { throw 'Проверьте копию ZIP' }
git clone --branch dev https://github.com/chipercu/L2-Bevy.git l2-bevy
if ($LASTEXITCODE) { throw 'Не удалось получить dev' }
Set-Location l2-bevy
Expand-Archive -LiteralPath $zip -DestinationPath .
$checks = (Get-Content target/v203-local-sha256.json -Raw | ConvertFrom-Json).PSObject.Properties
if (@($checks).Count -ne 225) { throw 'Неполный список файлов' }
foreach ($item in $checks) {
    if ((Get-FileHash -LiteralPath $item.Name).Hash -ne $item.Value) { throw $item.Name }
}
git status -sb
```

Итог — 225 совпавших файлов плюс список хешей, чистая dev. Если репозиторий уже получен, пропустить клонирование и перейти в его корень после проверки ветки и состояния файлов.

## Что включено

- `bsp-v188-test2.bundle/` — проверяемый комплект кистей, свойств, ролей и операций.
- `assets/world/bsp/visual-preview/` — установленные ресурсы F2, I, H, U и Z. Также включены локальные `assets/world/bsp/chunks/` и `assets/world/prepared-v1/`.
- `target/bsp-v198-verified/` — журнал строгой сборки, роли, проверенная грань и отдельный набор visual-preview. Исполняемые файлы компилятора не нужны.
- `target/v199/` — обе выгрузки T3D, пакеты Editor.u и Engine.u редактора и временный Oren_DEV_T_.u. Ограничения подмены зависимости описаны в V199.
- `target/v201/zones.json`, снимки `target/bsp-v202-installed-*.png` и локальный профиль `target/bsp-test-profile.toml`.

## Среда и проверка

Для анализа достаточно Git, Node.js и Python 3. На исходной машине использованы Node.js 22.16.0 и Python 3.13.3. Из корня проекта запустить по отдельности, проверяя код выхода.

```powershell
node tools/l2-world-extractor/legacy/bsp-t3d-audit.mjs original_unr/17_22.unr bsp-v188-test2.bundle target/v199/out/myLevel.t3d original_system/Engine.u target/v199/L2Editor/Engine.u
node tools/l2-world-extractor/legacy/bsp-zone-audit.mjs original_unr/17_22.unr bsp-v188-test2.bundle target/v199/out/myLevel.t3d
python -B tools/bsp_contact_audit.py bsp-v188-test2.bundle target/bsp-v198-verified/compile.log
```

На исходной машине распаковка проверена в отдельном каталоге с необходимыми отслеживаемыми файлами из Git. Совпали все хеши, 1067 слов поверхностей, анализ зон и контактов прошёл, повторный экспорт BZP1 совпал побайтно. Запуск на другом компьютере ещё не проверен.

Для сборки под Windows нужны Rust 1.95.0 с Cargo и rustfmt, инструменты MSVC и Windows SDK, цель WASM, wasm-bindgen-cli 0.2.130 по Cargo.lock и браузер с WebGPU. После установки Rust через rustup выполнить из корня проекта.

```powershell
rustup toolchain install 1.95.0 --component rustfmt --target wasm32-unknown-unknown
rustup override set 1.95.0
cargo install wasm-bindgen-cli --version 0.2.130 --locked
.\test-client.bat
```

Для запуска в IDEA см. [INTELLIJ_IDEA.md](INTELLIJ_IDEA.md). Сборка заново создаст web/pkg. Штатный запуск требует VITE_SSL_DIR с certificate.key, certificate.crt, certificate_ca.crt и доступного HTTPS-имени VITE_PUBLIC_HOST. Проверить маршрутизацию и порты 8030/8031. Закрытых ключей в архиве нет. Настроить HTTPS отдельно, не публиковать секреты в Git или чате.

Для повторного экспорта UCC дополнительно понадобятся копия `E:\L2-dev\soft\L2Editor` и ресурсы из `E:\L2-dev\Salvation\SERVER\Eternity Salvation` (Maps, Textures, StaticMeshes, Sounds, Animations, SysTextures). Настроить пути в копии UT2003.ini по V199. Для работы по готовым T3D эти каталоги не требуются.

## Задание V203

Сопоставить оригинальную геометрию Model400 из Z с точной реконструкцией из комплекта V198. Сначала проверить происхождение полигонов по brush_ref и polygon_index, границы и покрытие в одной системе координат. Выделить отсутствующие и лишние участки, отличия триангуляции и расхождения контактов 151/299 и 272/309. На одинаковых ракурсах проверить швы и тонкие грани. Не смешивать следующие выборки.

| Набор | Треугольников |
|---|---:|
| Z, полная диагностическая триангуляция Model400, включая портальные поверхности | 7384 |
| Установленный F2 → I, твёрдая часть BCI1 | 9540 |
| target/bsp-v198-verified/visual-preview/diagnostic-collision.bci1, твёрдая часть | 9548 |

Разница количества треугольников не доказывает потерю геометрии. Сохранить строгий отказ 151/299, исходные координаты, установленный F2 и отдельную роль Z. Не подменять каноническую геометрию, не включать автоматическое отсечение и не переходить к Static Mesh до приёмки. Задачи проекции порталов V201 и проверки на реальных телефонах остаются открытыми.

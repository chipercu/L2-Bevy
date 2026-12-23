# Запуск в IntelliJ IDEA

[Импорт оригинальных данных и сборка](STORAGE.md). Запуск через `scripts/run-ide.ps1` собирает недостающие игровые файлы из подготовленного Content. Отсутствующие исходники импортируйте из оригинального клиента.

## Первый запуск на Windows

1. На том ПК, где будет работать браузер, открыть корень проекта с `Cargo.toml`. В существующем клоне с чистой рабочей копией выполнить `git switch dev`, затем `git pull --ff-only origin dev`. Для нового клона использовать `git clone --branch dev https://github.com/chipercu/L2-Bevy.git`.
2. Проверить каталог `content/Maps/17_22/BSP/base/`. Старый путь `assets/world/bsp/visual-preview/` из архива V224 читается, если новой базы ещё нет. Для автоматической загрузки нужны `visual-solids.bsv1`, `visual-surfaces.bsv1`, `diagnostic-collision.bci1` и `surface-triangles.bscsv`. Для проверки зон и сборки игрового пакета нужен также `zones.bzp1`. Чтобы включить BSP в релиз, выберите исходный клиент в настройках и нажмите «Сохранить и собрать» в редакторе BSP. Эти частные данные отсутствуют в Git. Если каталога нет, перенести с рабочего ПК `data/local-archive/L2-Bevy-BSP-V224.zip` и распаковать в корень проекта рядом с `Cargo.toml`. Не заменять собственные изменённые файлы. Контрольная сумма SHA-256 архива `BF43C86C9F8BC140C1F751FB4ED835D1A14060DB3EE78DF9B874EFDECE0D69E4`.
3. Запуск и тесты работают без Node.js. Для браузерных проверок нужен Chrome или Edge. Для сборки нужны Rust 1.95 с Cargo и rustfmt, цель WASM, wasm-bindgen-cli из Cargo.lock и плагин Shell Script. Для установленного rustup при отсутствии компонентов выполнить из корня проекта следующие команды.

```powershell
rustup toolchain install 1.95.0 --component rustfmt --target wasm32-unknown-unknown
rustup override set 1.95.0
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

4. На удалённом ПК откройте IDEA и браузер в той же сессии рабочего стола. Выберите одну из трёх конфигураций. При появлении лишних конфигураций сравните список с файлами в `.run/` и выполните `git worktree list`. IDEA может обнаружить файлы `.run/*.run.xml` во вложенной рабочей копии, даже если каталог исключён из Git. Храните дополнительные рабочие копии рядом с проектом. Перемещайте их командой `git worktree move`, чтобы сохранить локальные изменения. После переноса синхронизируйте проект с диском.

| Что выбрать | Результат |
| --- | --- |
| **L2 - Run Client** | Локальная сборка `web-dev`, каталог ресурсов Rust и редактор на `http://127.0.0.1:8030/`. Порт задаёт `VITE_DEV_PORT`. |
| **L2 - Run Release** | Оптимизированная сборка с `game-client`, аудит WASM, подготовка `target/release-preview/distribution` и запуск на `http://127.0.0.1:8033/`. Порт задаёт `L2_PREVIEW_PORT`. Нажмите «Установить», дождитесь проверки файлов и выберите «Играть». |
| **L2 - Test** | Проверки конфигураций, каталога, редактора, Rust и обоих вариантов WASM. |

Используйте **Stop** перед повторным запуском. Сертификаты не нужны. Сборка и тесты форматируют Rust. Локальная проверка релиза использует отдельный неподписанный пакет только на обратной петле. Установка хранится в OPFS для текущего адреса и профиля браузера. Подписанный выпуск описан ниже.

В [редакторе](EDITOR.md) BSP загружается автоматически. Начиная с V226 нужен также `surface-triangles.bscsv`. При отсутствии файлов BSP можно отдельно работать с [моделями](STATIC_MESH_IMPORT.md). Укажите папку клиента через «Настройки редактора → Источники ресурсов». Для экспорта откройте «Импорт» под сценой. Список ресурсов обновляется при смене источника. Для замены материалов уже открытой сцены BSP перезапустите локальный редактор. После пересборки рельефа обновите страницу.

## Размер кэша сборки

В Windows для собственных модулей профиля `dev` сохраняются номера строк. Отладочные символы зависимостей отключены. В отладчике может не хватать информации о переменных. Профили `web-dev` и `release` остались прежними. При первом переходе на новый профиль Cargo пересоберёт нативные зависимости.

На основном ПК фоновая проверка IDEA задаёт полный путь к `rustc.exe`. Переход от этого значения `RUSTC` к пустому запускает повторную генерацию файла `cpufeatures` и сборку зависимых модулей. **L2 - Test** использует путь из текущего окружения для нативных проверок и сохраняет явно заданный `RUSTC`. При ручном запуске нативных команд в отдельном PowerShell с той же установкой Rust выполните в начале сеанса

```powershell
if (!$env:RUSTC) { $env:RUSTC = (Get-Command rustc.exe -CommandType Application | Select-Object -First 1).Source }
```

Для запуска сборки браузера используйте конфигурацию IDEA с исходным окружением. Переменную не нужно добавлять в системные настройки Windows.

При сборке из **Run Client**, **Run Release** и **Test** скрипт `scripts/maintain-build-cache.ps1` выполняет обслуживание не чаще раза в сутки после успешного прохода. Он проверяет стандартный `target` рядом с `Cargo.toml`. Удаляются только помеченные временем HTML-отчёты Cargo и целые записи `incremental` старше 30 дней по времени последнего изменения. Занятые профили, ссылки, каталоги с неизвестными файлами, библиотеки и релизные пакеты пропускаются. Режим `-Only` не запускает обслуживание. Отдельных фоновых задач нет.

В терминале из корня проекта можно сначала посмотреть список кандидатов. Вторая команда применяет те же правила сразу.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/maintain-build-cache.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/maintain-build-cache.ps1 -Apply
```

Для проверки редактора на готовом WASM достаточно `scripts/run-ide.ps1 -Only`. В **Test** команда `cargo check --all-targets` проверяет все примеры, а исполняемые тесты собираются для библиотеки, приложения, интеграционных проверок и `bsp_preview`. Если в другом примере появятся тесты, добавьте его в `scripts/test-client.ps1`.

## Как работает повторная сборка

Профиль `web-dev` использует инкрементальную компиляцию, 16 единиц генерации кода и отключённый LTO. Для зависимостей задано `opt-level = 3`. Cargo проверяет актуальность артефактов. Скрипт [build-web.ps1](../scripts/build-web.ps1) повторно запускает wasm-bindgen, если меняются WASM или параметры подготовки. После изменения файлов обновите страницу. Автоматической перезагрузки нет.

## Дополнительные команды

Команды ниже выполняются по отдельности из корня проекта в терминале IDEA. Каждая открывает отдельный процесс PowerShell с теми же параметрами, что использовались в конфигурациях IDE.

| Задача | Команда |
| --- | --- |
| Открыть уже собранный редактор с компилятором ресурсов | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/run-ide.ps1 -Only` |
| Только форматирование и проверка WASM | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/check-client.ps1` |
| Проверить безопасность на синтетических данных | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/test-production-security.ps1` |

## Локальный Production

**Для запуска уже активированной версии** достаточно `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/run-production.ps1`. Нужны внешний каталог состояния `L2_PRODUCTION_STATE` и доверенный публичный ключ `L2_RELEASE_PUBLIC_KEY`. По умолчанию сервер доступен на `http://127.0.0.1:8032/`.

**Для выпуска новой версии** сначала выполните `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/build-web.ps1 -Profile release` и дождитесь успеха. Затем выберите одну строку ниже. Эти команды подписывают, публикуют и активируют новую версию. Дополнительно нужны `L2_RELEASE_SIGNING_KEY` и `L2_PRODUCTION_STAGE`. Ключи и каталоги релизов храните за пределами проекта. Во время публикации не запускайте вторую сборку или публикацию.

| Состояние сервера | Команда |
| --- | --- |
| Остановлен | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/deploy-production.ps1` |
| Уже работает | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/deploy-production.ps1 -Hot` |

Скрипт выбирает следующий номер и новый каталог рядом с `L2_PRODUCTION_STAGE`. При первом запуске оставьте терминал открытым. Горячее обновление запускайте в другом терминале. Для [L2PACK](L2PACK.md) добавьте `-L2Pack` в конец выбранной команды.

### Ручная приёмка

При проверке отдельных этапов вместо `deploy-production.ps1` можно выполнить публикацию и активацию вручную. Задайте возрастающий `L2_RELEASE_SEQUENCE` и новый `L2_PRODUCTION_STAGE`. После успешной публикации активируйте тот же каталог. Работающий сервер сам проверит новую версию. Если сервер остановлен, запустите его через `run-production.ps1`.

| Действие | Команда |
| --- | --- |
| Опубликовать подписанную сборку | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/publish-production.ps1` |
| Активировать опубликованную версию | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/activate-production.ps1` |
| При работающем сервере на 8032 запустить Caddy на 8443 | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/run-https-proxy.ps1` |
| Проверить TLS и заголовки при запущенном прокси | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/test-production-tls.ps1` |
| Посмотреть права доступа Windows | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/audit-production-acl.ps1` |

Подробные сценарии приведены в [приёмке Production](PRODUCTION_ACCEPTANCE.md) и [проверке обновления L2PACK](M1.SEC_DESKTOP_RUNBOOK.md).

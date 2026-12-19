# Запуск в IntelliJ IDEA

## Редактор BSP на другом компьютере с Windows

1. На том ПК, где будет работать браузер, открыть корень проекта с `Cargo.toml`. В существующем клоне с чистой рабочей копией выполнить `git switch dev`, затем `git pull --ff-only origin dev`. Для нового клона использовать `git clone --branch dev https://github.com/chipercu/L2-Bevy.git`.
2. Проверить каталог `assets/world/bsp/visual-preview/`. Для F2 и I нужны `visual-solids.bsv1`, `visual-surfaces.bsv1` и `diagnostic-collision.bci1`. Если они уже есть с V203, сохранить их. Для U и Z нужны также `surface-triangles.bscsv` и `zones.bzp1`. Эти частные данные отсутствуют в Git. Если каталога нет, перенести с рабочего ПК `data/local-archive/L2-Bevy-BSP-V224.zip` и распаковать в корень проекта рядом с `Cargo.toml`. Не заменять собственные изменённые файлы. Контрольная сумма SHA-256 архива `BF43C86C9F8BC140C1F751FB4ED835D1A14060DB3EE78DF9B874EFDECE0D69E4`.
3. Нужны Node.js, Rust 1.95 с Cargo и rustfmt, цель WASM, wasm-bindgen-cli из Cargo.lock и плагин Shell Script. Для установленного rustup при отсутствии компонентов выполнить из корня проекта следующие команды.

```powershell
rustup toolchain install 1.95.0 --component rustfmt --target wasm32-unknown-unknown
rustup override set 1.95.0
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

4. В IDEA выбрать **L2 - BSP Editor** и нажать **Run**. Браузер откроет `http://127.0.0.1:8030/` на этом же ПК. Порт можно изменить через `VITE_DEV_PORT`. Сертификаты не требуются. Слева выбрать [Инструменты → BSP](BSP_V228.md) или [Static Mesh](STATIC_MESH_IMPORT.md). Отсутствие файлов предпросмотра BSP вызывает предупреждение и позволяет запустить экспорт моделей. Для остановки нажать **Stop**.

Начиная с V226 для редактора нужен также `surface-triangles.bscsv` из архива V224. Дополнительный каталог с UTX можно указать в переменной окружения `L2_BSP_TEXTURE_DIR` перед запуском. Кнопка «Сохранить и собрать» создаёт версию в `data/bsp-project/17_22/`. Для запуска сохранённого региона на том же компьютере открыть `http://127.0.0.1:8030/?bsp=game` при работающем локальном сервере.

Если конфигурация ещё не появилась, переоткрыть проект или запустить из терминала IDEA `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/run-ide.ps1 -LocalBsp`. Для переноса собственных правок использовать экспорт и импорт JSON. Хранилище браузера зависит от компьютера, профиля и адреса сайта.

Для [проверки размещений Static Mesh](STATIC_MESH_IMPORT.md) используйте ту же локальную конфигурацию **L2 - BSP Editor**. Дополнительную папку с оригинальными файлами USX укажите в `L2_STATIC_MESH_DIR`. Перезапустите конфигурацию после изменения набора пакетов.

## Обычный запуск с HTTPS

**Для просмотра через HTTPS используйте `L2 - Run Client`.** Откройте корень проекта, выберите эту конфигурацию и нажмите **Run**. Сборка, HTTPS-сервер и открытие браузера входят в один запуск. Для проверки BSP после загрузки сцены нажмите **F2**, затем **I** для сравнения сеток.

| Что нужно | Что выбрать | Результат |
| --- | --- | --- |
| Запустить клиент с последними изменениями | **L2 - Run Client** | Сборка `web-dev` в `web/pkg`, клиент и редактор в браузере |
| Проверить изменения | **L2 - Test** | Форматирование, проверка и тесты Rust, проверка WASM/WebGPU |
| Подготовить релиз | **L2 - Build Release** | Оптимизированная сборка и аудит WASM в `target/release-web/pkg`. Публикация выполняется отдельно |

Каждый пункт запускается самостоятельно. Перед повторным запуском клиента нажмите **Stop**. После изменения Rust снова выполните **Run Client**. После замены внешних ресурсов обычно достаточно обновить страницу. **Run Client** и **Test** запускают `cargo fmt --all`, поэтому могут изменить форматирование локальных файлов.

## Первый запуск

Нужны плагин **Shell Script**, Windows PowerShell, Node.js, Cargo, цель `wasm32-unknown-unknown` и версия `wasm-bindgen` из `Cargo.lock`. Если список конфигураций не обновился, переоткройте проект. Общие конфигурации находятся в `.run/`.

В **L2 - BSP Editor** откройте нижнюю вкладку **Asset Compiler**. Экспорт USX в GLB и сборка чанков работают на порту редактора (по умолчанию 8030). На удалённом компьютере запускайте конфигурацию и браузер в одной сессии рабочего стола. Порядок проверки описан в [инструкции по Static Mesh](STATIC_MESH_IMPORT.md).

Для HTTPS сохраните локальные настройки `VITE_*`. В `VITE_SSL_DIR` должны быть `certificate.key`, `certificate.crt` и `certificate_ca.crt`. Экспорт через публичный HTTPS отключён. Если порт занят после **Stop**, проверьте, какой процесс его удерживает.

## Дополнительные команды

Команды ниже выполняются по отдельности из корня проекта в терминале IDEA. Каждая открывает отдельный процесс PowerShell с теми же параметрами, что использовались в конфигурациях IDE.

| Задача | Команда |
| --- | --- |
| Открыть уже собранный редактор с компилятором ресурсов | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/run-ide.ps1 -Only -LocalBsp` |
| Только форматирование и проверка WASM | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/check-client.ps1` |
| Проверить безопасность на синтетических данных | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/test-production-security.ps1` |

## Локальный Production

**Для запуска уже активированной версии** достаточно `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/run-production.ps1`. Нужны внешний каталог состояния `L2_PRODUCTION_STATE` и доверенный публичный ключ `L2_RELEASE_PUBLIC_KEY`. По умолчанию сервер доступен на `http://127.0.0.1:8032/`.

**Для выпуска новой версии** сначала запустите **L2 - Build Release** и дождитесь успеха. Затем выберите одну строку ниже. Эти команды подписывают, публикуют и активируют новую версию. Дополнительно нужны `L2_RELEASE_SIGNING_KEY` и `L2_PRODUCTION_STAGE`. Ключи и каталоги релизов храните за пределами проекта. Во время публикации не запускайте вторую сборку или публикацию.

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

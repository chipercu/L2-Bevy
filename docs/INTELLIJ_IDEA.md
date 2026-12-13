# IntelliJ IDEA workflow

Open the repository root and use the shared configurations in .run/ (Shell Script plugin required). Windows PowerShell, Cargo, wasm-bindgen and Node.js must be available as before. Existing BAT files remain supported.

| Configuration | Action |
| --- | --- |
| L2 - Run Client | Incremental web-dev build, HTTPS server and browser |
| L2 - Run Only | Serve existing WASM without rebuilding |
| L2 - Check | WASM cargo check |
| L2 - Test | Existing full test script |
| L2 - Release | Optimized WASM build only |

Use Run Client for normal development; no separate Check is required. Stop before restarting. The IDE runner keeps PowerShell alive and starts Node in the same console; its finally block stops only its own server. IDE forced termination may bypass cleanup; verify port 8030 is released on your installation. Never kill unrelated processes automatically.

Existing VITE_* environment variables, certificate location, public domain and ports are preserved. No certificates are stored in the repository. If the Windows PowerShell path differs, adjust the interpreter locally. The Shell Script plugin must recognize the shared XML configurations; if absent, enable it and reopen the project.

Local acceptance: pull dev, select Check and run; select Run Client, verify browser and console, Stop, then Run Only and verify the port can be reused. Release and full Test are optional for ordinary edits. Windows/IDE execution has not yet been verified.

Run Client, Check and Test automatically run cargo fmt --all before compilation; Test also retains the strict formatting check. Run Only does not modify sources. Formatting changes tracked files locally: review git diff before pulling or committing; do not discard unrelated edits. CI/release checks can still enforce formatting without modifying files.

## Раздельный Release
L2 - Build Release (также прежний L2 - Release) пишет target/release-web/pkg, Dev сохраняет web/pkg. L2 - Publish Release требует локальные переменные L2_RELEASE_SIGNING_KEY, L2_RELEASE_PUBLIC_KEY, L2_RELEASE_SEQUENCE, L2_PRODUCTION_STAGE (новый внешний каталог с существующим родителем). Не хранить секреты в общих конфигурациях. L2 - Run Production запускает выбранный готовый каталог на loopback:8032; TLS-прокси пока не настроен. Старые Dev-конфигурации и адрес пока сохранены. Не запускать одновременно несколько публикаций или сборку Release во время публикации. Переключение версии требует перезапуска Production. Проверка Windows ожидается.

### Активация Production
Создать отдельный внешний каталог состояния и задать L2_PRODUCTION_STATE. После Publish Release выполнить L2 - Activate Production с теми же L2_PRODUCTION_STAGE и L2_RELEASE_PUBLIC_KEY. Затем перезапустить L2 - Run Production, который читает active.json. Активация не останавливает работающий сервер. Номер должен строго увеличиваться. Защитить каталог состояния и релизов правами ОС.

Production Run также требует L2_RELEASE_PUBLIC_KEY: сервер проверяет подпись и срок действия дескриптора до открытия порта. Использовать доверенный внешний публичный ключ, а не ключ из каталога публикации.

Сервер читает active.json самостоятельно: ручной запуск теперь node scripts/serve-production.mjs <external-state-directory> <public-key.der>. Номер и идентификатор активной версии должны совпадать с подписанным дескриптором.

### Актуализация Production
После первой активации backend автоматически проверяет новый active.json примерно раз в секунду и переключается только после полной проверки. Перезапуск для обычной активации не требуется. accepted.json сохраняет порог принятой версии. Для проверки строгой CSP и полного сценария см. [PRODUCTION_ACCEPTANCE.md](PRODUCTION_ACCEPTANCE.md). Предыдущие указания о необходимости перезапуска при каждом переключении устарели.

# L2PACK v1 — проект формата

Статус: интегрирован в opt-in Production L2PACK; локальная cold/warm/hot приёмка 28/28 по OWNER_CHECKLIST. Частичное обновление в браузере ещё не принято. Цель: уменьшить число HTTP запросов для небольших ресурсов, сохранив проверку SHA-256, дедупликацию OPFS и ленивый стриминг. Не шифрование и не DRM: браузер получает открытые байты.

## Контракт
Существующие manifest schema 1/2 и логические packages остаются неизменными до отдельной миграции. L2PACK — физический транспорт, не замена логическим пакетам Launcher. Индекс транспорта должен быть связан с подписанным descriptor; неподписанный индекс не является доверенным.
Предлагаемый бинарный формат: magic L2PK, uint32 LE version=1, uint32 LE count, uint32 LE reserved=0; затем count записей по 48 байт: SHA-256 (32 raw bytes), offset uint64 LE, length uint64 LE. Payload без сжатия, последовательный, без промежутков; записи отсортированы по digest, уникальны. Offset абсолютный от начала файла. Нулевые ресурсы допустимы. Максимум 4096 записей и 16 MiB полного пакета для первого эксперимента. Крупные ресурсы остаются отдельными blobs.
Проверять границы, безопасные целые, порядок, отсутствие пересечений, точный размер, хеш каждого извлечённого ресурса. Полный пакет имеет SHA-256 в подписанном транспортном индексе. OPFS хранит проверенные отдельные blobs по прежним digest; не дублировать постоянный кеш пакетом.
## Этапы
1. Чистый codec и тесты повреждений/детерминизма.
2. Offline benchmark на копиях подготовленных ресурсов, без изменения исходников.
3. Подписанный индекс и серверный allowlist.
4. Ограниченный fetch/worker и OPFS integration, fallback на blobs.
5. Сравнение холодного/тёплого запуска, памяти и числа запросов.
Лимиты предварительные, корректировать по измерениям. Range и компрессия не входят в v1. Не менять текущий production transport до тестов и приёмки.

## Offline benchmark
После l2-build packs выполнить `.local/editor-tools/l2-build.exe benchmark <distribution>/manifest.json <output>/transport.experimental.json`. JSON сравнивает отдельные blobs и полные пакеты для пяти сценариев. Частичный кеш и sparse выборка детерминированы по digest, не отражают реальный маршрут камеры. Не измеряет задержки, память, HTTP/2 multiplexing или повторные попытки.

Экспериментальная публикация: `.local/editor-tools/l2-build.exe publish production --l2pack` с существующими signing env. Все blobs сохраняются. Без флага прежний транспорт. Не включать в штатный deploy до браузерной приёмки.

Для Windows используйте `deploy-production.ps1 -L2Pack` при первом запуске и `deploy-production.ps1 -Hot -L2Pack` для обновления работающего сервера. [Команды для терминала IDEA](INTELLIJ_IDEA.md). Для Linux переносится готовый подписанный пакет по инструкции [LINUX_DEPLOYMENT.md](LINUX_DEPLOYMENT.md).

Benchmark: поля clientRequests/clientBytes/clientExtraBytes моделируют последовательную установку OPFS только required-only packs; lazy streaming использует blobs. Старые packRequests/packBytes показывают гипотетическую загрузку целых пакетов. partial-launcher моделирует частично прогретый кеш. Это расчёт payload, не замер HTTP overhead, времени или памяти.

HTTP microbenchmark: `.local/editor-tools/l2-build.exe benchmark-http` запускает временный loopback HTTP/1.1 сервер, сравнивает последовательные GET blobs и одного пакета с SHA-256, 128 x 4096 bytes, 5 ms искусственной задержки на запрос, три раунда с чередованием порядка. JSON содержит фактические requests, payloadBytes и elapsedMs. Не включает OPFS, TLS, HTTP/2, заголовки в подсчёте байтов или реальные ресурсы мира. Не использовать как прогноз производительности production.

Первый HTTP microbenchmark CI 49163650765: sequential blobs 792.856/731.343/727.954 ms, pack 14.532/19.710/10.891 ms; медианы 731.343 и 14.532 ms (50.3x), 128 vs 1 GET, 524288 vs 530448 payload bytes. Не production benchmark. Следующая версия добавляет parallel-blobs (6 workers по умолчанию), циклический порядок трёх режимов; результаты ожидаются.

Parallel HTTP CI 49163775655: median sequential 736.257 ms, parallel(6) 165.462 ms, pack 16.297 ms (10.15x vs parallel). Synthetic loopback only.

Compiler prioritizes required packages before optional packages, including shared digest aliases. Schema 1 treats regional terrain/chunks/ and legacy world/prepared-v1/ paths as optional, matching installationPlan. Package boundaries remain separate; this does not guarantee stable grouping after insertions or deletions.

Oversized logical groups now split recursively by digest prefix. Unaffected sibling buckets retain their identity; crossing split/merge thresholds can change several packs. Codec and Docker CI 49165480920/49165481122 passed.

Incremental update model: `.local/editor-tools/l2-build.exe benchmark new-manifest.json transport.experimental.json old-manifest.json`. The release-update-launcher scenario assumes all previous required digests remain cached, no optional downloads, no eviction or retries. Reports new required payload and full-pack overhead; not actual browser traffic. New regression CI pending.

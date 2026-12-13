# Linux Production (Docker Compose)

Предварительная инструкция, до успешной интеграционной приёмки.
Требуются Linux, Docker Engine с Compose v2, GNU coreutils, доверенный оператор с доступом к Docker (эквивалент root), DNS домена и входящие TCP 80/443.

## Подготовка
В каталоге checkout ветки dev:
```sh
export L2_DATA_DIR=/opt/l2-data
export L2_DOMAIN=game.example.com
sudo install -d -m 0755 "$L2_DATA_DIR" "$L2_DATA_DIR/trust" "$L2_DATA_DIR/releases" "$L2_DATA_DIR/incoming"
sudo install -d -m 0750 -o 1000 -g 1000 "$L2_DATA_DIR/state"
```
Заменить домен на собственный. Передать владение incoming и releases доверенному оператору, не backend. Если UID оператора 1000, выбрать отдельную учётную запись оператора или адаптировать UID контейнера. Docker mounts защищают backend от записи в releases даже при совпадении UID. Скопировать только public.der в trust с правами чтения 0644. Приватный ключ остаётся у издателя. Не копировать Windows state.

## Публикация
Передать готовый подписанный stage целиком, включая .production-ready, в incoming/release-0001. Завершить передачу до импорта. Не изменять опубликованные файлы.
```sh
docker compose -f deploy/compose.yaml build
sh deploy/import-release.sh release-0001
sh deploy/activate.sh release-0001
docker compose -f deploy/compose.yaml up -d
docker compose -f deploy/compose.yaml ps
docker compose -f deploy/compose.yaml logs backend proxy
```
Для обновления повторить import и activate с новым каталогом и возрастающим подписанным sequence. Не пересобирать образ при обновлении только ресурсов.

## Эксплуатация
Сохранять state, trust и releases вместе; не восстанавливать старый accepted.json для обхода anti-rollback. При сбое выпуска публиковать исправленный релиз с большим sequence. Не удалять активные или удерживаемые предыдущие версии. При оставшейся .import-lock или activation.lock сначала убедиться в отсутствии выполняющихся операций; только затем удалить пустой lock-каталог. Не удалять volumes Caddy при обычном обновлении.

Проверить HTTPS, заголовки CSP/COOP/COEP/CORP, Launcher, WebGPU, горячее обновление и перезапуск. Healthcheck диагностический: Docker restart policy не перезапускает unhealthy контейнер автоматически. Публичный TLS, реальная нагрузка и восстановление после аварии пока не приняты. Теги образов не закреплены digest.

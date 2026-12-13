# l2-bevy

Клон клиента **Lineage II** на **Bevy 0.19** + **WebGPU / WASM**.

Цель — современный клиент с улучшенным внешним видом. Референс поведения, координат и ship-ассетов — соседний [`l2-client`](../l2-client) (и его деплой на fuzzy-app.ru). Ассеты сюда копируются по мере нужды, не монтируются из чужого дерева.

## Сейчас

- Reference Terrain двух регионов 17_22 и 17_23, свободная камера и материал M1.2.5. После нового экспорта выполните `prepare-terrain-materials.bat` (Node 22.16+).
- Браузер: тот же URL, что у `l2-client` — **https://fuzzy-app.ru/** (порт `8030`, SSL из `VITE_SSL_DIR`).
- Desktop: `cargo run` (без HTTPS-оболочки).

Одновременно с `l2-client` на том же порту не поднять — останови один, запусти другой.

## Запуск (как у l2-client)

```text
start-client.bat
```

Режимы работы:

- `start-client.bat` — быстрый профиль web-dev, Cargo проверяет актуальность, wasm-bindgen пропускается при неизменном WASM. Затем HTTPS и браузер.
- `start-client-only.bat` — запуск готового WASM без Rust-инструментов.
- `test-client.bat` — проверка форматирования, native check/test и WASM check. Для исправления форматирования: `cargo fmt --all`.
- `build-release.bat` — оптимизированная сборка в web/pkg, без запуска сервера. Для просмотра используйте start-client-only.bat.

Первая сборка web-dev создаёт отдельный кэш. Не удаляйте target между итерациями. Закройте предыдущий сервер перед запуском. Режимы web-dev и release используют общий web/pkg; при переключении он обновляется. Изменения внешних assets не требуют Rust-сборки, но могут требовать перезагрузки страницы.

## Дальше (ориентир)

Текущая приёмка — M1.2.5. Клавиши B и N сравнивают три режима на обзорной камере и у стыка. F9 показывает маски 1–8 и число активных слоёв. O переключает проверяемую гипотезу о порядке смешивания. Методика приведена в [отчёте M1.2.5](docs/M1.2.5_OPTIMIZATION.md).

## Управление камерой

| Клавиша / мышь | Действие |
| --- | --- |
| ПКМ (удерж.) или `M` | Захват курсора |
| Мышь | Обзор |
| WASD | Горизонталь |
| Q / E | Вверх / вниз |
| Shift | Ускорение |
| Колесо | Скорость |

## Сборка

```powershell
# Desktop
cargo run

# WASM + WebGPU → web/pkg (то же, что npm run build)
.\scripts\build-web.ps1
```

Нужны: Rust **1.95** (Bevy 0.20+ требует 1.97 — пока 0.19), target `wasm32-unknown-unknown`, `wasm-bindgen-cli` **0.2.130**, Node для `serve.mjs`, сертификаты как у `l2-client` (`VITE_SSL_DIR`, по умолчанию `C:/Users/chipe/Desktop/SSL-SERT/ssl-fuzzy-app`).

У `l2-client` часто pinned `wasm-bindgen` **0.2.128** — перед его сборкой:

```powershell
cargo install wasm-bindgen-cli --version 0.2.128 --locked --force
```

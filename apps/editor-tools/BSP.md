# Диагностика BSP

В Windows запустите из корня проекта `./scripts/build-asset-index.ps1`. При обновлении со старой версии пересоберите инструменты до первого вызова. Для всех команд ниже используется `./.local/editor-tools/l2-diagnostics.exe`. Вне Windows для автономных команд можно использовать `cargo run --locked -p l2-editor-tools --bin l2-diagnostics --` перед именем команды.

## Проверка без игровых данных

Укажите новый каталог. Команды отказываются перезаписывать существующие результаты.

```powershell
$tool = './.local/editor-tools/l2-diagnostics.exe'
& $tool bsp-grid target/test-grid
& $tool bsp-collision target/test-grid/0_0.bsm1 1 10 1 0 -1 0 20
& $tool bsp-partition target/test-grid/0_0.bsm1 target/test-cells 128
cargo test --locked -p l2-editor-tools --bin l2-diagnostics --test bsp_cli
cargo test --locked --test bsp_preview
```

Для интерактивного опыта с синтетическими кистями используйте `cargo run --locked --example bsp_editor`. Тесты истории и дверного проёма выполняются без окна.

## Команды

| Вызов | Результат |
|---|---|
| `bsp-diagnose GEOMETRY REPORT.tsv` | Объём, замкнутость, ошибки граней и результаты проверок по кистям |
| `bsp-repair-audit GEOMETRY REPORT.tsv [TOLERANCE]` | Кандидаты ремонта без изменения исходника. Допуск сварки задаётся в исходных единицах UE |
| `bsp-inspect-failures GEOMETRY` | Вывод контуров, непарных рёбер и граней проблемных кистей |
| `bsp-compile GEOMETRY OVERLAY OPERATIONS OUT.bsm1` | Сборка с явно заданными операциями |
| `bsp-compile-mixed GEOMETRY OVERLAY OPERATIONS ROLES DIR --experimental` | Раздельные solids.bsm1 и surfaces.bsm1. Признак завершения EXPERIMENTAL_COMPLETE записывается последним |
| `bsp-compile-mixed --inspect-brush GEOMETRY REF` | Исходные грани и контуры одной кисти |
| `bsp-compile-mixed --validate-cap GEOMETRY FILE` | Проверка заранее согласованной грани |
| `bsp-partition INPUT.bsm1 DIR CELL_SIZE` | Ячейки BSM1 и index.bsi1. Размер ячейки в метрах |
| `bsp-collision INPUT.bsm1 OX OY OZ DX DY DZ MAX` | Ближайшее пересечение луча со всеми поверхностями. Координаты и расстояние в локальных метрах |

GEOMETRY — geometry.bsp1, OVERLAY — reviewed.bse1, OPERATIONS — operations.bin, ROLES — roles.bin. Используйте файлы одной проверенной выгрузки. Перед сборкой проверьте контрольные суммы и порядок кистей. Храните результаты вне публикуемых ресурсов. Диагностическое пересечение не устанавливает правила игровых коллизий.

В Windows сценарии `scripts/bsp-diagnose.ps1` и `scripts/bsp-compile-diagnostic.ps1` используют установленный инструмент. Второй включает `--repair-source`. Контрольные точки привязаны к входным файлам и хешу исполняемого файла. После смены компилятора начните заново в новом каталоге. Вариант `--reviewed-cap FILE` исключает контрольные точки и возобновление. Для региона 17_22 описание ранее проверенной грани хранится в [17_22-brush78-cap.txt](17_22-brush78-cap.txt).

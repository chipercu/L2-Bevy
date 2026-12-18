# Компиляция BSP региона 17_22

## V210 — дополнительные вершины Model400

[Проверка плоскостей и рёбер](BSP_V210.md). Из 14 исключений у восьми на плоскость попадает первая точка короткой последовательности. Ещё у пяти первая точка точно совпадает с пересечением исходного ребра и плоскости предка. У 1922 остаётся разница 1/128 UE по X. На коротких последовательностях сохраняются девять из 16 дефектов границы. В отрисовке и коллизиях сохраняем прежние правила.

## V209 — округление углов и общие рёбра

[Сверка с UCC и Model400](BSP_V209.md). На 28 углах V208 три порядка округления дали одинаковые координаты. В контурах есть 22 точных совпадения, из них 12 на той же грани. В пяти случаях при радиусе поиска 0,125 UE один конец общего ребра совпадает только с более ранней кистью, второй только с более поздней. Единый приоритет кисти для всего ребра не подходит. Порядок вставки точек UE2 и триангуляция 16 контуров остаются открытыми.

## V208 — история операций на встречных гранях

[Трассировка четырёх сечений](BSP_V208.md). Все четыре расстояния присутствуют после размещения исходных кистей. Подготовка 317/1 увеличивает расстояние в одной пробе на 0,020822 мм. После подготовки расстояния сохраняются до BCI1. Для 169/5 и 369/4 в V198 остаётся зазор 1,240234 мм, для 208/1 и 272/3 — твёрдая прослойка 0,000948 мм. Переходы между листьями Model400 в этих пробах не подтверждают пересечения с конечными полигонами. Строгий отказ и F2 без изменений.

## V207 — сохранённые секции и встречные грани

[Сверка по секциям UE2 и локализация расхождений](BSP_V207.md). Все 94 угла 16 исключённых узлов совпали по порядку и координатам с отдельной записью в Model400. Индексы отрисовки UE2 пока не подтверждены. Из 230,691 м² проекций только в V198 вне неба 230,350 м² перекрываются встречными гранями V198 при ширине слоя 4 мм. Проверить историю операций для крупных пар и остаток у 132, 249, 317. Допуски и коллизии сохранены.

## V206 — извлечение исходных поверхностей

[Прямой экспорт и сопоставление с V198](BSP_V206.md). В диагностических BSM1 сохранены 2650 из 2666 узлов Model400 и все 61 узел Model5. У 16 контуров Model400 обнаружены обратные ходы и пересечения в проекции, исходные углы оставлены в JSON. Все 53 узла неба каждой карты прошли проверку. На сопоставимой части вне неба смена диагоналей оставляет 230,691 м² проекций только в V198 по ключам кисть/грань. Штатный просмотр и коллизии не менялись.

## V205 — контрольные операции и открытая кисть неба

[Сравнение ролей Brush279](BSP_V205.md). Контрольный блок проверен в Rust. В отдельной сборке Surface сохранены все 162 производных треугольника 78 без добавленных 48 треугольников крышки. На обеих картах по разные стороны крышки все 48 пар проб совпали по листу. В закрытой реконструкции внутри оказался сам SkyZoneInfo0. Строгий отказ на контактах сохраняется. Далее V206, прямое извлечение оригинальных поверхностей для сравнения.

## V204 — проверка пространства на двух картах

[Model400 и Model5](BSP_V204.md). На каждой карте модель трёх вычитаний из заполненного пространства совпала с признаком открытого листа в 34 из 34 проб. Оболочки 170/222 окружают SkyZoneInfo0. Вторая карта использует другой номер зоны неба. У Brush279 в обеих картах все 42 пары проб попали в зону неба. Далее нужны контролируемые примеры для проверки исходного состояния CSG и роли открытой кисти. Семантика коллизий пока не установлена.

## V203 — трассировка операций и близкие ракурсы

[Разбор 170/222 и 369/4](BSP_V203_TRACE.md). Обе операции Subtract получают пустой локальный вход. Все десять внешних граней отсутствуют даже при смене владельца. На MSVC воспроизведён BCI1 V198. У четырёх близких проекций WebGPU маски совпали с эталоном. Дальше независимо проверить исходное заполнение пространства и перспективные виды с глубиной. Строгий отказ сохранён.

## V203 — сверка после переноса

[Сравнение Model400 и V198](BSP_V203.md). Совпали 225 хешей. Повторная сборка с системной fma дала идентичный BCI1 и строгий отказ. Пять граней 170/222 целиком за пределами V198. Дальше проверить порядок и результат операций этих кистей, затем перекрытия разных владельцев и швы в WebGPU. Не заменять установленный F2.

## Перед V203 — переход на другой компьютер

[Перенос, проверка и задание V203](BSP_HANDOFF_V203.md). Последняя реализация V202 — `48157b6`. Продолжать с прямой сверки Model400 и реконструкции V198. Сначала различить установленный BCI1 (9540 треугольников) и отдельную проверенную сборку (9548). Архив локальных входных данных хранится отдельно от Git.

## M1.5 BSP — V202, 18 декабря 2026

[Инспектор зон Model400](BSP_V202.md). Z включает отдельный слой. X сравнивает всю модель с выбранной зоной и её соседями, V выделяет порталы. В Chrome проверены стартовый ракурс, камера N (2/63), свободное движение и выбор M (2/708). Следующая проверка — сравнить покрытие через два проёма с полной моделью. Строгий отказ 151/299 и проверка тонких швов V198 сохраняются.

## M1.5 BSP — V201, 18 декабря 2026

[Проверка зон и порталов](BSP_V201.md). Совпали маски 2666 узлов и соседство 17 записей. Из каждой зоны 2–16 достижима вся группа. В лучшем варианте обхода совпали 1924 позиции статических моделей с явным номером зоны, остаются 46 расхождений зон эффектов и тумана. Отсечение отключено. Следующая проверка — проекция проёмов и границ объектов относительно полной сцены. Ограничения V198–200 сохраняются.

## M1.5 BSP — V200, 18 декабря 2026

[Режим H и результаты сверки двух карт](BSP_V200.md). В обоих Editor.u у SheetBuilder найдено пояснение к 0x108. Добавлены наблюдения по 2666 узлам. Включение H не меняет коллизии. Следующий эксперимент — отделить строительную кисть на контролируемой карте и проверить видимость и блокировку отдельных поверхностей. Сохранить строгий отказ на контакте 151/299 и проверку швов V198.

## M1.5 BSP — V199, аудит L2Editor, 18 декабря 2026

Повторный экспорт уровня без перестроения дал идентичный T3D. В [отчёте V199](BSP_V199.md) описаны воспроизведение, проверка 292 кистей и сравнение флагов с 1067 поверхностями Model400. Геометрия и коллизии V198 сохранены. Следующая проверка — независимо подтвердить роль Brush357 и значения битов на изолированных тестовых формах. Контакты и проверка проекции V198 остаются открытыми.

## M1.5 BSP — V198, 18 декабря 2026

**Статус.** На основе V197 (`f291553`) в Bevy добавлен просмотр твёрдой части BCI1 с парой f32 на координату. Обычный F2 использует прежние BSV1. Когда загружены визуальная сетка и диагностические коллизии, нажать I или выбрать **Inspector → Streaming → BSP diagnostics → Split positions (I)**. Твёрдые поверхности станут зелёными, синие останутся на месте. Повторное I возвращает BSV1, F2 выгружает оба слоя. Счётчик показывает число вершин и треугольников до проекции. Правила точности и границы проверки описаны в ADR 044.

**Повторная сборка 17_22.** Из корня в PowerShell указать новый путь вывода для каждого запуска.

```powershell
.\scripts\bsp-compile-diagnostic.ps1 -Bundle .\bsp-v188-test2.bundle -Output .\target\bsp-v198-verified -ReviewedCap .\docs\diagnostics\17_22-brush78-cap.txt -Budget 100000000 -VisualPreview
python -B tools/bsp_contact_audit.py bsp-v188-test2.bundle target/bsp-v198-verified/compile.log
```

Строгий результат — код 1, `contact collision precision loss`. На 2101 полигоне нет невалидных и отсутствующих обратных рёбер, есть 6 повторов направлений и 3 контактных ребра. Выборочные пробы центров прошли 2101/2101. Точная сверка подтвердила контакты 151/299 и 272/309. SHA-256 диагностического BCI1 совпал с V197. В обычном f32 при проверке 9548 треугольников выявлено 294 вырождения и 11 нарушений ориентации. BSM1 оставляет 9254 треугольника твёрдой части. При восстановлении пары f32 на CPU в f64 нарушений нет, максимальная ошибка позиции 1,782·10⁻¹² м.

**Проверки.** Прошли cargo fmt, native и WASM/WebGPU cargo check, cargo test --lib --tests с локальным профилем V197 (138 тестов), 31 тест Node.js и 4 Python. Собран web-dev с wasm-bindgen 0.2.130. В Chrome 159 на Windows, AMD GCN 2, проверены кнопки редактора, возврат к исходному виду, выгрузка и повторная загрузка. Установленный ранее BCI1 содержит 4818 вершин и 9540 треугольников. Для второго набора локальный HTTP-сервер отдавал свежие файлы из target под именами F2 без замены установленных ресурсов. В этом запуске 4822 вершины и 9548 треугольников, у снимков области сцены до и после двойного переключения совпал SHA-256. Один стартовый ракурс, без замеров производительности и мобильной приёмки.

**Продолжение.** Проверить покрытие и швы после проекции у тонких граней с близких ракурсов. Учитывать ограничения V196. При появлении независимых данных о построении Model400 проверить происхождение общих углов. Точную геометрию и строгий отказ на контакте 151/299 сохранить. До приёмки не переходить к Static Mesh.

## История M1.5 BSP, 14 декабря 2026

**Для обычного чата.** Продолжай BSP 17_22 в chipercu/L2-Bevy dev с V197. Прочитай AGENTS.md и записи V197–V193 ниже. Повторный запуск `cargo test --locked -j 1 --target-dir target/bsp-verify --config target/bsp-test-profile.toml --lib --tests --quiet` прошёл, 135 тестов, код 0. Профиль локальный, без оптимизации и отладочной информации. Для проверки карты используй новую выходную папку. Не меняй точную геометрию ради закрытия контакта. Следующее независимое исследование при наличии дополнительных данных — выяснить, как исходный редактор получал общие углы. Простого правила приоритета по порядку Level для всех наблюдений нет.

**Продолжить с V197.** База dev `5dff7a7`, коммит найти через `git log -1 --oneline -- src/bsp/csg/incidence.rs`. Последний прогон `bsp-v197-verified/compile.log` из основного каталога на пакете bsp-v188-test2.bundle с -VisualPreview дал код 1. Сетка BCI1 совпала с V196 по SHA-256, все числа V196 ниже воспроизведены. Отсутствующих обратных рёбер 0, повторов направлений 6. Владелец требует точную геометрию кистей и строгий отказ на контакте 151/299. Это исключает успешную строгую сборку при текущих преобразованиях. Не переходить к Static Mesh и не заменять геометрию данными Model400.

**Исправление.** Новый тест partial_wedge_contact_cannot_hide_behind_two_closed_shells воспроизвёл ложное принятие двух оболочек с частично совпадающими рёбрами до разбиения. После проверки пар валидатор ищет вершину строго внутри чужого сегмента, включая наклонные рёбра. Зазор 10⁻¹⁰ при epsilon 10⁻⁸ в тесте остаётся зазором. После исправления 109 тестов автономного компилятора, 25 тестов Node.js, 4 теста Python прошли. Проверены cargo fmt и cargo check --locked в native и WASM/WebGPU с --config profile.dev.package.l2-bevy.debug=0 для отдельной пересборки пакета.

**Сверка оригинала.** Команды V194 и V193, журнал заменить на V197. В Model400 точка 1139 лежит внутри ребра 151/3, 1204 совпадает с углом 151/0. В 15 точках с расстоянием до ближайшего угла одной грани 1/32 UE и попаданием на угол или ребро другой кисти после округления мировых координат в 10 случаях совпавшая кисть раньше в Level, в 5 позже. Для 1/64 UE результаты 9 раньше, 11 позже, 6 смешанных. Это сравнение совпадений, без вывода о механизме их возникновения. При округлении мировых координат до f32 зазор 237 исчезает на всём исходном участке контакта 272/309. У 151/299 нижний зазор сохраняется 1/32 UE при нулевом верхнем. Округление не применяется к исходным данным.

**Последний строгий прогон — V196.** `bsp-v196-verified/compile.log`, код 1, `contact collision precision loss`. Воспроизведены результаты V193, включая SHA-256 BCI1. Невалидных полигонов 0, отсутствующих обратных рёбер 0, повторов направлений 6, совпадений проб 2101/2101, диагностический объём 11917,26138806005 м³. В f32 остаются 294 вырождения и 11 нарушений ориентации. Три теста Python прошли, точная сверка обоих контактов на новом журнале прошла.

**Текущая точка V196 после adb4835.** Найти коммит через `git log -1 --oneline -- tools/bsp-webgpu-precision.mjs`. Прошли 23 теста Node.js по команде V194. Запуск страницы описан в V191. Матрицы получены из Bevy 0.19 для camera_start() из src/main.rs, PerspectiveProjection по умолчанию с aspect_ratio 16/9. Это отдельный WebGPU-тест на AMD GCN 2, без запуска клиента. Вершинный шейдер возвращает X,Y,W до растеризации, деление и сравнение ориентации выполняются на CPU в f64.

Из 9548 треугольников 210 выходят за границы кадра хотя бы одной вершиной. Среди оставшихся 9338 прямой расчёт дал 232 вырождения и 168 переворотов, пара f32 с обычной матричной проекцией дала 223 и 191. Даже однократное округление эталонной проекции f64 до f32 дало 211 и 163. Максимальная минимальная высота затронутых треугольников среди трёх вариантов меньше 0,000065 пикселя при 1920×1080. Это один ракурс, без проверки покрытия пикселей. V192 подтверждает нормали только до проекции. Сохранять все треугольники и проверки.

**Скопировать в обычный чат.** Продолжай BSP 17_22 в chipercu/L2-Bevy dev с V196. Прочитай AGENTS.md и верх docs/BSP_PROGRESS.md до V189. Сохрани локальные правки. Строгий запуск V193 дал код 1. Точная геометрия кистей с текущими преобразованиями и строгий отказ на контакте 151/299 обязательны по решению владельца. Подмена исходной геометрии моделью Model400, сварка нижних углов и ослабление проверок исключены. Ноль повторов при этих условиях невозможен. V195 и V196 проверили связность и проекцию, упомянутые как следующие действия ниже. При появлении независимых данных о построении уровня сверить способ формирования общих углов в Model400. До приёмки не переходить к Static Mesh.

**Начать с V195.** Ветка dev, база V194 `724612e`. Найти коммит через `git log -1 --oneline -- tools/l2-world-extractor/legacy/bsp-model400.mjs`. Команды запуска и тестов V194 ниже. Прошли 22 теста Node.js и проверка оригинального 17_22.unr. Последний строгий прогон компилятора V193 остаётся актуален. Изменены только диагностика и документация.

**Для следующего чата.** Продолжай BSP 17_22 в chipercu/L2-Bevy dev. Прочитай AGENTS.md и начало docs/BSP_PROGRESS.md. Контракт владельца — сохранить точную геометрию кистей и строгий отказ на контакте 151/299. Не подменять её данными Model400. До приёмки не переходить к Static Mesh. В исходных кистях контакт четырёх граней доказан для текущих преобразований. В хранимой модели обнаружена другая связность. При сохранении точных кистей критерий нуля повторов недостижим. Независимое направление — проверить путь пар f32 до проекции в Bevy. Сохраняй локальные правки.

**Сверка связности V195.** Для зафиксированного SHA-256 разобраны 2666 узлов единого дерева, 1067 поверхностей и 12716 используемых углов. Проверены ссылки и материалы по всем исходным полигонам-владельцам. Поиск учитывает частичные перекрытия на той же прямой. На верхнем участке 151/299 в Model400 только 299/4 (1142→1207) и 151/4 (1207→1142). У нижних углов 1139 и 1204 относительно ближайших углов граней 299/0 и 299/2 смещение по Y равно −1/32 UE. На участке 272/309 в Model400 только 272/0 и 237/0. Точка 4276 совпадает с округлением угла 338/1, расстояние до угла 309/1 равно 0,0155792236328125 UE. Простое округление мировых координат f32 не объясняет все эти различия. Механизм построения оригинальной модели не установлен.

Проверка сырых индексов Model400 без согласования T-стыков дала 6563 ребра, из них 833 с числом вхождений, отличным от двух, и 57 пар одного направления. Максимальное отклонение от плоскости узла 0,246604 UE. Это наблюдения по конкретной версии карты. Проверка не доказывает замкнутость и не разрешает экспорт.

**Текущая точка V194 после 805a158.** Для обычного чата скопировать следующий абзац. Коммит найти через `git log -1 --oneline -- tools/l2-world-extractor/legacy/bsp-coordinate-audit.mjs`.

Продолжай M1.5 BSP 17_22 в chipercu/L2-Bevy, ветка dev. Прочитай AGENTS.md и верх docs/BSP_PROGRESS.md до V189. Сохрани локальные правки и точные исходные данные. Последний строгий запуск V193 завершился с кодом 1. Контракт владельца требует строгого отказа на исходном контакте 151/299. При текущих преобразованиях он несовместим с нулём повторов направлений. До приёмки не переходи к Static Mesh. V194 подтвердил воспроизводимость экспорта. Для независимой сверки связности нужна проверенная расшифровка ссылок узлов и поверхностей Model400. Не выводи связность из совпадения координат. Для рендера отдельно остаётся проверка проекции пары f32 в Bevy. Сохраняй передачу работы в начале этого файла.

Запуск V194 из корня проекта — `node tools/l2-world-extractor/legacy/bsp-coordinate-audit.mjs data/source/Maps/17_22/raw/17_22.unr bsp-v188-test2.bundle`. Повторный экспорт в памяти дал те же geometry.bsp1, reviewed.bse1 и operations.bin побайтово. Все 292 ссылки совпали с массивом Level. В наблюдаемом блоке из 4398 троек f32 в Model400 найдены обе крайние точки 151/299 и только правая 272/309 после округления мировых координат. Среди 2205 углов, уникальных внутри каждой кисти, совпали 1819 при текущем преобразовании, 1823 при округлении локальной разности до сложения, 1767 при округлении смещения, 0 без PrePivot. На шести исследованных кистях три варианта с PrePivot дали одинаковые счётчики. Оснований менять преобразования нет. Проверка привязана к SHA-256 исходной карты. Порядок вычисления CSG и семантика трансформаций движка не доказаны.

Исправлена проверка candidateReview после чтения JSON. Выявлены 234 различия знака нуля, остальные байты проверяются строго, SHA-256 считается по исходным байтам. Прошли 18 тестов `node --test tools/bsp-webgpu-precision.test.mjs "tools/l2-world-extractor/legacy/bsp*.test.mjs"`. Rust и входные данные компилятора с V190 не менялись.

**Начать здесь, V193.** Ветка dev, V191 `8b41f38`, V192 `8967710`, объединение с документацией M1.7 `7ba9982`. Коммит V193 найти через `git log -1 --oneline -- tools/bsp_contact_audit.py`. Дальнейшие пункты про V190–192 ниже исторические. Последний запуск `bsp-v193-verified/compile.log` завершился с кодом 1, `contact collision precision loss`. Невалидных полигонов 0, отсутствующих обратных рёбер 0, повторов направлений 6, три контакта четырёх граней. Все 2101 центра прошли выборочную проверку. Диагностический объём 11917,26138806005 м³. Строгая замкнутость не достигнута. BCI1 совпадает с V190 по SHA-256. В обычном f32 остаются 294 вырождения и 11 нарушений ориентации.

**Сверка с источником.** Запустить `python tools/bsp_contact_audit.py bsp-v188-test2.bundle bsp-v193-verified/compile.log` и `python -B -m unittest discover -s tools -p test_bsp_contact_audit.py` (3 теста прошли). Используется ref, не orderIndex. При преобразованиях candidate.json точные рациональные пересечения рёбер четырёх исходных граней дают 3,66 м для 151/299 и 75,0000305176 UE до отсечения для 272/309. Грань 338/4 отсекает справа, грань 237/5 оставляет зазор минимум 0,0000196171 UE по Y на этой линии. Остаток 0,155181845606 мм. Все концы и оба направления совпадают с журналом после перевода в метры f64 без допуска. Это локальная сверка при экспериментальных преобразованиях. Флаги transformsVerified и csgOrderVerified остаются false.

**Для следующего чата.** Продолжай BSP 17_22 в chipercu/L2-Bevy dev. Прочитай AGENTS.md и начало docs/BSP_PROGRESS.md, сверь git status и log. Сохрани исходные данные, проверки и локальные правки. Владелец выбрал точную геометрию и строгий отказ на контакте 151/299. Это исключает успешную строгую компиляцию с нулём повторов при текущих преобразованиях. Не раздвигать грани и не выдавать диагностическую сетку за принятую. Независимая оставшаяся работа — проверить источник трансформаций и порядок CSG по данным экспорта, а также прохождение общей позиции до проекции в Bevy. V192 подтверждает нормали до проекции. Не переходить к Static Mesh.

**V192 после 8b41f38.** В WebGPU вычислены рёбра из пар f32 уже после вычитания камеры. Для векторного произведения взяты два коротких ребра в циклическом порядке. На AMD GCN 2 в четырёх кадрах по 9548 треугольников, ноль вырожденных и перевёрнутых, минимальный косинус с нормалью f64 равен 0,99999588. Команды V191 ниже, теперь 4 теста. Проверка не охватывает позицию после проекции, BSM1 остаётся с потерями. Следующий шаг — сверить 272/309 в editable.json по ref с учётом отсечения кистью 338 и зазора до 237.

**Точка продолжения V191.** Ветка dev, V190 `d17914e`. Строгий результат карты по-прежнему код 1. Контракт владельца требует сохранить точный контакт 151/299 и отказ компилятора. Не переходить к Static Mesh. В Chrome на AMD GCN 2 проверена передача 4822 общих вершин из `bsp-v190-verified/visual-preview/diagnostic-collision.bci1` через вершинный шейдер WebGPU с компенсированным вычитанием камеры. После чтения обеих компонент и сложения на CPU в f64 все 9548 треугольников сохраняют ориентацию. Максимальная ошибка 5,953·10⁻¹² м. Только старшая компонента даёт соответственно 294/11, 288/10, 341/8 и 223/6 вырождений/переворотов на четырёх позициях камеры. Это проверка по точкам. Реальный вывод треугольников Bevy и формат BSM1 не изменены.

Воспроизведение из корня проекта — `node --test tools/bsp-webgpu-precision.test.mjs` (3 теста прошли), затем `python -m http.server 8765 --bind 127.0.0.1 --directory tools`. Открыть http://127.0.0.1:8765/bsp-webgpu-precision.html и выбрать указанный BCI1. Следующий шаг — проверить ориентацию по рёбрам, вычисленным прямо на GPU до сложения компонент позиции. Сверить git log и статус, сохранить прежние локальные правки.

**Старт для обычного чата — V190.** Продолжай работу над BSP 17_22 в dev. Исправление расхождений V189 опубликовано как `27482e6`. Текущий коммит V190 ищи по `git log -1 --oneline -- src/bsp/mixed/contacts.rs`. Последний прогон `bsp-v190-verified/compile.log` завершился с кодом 1. Воспроизведены результаты V189 ниже. Дополнительно к 294 вырожденным треугольникам обнаружены 11 треугольников с нарушенной ориентацией после округления до f32. Проверка отклоняет оба вида дефектов. Сводка Studio включает оба счётчика и состояние топологии.

Следующий шаг — проверить представление общей вершины двумя компонентами f32 на пути до отрисовки. В V47 и V79 реконструкция на CPU в f64 сохраняет все 9548 треугольников с максимальной ошибкой 1,782·10⁻¹² м. Независимая сверка `visual-preview/diagnostic-collision.bci1` показала, что сложение двух компонент с немедленным округлением суммы до f32 возвращает все 294 вырождения и 11 переворотов. Проверки на GPU пока нет. Согласованный строгий отказ на контакте 151/299 обязателен даже при успешной проверке точности. Установка в клиент не выполнялась.

Проверки на изолированной копии — V189 полный Cargo 132 теста, V190 библиотека 116, автономный компилятор 107, Node.js 9, native и WASM/WebGPU `cargo check --locked` прошли. Для Cargo использован отдельный каталог сборки, профиль тестов без оптимизации и отладочной информации и `-j 1` из-за ограничения файла подкачки Windows. В репозитории есть прежние расхождения `cargo fmt --all -- --check`, начиная с `examples/bsp_collision.rs`. Новый модуль representatives прошёл rustfmt.

Репозиторий `chipercu/L2-Bevy`, ветка `dev`, каталог `E:\L2-dev\l2-bevy`. Прочитай этот раздел, затем `AGENTS.md` и `docs/V187_BSP_AUTO_EXPORT.md` (V188.2). Сверь `git log -5 --oneline` и `git status -sb`. Нижние записи V14–V154 исторические. При работе через обычный чат без локальных файлов используй GitHub dev и приложенный журнал. Обновляй этот раздел после каждого проверенного результата.

**База V188 — 5046124.** В исходном рабочем каталоге обнаружены 39 локально изменённых файлов. Сохрани их. Для сверки чистого коммита создано отдельное дерево `target/bsp-continuation`. Ветка master, оригинальные игровые данные и версии зависимостей вне задачи. Коммитить в dev только согласованные файлы, без ресурсов и бинарных результатов.

**Задача.** Продолжить строгую компиляцию 17_22 до перехода к Static Mesh. В журнале `bsp-v188-test2/compile.log` есть диагностический пакет, но строгий компилятор завершился с кодом 1 и `contact collision precision loss`. В f64 имеется 4818 вершин, 9540 треугольников. После преобразования в f32 вырождаются 294 треугольника. Проверка сторон граней по исходным операциям дала 2095 совпадений, 0 неоднозначных, 2 расхождения (200/1 и 283/0). Обнаружены три геометрических ребра контакта. Владелец выбрал точную геометрию и строгий отказ на контакте 151/299. Диагностическое спаривание полурёбер и предварительный просмотр не дают права на публикацию.

**V189, исследование после 7429294.** В `bsp-v189-trace1` и `bsp-v189-trace2` сопоставлены фрагменты до и после сварки. У 200/1 две вершины смещены от плоскости на 9,537·10⁻⁹ м, у 283/0 одна на 9,772·10⁻⁹ м. Центры смещены на 4,768·10⁻⁹ и 3,257·10⁻⁹ м, что превышает ближайшую пробу 2,5·10⁻⁹ м. Сварка выбирает первую точку в группе. Ранний выбор вершины на всех инцидентных плоскостях дал 2097 совпадений, но 18 открытых рёбер (`bsp-v189-planes1`). Этот вариант отклонён. Поздняя коррекция с проверкой выпуклости сохранила топологию, оба расхождения остались (`bsp-v189-planes2`).

**V189, последняя проверка — `bsp-v189-verified/compile.log`.** Коммит исправления найти командой `git log -1 --oneline -- src/bsp/mixed/representatives.rs`. Вариант planes3 с ранним выбором снова отклонён из-за открытых рёбер. В planes4 найдены четыре невыпуклые соседние грани. В planes5 и финальном прогоне после согласования швов восстановлены четыре вершины из исходных фрагментов CSG. Каждая лежит на плоскостях всех инцидентных граней с точностью округления. Четыре грани разделены по внутренним диагоналям с сохранением атрибутов. Проверка ближайших проб по обе стороны центров дала 2101 совпадение, 0 неоднозначных, 0 расхождений. Это выборочная проверка. Невалидных полигонов 0, открытых рёбер 0, повторов направлений 6 на трёх контактах (151/299 и 272/309). Диагностический объём 11917,26138806005 м³. Каноническая сетка f64 содержит 4822 вершины и 9548 треугольников. Предпросмотр сохранил 9254. Строгий запуск завершился с кодом 1.

**Ближайшее действие — точность f32.** В `src/bsp/mixed/contacts.rs` проверить единое представление общей вершины для всех граней при преобразовании в f32. У 150 из 294 вырожденных треугольников совпали углы. Локальные системы граней V45 дают 0 вырождений и 0 переворотов, но максимальная щель V46 составляет 1,559·10⁻⁶ м. Нужна проверка общей реконструкции на реальном пути до рендера. Не принимать удаление треугольников или смену критерия за исправление. В `src/bsp/mixed.rs` после проверки точности остаётся строгий отказ `nonmanifold rebuilt boundary`. Точный контакт 151/299 несовместим с требованием нуля повторов геометрических направлений при выбранном владельцем контракте. Сохранять материалы, UV, ориентацию и происхождение. Установку пакета в клиент владелец отдельно не подтверждал.

Из корня проекта в PowerShell, каждый раз в новую папку

```powershell
$out = "bsp-check-17_22-" + [guid]::NewGuid().ToString("N")
.\scripts\bsp-compile-diagnostic.ps1 -Bundle .\bsp-v188-test2.bundle -Output $out -ReviewedCap .\docs\diagnostics\17_22-brush78-cap.txt -Budget 100000000 -VisualPreview
Get-Content "$out\compile.log" -Tail 20
```

Для нового чата без доступа к репозиторию приложи этот файл и `compile.log` последнего запуска. Включай в отчёт SHA, фактические результаты проверок, оставшиеся ошибки и следующий шаг.

## Условия воспроизведения

14 декабря 2026 года. Исходная версия V14 — `1c75caf` в `dev`. Диагностика использует `geometry.bsp1`, размещения из `reviewed.bse1`, порядок и операции из подготовленного комплекта, роли из штатного скрипта и рассмотренную крышку кисти 78. В комплекте 292 кисти, из них 240 обрабатываются как тела, 52 как отдельные поверхности. SHA-256 геометрии — `8cf60b6715c4565e1cb2d47af11e7c132ba6c06cadd73fb663b5494af3e28da2`.

```powershell
.\scripts\bsp-compile-diagnostic.ps1 -Bundle ".\bsp-17_22-diagnostic" -Output ".\bsp-diagnostic-cap78-v15" -ReviewedCap ".\docs\diagnostics\17_22-brush78-cap.txt" -Budget 100000000
```

Для нового запуска требуется свободное имя выходного каталога. Номер ниже соответствует суффиксу каталога. Показатели взяты из его `compile.log`. «Без обратного» и «повторы» считают различные направленные рёбра. Метрика V14 дополнительно учитывает кратность.

| Запуск | Изменение | Полигоны | Невалидные | Без обратного | Повторы |
|---|---|---:|---:|---:|---:|
| v15 | Воспроизведение V14 | 12 889 | 0 | 80 | 18 |
| v16 | Отсечение исходных граней операндов | Остановка на кисти 284 | — | — | — |
| v17 | Восстановление целой грани при сохранении обеих половин | Остановка на кисти 334 | — | — | — |
| v18 | Классификация узкого поперечного фрагмента по знаку расстояния | 2 030 | 0 | 28 | 6 |
| v19 | Размещение в единицах UE до перевода в метры | 2 039 | 0 | 25 | 6 |

В v17 треугольник грани 4 кисти 334 целиком попал в полосу допуска секущей плоскости. Нормали взаимно перпендикулярны. На таком фрагменте направление нормали не определяет сторону. В v18 сторона вычисляется по вершинам, а фрагмент с неопределимой стороной по-прежнему приводит к ошибке.

## Контакт кистей 151 и 299

В мировых координатах UE верхнее ребро грани 3 кисти 299 при `Y = 149852`, `Z = −2891` занимает отрезок `X = −79659 … −79293`. На этой же прямой лежит ребро кисти 151, от `−80061` до `−79293`. Длина общей части — 366 UE, или 3,66 м. Обе верхние грани имеют индекс 4. На высоте `Z = −3071` боковая грань 151 остаётся на `Y = 149852`, а грань 299 смещается до `Y = 149852 + 1/32`. Это клиновидная щель с четырьмя инцидентными гранями у верхней кромки.

Проверка воспроизводится чтением обеих кистей через `bsp-compile-mixed.exe --inspect-brush geometry.bsp1 <ref>` и применением соответствующих размещений. Для независимой сверки координаты вершин и коэффициенты из бинарных входов преобразованы в рациональные числа без округления. Проверены мировые ограничивающие параллелепипеды всех 292 кистей в кубе с центром `(−79520, 149852, −2891)` и полуразмером 1 UE. Его пересекают только кисти 125, 151 и 299. Операция вычитания 125 предшествует обоим объединениям. Более поздние кисти не изменяют эту внутреннюю часть контакта.

Владелец выбрал сохранение исходной геометрии и строгий отказ на контакте. Для каждого геометрического сегмента проверка требует ровно одно вхождение в каждом направлении. На общей кромке после согласованного разбиения их по два. Положительная сумма объёмов двух тел не подтверждает корректность такой границы. При отказе карта остаётся без итоговых мешей и маркера завершения.


## Восстановление исходников после Codex

Локальный файл src/bsp/mixed/seams.rs не был включён в исходный push. Восстановлен в 234d926 вместе с тестом допуска проекции. Временная реализация заменена. По ранее полученной диагностике v27: 2097 полигонов, 0 невалидных, 3 направления без обратного, 6 повторов; эти показатели требуют повторного воспроизведения на текущем dev. Строгий отказ на неманифолдной границе сохранён.

Следующий запуск: v28, свежий выходной каталог, без использования старого checkpoint. Перед git pull сохранить локальный seams.rs вне дерева исходников, поскольку теперь путь отслеживается Git. Не удалять диагностические каталоги.


### V31 local diagnostic result

Owner compile(9).log confirms commit 6bce0cd: brush 211 face 5 bounded projection accepted; 5 chains conformed; residual score 36 -> 6. 2097 polygons, zero invalid, zero missing reverse, zero unmatched incidence, three balanced four-face contact edges in two components (151/299 and 272/309). Strict manifold gate still rejects. Do not remove faces or perturb source geometry to pass this gate. Next investigate source-space contact 272/309 and distinguish geometric incidence from sheet connectivity. No final acceptance.

### V32–V35 diagnostic implementation

Commits c11b967 and c5c6bb2 add bounded half-edge pairing by source brush for balanced two-by-two contacts, corner fan orbits, positive aggregate signed volume and boundary mesh conversion checks. Geometry and attributes are not mutated. The strict export gate remains unchanged. This is a candidate connectivity audit, not proof of source-space contact or geometric nonintersection; 272/309 source-space verification remains outstanding. Per-sheet orientation/volume and collision export remain outstanding. Tests added but not executed here.

Owner gate: run cargo test --lib bsp (if the BSP module is in the library target), then repeat reviewed-cap diagnostic with fresh output bsp-diagnostic-cap78-v35. Expect V32 contact lines and V35 audit or explicit rejection. The final nonmanifold error is still expected. Do not mark accepted.

### V38–V41 indexed triangle candidate

V38 e8c2f0a retains corner identities. V39 ab06dd9 triangulates with unique face centers and validates directed triangle edges. V40 f38f446 integrates candidate diagnostics. V41 0ab6ba1 rejects zero-area or nonfinite triangles after f32 conversion. Strict export gate remains; no collision engine integration, source-space 272/309 proof or per-shell volume acceptance yet. Tests not executed remotely. Run fresh cap78-v41 diagnostic and inspect V39/V40/V41 lines. No source or dependency changes.

## V46–V53 diagnostic gate

Local V47: 2097 polygons, zero invalid/open edges, three balanced contacts; 2721 contour vertices, 4818 triangulated vertices, 9540 triangles. High/low decoded in f64: maximum error 1.7815220808432536e-12 m, zero collapsed/flipped by orientation audit. Native f32 still collapses 294 triangles. V46 first-copy seam gap 1.5587351652515237e-6 m.

V48–V52 add encoding alias/edge distortion audit, in-memory BSPIDX01 f64 indexed serialization and bounded decoding, native material-batched render audit, and connected collision shell signed volumes. Commits f98e79a, 3858ea9, c4b824d. These are diagnostic candidates only; no GPU high/low shader, physics backend, persistent export or acceptance. Same-brush contact pairing remains a hypothesis, especially for subtractive contacts. Source-space proof and occupancy checks remain required.

Owner gate V53: run the existing diagnostic script with fresh output bsp-diagnostic-cap78-v53, reviewed cap and budget 100000000. Inspect V48/V50/V51/V52 lines; native f32 rejection is expected unless precision defects are resolved. Run cargo test --lib bsp:: where supported. No remote build/test performed. Do not mark accepted or bypass strict export gate.

### V53 local result
2097 polygons, zero invalid/open edges, 3 balanced contacts. V48 zero aliases, relative edge error 4.148287643300567e-6. V50 round trip 230128 bytes, 4818 vertices, 9540 triangles. V51 42 batches, 294 degenerate triangles. V52 33 connected shells, 7 negative signed volumes; containment and occupancy not proven. Native f32 gate still rejects. Next prioritize derived render geometry with bounded simplification and shared seam validation, retaining canonical f64 geometry; no physics backend assumed.

## V54–V60 derived render trial
Commits 88fa86b, bff33d7, e6b5384 introduce shared indexed contraction of adjacent corners with identical f32 coordinates, contour incidence checks, rounded polygon validation, retriangulation orientation audit and conditional material/UV/normal buffer validation. Canonical f64 geometry remains unchanged. This is a conservative diagnostic trial, not an accepted simplifier: invalid contours or polygons prevent subsequent stages; full triangle vertex-link and intersection checks remain outstanding. V59 builds buffers in memory only, no publication. Run fresh diagnostic output bsp-diagnostic-cap78-v60 and inspect V54/V56/V57/V58/V59 lines (later lines may be absent if earlier gates reject). Original native f32 rejection remains expected. No remote compilation or tests performed.

## V61–V66 derived contour recovery trial
V61 6f2833d classifies invalid contours. V62 b59576b omits contours with fewer than three distinct indexed roots in the derived trial only, preserving source mapping. V63–64 69b5f21 cancel immediate backtracking and validate triangle directed edge incidence. V65 reuses conditional material buffer generation; no persistent export. V66 owner gate: fresh output bsp-diagnostic-cap78-v66, inspect V54, V61, V62, V56, V57, V64, V58, V59. Later lines may be absent on rejection. No remote compilation or tests. Vertex links, geometric intersections, omission error bounds and source occupancy remain unproven; strict export gate retained.

## V67–V75 independent rounded render trial
V67–69 classify strict validation failures and measure rounding displacement. V70 5eeb016 introduces independent rounded fan audit; V71 ebf8e22 selects alternate centers, V72 72f2128 checks vertex links, V73 measures retained corner displacement only, V74 56c8d82 builds material buffers from the actual trial fans with source UV and normals. V75 owner gate: use fresh output bsp-diagnostic-cap78-v75; inspect V70–V74, V54, V67–V69 and canonical high-low metrics. No map-specific conditions added. Full surface error bounds, self-intersection and source occupancy proof remain outstanding. Strict export gate retained. No remote compilation or tests.

## V76–V82
Boundary-anchor fallback applied consistently to render and topology audits (0098700). High-low material attribute batches and CPU reconstruction (4fad20b). V81 compares candidates. V82 local gate: fresh bsp-diagnostic-cap78-v82, inspect V77, V72, V74, V79–V81. GPU shader, surface error, occupancy and collision acceptance outstanding. No publication or remote compilation.

## V83–V88
V82 local: native 294, derived 38, high-low CPU 0 defects; 33 faces recovered by boundary anchors. V83 interval fallback; V84–85 projected edge audit and regression; V86 plane offset and area delta (not full surface distance); V87 camera-relative f32 emulation at three synthetic origins, not GPU execution. V88 owner gate: fresh bsp-diagnostic-cap78-v88; inspect V83–87 and V74/V81. Strict export retained; no remote compilation or tests. Global intersections and occupancy proof outstanding.

## V89–V94
Spatial frame sweep and adaptive triangle-local diagnostic buffers. V91 measures gap against first reconstruction per canonical ID, not maximum pairwise gap. V92 checks canonical incidence, not GPU seam closure. V94 owner gate: fresh bsp-diagnostic-cap78-v94; inspect V89–V93. No GPU execution, publication, or remote compilation. Strict export retained.

## V95–V100
V94 confirmed 9540 triangles, adaptive local defects 0, reference seam gap 1.5587351652515237e-6 m. V95 pairwise bound; V96–99 shared indexed high-low CPU reference, differences evaluated in f64 before rounding. Not GPU execution or collision acceptance. V100 owner gate: fresh bsp-diagnostic-cap78-v100, inspect V95–99. Strict export retained; no remote compilation.

## V101–V106
Adaptive shared anchors and edge-vector discrepancy audit; translated f32 frame trials at three synthetic offsets. V104 regression coverage still requires dedicated tests; V105 collision architecture decision: keep canonical f64 indexed geometry separate from derived rendering; runtime collision and source occupancy remain unverified. V106 owner gate: fresh bsp-diagnostic-cap78-v106, inspect V101–103. No export relaxation or remote compilation.

## V107–V112
V106 adaptive shared anchors: zero local defects, 428 translated defects, edge discrepancy 3.814697265625e-6 m. V107–108 inspect oriented contact rays; V109–111 compare shell signed volumes and canonical payload. These are necessary diagnostics, not source occupancy, cavity nesting or runtime collision proof. V112 local gate: fresh bsp-diagnostic-cap78-v112. Strict export retained. No remote compilation.

## Source occupancy and contact topology gate (V118)
Prepared source operands are classified in operation order using three-valued point queries. Repaired face centers are sampled on both sides; contact cross-sections sample four angular sectors at three radii and pair halfedges around occupied sectors. These finite samples are not a proof of global occupancy. Native diagnostic path uses the new pairing; strict export remains unchanged. Added ordered Union/Subtract/Intersect regression. Owner: run cargo test --lib ordered_occupancy_queries and a fresh bsp-diagnostic-cap78-v118. Inspect Source occupancy face audit, Source contact occupancy, indexed topology and precision diagnostics. No remote compilation or acceptance.

## V121–124 canonical collision separation
V121 local run: all three contact edges classified at three radii per sector; subtractive 272/309 contact requires cross-brush pairing. 2095/2097 sampled face centers verified, two mismatches remain. Indexed topology: 4818 vertices, 9540 triangles, 33 shells. Native f32 collapse 294 remains. V122–124 validate canonical roundtrip, deterministic median-split f64 BVH, triangle-center coverage and 48 ray comparisons against brute force. Ray comparisons share the same intersection predicate and do not establish watertight boundary handling or occupancy. No runtime publication. Owner: cargo test --lib collision_ and fresh bsp-diagnostic-cap78-v124. No remote compilation. Production gate unchanged.

## V125–128 visual-only viewport
V126 local diagnostic produced 9246 retained solid triangles, 294 removed; canonical 9540 unchanged. V127 isolated Bevy scene adapter d961835; V128 viewport d9a3787 uses dedicated bsv1 asset loader (BSM1 payload), F2 toggle, no collision registration. Copy visual-solids.bsm1 and visual-surfaces.bsm1 to assets/world/bsp/visual-preview/ with bsv1 extensions. Run cargo run --release --bin l2-bevy, press F2 after terrain load. Check alignment, scale, visible geometry, F2 unload/reload and logs. F1 toggles terrain for inspection. No production acceptance; two occupancy mismatches and f32 precision loss remain. V127–128 not compiled remotely.

## V128 owner visual acceptance
Owner reported all six checks passed: BSP visible in editor, scale matches terrain, correct placement, no major holes/distortion, F2 unload and reload work. Visual-only preview for 17_22 accepted by owner. This is not production mesh or collision acceptance. Preserve canonical f64 data and strict export gate. Next: integrate canonical collision queries with existing collision world, resolve two occupancy mismatches, then validate additional regions. No independent GPU capture or automated test results supplied.

### V128 browser visual smoke test
Owner supplied Desktop and browser editor screenshots showing visual-only BSP 17_22 alongside terrain. Browser screenshot: 59.8 FPS, 16.72 ms, terrain resident 28/32, failed 0. Browser visual display confirmed; not a controlled benchmark or collision acceptance. Browser unload/reload not separately confirmed. Next canonical collision integration; keep visual-only layer isolated.

## V129–135 canonical diagnostic runtime gate
V129 exports diagnostic-collision.bci1 (BSPIDX01) in opt-in visual-preview directory after BVH comparisons. V130 loads f64 into existing CollisionMesh; V131–132 camera ray gizmos; V133 isolated CollisionWorld with outward rounded bounds; V134 browser controls and status. Re-run diagnostic with -VisualPreview and fresh output v135, expect strict precision error after candidate files. Copy bci1 to assets/world/bsp/visual-preview/ alongside accepted bsv1 files. Run native and L2 - Run Client, F2, aim at solid, P; verify hit and miss, ground log, unload/reload, no player collision. Run cargo test --lib canonical_collision_preserves_f64. Material sentinel -1, no independent surface collision, no production acceptance. No local compilation performed by agent.

## V136 browser diagnostic acceptance
Owner screenshot confirms canonical asset load (9540 triangles), repeated visual layer reload, camera ray hits and successful ground queries in WASM. Orange hit marker visible; frozen green ray side-view not confirmed. Diagnostic query smoke test passed, not player collision or production acceptance. Desktop collision runtime and source occupancy mismatches remain outstanding.

## V141 browser walker smoke test
Owner screenshot and report confirm diagnostic walker spawn, movement, blocking by white solid BSP and passage through blue surface BSP. Green grounded marker visible. Surface collision is not included in canonical solid candidate; original polygon collision flags must be audited before enabling surface collision. Terrain integration, slope and sliding regression tests, production collision acceptance remain outstanding.

## V142–143 surface policy and terrain support
V142 f5c3c36 exports surface-flags.csv with source polygon provenance; no collision flag mapping assumed. V143 1910323 adds diagnostic heightfield support to walker, using existing reference and seam sampling and BSP overlap guard. Height sampling is not a continuous capsule sweep; terrain-only spawn, slope transitions, holes, streaming residency and mixed contacts require further work. Next fresh diagnostic export must include surface-flags.csv for owner review. No compilation or tests run by agent. Production gate unchanged.

## V144–145 combined diagnostic acceptance gate
V144 16510fa adds terrain or BSP spawn and uphill height delta guard. V145 owner gate: fresh v145 diagnostic export with -VisualPreview, inspect surface-flags.csv and compile.log; copy new bci1 only if generated; rebuild browser via L2 - Run Client. Test K spawn on BSP and terrain, arrow movement across boundary, uphill/downhill, wall sliding, F2 unload. Surface flags remain unclassified, terrain support is point sampling rather than continuous sweep, residency and holes not distinguished. No production acceptance or agent-side compilation. Two source occupancy mismatches remain unresolved.

## V145 owner acceptance after V146 startup fix
Owner reports all eight diagnostic checks passed: BSP spawn, terrain spawn, both transition directions, gentle uphill, downhill, white wall sliding, walker removal on BSP disable. This is diagnostic smoke acceptance, not production terrain capsule sweep or streaming residency acceptance. Surface collision policy and strict CSG publication remain outstanding.

## V147–154 open surface diagnostic acceptance
V147–149 open f64 triangles, provenance CSV export and exact flag selection. V150–153 overlapping diagnostic layers, U cycling and browser command, load error reporting. Default off; each group is experimental, not original collision semantics. Export fresh v154 with -VisualPreview, copy surface-triangles.csv to assets/world/bsp/visual-preview/surface-triangles.bscsv, rebuild client. F2 then U requests asset; U again activates first group; cycle five groups and off. K respawns walker after each change. Verify white walls remain blocking, selected blue surfaces block from both sides, unselected surfaces do not gain collision, F2 resets selection. P forward ray remains solid-only. No agent compilation; production gate unchanged.

## V154 owner acceptance
Owner reports 8/8 diagnostic checks passed: client startup, web Surface group button, all five groups, selected surface blocking, unselected surface passage, solid wall blocking, terrain compatibility, F2 reset. Diagnostic combined collision smoke test accepted. Original flag semantics, continuous terrain capsule sweep, production streaming and strict CSG publication remain unverified. No automatic production surface policy inferred from these results.

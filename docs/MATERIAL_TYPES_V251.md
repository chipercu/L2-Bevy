# Типы материалов Salvation · V251

Проверены таблицы пакетов активного источника. Для 22 372 объявленных классов прослежена цепочка наследования по `superPath`. В таблицу включён сам `Engine.Material` и все его потомки. Найдено 53 класса, для 25 из них есть 136 139 записей экспорта с учётом текстур. Ноль означает отсутствие сохранённых экземпляров данного класса в проверенных пакетах. Создание объектов во время игры таким способом не проверяется.

## Охват и воспроизведение

В каталогах первого уровня прочитаны 1 463 пакета (675 UTX, 308 USX, 212 UNR, 86 UKX, 80 U, 76 UAX, 16 UIX, 10 UGX). Для двух звуковых архивов NPC крупнее 256 МиБ отдельно проверены таблицы без декодирования звука. В них только звук и группы пакетов. Ошибок таблиц и противоречий между родительскими классами не обнаружено.

1. Получить активный корень через `clientRoot`. Для каждого пакета зафиксировать SHA-256 файла и прочитать таблицы имён, импорта и экспорта через `scanPackage` без текстурных данных. Для крупных архивов достаточно таблиц с проверкой смещений и размеров.
2. Для экспортов с `classRef == 0` собрать пары `path → superPath`, сравнивать пути без учёта регистра и остановить обход при цикле. Выбрать классы, чья цепочка доходит до `Engine.Material`.
3. Сгруппировать экспорты по точному `classPath`, без суммирования дочерних типов в родительском. Одинаковые по SHA-256 пакеты учитывать один раз. Осталось 1 417 уникальных пакетов. Это число записей, независимо от того, видны ли они на карте. Локальный отчёт этого прохода хранится в `data/diagnostics/materials/types-v251.json`.

Обе папки `System-eu` и `System-ru` содержат по 40 одинаковых по SHA-256 пакетов U. У `Engine.u` SHA-256 равен `ca8605bc886883dc59dfef3fe2644ae319d2761e87e3daec4e9dbe45cff12cc9`. У трёх файлов `L2CompiledShader.bin`, `L2PreCompiledShader.bin`, `Predefinedshader.bin` проверено совпадение между локализациями. Содержимое скомпилированных шейдеров, нативный код и создаваемые им классы не исследовались.

## Классы

Класс | Родитель | Пакет определения | Экземпляры
--- | --- | --- | ---:
Engine.Texture | Engine.BitmapMaterial | Engine.u | 71038
Engine.FinalBlend | Engine.Modifier | Engine.u | 44522
Engine.Shader | Engine.RenderedMaterial | Engine.u | 16560
Engine.TexEnvMap | Engine.TexModifier | Engine.u | 1508
Engine.Combiner | Engine.Material | Engine.u | 923
Engine.TexPanner | Engine.TexModifier | Engine.u | 455
Engine.FadeColor | Engine.ConstantMaterial | Engine.u | 254
Engine.TexCoordSource | Engine.TexModifier | Engine.u | 222
Engine.Cubemap | Engine.Texture | Engine.u | 95
Engine.GlowModifier | Engine.Modifier | Engine.u | 89
Engine.TexOscillator | Engine.TexModifier | Engine.u | 86
Engine.UserDefinableMaterial | Engine.Material | Engine.u | 66
Engine.VertexColor | Engine.RenderedMaterial | Engine.u | 62
Fire.FireTexture | Fire.FractalTexture | Fire.u | 60
Engine.TexRotator | Engine.TexModifier | Engine.u | 54
Engine.MaterialSequence | Engine.Modifier | Engine.u | 52
Engine.TexScaler | Engine.TexModifier | Engine.u | 30
Engine.ColorModifier | Engine.Modifier | Engine.u | 28
Engine.ConstantColor | Engine.ConstantMaterial | Engine.u | 23
Engine.TexPannerTriggered | Engine.TexPanner | Engine.u | 3
Fire.WetTexture | Fire.WaterTexture | Fire.u | 3
Engine.MaskTexture | Engine.Texture | Engine.u | 2
Engine.TexOscillatorTriggered | Engine.TexOscillator | Engine.u | 2
Engine.ColorWheel | Engine.Texture | Engine.u | 1
Engine.OpacityModifier | Engine.Modifier | Engine.u | 1
Engine.Material | Core.Object | Engine.u | 0
Engine.ShadowBitmapMaterial | Engine.BitmapMaterial | Engine.u | 0
Engine.RenderedMaterial | Engine.Material | Engine.u | 0
Engine.Modifier | Engine.Material | Engine.u | 0
Engine.TexModifier | Engine.Modifier | Engine.u | 0
Engine.BitmapMaterial | Engine.RenderedMaterial | Engine.u | 0
Engine.ConstantMaterial | Engine.RenderedMaterial | Engine.u | 0
Engine.RealtimeGenerationTexture | Engine.Texture | Engine.u | 0
Engine.ScriptedTexture | Engine.BitmapMaterial | Engine.u | 0
Engine.ParticleMaterial | Engine.RenderedMaterial | Engine.u | 0
Engine.ColorMask | Engine.RealtimeGenerationTexture | Engine.u | 0
Engine.ColorVariationMaterial | Engine.RenderedMaterial | Engine.u | 0
Engine.L2ColorModifier | Engine.Modifier | Engine.u | 0
Engine.TexPlanningPanner | Engine.TexPanner | Engine.u | 0
Engine.TexPlanning2Panner | Engine.TexPanner | Engine.u | 0
Engine.TexMatrix | Engine.TexModifier | Engine.u | 0
Engine.MaterialSwitch | Engine.Modifier | Engine.u | 0
Engine.BumpShader | Engine.RenderedMaterial | Engine.u | 0
Engine.ComplementModifier | Engine.Modifier | Engine.u | 0
Engine.ProjectorMaterial | Engine.RenderedMaterial | Engine.u | 0
Engine.TerrainMaterial | Engine.RenderedMaterial | Engine.u | 0
Engine.VolumeTexture | Engine.Texture | Engine.u | 0
Engine.CustomMakedMaterial | Engine.Material | Engine.u | 0
Fire.FractalTexture | Engine.Texture | Fire.u | 0
Fire.WaterTexture | Fire.FractalTexture | Fire.u | 0
Fire.WaveTexture | Fire.WaterTexture | Fire.u | 0
Fire.IceTexture | Fire.FractalTexture | Fire.u | 0
Fire.FluidTexture | Fire.WaterTexture | Fire.u | 0

## Что использует редактор

В `Engine.u` проверены таблицы перечислений `EOutputBlending`, `EFrameBufferBlending`, `EColorOperation`, `EAlphaOperation`, `ETexOscillationType`, `ETexRotationType`, `EColorFadeType`. Расшифровки в `crates/l2-ue2/src/material_ir.rs` соответствуют проверенному варианту Salvation. У другого клиента порядок может отличаться. Числовые значения остаются в данных. Перечисления не доказывают формулы шейдеров или значения пропущенных свойств.

- У `Shader` значение `OutputBlending=1` обозначает `OB_Masked`. Порог `AlphaRef` проверяется отдельно.
- У `FinalBlend` поле `FrameBufferBlending` имеет собственное перечисление. Режимы 0, 2 и 8 обозначают `FB_Overwrite`, `FB_AlphaBlend` и `FB_Add`.
- Просмотр связей в библиотеке охватывает импортированные узлы BSP и Static Mesh. Для локального образца предусмотрены `Texture`, `Shader`, `FinalBlend`, `Combiner`, `ConstantColor`, `FadeColor`, `TexPanner`, `TexScaler`, `TexRotator`, `TexOscillator` с ограничениями по входам и режимам. Операции смешивания с отдельной маской, окружение, кубические и процедурные текстуры, последовательности и триггеры требуют дальнейшей проверки.
- Для сцены действуют профили из [описания Static Mesh](STATIC_MESH_IMPORT.md) и отдельный профиль воды BSP. Анимация образца, расчёт света, туман, отражение и глубина в оригинальном клиенте не проходили покадровое сравнение. Статус связи не гарантирует отрисовку всего графа.

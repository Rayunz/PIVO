# PIVO от Rayun

**PIVO — неофициальный форк [VODKA](https://github.com/skuza-oss/vodka) от skuza и участников проекта.** Rayun самостоятельно поддерживает эту сборку. Вопросы и сообщения об ошибках PIVO направляйте в [Issues этого репозитория](https://github.com/Rayunz/PIVO/issues).

Лаунчер и среда запуска для Windows x64. Одна сборка для разных конфигураций ПК с настройками графики, управлением, статистикой кадров и подготовкой шейдеров.

**[Скачать PIVO для Windows x64](https://github.com/Rayunz/PIVO/releases/latest/download/PIVO-win64.zip)** · [Все версии](https://github.com/Rayunz/PIVO/releases) · [Сообщить о проблеме](https://github.com/Rayunz/PIVO/issues)

## Первый запуск

1. Распакуйте весь архив `PIVO-win64.zip` в отдельную папку с правами на запись. Оставьте `pivo.exe`, `pivo-launcher.exe` и `shader-replace` рядом.
2. Откройте `pivo-launcher.exe` и выберите папку со своим `game_scarlett_master.exe`. Игровые файлы в сборку не входят.
3. Откройте «Настройка ПК», затем «Компоненты». Установите рекомендованные для вашей видеокарты библиотеки. Для загрузки дополнительных компонентов нужен интернет.
4. Выберите разрешение и настройки графики. Нажмите «Подготовить шейдеры», дождитесь окончания и нажмите «Играть».

Для окна лаунчера нужен Microsoft Edge WebView2. Для игры требуются совместимая видеокарта с DirectX 12, расширенными барьерами и аппаратной трассировкой лучей, а также актуальный драйвер. При первом запуске на NVIDIA возможен запрос Windows для настройки профиля драйвера.

### Настройки и производительность

- **F9** переключает статистику. Частота кадров игры и частота вывода с генерацией показаны отдельно. **F10** открывает игровое меню.
- Лаунчер выбирает язык Windows при первом запуске. Язык и папки можно изменить в настройках.
- Движок выбирает оптимизированные пути AVX2 и BMI2 по возможностям процессора. Быстрая распаковка BC7 включена по умолчанию. Параметры распаковки и очереди рендеринга доступны в разделе «Дополнительно».
- Количество потоков загрузки зависит от доступной памяти и процессора. При сокращении запаса видеопамяти движок уменьшает объём предварительной загрузки и кэша неактивных текстур.
- Кэш хранит индексы прогретых конвейеров для восьми конфигураций. Первый запуск после обновления может занять больше времени.
- Лаунчер предлагает компоненты для DLSS, FSR и XeSS. Доступность функций зависит от видеокарты и драйвера. Пять потоков записи команд сохраняют возможность асинхронных вычислений.

### Графика и задержка ввода в 0.1.4

- В разделе графики доступна **анизотропная фильтрация 16×**. Она повышает чёткость текстур, видимых под углом, например дорожного покрытия. Применяется к текстурам, для которых игра уже использует анизотропную фильтрацию. По умолчанию выключена. После изменения перезапустите игру.
- **NVIDIA Reflex 2 Frame Warp** доступен в настройках масштабирования рядом с обычным Reflex и в меню F10. Это экспериментальная функция для NVIDIA RTX. Она уточняет поворот камеры перед выводом кадра. По умолчанию выключена. Для работы включите масштабирование, отключите генерацию кадров и используйте совместимую библиотеку NVIDIA `nvngx_latewarp.dll` в папке `dlss` или `streamline` рядом с `pivo.exe`. Лаунчер также проверяет каталог моделей NVIDIA NGX. После добавления библиотеки откройте раздел масштабирования заново и перезапустите игру. Библиотека в архив не входит. Состояние работы смотрите в F10.
- При загрузке текстур движок повторно использует временную память. Исправлены расчёт маски воды на краях кадра и выбор ресурсов в одном вычислительном шейдере на Radeon RX 6000. После обновления может потребоваться повторная подготовка шейдеров.

### Обновление

С версии **0.1.3** лаунчер при запуске проверяет стабильные релизы [Rayunz/PIVO](https://github.com/Rayunz/PIVO/releases). Для ручной проверки нажмите **«Обновления»** внизу слева. Когда появится новая версия, закройте игру и нажмите **«Обновить и перезапустить»**. Кнопка **«Позже»** скроет предложение до следующего запуска или ручной проверки.

Лаунчер скачает `PIVO-win64.zip`, проверит SHA-256 по данным GitHub, обновит файлы сборки и перезапустится. `pivo.exe` должен лежать рядом с `pivo-launcher.exe`. Обновление сохраняет настройки, привязки клавиш, сохранения, моды и кэш.

**Переход с 0.1.2** выполняется вручную один раз. Закройте игру и лаунчер, сделайте копии `data`, `bindings.ini` и `launcher-config.json`. Распакуйте содержимое папки `PIVO` из нового архива в папку с прежним `pivo-launcher.exe` с заменой файлов.

## Build from source

Use Windows x64 with Visual Studio C++ Build Tools, a Windows SDK with `dxc.exe`, Rust via rustup, Node.js 22.16+ and pnpm 10. The Rust toolchain is pinned in `rust-toolchain.toml`. Run the following from the repository root in PowerShell.

```powershell
pnpm --dir pivo install --frozen-lockfile
powershell.exe -NoProfile -File scripts/build-engine.ps1
powershell.exe -NoProfile -File scripts/build-launcher.ps1
```

For packaging, stage `SDL3.dll`, `sdl3-license.txt`, `D3D12/D3D12Core.dll` and `D3D12/LICENSE.txt` in a runtime directory. The [runtime manifest](pivo/src-tauri/src/runtimes.rs) lists the upstream archives, member names and SHA-256 hashes. The same four files are available in the Windows release. Pass the runtime directory to the packaging script.

```powershell
powershell.exe -NoProfile -File scripts/package.ps1 -RuntimeDir C:\PIVO-runtimes
```

The script writes `release/PIVO-win64.zip` and its SHA-256 checksum. Extract the ZIP outside the source tree before playing. The launcher and runtime keep game data outside source checkouts.

For each stable update, bump the version in `pivo/package.json`, `pivo/src-tauri/{Cargo.toml,Cargo.lock,tauri.conf.json}` and rebuild both executables. Publish the ZIP and `.sha256` together as a GitHub release tagged `vX.Y.Z` and mark it as latest. The launcher uses the archive digest returned by the GitHub Releases API and verifies the build IDs of both executables against the tag.

## Авторы и лицензия

Интерфейс PIVO адаптирован из VODKA 0.7.0, механизм обновления основан на VODKA 0.7.1. Ядро основано на Whiskey 0.1.1 (frizzynero и участники проекта), которая использует VODKA 0.7.0 на базе LARP.

В версии 0.1.2 использованы изменения [VODKA 0.7.1](https://github.com/skuza-oss/vodka/tree/0585b4086b34ce767e0e2e16274ddab240ceba9a) для DirectStorage, BCPack и кэша конвейеров, а также [SHADDER v10](https://github.com/shadder6/SHADDER/tree/e138276) для работы с видеопамятью и декодирования BC7 из LarpCeption. Дополнительные сведения об авторах сохранены в исходниках.

В версии 0.1.4 адаптированы идеи из [MiniXS от Androtim](https://github.com/Androtim/MiniXS/tree/4265fff) для обработки текстур и маски воды и [larp-amd от iceboerg00](https://github.com/iceboerg00/larp-amd/tree/3b762b7) для обработки индексов ресурсов на RDNA 2. Оба проекта основаны на LARP. Экспериментальный код Frame Warp уже входил в ядро PIVO, в этой версии добавлены управление через интерфейс и проверка доступности.

Исходный код распространяется по [GPL-3.0](LICENSE). У сторонних библиотек и шрифтов свои лицензии. Тексты лицензий входят в архив.

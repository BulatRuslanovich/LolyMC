# Локальная упаковка LolyMC

Сборщик на Rust работает с уже собранными программами. Он берёт только явно названные файлы. Java, игровые файлы, профили, локальная конфигурация и миры в поставку не входят.

## Подготовка

1. На Windows x64 и Linux x64 выполните `cargo build --release --locked -p lolymc-desktop`. Проверьте обе программы в режиме `--demo`. В Linux при сборке под X11 и Wayland нужны обычные системные библиотеки Iced и шрифты. На машине для упаковки установите NSIS 3, squashfs-tools и desktop-file-utils.
2. Если изменилась геометрия знака, выполните `cargo run --locked -p lolymc-desktop --example export_brand`. Проверьте изменения `assets/lolymc.ico` и `assets/lolymc.png`.
3. Поместите [runtime-x86_64 из выпуска 20251108](https://github.com/AppImage/type2-runtime/releases/tag/20251108) и его [лицензию](https://github.com/AppImage/type2-runtime/blob/20251108/LICENSE) в отдельный каталог. Второй файл назовите `type2-runtime.LICENSE`. Сборщик сверяет SHA-256 обоих файлов с константами в `packaging/linux.rs`.
4. Подготовьте уведомления о сторонних компонентах отдельно для каждой ОС. Сверьте лицензии с фактическим составом программ. Если файлы уведомлений не переданы, артефакты предназначены только для локального тестирования. До распространения нужно также утвердить лицензию самого проекта.

## Сборка

Пример запуска на Linux из корня проекта после переноса готового EXE в каталог `staging`.

~~~sh
cargo run --locked -p lolymc-runtime --example package -- \
  --windows staging/lolymc-desktop.exe \
  --linux target/release/lolymc-desktop \
  --runtime staging/runtime-x86_64 \
  --windows-notices staging/THIRD-PARTY-NOTICES-Windows.txt \
  --linux-notices staging/THIRD-PARTY-NOTICES-Linux.txt \
  --out-dir target/dist/candidate
(cd target/dist/candidate && sha256sum -c SHA256SUMS)
~~~

Для одной платформы передайте только соответствующие аргументы. Для Windows нужен `makensis` в PATH. Для каждого прогона используйте новый каталог вывода. Проверка SHA-256 помогает обнаружить изменения файла. Перед публикацией отдельно проверьте подписи и происхождение артефактов.

## Проверка на чистой системе

- ZIP распакуйте в доступную для записи папку. Запустите `LolyMC/lolymc-desktop.exe`. Маркер `portable.txt` включает хранение настроек рядом с программой. При обновлении сохраните каталог `LolyMC-data`.
- Установщик Windows работает для текущего пользователя. Проверьте чистую установку, повторную установку, возврат к предыдущему выпуску и удаление. Для проверки используйте отдельную библиотеку. Сравните файлы миров до и после.
- Для AppImage выполните `chmod +x LolyMC-*.AppImage` и запустите файл с аргументом `--demo`. Если FUSE недоступен, используйте `--appimage-extract-and-run --demo`. В AppImage флаг `--portable` отключён. Для переноса используйте постоянные каталоги `XDG_CONFIG_HOME` и `XDG_DATA_HOME`.

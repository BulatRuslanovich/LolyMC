# LolyMC

Открытый проект нативного лаунчера Minecraft Java Edition для Windows и Linux. Сейчас доступен консольный прототип анализа Vanilla. Можно запустить подготовленную Vanilla из командной строки. Графический интерфейс и автоматическая установка ещё в разработке.

**Неофициальный проект Minecraft. Mojang и Microsoft не участвуют в разработке и не одобряли этот продукт.**

## Проверка метаданных

Установите стабильный Rust через rustup и выполните из корня проекта.

~~~sh
cargo run --locked --bin audit
cargo run --locked --bin preview -- 1.21.1 windows
cargo run --locked --bin preview -- 1.13 linux
cargo run --locked --bin audit -- --offline
~~~

Первый запуск загружает [индекс версий Mojang](https://piston-meta.mojang.com/mc/game/version_manifest_v2.json) и JSON каждой версии. Игровые архивы, Java и данные профилей не нужны. Успешные загрузки сохраняются в `.cache/mojang`. При ошибке можно повторить команду. Режим `--offline` читает локальный индекс и проверяет SHA-1 файлов по нему.

Отчёт `.cache/report.json` содержит тип версии, URL, хеш, формат аргументов, требование Java, причину исключения или размеры списков библиотек. Поле error означает ошибку чтения или обработки данных. Preview печатает шаблон с отдельными JVM-аргументами, аргументами игры, classpath и списком архивов для извлечения. Пути условные, подстановки ещё не выполнены. Поддерживаются правила для Windows 10/11 и Linux x86-64 с отключёнными дополнительными функциями.

## Запуск локальной Vanilla

После audit укажите версию, корень отдельной подготовленной установки, путь к Java нужной версии и локальный ник. Для примера используется PowerShell.

~~~powershell
$java = 'C:\Program Files\Java\jdk-25\bin\java.exe'
cargo run --locked --bin launch -- check 26.3 D:\Games\LolyMC $java Steve
cargo run --locked --bin launch -- dry-run 26.3 D:\Games\LolyMC $java Steve
cargo run --locked --bin launch -- play 26.3 D:\Games\LolyMC $java Steve
~~~

В корне ожидаются `versions/26.3/26.3.jar`, `libraries/`, `assets/indexes/` и `assets/objects/`. Относительные пути вычисляются от текущего каталога. Используйте доверенные локальные файлы и JVM. Не указывайте рабочую папку чужой сборки. Аргументы и контрольные суммы берутся из локального кэша Mojang.

- `check` запускает проверку версии Java x64 и сверяет клиент, библиотеки, индекс и объекты ресурсов. Файлы автоматически не скачиваются.
- `dry-run` дополнительно загружает главный класс через JVM без выполнения main. Требуется Java 9 или новее.
- `play` запускает игру в `instances/26.3/` и ждёт завершения. Нативные библиотеки распаковываются во временную папку.

Игра может обращаться к сетевым службам. У локального профиля нет доступа к Realms и серверам с обязательной проверкой Microsoft.

## Разработка

~~~sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
~~~

[План и техническое задание](PLAN.md) · [Результаты проверки](docs/audit.md)

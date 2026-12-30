# Работа над LolyMC

[English quick start](#english-quick-start) · [Инструкции репозитория](AGENTS.md) · [План](PLAN.md) · [Безопасность](SECURITY.md)

## С чего начать

Прочитайте таблицу «Продолжить работу отсюда», техническое задание и нужный этап в `PLAN.md`. Сверьте ветку, последний коммит и изменения в рабочем каталоге. Учитывайте работу других участников, в том числе изменения, которые ещё не попали в коммит.

Для сборки нужен стабильный Rust. При использовании rustup настройки `rust-toolchain.toml` выбирают канал stable и компоненты rustfmt и Clippy. Выполняйте команды из корня репозитория.

~~~sh
cargo run --locked -p lolymc-desktop -- --demo
cargo run --locked -p lolymc-desktop -- --demo --compact
~~~

Демо использует данные в памяти. Для проверки реального сохранения создайте отдельную тестовую папку данных. Если выбрали `--portable`, помните о размещении данных рядом с исполняемым файлом. Не используйте рабочие миры игроков, каталоги других лаунчеров или домашнюю библиотеку для испытаний переноса, удаления и восстановления.

## Границы изменений

| Пакет | Зона ответственности | Пример проверки |
|---|---|---|
| `lolymc-core` | Разбор данных, совместимость и воспроизводимые планы без доступа к ОС и сети | Неизвестная версия загрузчика, конфликт зависимостей |
| `lolymc-runtime` | Файлы, сетевые запросы, архивы, Java, запуск процессов, отмена и восстановление | Прерывание копирования между дисками, восстановление из локального журнала |
| `lolymc-desktop` | Нативные экраны Iced, навигация, состояния операций и диалоги | Смена выбранной сборки до ответа фоновой задачи |

Опишите ожидаемое поведение и воспроизведите проблему на минимальных данных. Для исправления добавьте регрессионный тест. Временные каталоги, локальный HTTP-сервер и сгенерированные архивы позволяют проверять большинство сценариев без установленной игры. Для операций записи проверьте также отмену и повторную попытку. При импорте сравните содержимое источника до и после.

## Проверки

~~~sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
~~~

Для проверки отдельного изменения можно сузить область тестов.

~~~sh
cargo test --locked -p lolymc-core --lib transfer
cargo test --locked -p lolymc-runtime --test transfer
cargo test --locked -p lolymc-runtime --test relocate
cargo test --locked -p lolymc-runtime --test worlds
cargo test --locked -p lolymc-desktop -- transfer::tests
~~~

После загрузки зависимостей Cargo для работы без доступа к реестру можно выполнить `cargo test --workspace --locked --offline`. Флаг Cargo относится к получению зависимостей. Для проверки поведения приложения без сети отключайте сеть в отдельной тестовой среде. [Два дополнительных теста Modrinth](docs/modrinth.md) используют публичные метаданные и запускаются явно.

При ручной проверке интерфейса попробуйте пустую библиотеку, длинное название на русском, переключение сетки и списка, минимальную ширину окна, навигацию с клавиатуры и переход в другой раздел во время операции. Если запускаете Minecraft отдельно, зафиксируйте, удалось ли войти в мир, сохранить его и завершить игру. Открытие окна и успешный вход в мир — разные результаты.

## Аудит версий Minecraft

Этот инструмент проверяет метаданные и шаблоны запуска. Игровые архивы и Java для него не нужны. Первый вызов обновляет индекс Mojang и получает недостающие JSON версий. Кэш находится в `.cache/mojang`.

~~~sh
cargo run --locked --bin audit
cargo run --locked --bin preview -- 1.21.1 windows
cargo run --locked --bin preview -- 1.13 linux
cargo run --locked --bin audit -- --offline
~~~

`preview` читает локальный кэш и выводит шаблон аргументов JVM и игры, classpath и списки нативных архивов. `audit --offline` повторяет аудит по сохранённому индексу. В `.cache/report.json` записаны хеш индекса, версии, требования Java, причины исключения, результаты построения плана для каждой ОС и ошибки. Отличайте неподдерживаемый формат метаданных от ошибки загрузки или чтения. [Первичные результаты проверки](docs/audit.md) относятся к указанной там редакции индекса.

## Проверить уже установленную игру

Для отдельной тестовой установки в PowerShell можно явно указать путь к JVM. Замените примеры путей на расположение тестовой папки данных и подходящей Java x64. Вторая команда дополнительно вызывает режим `--dry-run` самой JVM. Он доступен с Java 9.

~~~powershell
$java = 'C:\Program Files\Java\jdk-21\bin\java.exe'
cargo run --locked --bin launch -- check 1.21.1 D:\Games\LolyTest $java Steve
cargo run --locked --bin launch -- dry-run 1.21.1 D:\Games\LolyTest $java Steve
~~~

CLI сначала ищет метаданные в `metadata/mojang` папки установки. При отсутствии и индекса, и закреплённой версии он проверяет кэш `.cache/mojang` от `audit`. Приложение с графическим интерфейсом использует метаданные в папке данных. Чтобы проверить автономный запуск именно из библиотеки, повторите его через карточку сборки.

## Перед отправкой

- Проверьте `git diff --check` и состав изменений. Не включайте кэш, личные настройки, ключи, журналы, игровые файлы, моды или собранные исполняемые файлы. Снимки интерфейса делайте на тестовой библиотеке.
- Обновите затронутые инструкции. По правилам [AGENTS.md](AGENTS.md) внесите итог в таблицу передачи работы и журнал `PLAN.md`. Отмечайте завершёнными только проверенные задачи. Отдельно укажите результаты и пробелы для Windows и Linux.
- В описании изменения укажите сценарий пользователя, проверенные команды и ограничения. Отметьте, затрагивает ли изменение формат данных и как восстановить прежнее состояние.
- Заголовок коммита пишите в повелительном наклонении на английском, например `Keep the selected profile when moving an instance`.

## English quick start

Read [AGENTS.md](AGENTS.md), the handoff table and the relevant stage in [PLAN.md](PLAN.md). Use stable Rust and the committed lockfile. Run the demo commands above to inspect the UI without loading a real library. For file operations, use isolated fixtures and preserve source data through success, cancellation and failure.

Keep deterministic planning in `lolymc-core`, platform I/O in `lolymc-runtime` and native Iced screens in `lolymc-desktop`. Include a regression test for bug fixes. Run formatting, Clippy and workspace tests using the commands under **Проверки**. Record Windows and Linux results separately, including untested scenarios. Update the handoff, completed items and session history in the project plan.

Keep commits focused and use short imperative subjects in English. Exclude game files, personal libraries, tokens and raw logs. Follow [SECURITY.md](SECURITY.md) for sensitive reports.

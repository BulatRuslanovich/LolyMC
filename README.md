# LolyMC

Открытый проект нативного лаунчера Minecraft Java Edition для Windows и Linux. Сейчас доступен консольный прототип анализа Vanilla. Окно приложения и запуск игры ещё в разработке.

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

## Разработка

~~~sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
~~~

[План и техническое задание](PLAN.md) · [Результаты проверки](docs/audit.md)

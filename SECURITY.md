# Безопасность LolyMC

[English](#reporting-a-security-issue) · [Восстановление](docs/recovery.md)

## Сообщить о проблеме

Если ошибка может раскрывать личные данные, запускать посторонний код или повреждать файлы вне выбранной сборки, передайте подробности разработчику по закрытому каналу. Не публикуйте технические детали в обычной задаче, запросе на слияние или комментарии.

Если в разделе **Security** репозитория доступна кнопка **Report a vulnerability**, используйте её. Если закрытая отправка недоступна и у вас нет согласованного личного контакта, запросите у владельца проекта приватный способ связи без описания уязвимости. У проекта пока нет отдельного опубликованного адреса для таких сообщений.

Полезно указать следующие сведения.

- Версия или коммит LolyMC, ОС и архитектура, режим запуска и затронутый раздел.
- Ожидаемые границы доступа, фактическое поведение и возможные последствия.
- Минимальная последовательность действий на искусственных данных в отдельном каталоге. Уберите имена пользователей и приватные пути.
- Наличие резервной копии и способ избежать повторного сбоя, если он известен.

Не отправляйте ключи API, файлы аккаунтов, токены, переписку, полные журналы или архивы реальных миров. Если нужен журнал, создайте [очищенный экспорт](docs/recovery.md) и прочитайте его перед передачей. Для обычных ошибок интерфейса или совместимости используйте шаблон публичного отчёта только после удаления личных данных.

## Работа с файлами

- Выбирайте доверенную папку данных и исполняемый файл Java. При запуске моды могут выполнять код с правами текущего пользователя. Forge и NeoForge могут запускать инструменты установки после подтверждения плана.
- Проверка контрольной суммы сравнивает содержимое с указанным значением. Даже совпадающий файл может содержать нежелательный код. Для локальных файлов сверяйте источник и точную версию.
- Перед импортом закройте игру и проверьте отчёт о копировании. Перед экспортом `.mrpack` проверьте список вложений, включая настройки и скрипты. Не отправляйте резервные копии как пример ошибки.
- При неожиданном изменении данных остановите повторные попытки, закройте программу и сохраните исходные файлы и журналы в отдельной приватной папке. См. [инструкции восстановления](docs/recovery.md).

LolyMC находится в разработке. Перечень поддерживаемых выпусков и сроки исправлений пока не установлены.

## Reporting a security issue

If an issue could expose personal data, execute unexpected code or modify files outside the selected instance, report it privately. Keep sensitive details out of public issues, pull requests and comments.

If **Security → Report a vulnerability** is available for this repository, use it. Otherwise, use an agreed private channel or ask the maintainer how to contact them privately without disclosing the issue. The project has no separate published security address at this time.

Include the app revision, OS, architecture, mode, affected feature, expected behavior, observed impact and minimal steps using synthetic data. Omit credentials, chat, user names, private paths, raw logs and real game data. If a log is necessary, review a [sanitized export](docs/recovery.md#english-quick-reference) before sending it.

Use a trusted Java executable and trusted mod sources. A matching checksum verifies file contents against a reference value. It does not evaluate what a mod or installer does when it runs. If files change unexpectedly, stop retries and preserve a private copy of the originals and journals before attempting recovery.

LolyMC is in development. There is no published support window or guaranteed response time.

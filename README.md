# L2 Next

Браузерный редактор игровых ресурсов и отдельный клиент на Rust и Bevy. В редакторе можно импортировать ресурсы UE2, собрать персонажа, отредактировать анимацию и подготовить тестовую сцену для клиента. Регионы, террейн и сетевая игра остаются в плане.

[Документация](docs/README.md) · [Что реализовано](docs/editor/AUDIT.md) · [Задачи](docs/development/TASKS.md) · [Правила разработки](AGENTS.md)

## Браузерный редактор

Выполняйте команды из корня проекта. Для Windows нужны Rust 1.97.1, цель WebAssembly, Node.js с npm и браузер с WebGPU. Версия wasm-bindgen CLI должна совпадать с Cargo.lock. Если нужная версия уже установлена, пропустите команду cargo install.

~~~powershell
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
npm.cmd --prefix apps/editor/ui ci --ignore-scripts
npm.cmd --prefix apps/editor/ui run editor
~~~

Для повторного запуска достаточно последней команды. Для сборки без запуска добавьте к ней `-- --build-only`. После изменения package-lock.json повторите установку зависимостей. Откройте [редактор](http://127.0.0.1:8038/). Порт можно сменить через переменную окружения `L2_EDITOR_PORT`. Остановите Host сочетанием Ctrl+C перед пересборкой. [Профили, кэш и диагностика](docs/development/BUILD_CACHE.md).

## Локальные ресурсы

Исходные пакеты клиента, локальный проект `content` и сборка `target/client` хранятся раздельно. После клонирования игровых ресурсов в библиотеке нет. Репозиторий l2-bevy для сборки не требуется.

1. Откройте **Инструменты → Импорт из оригинального клиента → Настройки источников**. Подключите папку клиента на компьютере Host.
2. В **Каталоге ресурсов** выберите объект, проверьте зависимости и подтвердите импорт. [Подробная инструкция и режимы повторного импорта](docs/editor/IMPORT.md).
3. Откройте импортированный ресурс в библиотеке. [Рабочее пространство](docs/editor/README.md#рабочее-пространство).

Для первичной загрузки совместимых GLB в пустой проект доступна команда `cargo run --locked -p l2-editor -- --init-library "path/to/one.glb"`. Для проверки существующей библиотеки используйте `cargo run --locked -p l2-editor -- .`.

## Тестовая сцена клиента

Откройте модель с материалами и выберите **Сборка → Собрать тестовую сцену**. В Windows укажите каталог assets из результата сборки. Вместо HASH подставьте имя созданной папки.

~~~powershell
$env:L2_ASSETS = (Resolve-Path 'target/client/HASH/assets').Path
cargo run --locked -p l2-client
~~~

Клиент загружает `main.l2scene`. Выбор клипа и подготовка анимаций описаны в [руководстве по анимации](docs/editor/ANIMATION.md). Для запуска игры по сети отдельного сценария пока нет.

## Запуск в RustRover

Конфигурация **L2 Next - Client** запускает клиент. Для тестовой сцены передайте `L2_ASSETS` в окружении конфигурации. **L2 Next - Check Content** проверяет библиотеку. **L2 Next - Editor Web** запускает Host для уже собранного интерфейса.

## Проверки

~~~powershell
cargo editor-test
npm.cmd --prefix apps/editor/ui test
~~~

## Проверки рабочего пространства и платформ

```powershell
cargo fmt --all -- --check
cargo check --locked --workspace --all-targets
cargo test --locked --workspace
cargo web-client-check
cargo web-editor-check
```

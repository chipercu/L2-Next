# L2 Next

Независимый проект на Rust 1.97.1 и Bevy 0.20.1. Старая рабочая копия l2-bevy служит справочником. Для сборки она не требуется.

[Архитектура и решения](docs/ARCHITECTURE.md) · [План и приёмка](docs/TASKS.md) · [Карта исходников для изучения экспорта](docs/REFERENCE.md)

## Запуск из корня проекта на Windows

```powershell
cargo run --locked -p l2-client
cargo run --locked -p l2-editor -- .
cargo run --locked -p l2-editor-ui
```

Клиент показывает синтетическую сцену. Нативный host пока только проверяет наличие каталога content. Отдельный запуск UI на Windows предназначен для разработки. Кнопка Rotate 45 deg должна поворачивать куб вокруг вертикальной оси. Изменение живёт только в памяти. Интерфейс ещё не соединён с host.

## Проверки

```powershell
cargo fmt --all -- --check
cargo check --locked --workspace --all-targets
cargo test --locked --workspace
cargo check --locked -p l2-client --target wasm32-unknown-unknown
cargo check --locked -p l2-editor-ui --target wasm32-unknown-unknown
```

rustup выбирает версию из rust-toolchain.toml. Для нативных сборок Windows в IDEA и оболочке использовать один путь к rustc.exe. Проверка WASM не создаёт готовый сайт. Оболочка Web, упаковка Android, редактор карт, импорт и сетевой клиент ещё не реализованы.

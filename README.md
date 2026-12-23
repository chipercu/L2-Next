# L2 Next

**[Целевая архитектура проекта](docs/TARGET_ARCHITECTURE.md)** · Будущая структура, граф зависимостей, данные, редактор, платформы и онлайн.

Независимый проект на Rust 1.97.1 и Bevy 0.20.1. Старая рабочая копия l2-bevy служит справочником. Для сборки она не требуется.

[Архитектура и решения](docs/ARCHITECTURE.md) · [План и приёмка](docs/TASKS.md) · [Карта исходников для изучения экспорта](docs/REFERENCE.md)

## Запуск из корня проекта на Windows

```powershell
cargo run --locked -p l2-client
cargo run --locked -p l2-editor -- .
cargo run --locked -p l2-editor-ui
```

Клиент показывает синтетическую сцену. По умолчанию host проверяет каталог content. Отдельный запуск UI на Windows предназначен для разработки.

## Браузерный редактор на Windows

Нужны цель wasm32-unknown-unknown, wasm-bindgen CLI версии 0.2.130 из Cargo.lock и браузер с WebGPU. Из корня проекта выполнить в PowerShell.

~~~powershell
cargo build --locked --target wasm32-unknown-unknown -p l2-editor-ui
wasm-bindgen --target web --out-dir target/editor-web --out-name editor target/wasm32-unknown-unknown/debug/l2-editor-ui.wasm
cargo run --locked -p l2-editor -- --web
~~~

Открыть [локальный редактор](http://127.0.0.1:8038/). Остановка сервера через Ctrl+C. После изменения UI повторить сборку и упаковку. Сервер разработки на loopback отдаёт оболочку, JS, WASM и один файл стилей редактора. Документы проекта не подключены. Отладочный WASM большой, при первом открытии дождитесь сцены.

В панели Inspector перетащите число Position X. Rotate +30 поворачивает объект, Teal / Amber переключает цвет, Reset возвращает начальную позу и цвет. Все изменения временные.

## Стили редактора

[workspace.css](apps/editor/ui/assets/styles/workspace.css) загружает Bevy Flair 0.9.0. В этом файле задаются размеры, расположение, отступы, границы и цвета панелей. Элементы управления и их состояния оформляет Feathers. Обычные стили HTML не применяются к объектам внутри Canvas.

Сохраните CSS и нажмите **Reload CSS** на верхней панели. Стандартная клавиша — **F8**. Это ручная перезагрузка стилей без сборки Rust, перезапуска сервера и перезагрузки страницы. Например, измените переменную `--panel`, проверьте цвет панелей, верните значение и снова нажмите Reload CSS. При изменении структуры интерфейса в Rust нужна повторная сборка. Для локального запуска UI используйте cargo run из раздела выше, чтобы Bevy нашёл каталог assets пакета.

## Команды и сочетания клавиш

**Shortcuts** открывает настройки. Выберите **Set shortcut** или текущее сочетание напротив команды и нажмите нужные клавиши. Поддерживаются физические клавиши A–Z, 0–9, F1–F12 и модификаторы Ctrl, Alt, Shift, Super. При конфликте редактор укажет занятую команду. Нажмите **Cancel** или Escape для отмены записи сочетания.

**Clear** снимает привязку одной команды. **Restore defaults** восстанавливает стандартные настройки всех команд. **Close** закрывает панель. Кнопки команд работают и без назначенных клавиш. Некоторые комбинации перехватываются браузером или ОС. Если редактор их не получает, выберите другое сочетание.

Привязки сохраняются сразу. В браузере они относятся к текущему профилю и адресу сайта (localStorage, ключ l2-next.shortcuts.v1). На Windows при нативном запуске — к файлу L2Next/shortcuts-v1.txt в LOCALAPPDATA. Это настройки рабочего места, в Content и игровой выпуск они не входят.

## Проверки

```powershell
cargo fmt --all -- --check
cargo check --locked --workspace --all-targets
cargo test --locked --workspace
cargo check --locked -p l2-client --target wasm32-unknown-unknown
cargo check --locked -p l2-editor-ui --target wasm32-unknown-unknown
```

rustup выбирает версию из rust-toolchain.toml. Для нативных сборок Windows в IDEA и оболочке использовать один путь к rustc.exe. Проверка WASM не создаёт готовый сайт. Оболочка Web для игры, упаковка Android, редактор карт, импорт и сетевой клиент ещё не реализованы.

# L2 Next

**[Целевая архитектура проекта](docs/TARGET_ARCHITECTURE.md)** · Будущая структура, граф зависимостей, данные, редактор, платформы и онлайн.

Независимый проект на Rust 1.97.1 и Bevy 0.20.1. Старая рабочая копия l2-bevy служит справочником. Для сборки она не требуется.

[Архитектура и решения](docs/ARCHITECTURE.md) · [План и приёмка](docs/TASKS.md) · [Карта исходников для изучения экспорта](docs/REFERENCE.md)

## Запуск в RustRover

Откройте корень проекта, выберите конфигурацию на верхней панели и нажмите **Run** (Shift+F10 в стандартной раскладке Windows).

| Конфигурация | Что запускается |
|---|---|
| L2 Next - Client | Игровой клиент с тестовой сценой |
| L2 Next - Check Content | Проверка каталога content с выводом пути в консоль |
| L2 Next - Editor Web | Сервер для уже собранного [браузерного редактора](#браузерный-редактор-на-windows) |

## Запуск из корня проекта на Windows

```powershell
cargo run --locked -p l2-client
cargo run --locked -p l2-editor -- .
```

Клиент показывает синтетическую сцену. По умолчанию host проверяет каталог content.

## Браузерный редактор

Панели редактора написаны на React и TypeScript, 3D-сцена работает на Bevy WASM и WebGPU. Нативный Rust Host отдаёт сборку на loopback. Для запуска готовой сборки нужен браузер с доступным WebGPU. Совместимость с Linux и macOS ещё предстоит проверить.

Для сборки нужны цель wasm32-unknown-unknown, wasm-bindgen CLI 0.2.130 из Cargo.lock и Node.js с npm (проверено на Node 22.16). Команды выполняются из корня проекта. На Windows в PowerShell с ограниченной политикой скриптов можно использовать npm.cmd.

~~~sh
npm --prefix apps/editor/ui ci --ignore-scripts
cargo web-editor
wasm-bindgen --target web --remove-name-section --remove-producers-section --out-dir target/editor-web --out-name editor target/wasm32-unknown-unknown/web-dev/l2_editor_viewport.wasm
npm --prefix apps/editor/ui run build
npm --prefix apps/editor/ui test
cargo test --locked -p l2-editor --test web_bundle -- --ignored --nocapture
cargo run --locked -p l2-editor -- --web
~~~

Откройте [редактор](http://127.0.0.1:8038/) и дождитесь появления куба. Для следующего запуска достаточно последней команды или конфигурации Editor Web. Node.js во время работы редактора не требуется. Сервер останавливается по Ctrl+C. Он отдаёт только оболочку, два файла JS, WASM и CSS. Документы проекта пока не подключены.

После изменения Rust в viewport повторите cargo web-editor, wasm-bindgen и сборку UI. TypeScript проверяет вызовы WASM по созданному editor.d.ts. Для правок React достаточно npm --prefix apps/editor/ui run build и перезагрузки страницы. При изменении CSS используйте Reload CSS или F8. Файл [workspace.css](apps/editor/ui/assets/styles/workspace.css) загружается напрямую с диска через разрешённый URL Host.

В Inspector задайте Position X ползунком или введите число и нажмите Enter. Escape отменяет ввод. Rotate +30° поворачивает куб, Teal / Amber переключает цвет, Reset возвращает начальную позу и цвет. Все правки сцены временные.

## Команды и сочетания клавиш

На верхней панели слева расположены команды сцены, справа — **Reload CSS** и **Settings**. Откройте **Settings**, чтобы изменить настройки редактора.

В разделе **Appearance** можно скрыть подсказки сочетаний на кнопках и строку состояния. Изменения применяются сразу и сохраняются отдельно от привязок (l2-next.appearance.v1 в браузере, L2Next/appearance-v1.txt в Windows).

В разделе **Keymap** задаются сочетания команд. Выберите **Set shortcut** или текущее сочетание напротив команды и нажмите нужные клавиши. Поддерживаются физические клавиши A–Z, 0–9, F1–F12 и модификаторы Ctrl, Alt, Shift, Super. При конфликте редактор укажет занятую команду. Нажмите **Cancel recording** или Escape для отмены записи сочетания.

**Clear** снимает привязку одной команды. **Restore defaults** восстанавливает стандартные настройки всех команд. **Close** закрывает окно. Вне записи сочетания его также закрывает Escape. Пока открыты настройки, команды сцены заблокированы. Кнопки команд работают и без назначенных клавиш. Некоторые комбинации перехватываются браузером или ОС. Если редактор их не получает, выберите другое сочетание.

Привязки сохраняются сразу для текущего профиля и адреса браузера (localStorage, ключ l2-next.shortcuts.v1). Это настройки рабочего места, в Content и игровой выпуск они не входят.

## Размер сборки

[Профили и очистка кэша](docs/BUILD_CACHE.md). Команды cargo cache-native, cargo cache-web-host и cargo cache-web только показывают объём. Для WASM используйте профиль web-dev во всех конфигурациях запуска.

## Проверки

```powershell
cargo fmt --all -- --check
cargo check --locked --workspace --all-targets
cargo test --locked --workspace
cargo check --locked --profile web-dev -p l2-client --target wasm32-unknown-unknown
cargo check --locked --profile web-dev -p l2-editor-viewport --target wasm32-unknown-unknown
```

rustup выбирает версию из rust-toolchain.toml. Для нативных сборок Windows в IDEA и оболочке использовать один путь к rustc.exe. Проверка WASM не создаёт готовый сайт. Оболочка Web для игры, упаковка Android, редактор карт, импорт и сетевой клиент ещё не реализованы.

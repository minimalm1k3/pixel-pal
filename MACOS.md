# Pixel Pal для macOS

Тестовая версия для macOS 13 и новее. Один образ подходит для Apple Silicon и Intel.

1. В [GitHub Actions](https://github.com/vaban-ru/pixel-pal/actions/workflows/macos.yml) открой успешную сборку нужного коммита и скачай архив Pixel-Pal-macOS. Для скачивания может понадобиться вход в GitHub.
2. Распакуй архив, открой `Pixel-Pal.dmg`, перетащи Pixel Pal в «Программы» и извлеки образ. Запусти приложение из «Программ».
3. Тестовая сборка подписана локально (ad hoc), без Developer ID и нотариализации Apple. Если macOS не может проверить разработчика, сверь источник и контрольную сумму образа с журналом сборки. Только если доверяешь файлу, используй [инструкцию Apple](https://support.apple.com/ru-ru/102445) для открытия конкретного приложения.
4. В строке меню появится Pixel Pal. Там доступны настройки и выход. Правый клик по питомцу открывает Hub. Чтобы переместить питомца, перетащи его. В настройках Alt означает Option, Win означает Command.

| Сочетание по умолчанию | Действие |
| --- | --- |
| ⌥ ⇧ R | Быстрое напоминание |
| ⌥ ⇧ S | Выделить область для снимка |
| ⌥ ⇧ F | Снимок монитора под курсором |

## Проверка на Mac

- Открой настройки, переключи тему и язык, примерь скин в студии. Перезапусти приложение и проверь позицию и настройки.
- Проверь напоминание, таймер перерыва, поиск курсора, круговое меню и монитор нагрузки.
- Разреши запись экрана для снимков. Проверь выделение между мониторами, подпись, отмену, копирование и сохранение PNG. Для больших раскладок экранов редактор снижает масштаб до 1× и ограничивает холст 48 мегапикселями.
- Для управления «Музыкой», Spotify и VLC macOS может запросить автоматизацию. Реакция на системный звук и чтение видимых баннеров по умолчанию выключены. Для них нужны запись экрана и звука и универсальный доступ соответственно.
- Включи внешний дисплей, разреши локальную сеть и подключи Android в той же сети. Проверь анимацию, Hub, звук и повторное подключение.

Стандартные баннеры macOS остаются видимыми. Доступность текста зависит от настроек предпросмотра и версии системы. По кнопке обновления Pixel Pal скачивает DMG из GitHub Releases, сверяет SHA-256, подпись, идентификатор и версию приложения, затем меняет копию в «Программах» и запрашивает запуск через macOS. При отказе команды запуска приложение пытается вернуть старую версию. Если у приложения нет прав на замену или macOS не разрешает запуск, установи доверенный DMG вручную. Подробнее см. [политику конфиденциальности](PRIVACY.md).

## macOS preview

macOS 13 or later, Apple Silicon and Intel. Download the Pixel-Pal-macOS artifact from a successful [Actions run](https://github.com/vaban-ru/pixel-pal/actions/workflows/macos.yml). Unzip, open the disk image, drag Pixel Pal to Applications and launch it there. The build is ad hoc signed without Apple notarization. Verify the SHA-256 in the build log and follow [Apple’s guidance](https://support.apple.com/en-us/102445) only if you trust the source.

Use the menu bar for settings and quit. Right-click the pet for Hub. Option-Shift-R opens reminders, Option-Shift-S captures a region and Option-Shift-F selects the display under the pointer. The editor limits the desktop canvas to 48 megapixels. Music, Spotify and VLC use Automation. Screenshot capture and optional audio analysis use ScreenCaptureKit. Optional banner reactions require Accessibility and leave system banners visible. User-initiated updates verify the release digest and bundle, then swap the application and request a launch through macOS. If the launch request fails, Pixel Pal tries to restore the previous bundle. Install manually if the folder is read-only or approval is required.

## Local build

Install Xcode Command Line Tools and stable Rust with rustup. Run from the repository root on macOS.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo test --locked
bash installer/macos.sh
```

The output is `target/Pixel-Pal.dmg`. The script verifies both architectures, the app signature and the mounted disk image. The CI job also launches the app with an isolated home directory and checks the pet and settings windows.

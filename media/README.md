# Медиакит Federra 0.2.1

Материалы для статей, анонсов и страниц проекта. Снимки чата и поиска обновлены 29 декабря 2026 года на macOS в ветке 0.2.1. Снимки выделения и настроек сделаны 28 декабря в версии 0.2.0. Внешний вид к выпуску может измениться.

[![Federra. Ваши чаты. Ваш сервер. Ваша свобода.](banners/ru/orbit-1200x630.png)](banners/ru/orbit-1200x630.png)

## Значок приложения

[Оригинал PNG, 1024 × 1024](icons/federra-1024.png) · [Для macOS, ICNS](icons/federra.icns) · [Для Windows, ICO](icons/federra.ico)

Квадратные PNG по длине стороны в пикселях — [16](icons/federra-16.png) · [24](icons/federra-24.png) · [32](icons/federra-32.png) · [48](icons/federra-48.png) · [64](icons/federra-64.png) · [128](icons/federra-128.png) · [180](icons/federra-180.png) · [192](icons/federra-192.png) · [256](icons/federra-256.png) · [512](icons/federra-512.png) · [1024](icons/federra-1024.png).

Сборки используют [исходный PNG](../ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png) и [значок Windows](../packaging/ElementNative.ico). Если рисунок изменится, обновите копии здесь. Для ICNS используйте размеры 1× и 2× из [упаковщика macOS](../scripts/package-macos.sh).

## Баннеры

| Для чего | Размер PNG | Русский | English |
| --- | --- | --- | --- |
| Карточка ссылки на тёмном фоне | 1200 × 630 | [Орбита](banners/ru/orbit-1200x630.png) | [Orbit](banners/en/orbit-1200x630.png) |
| Квадратная публикация на светлом фоне | 1080 × 1080 | [Диалог](banners/ru/dialogue-1080x1080.png) | [Dialogue](banners/en/dialogue-1080x1080.png) |
| Узкая синяя шапка | 900 × 300 | [Сигнал](banners/ru/signal-900x300.png) | [Signal](banners/en/signal-900x300.png) |

Английский слоган взят из [README](../README.md). Русский вариант для этих баннеров — «Ваши чаты. Ваш сервер. Ваша свобода.»

## Снимки приложения на macOS

| Интерфейс | Чат и опрос | Выделение в тёмной теме | Глобальный поиск | Оформление |
| --- | --- | --- | --- | --- |
| Русский | [Чат](screenshots/macos/ru/chat.png) | [Выделение](screenshots/macos/ru/selection.png) | [Поиск](screenshots/macos/ru/search.png) | [Настройки](screenshots/macos/ru/appearance.png) |
| English | [Chat](screenshots/macos/en/chat.png) | [Selection](screenshots/macos/en/selection.png) | [Search](screenshots/macos/en/search.png) | [Settings](screenshots/macos/en/appearance.png) |
| Deutsch | [Chat](screenshots/macos/de/chat.png) | [Auswahl](screenshots/macos/de/selection.png) | [Suche](screenshots/macos/de/search.png) | [Einstellungen](screenshots/macos/de/appearance.png) |
| 日本語 | [チャット](screenshots/macos/ja/chat.png) | [選択](screenshots/macos/ja/selection.png) | [検索](screenshots/macos/ja/search.png) | [設定](screenshots/macos/ja/appearance.png) |

Основное окно — 2604 × 2064 или 2606 × 2064, настройки — 2128 × 1576. Все снимки в PNG с профилем sRGB и прозрачностью вокруг окна. [Демонстрационный профиль](../src/screenshots.rs) использует вымышленные чаты без входа на сервер. Язык меняется у элементов интерфейса. Названия чатов, сообщения и опрос на всех снимках одинаковые.

Для повторной съёмки задайте `ELEMENT_LANGUAGE` равным `ru`, `en`, `de` или `ja` и следуйте [инструкции разработчика](../README.md#development). Команда перезаписывает `docs/screenshots`, поэтому запускайте её в отдельной копии и переносите четыре PNG после проверки. На кадре поиска должны быть видны два результата по запросу «Al». Иллюстрации для [Mac App Store](../docs/screenshots/appstore/) собираются отдельно.

Сведения о фотографиях и пиктограммах — в [разделе Credits](../README.md#credits).

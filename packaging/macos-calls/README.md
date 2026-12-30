# CallMedia

Модуль для macOS 13 и новее. Для LiveKit 2.21.0 нужен Swift 6.2 или новее.
Из каталога пакета можно собрать библиотеку и проверить ABI без комнаты, устройств и токенов.

```sh
swift test --traits CallLab --disable-automatic-resolution
bin="$(swift build --show-bin-path)"
clang -Iinclude Tests/smoke.c -L"$bin" -lCallMedia -Wl,-rpath,"$bin" -o "$bin/c-smoke"
rustc --edition 2021 Tests/smoke.rs -L "$bin" -C link-arg=-Wl,-rpath,"$bin" -o "$bin/rust-smoke"
"$bin/c-smoke" && "$bin/rust-smoke"
```

## Подключение к Federra

Для macOS с функцией Cargo `desktop` пакет `federra-macos-calls` собирает
`CallMedia` через SwiftPM. Скрипт упаковки помещает библиотеку и оба
фреймворка в `Contents/Frameworks` и подписывает их до подписи приложения.
Для отладки Cargo включает `CallLab`, чтобы два тестовых клиента могли
обмениваться синтетическими сигналами. При ручных тестах используйте тот же
флаг SwiftPM. Упаковка проверяет отсутствие тестовых символов в Release.

Команда `federra_call_command` из [CallMedia.h](include/CallMedia.h)
копирует данные до возврата в Rust. События возвращаются через функцию
обратного вызова с номером попытки. Rust оставляет токены Matrix и OpenID
у себя. Он передаёт допуск LiveKit и ключи в памяти. Публикация начинается
после установки собственного ключа и ключа первого собеседника. Для каждого
устройства используется отдельная очередь ключей. При изменении состава
новый ключ отправителя активируется без повторного запуска камеры и микрофона.
Команда 6 удаляет устройство из окна и заменяет его установленные ключи
случайными значениями. При завершении Rust освобождает `Call`.
Повторное открытие из баннера возвращает существующее окно.

Для самопроверки есть `int32_t federra_calls_self_test(void)`.
Ноль означает успех, 1 означает ошибку параметров, 2 означает самопроизвольную смену
индекса, 3 означает ошибку выбора индекса или разделения ключей. Проверка использует
только синтетические байты и настоящий BaseKeyProvider.

## Контракт Swift

Создайте `MediaSession(events:)` на MainActor. Сессия допускает одну попытку за раз.
Первый аргумент каждой команды и события — UInt64. Для каждого подключения увеличивайте
номер, в том числе после неудачи. События не содержат ключей и токенов.

1. `try await connect(id, url: url, token: token, roomName: name, participant: identity)`
   сверяет имя комнаты и локального участника с ожидаемыми значениями из Rust.
   Несовпадение прерывает подключение до установки ключей и публикации.
   После connecting приходит connected или failed. При неожиданном
   отключении сессия освобождает комнату и сообщает failed.
2. `try install(id, key: bytes, participant: identity, index: index)` принимает
   материал ключа и индекс UInt8. Rust проверяет длину по формату события.
   Для Element Call 0.30.2 она составляет 32 байта, для старого стенда
   Element Web — 16. Вызов передаёт весь массив без усечения.
   Событие installed подтверждает вызов провайдера.
3. `try activate(id, index: index)` выбирает только установленный локальный индекс
   и сообщает activated. При ротации повторите установку и активацию отдельно.
4. `try await set(id, track: .microphone, enabled: true)` или `.camera` сообщает
   changed после успеха. Включение требует активации. Пока macOS запрашивает доступ к камере, микрофон можно отключить.
5. `await disconnect(id)` завершает попытку и сообщает ended. Повторный и
   устаревший отбой безопасны. Дождитесь терминального события перед новым вызовом.

Для каждой комнаты создаётся новый провайдер. При завершении сессия освобождает
ссылки на него. Гарантии обнуления памяти стороннего SDK нет. Доверие к источнику
ключей, совместимость с Element, передача медиа и упаковка приложения требуют
отдельных проверок.

## Окно AppKit

Внутри пакета вызовите `present(id, title: title, labels: labels)` между
`connecting` и первой активацией ключа. Передайте локализованные подписи
кнопок. Обновляйте список имён через `window?.updateParticipants(id, names: names)`.
Повторный вызов `present` возвращает то же окно. При сворачивании
медиасессия остаётся активной. Кнопка показа запускает
`WindowShare`. На macOS 14 и новее системный выбор ограничен одним окном.
На macOS 13 приложение показывает список окон ScreenCaptureKit. Поток
передаёт кадры в `BufferCapturer` для отдельной дорожки `.screenShareVideo`.
После остановки следующий показ требует нового выбора.

Закрытие окна сразу аннулирует попытку в Swift. Обработчик `endRequested`
должен остановить соответствующую попытку Matrix в Rust. После отключения
от LiveKit приходит `ended`. При ошибке включения дорожки приходит
`trackFailed`, остальные дорожки продолжают работать. Если отключить
дорожку не удалось, сессия завершается с `failed`.

## Зависимости

Package.resolved фиксирует версии и Git-ревизии. SHA-256 архивов проверяет
SwiftPM по манифестам закреплённых пакетов.

- livekit/client-sdk-swift 2.21.0 — Apache-2.0, см. LICENSE и NOTICE.
  В CLiveKitProto включён nanopb 0.4.9.2 под zlib, см. LICENSE-nanopb.txt.
  В Broadcast/NOTICE упомянут react-native-webrtc под MIT.
- livekit/livekit-ffi-xcframework 0.13.4 — Apache-2.0.
  [RustLiveKitFFI.xcframework.zip](https://github.com/livekit/livekit-ffi-xcframework/releases/download/0.13.4/RustLiveKitFFI.xcframework.zip)
  имеет SHA-256 `8ce8b56643a331f102ec7dc9430c88e98b02dae05ab31eb6e0e01242632ddb3b`.
- livekit/webrtc-xcframework 150.7871.10 — MIT для пакета, BSD-3-Clause для WebRTC
  внутри XCFramework (см. LiveKitWebRTC.xcframework/LICENSE). По README пакета
  сборка основана на webrtc-sdk/webrtc и webrtc-sdk/webrtc-build.
  [LiveKitWebRTC.xcframework.zip](https://github.com/livekit/webrtc-xcframework/releases/download/150.7871.10/LiveKitWebRTC.xcframework.zip)
  имеет SHA-256 `8a521ec9ce843b143310c92260077717d3ddb4df82c21f3d99da92c455b7dd60`.

Перед распространением проверьте также лицензии компонентов внутри готовых
бинарников и включите необходимые тексты и уведомления.

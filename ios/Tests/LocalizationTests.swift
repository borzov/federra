import XCTest

final class LocalizationTests: XCTestCase {
    func testNativeResources() throws {
        let languages = Set(["en", "ru", "de", "fr", "es", "pt-BR", "it", "pl", "nl", "ja", "zh-Hans"])
        XCTAssertEqual(Set(Bundle.main.localizations).subtracting(["Base"]), languages)
        for language in languages {
            let url = try XCTUnwrap(Bundle.main.url(forResource: language, withExtension: "lproj"))
            let bundle = try XCTUnwrap(Bundle(url: url))
            for key in ["Войти", "Удалить аккаунт", "Удалить навсегда", "Убрать реакцию %@", "Ветка · новых %llu",
                        "Настройки", "Пометить непрочитанным", "Отметить прочитанным", "Включить уведомления",
                        "Отключить уведомления", "Чаты не найдены", "Поиск везде", "Удалить для всех только свои сообщения?",
                        "История правок", "Исходный код события", "Экспорт чата",
                        "Оформление", "Конфиденциальность", "Данные и хранилище", "%@ печатает…",
                        "Показывать отметки о прочтении", "Отправлять публичные отметки о прочтении", "Ключевые слова",
                        "Проверить контакт", "Контакт проверен", "Запрос проверки от %@",
                        "Файл ключей E2EE", "Импортировано ключей: %llu", "Проверьте файл ключей и парольную фразу.",
                        "Информация о чате", "Участники и роли", "Кто может читать историю?", "Включить шифрование",
                        "Вступить в %@? Другие участники увидят ваш Matrix ID.",
                        "Доступны только сообщения из кэша этого устройства. История может быть неполной.",
                        "Файл сохранится вне Federra без шифрования. Его смогут прочитать другие приложения."] {
                XCTAssertNotEqual(bundle.localizedString(forKey: key, value: "MISSING", table: nil), "MISSING")
            }
            let title = "Иван 100% {name}"
            let label = String(localized: "Отправить файл в «\(title)»?", bundle: bundle)
            XCTAssertTrue(label.contains(title))
            let reason = bundle.localizedString(forKey: "NSMicrophoneUsageDescription", value: "MISSING", table: "InfoPlist")
            XCTAssertNotEqual(reason, "MISSING")
        }
    }
}

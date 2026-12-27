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
                        "Отключить уведомления", "Чаты не найдены"] {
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

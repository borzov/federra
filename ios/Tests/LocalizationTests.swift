import XCTest
@testable import Federra

final class LocalizationTests: XCTestCase {
    func testWelcomeHasInAppRavenArtwork() {
        XCTAssertNotNil(Raven.artwork)
    }

    func testNativeResources() throws {
        let languages = Set(["en", "ru", "de", "fr", "es", "pt-BR", "it", "pl", "nl", "ja", "zh-Hans"])
        XCTAssertEqual(Set(Bundle.main.localizations).subtracting(["Base"]), languages)
        let manifest = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "localization", withExtension: "json"))
        let mapping = try JSONDecoder().decode([String: [String: String]].self, from: Data(contentsOf: manifest))
        let required = ["Название, #адрес или ссылка", "Изменить пространство", "Повторить добавление",
                        "Отменить заявку", "Ожидайте решения организатора.", "Участники и права", "Пока нет доступа",
                        "Перед выходом назначьте другого администратора.", "Управление списком", "Проверить в поиске",
                        "Войти", "Удалить аккаунт", "Удалить навсегда", "Убрать реакцию %@", "Ветка · новых %llu",
                    "Настройки", "Пометить непрочитанным", "Отметить прочитанным", "Включить уведомления",
                    "Отключить уведомления", "Чаты не найдены", "Поиск везде", "Удалить для всех только свои сообщения?",
                    "История правок", "Исходный код события", "Экспорт чата",
                    "Оформление", "Конфиденциальность", "Данные и хранилище", "%@ печатает…",
                    "Показывать отметки о прочтении", "Отправлять публичные отметки о прочтении", "Ключевые слова",
                    "Проверить контакт", "Контакт проверен", "Запрос проверки от %@",
                    "Шифрование", "Восстановить историю", "Позже откройте «Настройки» → «Шифрование» → «Восстановить историю».",
                    "Зашифрованная копия ключей на сервере Matrix поможет восстановить историю на новом устройстве.",
                    "Импорт и экспорт ключей", "Пароль файла", "Повторите пароль файла", "Пароли не совпадают.",
                    "Выбрать файл…", "Импортировано ключей: %llu", "Проверьте файл ключей и пароль от него.",
                    "Информация о чате", "Участники и роли", "Кто может читать историю?", "Включить шифрование",
                    "Вступить в %@? Другие участники увидят ваш Matrix ID.",
                    "Доступны только сообщения из кэша этого устройства. История может быть неполной.",
                    "Файл сохранится вне Federra без шифрования. Его смогут прочитать другие приложения."]
        let strings = try XCTUnwrap(mapping["strings"])
        XCTAssertTrue(Set(required).isSubset(of: Set(strings.values)))
        for language in languages {
            let url = try XCTUnwrap(Bundle.main.url(forResource: language, withExtension: "lproj"))
            let bundle = try XCTUnwrap(Bundle(url: url))
            for (section, table) in [("strings", "Localizable"), ("permissions", "InfoPlist")] {
                let keys = try XCTUnwrap(mapping[section])
                XCTAssertFalse(keys.isEmpty)
                for key in keys.values {
                    let value = bundle.localizedString(forKey: key, value: "MISSING", table: table)
                    XCTAssertNotEqual(value, "MISSING", "\(language) · \(table) · \(key)")
                    XCTAssertFalse(value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, "\(language) · \(key)")
                }
            }
            let hint = String(localized: "Позже откройте «Настройки» → «Шифрование» → «Восстановить историю».", bundle: bundle)
            XCTAssertTrue(hint.contains(String(localized: "Шифрование", bundle: bundle)), language)
            XCTAssertTrue(hint.contains(String(localized: "Восстановить историю", bundle: bundle)), language)
            let title = "Иван 100% {name}"
            let label = String(localized: "Отправить файл в «\(title)»?", bundle: bundle)
            XCTAssertTrue(label.contains(title))
        }
    }
}

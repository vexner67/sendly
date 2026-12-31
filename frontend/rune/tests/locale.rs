use sendly_web::locale::{set, text, translate};

#[test]
fn default_locale_passes_russian_and_unknown_strings_through() {
    set(false);
    assert_eq!(translate("Отправить по ссылке"), "Отправить по ссылке");
    assert_eq!(
        translate("Отправить по ссылке | Sendly"),
        "Отправить по ссылке | Sendly"
    );
    assert_eq!(translate("Unknown future string"), "Unknown future string");
}

#[test]
fn english_locale_translates_ui_copy_and_titles_then_restores_russian() {
    set(true);
    let cases = [
        ("Отправить по ссылке", "Send via link"),
        ("Отправить по коду", "Send via code"),
        ("Получить по ссылке", "Receive via link"),
        ("Получить по коду", "Receive via code"),
        ("Отправить по ссылке | Sendly", "Send via link | Sendly"),
        ("Отправить по коду | Sendly", "Send via code | Sendly"),
        ("Получить по ссылке | Sendly", "Receive via link | Sendly"),
        ("Получить по коду | Sendly", "Receive via code | Sendly"),
        ("Файл готов | Sendly", "File ready | Sendly"),
        ("Файлы загружены | Sendly", "Files uploaded | Sendly"),
        ("Страница не найдена | Sendly", "Page not found | Sendly"),
        ("Создать код", "Create code"),
        ("Создать ссылку", "Create link"),
        ("Продолжить", "Continue"),
        ("Получить", "Receive"),
        ("Пароль (обязательно)", "Password (required)"),
        ("Пароль (необязательно)", "Password (optional)"),
        ("Срок хранения", "Retention"),
        ("Показать пароль", "Show password"),
        ("Открыть меню", "Open menu"),
        ("Закрыть меню", "Close menu"),
        ("Sendly на GitHub", "Sendly on GitHub"),
        ("Заполните это поле", "Please fill out this field"),
        ("Скопировано", "Copied"),
        ("Скачать все", "Download all"),
        ("Отмена", "Cancel"),
        (
            "Неверный пароль или поврежден ключ в ссылке",
            "Wrong password or damaged link key",
        ),
        ("Unknown future string", "Unknown future string"),
    ];
    for (source, expected) in cases {
        assert_eq!(translate(source), expected, "translation for {source:?}");
    }
    let rendered = text("Отправить по ссылке");
    assert!(rendered.text.is_some());
    set(false);
    assert_eq!(translate("Отправить по ссылке"), "Отправить по ссылке");
    assert_eq!(translate("Файл готов | Sendly"), "Файл готов | Sendly");
}

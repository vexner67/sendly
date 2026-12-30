use std::cell::Cell;
use std::cmp::Reverse;
use std::sync::OnceLock;

thread_local! {
    static ENGLISH: Cell<bool> = const { Cell::new(false) };
}

const TRANSLATIONS: &[(&str, &str)] = &[
    (
        "Ссылка или код перестанут работать. Уже скачанные копии останутся у получателей.",
        "The link or code will stop working. Already downloaded copies will remain with recipients.",
    ),
    (
        "Этот файл загружен до перехода на сквозное шифрование. Он расшифровывается сервером.",
        "This file was uploaded before end-to-end encryption. It is decrypted by the server.",
    ),
    (
        "Браузер не поддерживает шифрование. Откройте сайт по https в современном браузере",
        "This browser does not support encryption. Open the site over HTTPS in a modern browser",
    ),
    (
        "Ссылка неполная или повреждена. Скопируйте её целиком, включая часть после #",
        "The link is incomplete or damaged. Copy it in full, including the part after #",
    ),
    (
        "Не удалось расшифровать файл: неверный ключ или файл поврежден",
        "Could not decrypt the file: wrong key or damaged file",
    ),
    (
        "Не удалось создать код. Повторите отправку",
        "Could not create a code. Try sending again",
    ),
    (
        "Операция отменена или время ожидания истекло",
        "The operation was cancelled or timed out",
    ),
    (
        "Не удалось завершить операцию. Попробуйте снова",
        "Could not complete the operation. Try again",
    ),
    (
        "Проверьте имя файла, пароль и срок хранения",
        "Check the file name, password and retention period",
    ),
    (
        "Проверьте адрес ссылки или вернитесь на главную.",
        "Check the link address or return to the home page.",
    ),
    (
        "Ссылка и код получения больше не работают.",
        "The link and access code no longer work.",
    ),
    (
        "Неверный пароль или поврежден ключ в ссылке",
        "Wrong password or damaged link key",
    ),
    (
        "Измените имя файла: без служебных символов, до 240 байт",
        "Rename the file: no service characters, up to 240 bytes",
    ),
    (
        "Общий размер файлов превышает допустимый лимит",
        "Total file size exceeds the allowed limit",
    ),
    (
        "До 10 файлов, общий размер до",
        "Up to 10 files, total size up to",
    ),
    (
        "Вставьте полную ссылку на файл с этого сайта",
        "Paste the full file link from this site",
    ),
    (
        "Выберите файлы или перетащите их сюда",
        "Choose files or drop them here",
    ),
    (
        "Отпустите файлы, чтобы добавить",
        "Drop files to add them",
    ),
    (
        "Не удалось открыть файл",
        "Could not open the file",
    ),
    (
        "Формат файла не соответствует зашифрованной ссылке",
        "The file format does not match the encrypted link",
    ),
    (
        "Код не найден или срок доступа истек",
        "Code not found or access period expired",
    ),
    (
        "Файл удален или срок ссылки истек",
        "The file was deleted or the link expired",
    ),
    (
        "Сервис занят. Повторите позже",
        "Service is busy. Try again later",
    ),
    (
        "Адрес сайта не соответствует настройкам сервера",
        "The site address does not match the server settings",
    ),
    (
        "Неверный пароль или код получения",
        "Wrong password or access code",
    ),
    (
        "Пароль должен содержать до",
        "Password must be at most",
    ),
    (
        "Можно выбрать до 10 файлов",
        "You can choose up to 10 files",
    ),
    (
        "Отправить другие файлы",
        "Send other files",
    ),
    (
        "Пароль (необязательно)",
        "Password (optional)",
    ),
    (
        "Пароль (обязательно)",
        "Password (required)",
    ),
    (
        "Отправить по ссылке",
        "Send via link",
    ),
    (
        "Отправить по коду",
        "Send via code",
    ),
    (
        "Получить по ссылке",
        "Receive via link",
    ),
    (
        "Получить по коду",
        "Receive via code",
    ),
    (
        "Получение файла",
        "Receiving file",
    ),
    (
        "Файлы загружены",
        "Files uploaded",
    ),
    (
        "Передача удалена",
        "Transfer deleted",
    ),
    (
        "Страница не найдена",
        "Page not found",
    ),
    (
        "Передача удалена",
        "Transfer deleted",
    ),
    (
        "Удалить передачу?",
        "Delete transfer?",
    ),
    (
        "Удалить передачу",
        "Delete transfer",
    ),
    (
        "Скопировать ссылку",
        "Copy link",
    ),
    (
        "Скопировать код",
        "Copy code",
    ),
    (
        "Показать пароль",
        "Show password",
    ),
    (
        "Скрыть пароль",
        "Hide password",
    ),
    (
        "Срок доступа:",
        "Available until",
    ),
    (
        "Доступ по ссылке",
        "Access via link",
    ),
    (
        "Доступ по коду",
        "Access via code",
    ),
    (
        "Ссылка на файлы",
        "File link",
    ),
    (
        "Код получения",
        "Access code",
    ),
    (
        "Срок хранения",
        "Retention",
    ),
    (
        "Скачивание началось",
        "Download started",
    ),
    (
        "Выберите файлы",
        "Choose files",
    ),
    (
        "Добавить файлы",
        "Add files",
    ),
    (
        "Создать ссылку",
        "Create link",
    ),
    (
        "Создать код",
        "Create code",
    ),
    (
        "На главную",
        "Home",
    ),
    (
        "Отправить файлы",
        "Send files",
    ),
    (
        "Закрыть ошибку",
        "Dismiss error",
    ),
    (
        "Заполните это поле",
        "Please fill out this field",
    ),
    (
        "Ссылка скопирована",
        "Link copied",
    ),
    (
        "Код скопирован",
        "Code copied",
    ),
    (
        "Скачать файл",
        "Download file",
    ),
    (
        "Скачать все",
        "Download all",
    ),
    (
        "Скачать:",
        "Download:",
    ),
    (
        "Файл недоступен",
        "File unavailable",
    ),
    (
        "Файлы готовы",
        "Files ready",
    ),
    (
        "Файл готов",
        "File ready",
    ),
    (
        "Отмена",
        "Cancel",
    ),
    (
        "Повторить",
        "Retry",
    ),
    (
        "Скопировано",
        "Copied",
    ),
    (
        "Удаление…",
        "Deleting…",
    ),
    (
        "Загрузка...",
        "Loading...",
    ),
    (
        "Загрузка…",
        "Loading…",
    ),
    (
        "Подготовка…",
        "Preparing…",
    ),
    (
        "Отправка…",
        "Sending…",
    ),
    (
        "Получение…",
        "Receiving…",
    ),
    (
        "Всего:",
        "Total:",
    ),
    (
        "Размер:",
        "Size:",
    ),
    (
        "Доступ до",
        "Available until",
    ),
    (
        "Показать",
        "Show",
    ),
    (
        "Скрыть",
        "Hide",
    ),
    (
        "Убрать",
        "Remove",
    ),
    (
        "Удалить",
        "Delete",
    ),
    (
        "Скачать",
        "Download",
    ),
    (
        "Получить",
        "Receive",
    ),
    (
        "Продолжить",
        "Continue",
    ),
    (
        "Пароль",
        "Password",
    ),
    (
        "Ссылка",
        "Link",
    ),
    (
        "Код",
        "Code",
    ),
    (
        "Файлы",
        "Files",
    ),
    (
        "Открыть меню",
        "Open menu",
    ),
    (
        "Закрыть меню",
        "Close menu",
    ),
    (
        "Sendly на GitHub",
        "Sendly on GitHub",
    ),
    (
        "1 час",
        "1 hour",
    ),
    (
        "12 часов",
        "12 hours",
    ),
    (
        "1 день",
        "1 day",
    ),
    (
        "3 дня",
        "3 days",
    ),
    (
        "7 дней",
        "7 days",
    ),
    (
        "14 дней",
        "14 days",
    ),
    (
        "января",
        "January",
    ),
    (
        "февраля",
        "February",
    ),
    (
        "марта",
        "March",
    ),
    (
        "апреля",
        "April",
    ),
    (
        "мая",
        "May",
    ),
    (
        "июня",
        "June",
    ),
    (
        "июля",
        "July",
    ),
    (
        "августа",
        "August",
    ),
    (
        "сентября",
        "September",
    ),
    (
        "октября",
        "October",
    ),
    (
        "ноября",
        "November",
    ),
    (
        "декабря",
        "December",
    ),
    (
        "символов",
        "characters",
    ),
    (
        " МБ",
        " MB",
    ),
    (
        " КБ",
        " KB",
    ),
    (
        " Б",
        " B",
    ),
];

fn dictionary() -> &'static [(&'static str, &'static str)] {
    static SORTED: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    SORTED
        .get_or_init(|| {
            let mut entries = TRANSLATIONS.to_vec();
            entries.sort_by_key(|(source, _)| Reverse(source.len()));
            entries
        })
        .as_slice()
}

fn replace_phrases(mut value: String) -> String {
    for (source, target) in dictionary() {
        if value.contains(source) {
            value = value.replace(source, target);
        }
    }
    value
        .replace(". Повторите через ", ". Try again in ")
        .replace(" с", " s")
}

pub fn set(english: bool) {
    ENGLISH.set(english);
}

pub fn translate(value: impl Into<String>) -> String {
    translate_for(ENGLISH.get(), value)
}

pub fn translate_for(english: bool, value: impl Into<String>) -> String {
    let value = value.into();
    if !english {
        return value;
    }
    replace_phrases(value)
}

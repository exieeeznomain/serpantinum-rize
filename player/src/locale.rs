use std::sync::LazyLock;

static LOCALE: LazyLock<(String, String)> = LazyLock::new(|| {
    let language = std::env::var("RIZE_LANG")
        .ok()
        .or_else(crate::theme::language)
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    locale_pair(&language)
});

pub fn tr(s: &str) -> &str {
    if youtube().0 != "ru" {
        english(s)
    } else {
        s
    }
}
fn english(s: &str) -> &str {
    match s {
        "RIZE · Музыка" => "RIZE · Music",
        "Треков" => "Tracks",
        "Избранное" => "Favorites",
        "Поиск" => "Search",
        "Медиатека" => "Library",
        "Закрыть панель" => "Close panel",
        "Импорт плейлиста" => "Import playlist",
        "Отменить импорт" => "Cancel import",
        "Читаю плейлист…" => "Reading playlist…",
        "Название" => "Name",
        "Сохранить в медиатеку" => "Save to library",
        "Яндекс Музыка · Deezer · SoundCloud" => "Yandex Music · Deezer · SoundCloud",
        "Вставь ссылку на плейлист" => "Paste a playlist link",
        "Загрузить плейлист" => "Load playlist",
        "Создать" => "Create",
        "Импортировать" => "Import",
        "Добавить в плейлист" => "Add to playlist",
        "Выбрать плейлист" => "Choose playlist",
        "Отмена" => "Cancel",
        "Перемешать и включить" => "Shuffle and play",
        "Название плейлиста" => "Playlist name",
        "Трек или исполнитель" => "Track or artist",
        "Найти" => "Search",
        "+  Новый плейлист" => "+  New playlist",
        "Поиск…" => "Searching…",
        "Пока нет треков" => "No tracks yet",
        "Убрать из плейлиста" => "Remove from playlist",
        "Свернуть плеер" => "Collapse player",
        "Загрузка…" => "Loading…",
        "Развернуть плеер" => "Expand player",
        "Предыдущий" => "Previous",
        "Воспроизвести" => "Play",
        "Пауза" => "Pause",
        "Следующий" => "Next",
        "Убрать из избранного" => "Remove from favorites",
        "В избранное" => "Add to favorites",
        "Ошибка записи" => "Save failed",
        "Ошибка импорта" => "Import failed",
        "Ничего не найдено или поиск недоступен" => {
            "No matches or search unavailable"
        }
        "Не удалось открыть плеер" => "Could not open player",
        "Не удалось обновить плеер" => "Could not refresh player",
        "Требуется HTTPS" => "HTTPS required",
        "Сбой загрузки трека" => "Track failed to load",
        "Поток прервался. Нажми ▶ для повтора" => {
            "Stream interrupted. Press play to retry"
        }
        "Не найдена точная версия трека" => "No matching recording found",
        "Не удалось получить аудиопоток" => "Audio stream unavailable",
        "Не удалось изменить громкость" => "Could not change volume",
        "MPRIS недоступен" => "MPRIS unavailable",
        "Не удалось прочитать треки" => "Could not read tracks",
        "Импорт" => "Import",
        "Apple Music вернула неполный список" => {
            "Apple Music returned a partial playlist"
        }
        "Apple Music: нет данных трека" => "Missing Apple Music track data",
        "Нужна полная ссылка Apple Music" => "Paste the full Apple Music link",
        "Apple Music: нужен Firefox для полного импорта" => {
            "Install Firefox to import all Apple Music tracks"
        }
        "Для импорта нужен Python 3" => "Install Python 3 to import this playlist",
        "Apple Music: повтори полный импорт" => {
            "Apple Music import failed. Try again"
        }
        "Не найден yt-dlp" => "yt-dlp not found",
        "Плейлист недоступен" => "Playlist unavailable",
        "Нет сети" => "Network unavailable",
        "Проверь ссылку" => "Check the link",
        "Нужна HTTPS-ссылка" => "Use an HTTPS link",
        "Нужна ссылка на плейлист" => "Paste a playlist link",
        "Нет номера плейлиста" => "Missing playlist ID",
        "Сервис не поддерживается" => "Unsupported service",
        "Вставь одну HTTPS-ссылку на плейлист" => {
            "Paste one HTTPS playlist link"
        }
        "Время ожидания истекло" => "Request timed out",
        _ => s,
    }
}

pub fn youtube() -> (&'static str, &'static str) {
    (&LOCALE.0, &LOCALE.1)
}

fn locale_pair(value: &str) -> (String, String) {
    let mut parts = value
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .split(['-', '_']);
    let lang = parts.next().unwrap_or_default().to_ascii_lowercase();
    let default = match lang.as_str() {
        "ru" => "RU",
        "uk" => "UA",
        "en" => "US",
        "pt" => "BR",
        "ja" => "JP",
        "zh" => "CN",
        "ko" => "KR",
        "de" => "DE",
        "fr" => "FR",
        "es" => "ES",
        "it" => "IT",
        "pl" => "PL",
        "tr" => "TR",
        "be" => "BY",
        "ar" => "SA",
        "hi" => "IN",
        "nl" => "NL",
        "sv" => "SE",
        "cs" => "CZ",
        "kk" => "KZ",
        "vi" => "VN",
        _ if lang.len() == 2 && lang.bytes().all(|b| b.is_ascii_alphabetic()) => "US",
        _ => return ("en".into(), "US".into()),
    };
    let region = parts
        .find(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic()))
        .unwrap_or(default);
    (lang, region.to_ascii_uppercase())
}

#[test]
fn language_and_region() {
    for (tag, hl, gl) in [
        ("ru", "ru", "RU"),
        ("uk", "uk", "UA"),
        ("ru_KZ.UTF-8", "ru", "KZ"),
        ("en-GB", "en", "GB"),
        ("zh-Hant-TW", "zh", "TW"),
        ("C", "en", "US"),
        ("", "en", "US"),
    ] {
        assert_eq!(locale_pair(tag), (hl.into(), gl.into()));
    }
}

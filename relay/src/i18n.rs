//! The languages of the relay's menu: which one applies, and every text the menu shows.
//!
//! The texts are in `relay/locales/<id>.json`. English is the fallback for a missing translation and
//! the language of logs, errors on the command line and `--help`, which are the same everywhere.
use std::{collections::HashMap, ffi::OsStr, fmt, path::Path, sync::LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    German,
    Turkish,
    Spanish,
    French,
    Arabic,
}

impl Language {
    pub const ALL: [Self; 6] = [
        Self::English,
        Self::German,
        Self::Turkish,
        Self::Spanish,
        Self::French,
        Self::Arabic,
    ];

    /// The language subtag, which is also the value in the settings.
    pub const fn id(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::German => "de",
            Self::Turkish => "tr",
            Self::Spanish => "es",
            Self::French => "fr",
            Self::Arabic => "ar",
        }
    }

    /// The language's own name, the same in every UI language.
    pub const fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "Deutsch",
            Self::Turkish => "Türkçe",
            Self::Spanish => "Español (España)",
            Self::French => "Français",
            Self::Arabic => "العربية",
        }
    }

    pub fn is_rtl(self) -> bool {
        self == Self::Arabic
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.id().eq_ignore_ascii_case(id))
    }

    /// The supported language of a locale tag such as `de-AT` or `ar-Arab-EG`.
    fn from_tag(tag: &str) -> Option<Self> {
        let well_formed = tag.split('-').all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        });
        let language = tag.split('-').next()?;
        well_formed.then(|| Self::from_id(language)).flatten()
    }
}

/// The one rule for the language of the UI: the user's own choice, else the first supported entry in
/// the system's list of preferred languages, else English. `choice` is `None` for Automatic.
pub fn resolve<T: AsRef<str>>(
    choice: Option<Language>,
    preferred: impl IntoIterator<Item = T>,
) -> Language {
    choice
        .or_else(|| {
            preferred
                .into_iter()
                .find_map(|tag| Language::from_tag(tag.as_ref()))
        })
        .unwrap_or(Language::English)
}

/// Lists every message with the values it contains. A catalog has one text for each name, with a
/// `{placeholder}` for each value.
macro_rules! messages {
    ($($(#[$comment:meta])* $name:ident $({ $($value:ident),+ })?,)+) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum Message {
            $($(#[$comment])* $name $({ $($value: String),+ })?,)+
        }

        impl Message {
            /// The name of every message and of its values.
            #[cfg(test)]
            const ALL: &[(&str, &[&str])] =
                &[$((stringify!($name), &[$($(stringify!($value)),+)?])),+];

            fn parts(&self) -> (&'static str, Vec<(&'static str, &str)>) {
                match self {
                    $(Self::$name $({ $($value),+ })? => (
                        stringify!($name),
                        vec![$($((stringify!($value), $value.as_str())),+)?],
                    ),)+
                }
            }
        }
    };
}

messages! {
    // The state of the relay in one sentence.
    Starting,
    Running { address },
    Restarting,
    RestartRefused { address, error },
    Failed { error },
    Stopping,
    Stopped,
    // The same in short lines, below each other.
    On,
    NotRestarted { error },
    Tooltip { app, status },
    // The items of the menu.
    LanguageMenu,
    Automatic,
    AutomaticNow { language },
    LanguageNotSaved { error },
    OpenSettings,
    Start,
    Restart,
    /// Also the title of the window that this item opens.
    About { app },
    Quit { app },
    // The About window.
    Version { version },
    WhatsNew,
    NoReleaseNotes,
    // What is wrong with the settings. Never contains a token.
    SettingMissing { setting },
    TokenInvalid { setting },
    TokensInvalid { first, second },
    TokensEqual,
    DeviceIdInvalid,
    AddressInvalid { setting },
    NetworkAddress { setting },
    ListenFailed { address },
    SettingsNotOpened { file },
    SettingsNotAFile { file },
    /// The texts name the limit, `MAX_SETTINGS_FILE_BYTES`.
    SettingsTooLarge { file },
    SettingsNotPrivate { file },
    SettingsNotText { file },
    SettingsNotWritten { file },
    NoSettingsFile { option },
    LineInvalid { line },
    LineUnknown { line },
    LineRepeated { line, setting },
    // Why the system refused something.
    Caused { problem, cause },
    FileMissing,
    AccessDenied,
    AddressInUse,
    AddressUnavailable,
    SystemError { code },
}

type Catalog = HashMap<String, String>;

static CATALOGS: LazyLock<[Catalog; 6]> = LazyLock::new(|| {
    [
        include_str!("../locales/en.json"),
        include_str!("../locales/de.json"),
        include_str!("../locales/tr.json"),
        include_str!("../locales/es.json"),
        include_str!("../locales/fr.json"),
        include_str!("../locales/ar.json"),
    ]
    .map(|text| serde_json::from_str(text).expect("the tests parse every catalog"))
});

fn catalog(language: Language) -> &'static Catalog {
    &CATALOGS[language as usize]
}

impl Message {
    /// The text for the UI. Values that may run in the other direction are isolated, so that an
    /// address keeps its order inside a right-to-left sentence. A file has only its name here, because
    /// a line of the menu is short; the log has the path.
    pub fn text(&self, language: Language) -> String {
        self.render(catalog(language), |name, value| {
            let value = match Path::new(value).file_name().and_then(OsStr::to_str) {
                Some(file) if name == "file" => file,
                _ => value,
            };
            if language.is_rtl() || value.chars().any(is_rtl) {
                isolate(value)
            } else {
                value.to_owned()
            }
        })
    }

    /// A message without a text in `catalog` is shown in English.
    fn render(&self, catalog: &Catalog, show: impl Fn(&str, &str) -> String) -> String {
        let (name, values) = self.parts();
        let Some(text) = catalog
            .get(name)
            .or_else(|| self::catalog(Language::English).get(name))
        else {
            return name.to_owned();
        };
        fill(text, &values, show)
    }
}

/// Replaces each `{placeholder}` once. A value that contains braces is inserted as it is.
fn fill(text: &str, values: &[(&str, &str)], show: impl Fn(&str, &str) -> String) -> String {
    let mut filled = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        let (name, after) = after.split_once('}').unwrap_or((after, ""));
        if let Some((_, value)) = values.iter().find(|(known, _)| *known == name) {
            filled.push_str(&show(name, value));
        }
        rest = after;
    }
    filled + rest
}

/// Hebrew, Arabic and the scripts between them, with their presentation forms.
fn is_rtl(character: char) -> bool {
    matches!(character, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fefc}')
}

const ISOLATE: char = '\u{2068}';
const END_ISOLATE: char = '\u{2069}';

/// Keeps the text in its own direction, whatever surrounds it. The two characters are invisible.
pub fn isolate(text: &str) -> String {
    format!("{ISOLATE}{text}{END_ISOLATE}")
}

/// Cuts a text for one line of the menu. What was isolated stays isolated.
pub fn shorten(text: String, max_chars: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(max_chars) else {
        return text;
    };
    let mut short = text[..end].to_owned();
    let open = short.matches(ISOLATE).count() - short.matches(END_ISOLATE).count();
    short.push('…');
    short.extend(std::iter::repeat_n(END_ISOLATE, open));
    short
}

/// English without invisible characters, for logs and the command line.
impl fmt::Display for Message {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.render(catalog(Language::English), |_, value| value.to_owned()))
    }
}

impl std::error::Error for Message {}

/// The reason for an error in the UI language: the message, and why the system refused it. An error
/// without a message of its own is shown as it is, in English.
pub fn explain(error: &anyhow::Error, language: Language) -> String {
    let problem = error.downcast_ref::<Message>();
    let cause = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>())
        .and_then(system_cause);
    match (problem, &cause) {
        (Some(problem), Some(cause)) => Message::Caused {
            problem: problem.text(language),
            cause: cause.text(language),
        }
        .text(language),
        (Some(message), None) | (None, Some(message)) => message.text(language),
        (None, None) => format!("{error:#}"),
    }
}

fn system_cause(error: &std::io::Error) -> Option<Message> {
    use std::io::ErrorKind;
    Some(match error.kind() {
        ErrorKind::NotFound => Message::FileMissing,
        ErrorKind::PermissionDenied => Message::AccessDenied,
        ErrorKind::AddrInUse => Message::AddressInUse,
        ErrorKind::AddrNotAvailable => Message::AddressUnavailable,
        _ => Message::SystemError {
            code: error.raw_os_error()?.to_string(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .map(|rest| rest.split_once('}').expect("a closed placeholder").0)
            .collect()
    }

    fn words(text: &str) -> Vec<String> {
        text.split(|character: char| !character.is_alphabetic())
            .map(str::to_lowercase)
            .collect()
    }

    #[test]
    fn automatic_takes_the_first_supported_language_of_the_system() {
        for (preferred, expected) in [
            (&["it-IT", "de-AT", "fr-FR"][..], Language::German),
            (&["es-MX"], Language::Spanish),
            (&["ar-EG"], Language::Arabic),
            (&["ar-Arab-EG", "en"], Language::Arabic),
            (&["TR-tr"], Language::Turkish),
            (
                &["", "-de", "de_DE", "de--AT", "fr-é", "tr"],
                Language::Turkish,
            ),
            (&["deu", "es-419"], Language::Spanish),
            (&["en-GB", "de"], Language::English),
            (&["it-IT", "ja"], Language::English),
            (&[], Language::English),
        ] {
            assert_eq!(resolve(None, preferred), expected, "{preferred:?}");
        }
    }

    #[test]
    fn a_choice_wins_over_the_system() {
        for language in Language::ALL {
            assert_eq!(resolve(Some(language), ["de-DE", "ar"]), language);
            assert_eq!(Language::from_id(language.id()), Some(language));
        }
        assert_eq!(Language::from_id("de-DE"), None);
    }

    #[test]
    fn languages_keep_their_own_names() {
        assert_eq!(
            Language::ALL.map(|language| (language.id(), language.name(), language.is_rtl())),
            [
                ("en", "English", false),
                ("de", "Deutsch", false),
                ("tr", "Türkçe", false),
                ("es", "Español (España)", false),
                ("fr", "Français", false),
                ("ar", "العربية", true),
            ]
        );
    }

    #[test]
    fn every_catalog_has_every_message_with_the_same_values() {
        for language in Language::ALL {
            let catalog = catalog(language);
            for (name, values) in Message::ALL {
                let text = catalog
                    .get(*name)
                    .unwrap_or_else(|| panic!("{} lacks {name}", language.id()));
                assert!(!text.trim().is_empty(), "{} {name}", language.id());
                assert_eq!(
                    placeholders(text),
                    values.iter().copied().collect(),
                    "{} {name}",
                    language.id()
                );
            }
            assert_eq!(catalog.len(), Message::ALL.len(), "{}", language.id());
        }
    }

    #[test]
    fn a_missing_translation_is_english_and_the_others_stay() {
        let mut arabic = catalog(Language::Arabic).clone();
        arabic.remove("Restart");
        assert_eq!(
            Message::Restart.render(&arabic, |_, _| unreachable!()),
            "Restart"
        );
        assert_eq!(
            Message::OpenSettings.render(&arabic, |_, _| unreachable!()),
            "فتح ملف الإعدادات"
        );
    }

    /// German, Turkish and Spanish speak to the user informally, French formally.
    #[test]
    fn catalogs_keep_their_form_of_address() {
        for (language, other_form) in [
            (
                Language::German,
                &["sie", "ihnen", "ihr", "ihre", "ihrem", "ihren", "ihrer"][..],
            ),
            (
                Language::Turkish,
                &[
                    "siz",
                    "size",
                    "sizi",
                    "sizin",
                    "seçin",
                    "başlatın",
                    "lütfen",
                ],
            ),
            (
                Language::Spanish,
                &["usted", "ustedes", "vosotros", "inicie", "seleccione"],
            ),
            (Language::French, &["tu", "te", "toi", "ton", "ta", "tes"]),
        ] {
            for text in catalog(language).values() {
                for word in words(text) {
                    assert!(!other_form.contains(&word.as_str()), "{text}");
                }
            }
        }
    }

    /// The first letter outside of a value decides the direction of a line.
    #[test]
    fn arabic_texts_run_from_right_to_left() {
        for text in catalog(Language::Arabic).values() {
            let mut in_value = false;
            let first = text.chars().find(|&character| {
                in_value = character == '{' || in_value && character != '}';
                !in_value && (character.is_alphabetic() || character == '\u{200f}')
            });
            assert!(
                first.is_some_and(
                    |first| ('\u{600}'..'\u{700}').contains(&first) || first == '\u{200f}'
                ),
                "{text}"
            );
        }
    }

    #[test]
    fn values_are_inserted_once_and_as_they_are() {
        let message = Message::LanguageNotSaved {
            error: "{app} {".into(),
        };
        assert_eq!(message.to_string(), "Language not saved: {app} {");
        let address = "127.0.0.1:9090".to_owned();
        let running = Message::Running { address };
        assert_eq!(running.text(Language::German), "Läuft auf 127.0.0.1:9090");
    }

    #[test]
    fn the_menu_shows_the_name_of_a_file_and_the_log_its_path() {
        let missing = |file: &str| Message::SettingsNotOpened { file: file.into() };
        let message = missing("/home/me/relay.env");
        assert_eq!(
            message.text(Language::English),
            "Cannot open settings file relay.env"
        );
        assert_eq!(
            message.to_string(),
            "Cannot open settings file /home/me/relay.env"
        );
        assert_eq!(
            missing("/home/me/ملف").text(Language::English),
            "Cannot open settings file \u{2068}ملف\u{2069}"
        );
    }

    #[test]
    fn a_shortened_text_ends_what_it_isolates() {
        let text = format!("a{}", isolate(&format!("b{}", isolate("cdef"))));
        assert_eq!(shorten(text.clone(), 20), text);
        assert_eq!(shorten(text, 5), "a\u{2068}b\u{2068}c…\u{2069}\u{2069}");
    }

    #[test]
    fn errors_explain_the_cause_in_the_language_of_the_ui() {
        use anyhow::Context;
        let refused = |kind: std::io::ErrorKind| {
            Err::<(), _>(std::io::Error::from(kind))
                .context(Message::ListenFailed {
                    address: "127.0.0.1:80".into(),
                })
                .unwrap_err()
        };
        assert_eq!(
            explain(&refused(std::io::ErrorKind::AddrInUse), Language::German),
            "Auf 127.0.0.1:80 sind keine Verbindungen möglich: \
             Ein anderes Programm nutzt diese Adresse"
        );
        assert_eq!(
            explain(
                &refused(std::io::ErrorKind::PermissionDenied),
                Language::English
            ),
            "Cannot listen on 127.0.0.1:80: access denied"
        );
        let other = std::io::Error::from_raw_os_error(28);
        assert_eq!(
            explain(&other.into(), Language::Turkish),
            "sistem hatası 28"
        );
    }
}

//! Text rules Calibre applies to metadata: sort strings, file-name sanitising,
//! date normalising and language codes.
//!
//! These are format-level conventions, not Calibre code. Getting them right
//! matters because Calibre and Rulibre both derive `{author}/{title (id)}`
//! paths and `books.sort` from them, and a library whose sort strings disagree
//! with what Calibre would write looks unsorted the moment Calibre opens it.

/// Articles that Calibre moves to the end of a title sort string, per language.
///
/// Only the languages where the rule differs from English are listed; anything
/// else falls back to English, which is what Calibre does.
const ARTICLES: &[(&str, &[&str])] = &[
    ("eng", &["A ", "The ", "An "]),
    ("epo", &["La ", "L'", "L´"]),
    (
        "spa",
        &[
            "El ", "La ", "Lo ", "Los ", "Las ", "Un ", "Una ", "Unos ", "Unas ",
        ],
    ),
    (
        "fra",
        &[
            "Le ", "La ", "L'", "L´", "L’", "Les ", "Un ", "Une ", "Des ", "De La ", "D'", "D´",
            "D’",
        ],
    ),
    ("pol", &[]),
    (
        "ita",
        &[
            "Lo ", "Il ", "L'", "L´", "La ", "Gli ", "I ", "Le ", "Uno ", "Un ", "Una ", "Un'",
            "Un´", "Dei ", "Degli ", "Delle ", "Del ", "Della ", "Dello ", "Dell'", "Dell´",
        ],
    ),
    (
        "por",
        &["A ", "O ", "Os ", "As ", "Um ", "Uns ", "Uma ", "Umas "],
    ),
    ("ron", &["Un ", "O ", "Nişte "]),
    (
        "deu",
        &[
            "Der ", "Die ", "Das ", "Den ", "Ein ", "Eine ", "Einen ", "Dem ", "Des ", "Einem ",
            "Eines ",
        ],
    ),
    (
        "nld",
        &[
            "De ", "Het ", "Een ", "'n ", "'s ", "Ene ", "Ener ", "Enes ", "Den ", "Der ", "Des ",
            "'t ",
        ],
    ),
    ("swe", &["En ", "Ett ", "Det ", "Den ", "De "]),
    ("tur", &["Bir "]),
    ("afr", &["'n ", "Die "]),
    (
        "ell",
        &[
            "O ", "I ", "To ", "Ta ", "Tus ", "Tis ", "'Enas ", "'Mia ", "'Ena ", "'Enan ",
        ],
    ),
    ("hun", &["A ", "Az ", "Egy "]),
];

const DEFAULT_ARTICLES: &[&str] = &["A ", "The ", "An "];

/// Words that make Calibre keep a name as-is instead of turning it into
/// `Surname, First`: company names and the like.
const AUTHOR_COPY_WORDS: &[&str] = &[
    "Agency",
    "Corporation",
    "Company",
    "Co.",
    "Council",
    "Committee",
    "Inc.",
    "Institute",
    "National",
    "Society",
    "Club",
    "Team",
    "Software",
    "Games",
    "Entertainment",
    "Media",
    "Studios",
];

const AUTHOR_PREFIXES: &[&str] = &["Mr", "Mrs", "Ms", "Dr", "Prof"];

const AUTHOR_SUFFIXES: &[&str] = &[
    "Jr", "Sr", "Inc", "Ph.D", "Phd", "MD", "M.D", "I", "II", "III", "IV", "Junior", "Senior",
];

/// Quote pairs Calibre strips from a title before sorting it.
const QUOTE_PAIRS: &[(char, &[char])] = &[
    ('"', &['"']),
    ('\'', &['\'']),
    ('“', &['”', '“']),
    ('”', &['”']),
    ('„', &['”', '“']),
    ('‚', &['’', '‘']),
    ('’', &['’', '‘']),
    ('‘', &['’', '‘']),
    ('‹', &['›']),
    ('›', &['‹']),
    ('《', &['》']),
    ('〈', &['〉']),
    ('»', &['«', '»']),
    ('«', &['«', '»']),
    ('「', &['」']),
    ('『', &['』']),
];

/// `books.sort`: "The Hobbit" → "Hobbit, The".
///
/// `lang` is the book's ISO-639-2/B code when known; without it the English
/// article list is used, exactly like Calibre's default.
pub fn title_sort(title: &str, lang: Option<&str>) -> String {
    let title = title.trim();
    let (title, quote) = strip_quotes(title);
    let articles = lang
        .and_then(|l| {
            ARTICLES
                .iter()
                .find(|(code, _)| *code == l)
                .map(|(_, list)| *list)
        })
        .unwrap_or(DEFAULT_ARTICLES);

    for article in articles {
        if let Some(rest) = strip_article(title, article) {
            let mut sorted = format!("{rest}, {}", article.trim_end_matches(['\'', '´', '’']));
            // Re-strip quotes now that the article moved: "The 'Hobbit'" and
            // "Hobbit, The" must sort the same.
            let (inner, _) = strip_quotes(&sorted);
            if inner.len() != sorted.len() {
                sorted = inner.to_string();
            }
            return sorted.trim().to_string();
        }
    }
    let _ = quote;
    title.to_string()
}

fn strip_quotes(title: &str) -> (&str, Option<char>) {
    let mut first = title.chars();
    let Some(open) = first.next() else {
        return (title, None);
    };
    let Some((_, closers)) = QUOTE_PAIRS.iter().find(|(q, _)| *q == open) else {
        return (title, None);
    };
    let rest = &title[open.len_utf8()..];
    let mut chars = rest.chars();
    let Some(last) = chars.next_back() else {
        return (title, None);
    };
    if closers.contains(&last) && rest.len() > last.len_utf8() {
        let inner = &rest[..rest.len() - last.len_utf8()];
        (inner, Some(open))
    } else {
        (title, None)
    }
}

/// `title` without `article`, when the article starts it (case-insensitively).
fn strip_article<'a>(title: &'a str, article: &str) -> Option<&'a str> {
    if title.len() <= article.len() {
        return None;
    }
    let head = title.get(..article.len())?;
    if head.eq_ignore_ascii_case(article) {
        Some(title[article.len()..].trim_start())
    } else {
        None
    }
}

/// `books.author_sort`: "J.R.R. Tolkien" → "Tolkien, J.R.R.".
///
/// Mirrors Calibre's default `comma` method: the last word is the surname,
/// honouring name prefixes/suffixes and the company-name word list.
pub fn author_sort(author: &str) -> String {
    let author = author.trim();
    if author.is_empty() {
        return String::new();
    }
    // Already in "Surname, First" form: Calibre leaves it alone.
    let without_brackets = remove_bracketed_text(author);
    if without_brackets.contains(',') {
        return author.to_string();
    }

    let tokens: Vec<&str> = without_brackets.split_whitespace().collect();
    if tokens.len() < 2 {
        return author.to_string();
    }
    if tokens
        .iter()
        .any(|t| AUTHOR_COPY_WORDS.iter().any(|w| w.eq_ignore_ascii_case(t)))
    {
        return author.to_string();
    }

    let mut first = 0;
    while first < tokens.len()
        && AUTHOR_PREFIXES
            .iter()
            .any(|p| p.eq_ignore_ascii_case(tokens[first]) || format!("{p}.") == tokens[first])
    {
        first += 1;
    }
    if first == tokens.len() {
        return author.to_string();
    }

    let mut last = tokens.len() - 1;
    while last > first
        && AUTHOR_SUFFIXES
            .iter()
            .any(|s| s.eq_ignore_ascii_case(tokens[last]) || format!("{s}.") == tokens[last])
    {
        last -= 1;
    }

    let suffix = tokens[last + 1..].join(" ");
    let surname = tokens[last];
    let given = tokens[first..last].join(" ");

    let mut sort = surname.to_string();
    if !given.is_empty() {
        sort.push_str(", ");
        sort.push_str(&given);
    }
    if !suffix.is_empty() {
        sort.push(' ');
        sort.push_str(&suffix);
    }
    sort
}

/// `author_sort` for a list of authors: "Tolkien, J.R.R. & Kay, Guy Gavriel".
pub fn authors_sort(authors: &[String]) -> String {
    authors
        .iter()
        .map(|a| author_sort(a))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" & ")
}

fn remove_bracketed_text(author: &str) -> String {
    let mut out = String::with_capacity(author.len());
    let mut depth = 0usize;
    for c in author.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Characters Calibre replaces in a path component: the union of the invalid
/// sets of Windows, macOS and Linux, plus control characters.
fn is_unsafe_char(c: char) -> bool {
    matches!(
        c,
        '\\' | '|' | '?' | '*' | '<' | '"' | ':' | '>' | '+' | '/'
    ) || (c as u32) < 32
}

/// A single path component (author or title) as Calibre writes it.
///
/// Control characters and path separators become `_`, whitespace collapses to
/// single spaces, dots cannot start or end the name, and the result is capped
/// at `limit` characters.
pub fn sanitize_component(value: &str, limit: usize) -> String {
    let mapped: String = value
        .chars()
        .map(|c| if is_unsafe_char(c) { '_' } else { c })
        .collect();
    let collapsed = mapped.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().trim_end_matches('.');
    let trimmed = trimmed.trim_start_matches('.');
    let trimmed = trimmed.replace("..", "_");
    let trimmed = if trimmed.is_empty() {
        "Unknown".to_string()
    } else {
        trimmed
    };
    let capped: String = trimmed.chars().take(limit).collect();
    let capped = capped.trim_end().trim_end_matches('.').to_string();
    if capped.is_empty() {
        "Unknown".to_string()
    } else {
        capped
    }
}

/// Windows device names, which cannot be a path component.
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Appends `w` to a reserved device name, the way Calibre does.
pub fn avoid_reserved_name(name: String) -> String {
    if WINDOWS_RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(&name))
    {
        format!("{name}w")
    } else {
        name
    }
}

/// Strips HTML tags and decodes the common entities in a description.
pub fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for c in input.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}

/// `YYYY-MM-DD` from the many shapes a date takes in an OPF or PDF.
pub fn iso_date(value: &str) -> Option<String> {
    let value = value.trim();
    // Shortest accepted shape is "1937-9-1"; the day/month parse does the rest.
    // `len()` counts bytes: "XX век" is long enough, but byte 4 falls inside
    // "в", and `split_at` would panic there.
    if value.len() < 8 || !value.is_char_boundary(4) {
        return None;
    }
    let (year, rest) = value.split_at(4);
    if !year.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let sep = rest.chars().next()?;
    if !matches!(sep, '-' | '/' | '.') {
        return None;
    }
    let rest = &rest[1..];
    let (month, day) = rest.split_once(sep)?;
    let month = leading_digits(month)?;
    let day = leading_digits(day)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(format!("{year}-{month:02}-{day:02}"))
}

/// The number at the start of `value`, ignoring any trailing separator or time.
fn leading_digits(value: &str) -> Option<u32> {
    let digits: String = value.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// `YYYY-MM-DD` from a PDF `CreationDate` (`D:YYYYMMDDhhmmss…`).
pub fn pdf_date(value: &str) -> Option<String> {
    let digits: String = value
        .trim()
        .trim_start_matches("D:")
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.len() < 8 {
        return None;
    }
    let year = &digits[0..4];
    let month = &digits[4..6];
    let day = &digits[6..8];
    let month: u32 = month.parse().ok()?;
    let day: u32 = day.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(format!("{year}-{month:02}-{day:02}"))
}

/// An ISBN with the hyphens and spaces a publisher may have left in.
pub fn clean_isbn(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase()
}

/// A series index, from `"2"`, `"2.5"` or `"Book 2"`.
pub fn parse_index(value: &str) -> Option<f64> {
    let digits: String = value
        .trim()
        .chars()
        .skip_while(|c| !c.is_ascii_digit() && *c != '.')
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits.parse().ok()
}

/// True when `value` has the shape of a UUID.
pub fn looks_like_uuid(value: &str) -> bool {
    let value = value.trim();
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|g| g.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Splits an author string the way Calibre does: on `&`, `;` and " and ".
pub fn split_authors(value: &str) -> Vec<String> {
    let mut authors = Vec::new();
    for chunk in value.split(['&', ';']) {
        for part in split_on_and(chunk) {
            let part = part.trim();
            if !part.is_empty() {
                authors.push(part.to_string());
            }
        }
    }
    if authors.is_empty() && !value.trim().is_empty() {
        authors.push(value.trim().to_string());
    }
    authors
}

fn split_on_and(value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = value.trim();
    loop {
        let lower = rest.to_lowercase();
        let Some(pos) = lower.find(" and ") else {
            parts.push(rest.to_string());
            break;
        };
        parts.push(rest[..pos].to_string());
        rest = rest[pos + " and ".len()..].trim_start();
    }
    parts
}

/// A title reduced to its comparable core, for duplicate detection.
///
/// Calibre compares titles after dropping punctuation, the leading article and
/// runs of separators, so "The Hobbit" and "hobbit" are the same book. Matching
/// that means Rulibre merges where Calibre merges, and does not merge where it
/// does not.
pub fn fuzzy_title(title: &str) -> String {
    let mut stripped = String::with_capacity(title.len());
    for c in title.trim().to_lowercase().chars() {
        if matches!(
            c,
            '[' | ']' | '(' | ')' | '{' | '}' | '<' | '>' | '\'' | '"' | ';' | ',' | ':' | '#'
        ) {
            continue;
        }
        stripped.push(if matches!(c, '-' | '.' | '_') { ' ' } else { c });
    }
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    // Drop a leading article the same way `title_sort` does, then compare what
    // is left as plain words.
    let sorted = title_sort(&collapsed, None);
    let without_article = sorted
        .split_once(", ")
        .map_or(sorted.as_str(), |(rest, _)| rest);
    without_article.trim().to_string()
}

/// ISO-639-2/B code for a language tag or name, as `languages.lang_code` uses.
///
/// `en`/`eng`/`English` all become `eng`, `ru`/`rus`/`Russian` become `rus`.
pub fn canonical_language(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let tag = trimmed
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if tag.is_empty() {
        return None;
    }
    // A full language name, as some OPFs carry ("Russian", "en" already lower).
    let name = trimmed.to_ascii_lowercase();
    if let Some((code, _)) = LANGUAGES.iter().find(|(_, alias)| *alias == name) {
        return Some((*code).to_string());
    }
    if let Some((code, _)) = LANGUAGES.iter().find(|(code, _)| *code == tag) {
        return Some((*code).to_string());
    }
    LANGUAGES
        .iter()
        .find(|(_, alias)| *alias == tag)
        .map(|(code, _)| (*code).to_string())
}

/// ISO-639-2/B codes with their ISO-639-1 two-letter form (and, for the
/// languages where it is natural, the English name).
const LANGUAGES: &[(&str, &str)] = &[
    ("eng", "en"),
    ("eng", "english"),
    ("rus", "ru"),
    ("rus", "russian"),
    ("ukr", "uk"),
    ("ukr", "ukrainian"),
    ("bel", "be"),
    ("deu", "de"),
    ("deu", "german"),
    ("fra", "fr"),
    ("fra", "french"),
    ("spa", "es"),
    ("spa", "spanish"),
    ("ita", "it"),
    ("ita", "italian"),
    ("por", "pt"),
    ("por", "portuguese"),
    ("nld", "nl"),
    ("nld", "dutch"),
    ("pol", "pl"),
    ("pol", "polish"),
    ("ces", "cs"),
    ("slk", "sk"),
    ("slv", "sl"),
    ("srp", "sr"),
    ("hrv", "hr"),
    ("bos", "bs"),
    ("bul", "bg"),
    ("mkd", "mk"),
    ("ron", "ro"),
    ("hun", "hu"),
    ("ell", "el"),
    ("ell", "greek"),
    ("tur", "tr"),
    ("swe", "sv"),
    ("nor", "no"),
    ("dan", "da"),
    ("fin", "fi"),
    ("isl", "is"),
    ("est", "et"),
    ("lav", "lv"),
    ("lit", "lt"),
    ("heb", "he"),
    ("ara", "ar"),
    ("fas", "fa"),
    ("hin", "hi"),
    ("ben", "bn"),
    ("tam", "ta"),
    ("tel", "te"),
    ("tha", "th"),
    ("vie", "vi"),
    ("ind", "id"),
    ("msa", "ms"),
    ("zho", "zh"),
    ("zho", "chinese"),
    ("jpn", "ja"),
    ("jpn", "japanese"),
    ("kor", "ko"),
    ("kat", "ka"),
    ("hye", "hy"),
    ("aze", "az"),
    ("kaz", "kk"),
    ("uzb", "uz"),
    ("lat", "la"),
    ("epo", "eo"),
    ("afr", "af"),
    ("swa", "sw"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_articles_move_to_the_end() {
        assert_eq!(title_sort("The Hobbit", None), "Hobbit, The");
        assert_eq!(title_sort("A Game of Thrones", None), "Game of Thrones, A");
        assert_eq!(
            title_sort("An Unfinished Life", None),
            "Unfinished Life, An"
        );
        assert_eq!(title_sort("Dune", None), "Dune");
    }

    #[test]
    fn title_sort_respects_the_language() {
        assert_eq!(title_sort("Der Prozess", Some("deu")), "Prozess, Der");
        assert_eq!(
            title_sort("Le Petit Prince", Some("fra")),
            "Petit Prince, Le"
        );
        // Russian has no article list, so the title stays as it is.
        assert_eq!(title_sort("Война и мир", Some("rus")), "Война и мир");
        // A language without a rule falls back to English articles.
        assert_eq!(title_sort("The Hobbit", Some("rus")), "Hobbit, The");
    }

    #[test]
    fn quoted_titles_sort_without_the_quotes() {
        assert_eq!(title_sort("\"The Hobbit\"", None), "Hobbit, The");
        assert_eq!(title_sort("«Война и мир»", Some("rus")), "Война и мир");
    }

    #[test]
    fn author_sort_uses_the_last_word_as_the_surname() {
        assert_eq!(author_sort("J.R.R. Tolkien"), "Tolkien, J.R.R.");
        assert_eq!(author_sort("Ursula K. Le Guin"), "Guin, Ursula K. Le");
        assert_eq!(author_sort("Лев Толстой"), "Толстой, Лев");
    }

    #[test]
    fn author_sort_keeps_comma_names_and_company_names() {
        assert_eq!(author_sort("Tolkien, J.R.R."), "Tolkien, J.R.R.");
        // "Inc." is a copy word, "Ltd" is not — the same split Calibre makes.
        assert_eq!(author_sort("Acme Inc."), "Acme Inc.");
        assert_eq!(author_sort("Penguin Books Ltd"), "Ltd, Penguin Books");
        assert_eq!(author_sort("Plato"), "Plato");
    }

    #[test]
    fn author_sort_drops_honorifics_and_suffixes() {
        // Calibre moves the honorific away and keeps the suffix last.
        assert_eq!(author_sort("Dr. John Smith Jr"), "Smith, John Jr");
        assert_eq!(author_sort("Mr. Smith"), "Smith");
    }

    #[test]
    fn several_authors_join_with_an_ampersand() {
        assert_eq!(
            authors_sort(&["J.R.R. Tolkien".into(), "Guy Gavriel Kay".into()]),
            "Tolkien, J.R.R. & Kay, Guy Gavriel"
        );
    }

    #[test]
    fn components_are_sanitised_for_every_filesystem() {
        assert_eq!(sanitize_component("A/B: C?", 100), "A_B_ C_");
        assert_eq!(sanitize_component("  spaced   out  ", 100), "spaced out");
        assert_eq!(sanitize_component("...", 100), "Unknown");
        assert_eq!(sanitize_component("", 100), "Unknown");
        assert_eq!(
            sanitize_component("a".repeat(50).as_str(), 10),
            "a".repeat(10)
        );
        assert_eq!(sanitize_component("trailing.", 100), "trailing");
        assert_eq!(sanitize_component(".hidden", 100), "hidden");
    }

    #[test]
    fn reserved_windows_names_get_a_suffix() {
        assert_eq!(avoid_reserved_name("CON".into()), "CONw");
        assert_eq!(avoid_reserved_name("Hobbit".into()), "Hobbit");
    }

    #[test]
    fn html_descriptions_lose_their_markup() {
        assert_eq!(strip_html("<p>A &amp; B</p><br/>"), "A & B");
    }

    #[test]
    fn dates_normalise_to_iso() {
        assert_eq!(iso_date("1937-09-21"), Some("1937-09-21".into()));
        assert_eq!(
            iso_date("1937-09-21T00:00:00+00:00"),
            Some("1937-09-21".into())
        );
        assert_eq!(iso_date("1937/9/21"), Some("1937-09-21".into()));
        assert_eq!(iso_date("1937-9-1"), Some("1937-09-01".into()));
        assert_eq!(iso_date("1937"), None);
        // Not a date, and byte 4 is inside a multi-byte character: no panic.
        assert_eq!(iso_date("XX век"), None);
        assert_eq!(iso_date("Май 1937 года"), None);
        assert_eq!(iso_date("1937-сен-21"), None);
        assert_eq!(pdf_date("D:20240131120000Z"), Some("2024-01-31".into()));
        assert_eq!(pdf_date("nonsense"), None);
    }

    #[test]
    fn series_indices_parse_from_loose_text() {
        assert_eq!(parse_index("2"), Some(2.0));
        assert_eq!(parse_index("2.5"), Some(2.5));
        assert_eq!(parse_index("Book 3"), Some(3.0));
        assert_eq!(parse_index("none"), None);
    }

    #[test]
    fn isbns_lose_their_hyphens() {
        assert_eq!(clean_isbn("978-0-261-10221-7"), "9780261102217");
        assert_eq!(clean_isbn("9780261102217"), "9780261102217");
    }

    #[test]
    fn uuids_are_recognised_by_shape() {
        assert!(looks_like_uuid("b38f0e5c-f076-4bb9-8260-79ebda0ae4ee"));
        assert!(!looks_like_uuid("not-a-uuid"));
        assert!(!looks_like_uuid(""));
    }

    #[test]
    fn author_strings_split_like_calibre() {
        assert_eq!(
            split_authors("Jane Doe & John Roe"),
            vec!["Jane Doe", "John Roe"]
        );
        assert_eq!(
            split_authors("Jane Doe and John Roe"),
            vec!["Jane Doe", "John Roe"]
        );
        assert_eq!(
            split_authors("Jane Doe; John Roe"),
            vec!["Jane Doe", "John Roe"]
        );
        assert_eq!(split_authors("Jane Doe"), vec!["Jane Doe"]);
        assert_eq!(split_authors("  "), Vec::<String>::new());
    }

    #[test]
    fn languages_canonicalise_to_iso639_2b() {
        assert_eq!(canonical_language("en").as_deref(), Some("eng"));
        assert_eq!(canonical_language("eng").as_deref(), Some("eng"));
        assert_eq!(canonical_language("ru").as_deref(), Some("rus"));
        assert_eq!(canonical_language("en-US").as_deref(), Some("eng"));
        assert_eq!(canonical_language("Russian").as_deref(), Some("rus"));
        assert_eq!(canonical_language("zz"), None);
        assert_eq!(canonical_language(""), None);
    }
}

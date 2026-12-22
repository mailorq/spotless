// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares what the user types with the names in the library.
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// The longest text to search for, in characters.
pub const MAX_QUERY_CHARS: usize = 200;

/// Text without the differences a person does not type: case, accents, quotation marks, the
/// kind of a dash, compatibility forms such as full-width letters, and extra spaces.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct FoldedText(String);

impl FoldedText {
    pub fn new(text: &str) -> Self {
        let mut folded = String::with_capacity(text.len());
        // Checked on both sides of the decomposition: an acute accent on its own becomes a space
        // with a mark, and some letters come apart into an apostrophe and a letter.
        let visible = text.chars().filter(|c| !is_ignored(*c)).nfkd();
        for c in visible.filter(|c| !is_combining_mark(*c) && !is_ignored(*c)) {
            for c in c.to_lowercase() {
                match without_decomposition(c) {
                    Some(replacement) => folded.push_str(replacement),
                    None if c.is_whitespace() => {
                        if !folded.is_empty() && !folded.ends_with(' ') {
                            folded.push(' ');
                        }
                    }
                    None => folded.push(c),
                }
            }
        }
        folded.truncate(folded.trim_end().len());
        Self(folded)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Quotation marks and characters that are not visible.
fn is_ignored(c: char) -> bool {
    matches!(
        c,
        '\'' | '"'
            | '`'
            | '\u{00B4}'
            | '\u{02BC}'
            | '\u{2018}'..='\u{201F}'
            | '\u{2032}'..='\u{2036}'
            | '\u{00AB}'
            | '\u{00BB}'
            | '\u{2039}'
            | '\u{203A}'
            | '\u{FF02}'
            | '\u{FF07}'
            | '\u{00AD}'
            | '\u{200B}'..='\u{200D}'
            | '\u{2060}'
            | '\u{FEFF}'
    )
}

/// Letters people type in a plainer way although Unicode does not decompose them.
fn without_decomposition(c: char) -> Option<&'static str> {
    Some(match c {
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'ø' => "o",
        'ł' => "l",
        'đ' | 'ð' => "d",
        'þ' => "th",
        'ı' => "i",
        'ς' => "σ",
        '\u{2010}'..='\u{2015}' | '\u{2212}' => "-",
        _ => return None,
    })
}

/// The words of a query that occur in some text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WordSet(u128);

impl WordSet {
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// How well a name fits a query; the better one is the lesser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Relevance {
    /// The name starts with the query.
    Start,
    /// A later word of the name starts with the query.
    Word,
    /// Every word of the query is somewhere in the name.
    Name,
    /// Some words are only in what belongs to the name, such as the album of a track.
    Related,
}

/// What the user looks for. Every word has to occur, in any order and also inside a longer word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchQuery {
    text: String,
    words: Vec<String>,
}

impl SearchQuery {
    /// Text without a word, such as spaces only, gives a query that matches nothing.
    pub fn new(text: &str) -> Self {
        let FoldedText(text) = FoldedText::new(text);
        let words = text
            .split(' ')
            .filter(|word| !word.is_empty())
            .take(u128::BITS as usize)
            .map(str::to_owned)
            .collect();
        Self { text, words }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn words_in(&self, text: &FoldedText) -> WordSet {
        let mut found = 0;
        for (index, word) in self.words.iter().enumerate() {
            if text.0.contains(word) {
                found |= 1 << index;
            }
        }
        WordSet(found)
    }

    /// `related` are the words found in what belongs to the name. `None` when a word is missing.
    pub fn relevance(&self, name: &FoldedText, related: WordSet) -> Option<Relevance> {
        let in_name = self.words_in(name);
        if self.is_empty() || !self.is_complete(in_name.union(related)) {
            return None;
        }
        if !self.is_complete(in_name) {
            return Some(Relevance::Related);
        }
        let place = name
            .0
            .match_indices(&self.text)
            .find(|(at, _)| !name.0[..*at].ends_with(char::is_alphanumeric));
        Some(match place {
            Some((0, _)) => Relevance::Start,
            Some(_) => Relevance::Word,
            None => Relevance::Name,
        })
    }

    fn is_complete(&self, found: WordSet) -> bool {
        found.0.count_ones() as usize == self.words.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fold(text: &str) -> String {
        FoldedText::new(text).0
    }

    fn find(query: &str, name: &str, related: &str) -> Option<Relevance> {
        let query = SearchQuery::new(query);
        query.relevance(
            &FoldedText::new(name),
            query.words_in(&FoldedText::new(related)),
        )
    }

    #[test]
    fn folding_drops_what_people_do_not_type() {
        for (text, folded) in [
            ("Кино", "кино"),
            ("Ёлка", "елка"),
            ("Beyonc\u{e9}", "beyonce"),
            ("Beyonce\u{301}", "beyonce"),
            ("Röyksopp & Björk", "royksopp & bjork"),
            ("Ænima, Røyksopp, Łona", "aenima, royksopp, lona"),
            ("STRASSE Straße", "strasse strasse"),
            ("Don\u{2019}t Don't", "dont dont"),
            ("\u{ab}Группа крови\u{bb}", "группа крови"),
            ("A \u{2013} B \u{2014} C", "a - b - c"),
            ("ＡＢＣ　ｄ", "abc d"),
            ("ΟΔΟΣ οδος οδός", "οδοσ οδοσ οδοσ"),
            ("İstanbul ışık", "istanbul isik"),
            ("  a \t\n b  ", "a b"),
            ("\u{200b}\u{feff}", ""),
            ("\u{2764}\u{fe0f}", "\u{2764}"),
        ] {
            assert_eq!(fold(text), folded, "{text:?}");
        }
    }

    #[test]
    fn folding_ignores_the_case_of_every_character_and_is_stable() {
        // No character after these has a case or a decomposition.
        for c in '\0'..='\u{2ffff}' {
            let folded = fold(&format!("a{c}b"));
            let lower: String = c.to_lowercase().collect();
            assert_eq!(fold(&format!("a{lower}b")), folded, "{c:?}");
            assert_eq!(fold(&folded), folded, "{c:?}");
        }
    }

    #[test]
    fn every_word_has_to_occur_in_any_order() {
        assert_eq!(
            find("queen night", "Night", "Queen"),
            Some(Relevance::Related)
        );
        assert_eq!(
            find("night queen", "Night", "Queen"),
            Some(Relevance::Related)
        );
        assert_eq!(find("queen day", "Night", "Queen"), None);
        assert_eq!(find("a a", "a", ""), Some(Relevance::Name));
    }

    #[test]
    fn a_name_that_starts_with_the_query_comes_first() {
        use Relevance::{Name, Related, Start, Word};
        assert_eq!(find("queen", "Queen of Hearts", "Queen"), Some(Start));
        assert_eq!(find("queen", "Dancing Queen", ""), Some(Word));
        assert_eq!(find("heroes", "The \u{201c}Heroes\u{201d}", ""), Some(Word));
        assert_eq!(find("art", "Smart Art", ""), Some(Word));
        assert_eq!(find("art", "Smart", ""), Some(Name));
        assert_eq!(find("hearts queen", "Queen of Hearts", ""), Some(Name));
        assert_eq!(find("queen", "Innuendo", "Queen"), Some(Related));
        assert!(Start < Word && Word < Name && Name < Related);
    }

    #[test]
    fn a_query_without_words_matches_nothing() {
        for text in ["", "   ", "'", "\u{301}", "\u{200b}"] {
            assert!(SearchQuery::new(text).is_empty(), "{text:?}");
            assert_eq!(find(text, "Anything", "at all"), None, "{text:?}");
        }
    }

    #[test]
    fn symbols_are_searched_as_they_are() {
        assert_eq!(find("!!!", "Hello!!!", ""), Some(Relevance::Name));
        assert_eq!(find("ac/dc", "AC/DC", ""), Some(Relevance::Start));
        assert_eq!(find("c++", "C", ""), None);
        assert_eq!(find("%", "100 percent", ""), None);
    }

    #[test]
    fn a_query_of_many_words_is_safe() {
        // One character that stands for four words.
        let query = "\u{fdfa}".repeat(MAX_QUERY_CHARS);
        assert!(find(&query, &query, "").is_some());
        let numbers: Vec<String> = (0..300).map(|n| n.to_string()).collect();
        let query = numbers.join(" ");
        assert_eq!(find(&query, &query, ""), Some(Relevance::Start));
        assert_eq!(find(&query, "1", ""), None);
    }
}

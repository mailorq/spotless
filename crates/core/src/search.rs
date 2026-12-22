// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares what the user types with the names in the library.
use unicode_normalization::{
    UnicodeNormalization,
    char::{canonical_combining_class, compose},
};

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
        for c in visible.filter(|c| !is_ignored(*c)) {
            if let Some(letter) = folded.chars().last().and_then(|last| other_letter(last, c)) {
                folded.pop();
                folded.push(letter);
                continue;
            }
            if is_accent(c) {
                continue;
            }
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

/// The letter that `mark` makes of the one before it. Left apart, the plain letter would be found
/// in it. Korean syllables do stay apart, so that one that is still being typed is found too.
fn other_letter(letter: char, mark: char) -> Option<char> {
    match (letter, mark) {
        ('и', '\u{0306}') | (_, '\u{3099}' | '\u{309A}') => compose(letter, mark),
        _ => None,
    }
}

/// Marks above, below, across or around a letter, the points of Hebrew and Arabic, and the nukta.
/// The vowel signs of Indic scripts, the vowels and tones
/// of Thai and the voicing marks of Japanese make other letters and have classes of their own.
fn is_accent(c: char) -> bool {
    matches!(canonical_combining_class(c), 1 | 7 | 10..=36 | 200..)
        || matches!(c, '\u{20DD}'..='\u{20E0}' | '\u{20E2}'..='\u{20E4}')
}

/// Quotation marks, with the letters that look like them, and characters that are not visible.
fn is_ignored(c: char) -> bool {
    is_invisible(c)
        || matches!(
            c,
            '\'' | '"'
                | '`'
                | '\u{00B4}'
                | '\u{02B9}'..='\u{02BF}'
                | '\u{2018}'..='\u{201F}'
                | '\u{2032}'..='\u{2036}'
                | '\u{00AB}'
                | '\u{00BB}'
                | '\u{2039}'
                | '\u{203A}'
                | '\u{FF02}'
                | '\u{FF07}'
        )
}

/// `Default_Ignorable_Code_Point` of Unicode: joiners, marks of direction, variation selectors,
/// fillers and tags.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFF8}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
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
        let mut inside_word = false;
        let place = name.0.char_indices().find(|(at, c)| {
            // Every place is tried: where the query repeats itself, its matches overlap.
            let fits = !inside_word && name.0[*at..].starts_with(&self.text);
            inside_word = c.is_alphanumeric() || canonical_combining_class(*c) != 0;
            fits
        });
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
            ("Don\u{2019}t Don't Don\u{b4}t", "dont dont dont"),
            (
                "Hawai\u{2bb}i \u{2bf}Abd Gor\u{2b9}kii",
                "hawaii abd gorkii",
            ),
            ("\u{ab}Группа крови\u{bb}", "группа крови"),
            ("A \u{2013} B \u{2014} C", "a - b - c"),
            ("ＡＢＣ　ｄ", "abc d"),
            ("ΟΔΟΣ οδος οδός", "οδοσ οδοσ οδοσ"),
            ("İstanbul ışık", "istanbul isik"),
            ("  a \t\n b  ", "a b"),
            ("\u{200b}\u{feff}", ""),
            ("\u{2764}\u{fe0f}", "\u{2764}"),
            ("1\u{fe0f}\u{20e3} \u{2260}", "1 ="),
            ("a\u{34f}b\u{180e}c\u{3164}d\u{e0061}e", "abcde"),
            (
                "\u{200e}Abba\u{200f} \u{202a}Gold\u{202c} \u{2068}x\u{2069}",
                "abba gold x",
            ),
            (
                "\u{5e9}\u{5b8}\u{5dc}\u{5d5}\u{5b9}\u{5dd}",
                "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
            ),
            (
                "\u{645}\u{64f}\u{62d}\u{64e}\u{645}\u{651}\u{64e}\u{62f}",
                "\u{645}\u{62d}\u{645}\u{62f}",
            ),
            ("\u{95b}\u{93f}", "\u{91c}\u{93f}"),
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
    fn marks_that_make_another_letter_are_kept() {
        for (query, name) in [
            ("рай", "Украина"),
            ("мои", "Мо\u{439}"),
            ("\u{304b}", "\u{304c}"),
            ("\u{30cf}", "\u{30d0}"),
            ("\u{30cf}", "\u{30d1}"),
            ("\u{926}\u{93f}\u{932}", "\u{926}\u{93e}\u{932}"),
            ("\u{915}\u{940}", "\u{915}\u{942}"),
            ("\u{e01}\u{e34}\u{e19}", "\u{e01}\u{e38}\u{e19}"),
            (
                "\u{e40}\u{e2a}\u{e37}\u{e2d}",
                "\u{e40}\u{e2a}\u{e37}\u{e49}\u{e2d}",
            ),
        ] {
            assert_eq!(find(name, name, ""), Some(Relevance::Start), "{name}");
            assert_eq!(find(query, name, ""), None, "{query} in {name}");
        }
        for (query, name) in [
            ("мо\u{439}", "МОИ\u{301}\u{306}"),
            ("\u{30ac}", "\u{ff76}\u{ff9e}"),
            ("\u{ac00}", "\u{ac01}"),
            ("\u{915}", "\u{915}\u{940}"),
        ] {
            assert_eq!(find(query, name, ""), Some(Relevance::Start), "{name}");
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
        assert_eq!(find("live", "Alive (Live)", ""), Some(Word));
        assert_eq!(find("la la", "Shalala la la", ""), Some(Word));
        let yaar = "\u{92f}\u{93e}\u{930}";
        let pyaar = "\u{92a}\u{94d}\u{92f}\u{93e}\u{930}";
        assert_eq!(find(yaar, pyaar, ""), Some(Name));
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

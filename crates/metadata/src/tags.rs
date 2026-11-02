// SPDX-License-Identifier: GPL-3.0-or-later
use spotless_core::{MAX_TRACK_ARTISTS, TextKind, storable_text};

/// The tag keys a track uses, as ffprobe names them after its own mapping of the container's
/// fields (`TRACKNUMBER` and `trkn` both become `track`, `TYER` becomes `date`).
pub const TAG_KEYS: [&str; 8] = [
    "title",
    "artist",
    "artists",
    "album",
    "album_artist",
    "date",
    "track",
    "disc",
];

/// What the tags of a file say, cleaned to be storable. Every field may be missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTags {
    pub title: Option<String>,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
}

/// Reads tag entries as ffprobe reports them, the container's first and then the audio
/// stream's (Ogg keeps its comments on the stream). Keys compare without case, and the
/// first value of a key that can be stored wins; a value that cannot does not hide a later one.
pub fn interpret<'a>(entries: impl IntoIterator<Item = (&'a str, &'a str)>) -> FileTags {
    let entries: Vec<(&str, &str)> = entries.into_iter().collect();
    let listed = |value: &str| Some(artists(value)).filter(|names| !names.is_empty());
    FileTags {
        title: first(&entries, "title", |title| {
            storable_text(title, TextKind::Title)
        }),
        artists: first(&entries, "artists", listed)
            .or_else(|| first(&entries, "artist", listed))
            .unwrap_or_default(),
        album: first(&entries, "album", |album| {
            storable_text(album, TextKind::Title)
        }),
        album_artist: first(&entries, "album_artist", |name| {
            storable_text(name, TextKind::Name)
        }),
        year: first(&entries, "date", year),
        track_number: first(&entries, "track", position),
        disc_number: first(&entries, "disc", position),
    }
}

/// The first value of `key` that `read` accepts.
fn first<T>(entries: &[(&str, &str)], key: &str, read: impl Fn(&str) -> Option<T>) -> Option<T> {
    entries
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case(key))
        .find_map(|(_, value)| read(value))
}

/// ffprobe joins the values of a repeated key with `;`, as Vorbis comments repeat `ARTIST`
/// for each artist.
fn artists(value: &str) -> Vec<String> {
    let mut artists: Vec<String> = Vec::new();
    for name in value.split(';') {
        if artists.len() == MAX_TRACK_ARTISTS {
            break;
        }
        if let Some(name) = storable_text(name, TextKind::Name)
            && !artists.contains(&name)
        {
            artists.push(name);
        }
    }
    artists
}

/// The year of a date such as `2004`, `2004-05-01` or `2004-05-01T10:00:00`.
fn year(value: &str) -> Option<i32> {
    let digits = value.trim().get(..4)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|year| (1..=9999).contains(year))
}

/// A track or disc number such as `3` or `3/12`.
fn position(value: &str) -> Option<u32> {
    let number = value.split('/').next()?.trim();
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    number.parse().ok().filter(|number| *number > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_read_whatever_the_case_of_their_keys() {
        let tags = interpret([
            ("TITLE", "Song"),
            ("ARTIST", "One;Two; One "),
            ("album", "Disc"),
            ("ALBUM_ARTIST", "Band"),
            ("DATE", "2004-05-01"),
            ("track", "3/12"),
            ("DISC", "1/2"),
        ]);
        assert_eq!(
            tags,
            FileTags {
                title: Some("Song".into()),
                artists: vec!["One".into(), "Two".into()],
                album: Some("Disc".into()),
                album_artist: Some("Band".into()),
                year: Some(2004),
                track_number: Some(3),
                disc_number: Some(1),
            }
        );
    }

    #[test]
    fn the_artist_list_wins_over_the_display_artist() {
        let tags = interpret([("artist", "One feat. Two"), ("ARTISTS", "One;Two")]);
        assert_eq!(tags.artists, ["One", "Two"]);
        let tags = interpret([("artist", "Simon & Garfunkel")]);
        assert_eq!(tags.artists, ["Simon & Garfunkel"]);
    }

    #[test]
    fn the_container_value_comes_before_the_stream_value() {
        let tags = interpret([
            ("title", "  "),
            ("title", "From the stream"),
            ("title", "Late"),
        ]);
        assert_eq!(tags.title.as_deref(), Some("From the stream"));
    }

    #[test]
    fn a_value_that_cannot_be_stored_does_not_hide_a_later_one() {
        let tags = interpret([
            ("title", "\u{200B}"),
            ("title", "From the stream"),
            ("artists", "\u{202E};;"),
            ("artist", "One"),
            ("track", "x"),
            ("track", "4"),
        ]);
        assert_eq!(tags.title.as_deref(), Some("From the stream"));
        assert_eq!(tags.artists, ["One"]);
        assert_eq!(tags.track_number, Some(4));
    }

    #[test]
    fn values_that_cannot_be_stored_are_left_out() {
        let tags = interpret([
            ("title", "\u{200B}"),
            ("artist", ";;\u{202E};"),
            ("date", "05/2004"),
            ("track", "0"),
            ("disc", "x/2"),
        ]);
        assert_eq!(tags, FileTags::default());
        assert_eq!(year("0000"), None);
        assert_eq!(year("12345"), Some(1234));
        assert_eq!(position("99999999999"), None);
        assert_eq!(position(" 7 / 9"), Some(7));
    }

    #[test]
    fn a_long_artist_list_is_cut_to_the_limit() {
        let list: Vec<String> = (0..1_000).map(|n| format!("Artist {n}")).collect();
        let tags = interpret([("artists", list.join(";").as_str())]);
        assert_eq!(tags.artists.len(), MAX_TRACK_ARTISTS);
    }
}

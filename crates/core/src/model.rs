// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::HashSet;

use crate::{
    AlbumId, ArtistId, AudioProperties, ContentHash, DomainError, PlaylistId, PlaylistItemId,
    SearchQuery, TrackId,
};

const MAX_TITLE_CHARS: usize = 1000;
const MAX_NAME_CHARS: usize = 500;
const MAX_ARTISTS: usize = 64;
const MAX_CODEC_CHARS: usize = 32;
const MAX_PLAYLIST_NAME_CHARS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAlbum {
    pub title: String,
    pub artist: Option<String>,
    pub year: Option<i32>,
}

/// The album of a track update. `title` is stated; the rest may be left to the stored album.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumUpdate {
    pub title: String,
    /// The album artist the file states or its folder shows; `None` derives it.
    pub artist: Option<String>,
    /// `None` keeps the year of a stored album with the same title.
    pub year: Option<Option<i32>>,
}

/// Metadata read from a file of a track already in the library. A field the file does not
/// state stays as stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagUpdate {
    pub title: Option<String>,
    pub artists: Vec<String>,
    pub album: Option<AlbumUpdate>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    /// The stored cover of the picture in the file.
    pub cover: Option<ContentHash>,
}

impl TagUpdate {
    /// Like `NewTrack::normalized`, for the fields that are present.
    pub fn normalized(&self) -> Result<Self, DomainError> {
        check_numbers(self.track_number, self.disc_number)?;
        Ok(Self {
            title: self
                .title
                .as_deref()
                .map(|title| clean_text(title, "title", MAX_TITLE_CHARS))
                .transpose()?,
            artists: normalized_artists(&self.artists)?,
            album: normalized_album_update(self.album.as_ref())?,
            track_number: self.track_number,
            disc_number: self.disc_number,
            cover: self.cover,
        })
    }
}

fn normalized_album_update(
    album: Option<&AlbumUpdate>,
) -> Result<Option<AlbumUpdate>, DomainError> {
    let Some(album) = album else {
        return Ok(None);
    };
    let stated = NewAlbum {
        title: album.title.clone(),
        artist: album.artist.clone(),
        year: album.year.flatten(),
    };
    Ok(normalized_album(Some(&stated))?.map(|clean| AlbumUpdate {
        title: clean.title,
        artist: clean.artist,
        year: album.year.map(|_| clean.year),
    }))
}

/// Metadata of a track that is about to enter the library. The content hash and the size
/// are taken from the file pool, not from the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTrack {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<NewAlbum>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_ms: Option<u64>,
    /// The stored cover of the picture in the file.
    pub cover: Option<ContentHash>,
    pub audio: AudioProperties,
}

impl NewTrack {
    /// Returns a trimmed copy with duplicate and empty artist names removed, or an error
    /// for values that cannot be stored.
    pub fn normalized(&self) -> Result<Self, DomainError> {
        let title = clean_text(&self.title, "title", MAX_TITLE_CHARS)?;

        let artists = normalized_artists(&self.artists)?;
        let album = normalized_album(self.album.as_ref())?;

        check_numbers(self.track_number, self.disc_number)?;
        if self
            .duration_ms
            .is_some_and(|duration| i64::try_from(duration).is_err())
        {
            return Err(DomainError::field("duration", "out of range"));
        }

        let codec = self.audio.codec.trim();
        if codec.is_empty()
            || codec.chars().count() > MAX_CODEC_CHARS
            || !codec
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(DomainError::field(
                "codec",
                "must be a short ASCII identifier",
            ));
        }

        Ok(Self {
            title,
            artists,
            album,
            track_number: self.track_number,
            disc_number: self.disc_number,
            duration_ms: self.duration_ms,
            cover: self.cover,
            audio: AudioProperties {
                codec: codec.to_owned(),
                ..self.audio.clone()
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumRef {
    pub id: AlbumId,
    pub title: String,
    pub artist: Option<String>,
    pub year: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub id: TrackId,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<AlbumRef>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_ms: Option<u64>,
    /// The cover of its own picture, or else of its album.
    pub cover: Option<ContentHash>,
    pub audio: AudioProperties,
    pub content_hash: ContentHash,
    pub size_bytes: u64,
    pub added_at_ms: i64,
}

/// An album with the number of its tracks in the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumSummary {
    pub id: AlbumId,
    pub title: String,
    pub artist: Option<String>,
    pub year: Option<i32>,
    pub track_count: u32,
    /// The cover of its first track that has a picture.
    pub cover: Option<ContentHash>,
}

/// An artist of at least one track, with the number of those tracks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtistSummary {
    pub id: ArtistId,
    pub name: String,
    pub track_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playlist {
    pub id: PlaylistId,
    pub name: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub item_count: u32,
    /// The cover the user chose, or else that of its first track.
    pub cover: Option<ContentHash>,
    /// Whether the user chose the cover.
    pub own_cover: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaylistItem {
    pub id: PlaylistItemId,
    pub track_id: TrackId,
    pub position: u32,
    pub added_at_ms: i64,
}

/// An entry of a playlist together with its track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaylistTrack {
    pub item: PlaylistItemId,
    pub track: Track,
}

/// What adding to a playlist does when the playlist already holds some of the tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duplicates {
    /// Adds nothing, so the caller can ask first.
    Refuse,
    /// Adds only tracks that are not there yet, each once.
    Skip,
    Add,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedTracks {
    pub items: Vec<PlaylistItemId>,
    /// How many of the given tracks the playlist held before.
    pub duplicates: usize,
}

/// A list of tracks the library can give, each in an order of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackList {
    All,
    Album(AlbumId),
    Artist(ArtistId),
    Playlist(PlaylistId),
    Search(SearchQuery),
    /// The tracks that belong to no album.
    NoAlbum,
    /// The tracks that name no artist.
    NoArtist,
}

/// How many tracks no album and no artist lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UngroupedTracks {
    pub no_album: u32,
    pub no_artist: u32,
}

pub fn normalize_playlist_name(name: &str) -> Result<String, DomainError> {
    clean_text(name, "playlist name", MAX_PLAYLIST_NAME_CHARS)
}

/// Free text that comes from a file or a folder, each kind with its own length limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// A track or album title.
    Title,
    /// An artist name.
    Name,
    PlaylistName,
}

impl TextKind {
    const fn max_chars(self) -> usize {
        match self {
            Self::Title => MAX_TITLE_CHARS,
            Self::Name => MAX_NAME_CHARS,
            Self::PlaylistName => MAX_PLAYLIST_NAME_CHARS,
        }
    }
}

/// Turns untrusted text, such as a tag or a file name, into text that `NewTrack::normalized`
/// or `normalize_playlist_name` accepts: control characters become spaces, characters that are never part of a name are
/// dropped, and the rest is trimmed and cut to the limit. `None` when nothing visible is left.
pub fn storable_text(value: &str, kind: TextKind) -> Option<String> {
    let kept: String = value
        .chars()
        .filter(|c| !is_disallowed_format_char(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let cut: String = kept.trim().chars().take(kind.max_chars()).collect();
    let cut = cut.trim_end();
    (!cut.chars().all(is_invisible)).then(|| cut.to_owned())
}

/// The most artists a track keeps.
pub const MAX_TRACK_ARTISTS: usize = MAX_ARTISTS;

/// Characters that are never part of a name: direction overrides and isolates (they can make a
/// name display as something else), line and paragraph separators, annotation and object
/// replacement characters, private use and noncharacters.
fn is_disallowed_format_char(c: char) -> bool {
    let code = u32::from(c);
    matches!(
        c,
        '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FFF9}'..='\u{FFFC}'
            | '\u{E000}'..='\u{F8FF}'
            | '\u{F0000}'..='\u{FFFFD}'
            | '\u{100000}'..='\u{10FFFD}'
            | '\u{FDD0}'..='\u{FDEF}'
    ) || code & 0xFFFE == 0xFFFE
}

/// Characters that render as nothing on their own: joiners and selectors needed by emoji and
/// several scripts, fillers, format characters and combining marks. They are allowed inside a
/// name, but a name made only of them would look empty.
fn is_invisible(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{0300}'..='\u{036F}'
                | '\u{0600}'..='\u{0605}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{1AB0}'..='\u{1AFF}'
                | '\u{1DC0}'..='\u{1DFF}'
                | '\u{200B}'..='\u{200D}'
                | '\u{2060}'..='\u{2064}'
                | '\u{206A}'..='\u{206F}'
                | '\u{20D0}'..='\u{20FF}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FE20}'..='\u{FE2F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{110BD}'
                | '\u{13430}'..='\u{1343F}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E007F}'
                | '\u{E0100}'..='\u{E01EF}'
        )
}

fn normalized_artists(names: &[String]) -> Result<Vec<String>, DomainError> {
    let mut artists: Vec<String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for artist in names {
        let trimmed = artist.trim();
        if trimmed.is_empty() || !seen.insert(trimmed) {
            continue;
        }
        if artists.len() == MAX_ARTISTS {
            return Err(DomainError::field("artists", "too many artists"));
        }
        artists.push(clean_text(trimmed, "artist", MAX_NAME_CHARS)?);
    }
    Ok(artists)
}

/// An album without a title is none.
fn normalized_album(album: Option<&NewAlbum>) -> Result<Option<NewAlbum>, DomainError> {
    let Some(album) = album.filter(|album| !album.title.trim().is_empty()) else {
        return Ok(None);
    };
    Ok(Some(NewAlbum {
        title: clean_text(&album.title, "album", MAX_TITLE_CHARS)?,
        artist: match album.artist.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => {
                Some(clean_text(name, "album artist", MAX_NAME_CHARS)?)
            }
            _ => None,
        },
        year: match album.year {
            Some(year) if !(0..=9999).contains(&year) => {
                return Err(DomainError::field("year", "out of range"));
            }
            year => year,
        },
    }))
}

fn check_numbers(track: Option<u32>, disc: Option<u32>) -> Result<(), DomainError> {
    if track == Some(0) {
        return Err(DomainError::field("track number", "must be positive"));
    }
    if disc == Some(0) {
        return Err(DomainError::field("disc number", "must be positive"));
    }
    Ok(())
}

fn clean_text(value: &str, field: &'static str, max_chars: usize) -> Result<String, DomainError> {
    let trimmed = value.trim();
    if trimmed.chars().count() > max_chars {
        return Err(DomainError::field(field, "too long"));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || is_disallowed_format_char(c))
    {
        return Err(DomainError::field(
            field,
            "contains control or invisible formatting characters",
        ));
    }
    if trimmed.chars().all(is_invisible) {
        return Err(DomainError::field(field, "must not be empty"));
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AudioContainer;

    fn track() -> NewTrack {
        NewTrack {
            title: "  Song  ".into(),
            artists: vec![" A ".into(), "".into(), "A".into(), "B".into()],
            album: Some(NewAlbum {
                title: "Album".into(),
                artist: Some("  ".into()),
                year: Some(2020),
            }),
            track_number: Some(1),
            disc_number: None,
            duration_ms: Some(1000),
            cover: None,
            audio: AudioProperties {
                container: AudioContainer::Flac,
                codec: " flac ".into(),
                bitrate_kbps: None,
                sample_rate_hz: Some(44_100),
                channels: Some(2),
                lossless: true,
            },
        }
    }

    #[test]
    fn normalization_trims_and_deduplicates() {
        let normalized = track().normalized().unwrap();
        assert_eq!(normalized.title, "Song");
        assert_eq!(normalized.artists, vec!["A", "B"]);
        assert_eq!(normalized.album.unwrap().artist, None);
        assert_eq!(normalized.audio.codec, "flac");
    }

    #[test]
    fn normalization_rejects_invalid_values() {
        let cases: Vec<fn(&mut NewTrack)> = vec![
            |t| t.title = "   ".into(),
            |t| t.title = "a\u{0}b".into(),
            |t| t.title = "x".repeat(MAX_TITLE_CHARS + 1),
            |t| t.track_number = Some(0),
            |t| t.disc_number = Some(0),
            |t| t.duration_ms = Some(u64::MAX),
            |t| t.audio.codec = "fl ac".into(),
            |t| t.audio.codec = "".into(),
            |t| t.album.as_mut().unwrap().year = Some(10_000),
            |t| t.artists = (0..=MAX_ARTISTS).map(|i| i.to_string()).collect(),
        ];
        for (index, mutate) in cases.into_iter().enumerate() {
            let mut value = track();
            mutate(&mut value);
            assert!(value.normalized().is_err(), "case {index}");
        }
    }

    #[test]
    fn invisible_and_direction_changing_characters_are_rejected() {
        for bad in [
            "\u{200B}",
            "Mix\u{202E}3pm.exe",
            "a\u{2028}b",
            "x\u{2066}y",
            "\u{3164}",
            "\u{200D}",
            "\u{034F}",
            "\u{2800}",
            "\u{0301}",
            "\u{E000}",
            "a\u{FDD0}",
            "a\u{FFFE}",
            "\u{FFFC}",
        ] {
            assert!(normalize_playlist_name(bad).is_err(), "{bad:?}");
        }
        for good in [
            "Café",
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} family",
            "\u{2764}\u{FE0F}",
            "Ünïcödé 音楽",
            "\u{0645}\u{06CC}\u{200C}\u{062E}\u{0648}\u{0627}\u{0647}\u{0645}",
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
            "\u{182A}\u{1822}\u{180E}\u{1820}",
            "mu\u{00AD}sic",
            "\u{1F1FA}\u{1F1E6}",
        ] {
            assert!(normalize_playlist_name(good).is_ok(), "{good:?}");
        }
    }

    #[test]
    fn a_huge_artist_list_is_rejected_without_quadratic_work() {
        let mut value = track();
        value.artists = (0..200_000).map(|i| i.to_string()).collect();
        let started = std::time::Instant::now();
        assert!(value.normalized().is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn playlist_names_are_validated() {
        assert_eq!(normalize_playlist_name("  Mix  ").unwrap(), "Mix");
        assert!(normalize_playlist_name("").is_err());
        assert!(normalize_playlist_name("a\nb").is_err());
        assert!(normalize_playlist_name(&"x".repeat(201)).is_err());
    }

    #[test]
    fn untrusted_text_is_made_storable() {
        assert_eq!(
            storable_text("  Song\nTitle\t", TextKind::Title).as_deref(),
            Some("Song Title")
        );
        assert_eq!(
            storable_text("evil\u{202E}name", TextKind::Name).as_deref(),
            Some("evilname")
        );
        assert_eq!(storable_text(" \u{200B}\u{FEFF} ", TextKind::Name), None);
        assert_eq!(storable_text("", TextKind::Title), None);
        let long = storable_text(&"y".repeat(5_000), TextKind::Name).unwrap();
        assert_eq!(long.chars().count(), MAX_NAME_CHARS);
    }

    proptest::proptest! {
        #[test]
        fn storable_text_always_passes_validation(
            value in proptest::collection::vec(proptest::char::any(), 0..1_200)
        ) {
            let value: String = value.into_iter().collect();
            for (kind, field) in [(TextKind::Title, "title"), (TextKind::Name, "artist")] {
                if let Some(text) = storable_text(&value, kind) {
                    proptest::prop_assert!(
                        clean_text(&text, field, kind.max_chars()).is_ok(),
                        "{text:?}"
                    );
                }
            }
        }
    }
}

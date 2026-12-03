// SPDX-License-Identifier: GPL-3.0-or-later
//! Files without an album artist tag take their first artist as the album artist, which splits
//! a compilation, or an album with guest artists, into one album per artist. The files of one
//! folder that share an album title are looked at together to find the one artist of it.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// The name a compilation is filed under; the one common in tags themselves.
pub(crate) const VARIOUS_ARTISTS: &str = "Various Artists";

/// A file that states an album.
#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub(crate) folder: PathBuf,
    pub(crate) album: String,
    /// Stated by the file; files that state one join the group so the others can take it.
    pub(crate) album_artist: Option<String>,
    pub(crate) artist: Option<String>,
    pub(crate) disc: Option<u32>,
    pub(crate) track: Option<u32>,
    pub(crate) year: Option<i32>,
}

/// The album artist and year a group of members shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Album {
    pub(crate) artist: String,
    pub(crate) year: Option<i32>,
}

/// For every member whose folder and album title join files of several artists into one
/// album, the album they belong to. Members left out keep their own first artist.
pub(crate) fn shared_albums(members: &[Member]) -> Vec<Option<Album>> {
    let mut groups: HashMap<(&PathBuf, &str), Vec<usize>> = HashMap::new();
    for (index, member) in members.iter().enumerate() {
        groups
            .entry((&member.folder, member.album.as_str()))
            .or_default()
            .push(index);
    }
    let mut albums = vec![None; members.len()];
    for indices in groups.values() {
        let group: Vec<&Member> = indices.iter().map(|&index| &members[index]).collect();
        if let Some(album) = shared_album(&group) {
            for &index in indices {
                albums[index] = Some(album.clone());
            }
        }
    }
    albums
}

fn shared_album(group: &[&Member]) -> Option<Album> {
    // Two albums of one title dumped into one folder repeat their track numbers.
    if repeats_a_number(group) {
        return None;
    }
    let mut stated = group.iter().filter_map(|member| {
        member
            .album_artist
            .as_deref()
            .map(|artist| (artist, member.year))
    });
    if let Some((artist, year)) = stated.next() {
        return stated.all(|(other, _)| other == artist).then(|| Album {
            artist: artist.to_owned(),
            year,
        });
    }
    // In the order of the members, so the choice between spellings does not change from one
    // import to the next.
    let artists: Vec<&str> = group
        .iter()
        .filter_map(|member| member.artist.as_deref())
        .collect();
    // One spelling needs nothing.
    if artists.windows(2).all(|pair| pair[0] == pair[1]) {
        return None;
    }
    let artist = match main_artist(&artists) {
        Some(main) => main.to_owned(),
        // A compilation numbers every track; without numbers nothing tells it apart from
        // unrelated albums.
        None if group.iter().all(|member| member.track.is_some()) => VARIOUS_ARTISTS.to_owned(),
        None => return None,
    };
    let year = group[0].year;
    Some(Album {
        artist,
        year: year.filter(|_| group.iter().all(|member| member.year == year)),
    })
}

/// The artist, alone or with guests, of at least three quarters of `artists`: one stray
/// track does not turn an album into a compilation.
fn main_artist<'a>(artists: &[&'a str]) -> Option<&'a str> {
    let mut best: Option<(&str, usize)> = None;
    for candidate in artists
        .iter()
        .flat_map(|artist| [*artist, without_featured(artist)])
    {
        let count = artists
            .iter()
            .filter(|artist| same_name(artist, candidate) || is_with_guests(artist, candidate))
            .count();
        if best.is_none_or(|(_, most)| count > most) {
            best = Some((candidate, count));
        }
    }
    best.filter(|(_, count)| count * 4 >= artists.len() * 3)
        .map(|(artist, _)| artist)
}

fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

const FEATURED: [&str; 6] = [" feat", " ft.", " ft ", " featuring ", " (feat", " (ft"];

/// `name` without the featured guests it names.
fn without_featured(name: &str) -> &str {
    name.char_indices()
        .map(|(index, _)| index)
        .find(|&index| {
            let rest = name[index..].to_lowercase();
            FEATURED.iter().any(|mark| rest.starts_with(mark))
        })
        .map_or(name, |index| name[..index].trim_end())
}

/// Whether `name` is `main` followed by the words that add guests. A name that merely begins
/// with another, like "Queen Latifah" after "Queen", is someone else.
fn is_with_guests(name: &str, main: &str) -> bool {
    const JOINS: [&str; 5] = [" & ", " and ", ", ", " with ", " x "];
    let name = name.to_lowercase();
    name.strip_prefix(&main.to_lowercase()).is_some_and(|rest| {
        FEATURED
            .iter()
            .chain(&JOINS)
            .any(|join| rest.starts_with(join))
    })
}

fn repeats_a_number(group: &[&Member]) -> bool {
    let mut seen = HashSet::new();
    group.iter().any(|member| {
        member
            .track
            .is_some_and(|track| !seen.insert((member.disc.unwrap_or(1), track)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(folder: &str, artist: &str, track: Option<u32>, year: Option<i32>) -> Member {
        Member {
            folder: PathBuf::from(folder),
            album: "Hits".to_owned(),
            album_artist: None,
            artist: Some(artist.to_owned()),
            disc: None,
            track,
            year,
        }
    }

    fn artists(members: &[Member]) -> Vec<Option<String>> {
        shared_albums(members)
            .into_iter()
            .map(|album| album.map(|album| album.artist))
            .collect()
    }

    #[test]
    fn several_artists_with_their_own_numbers_are_a_compilation() {
        let members = [
            member("a", "Anna", Some(1), Some(2000)),
            member("a", "Boris", Some(2), Some(2001)),
        ];
        let albums = shared_albums(&members);
        let expected = Some(Album {
            artist: VARIOUS_ARTISTS.to_owned(),
            year: None,
        });
        assert_eq!(albums, [expected.clone(), expected]);
    }

    #[test]
    fn guests_leave_the_album_to_its_artist() {
        let members = [
            member("a", "Queen", Some(1), Some(1981)),
            member("a", "queen feat. David Bowie", Some(2), Some(1981)),
            member("a", "Queen & Paul Rodgers", None, Some(1981)),
        ];
        let albums = shared_albums(&members);
        assert!(albums.iter().all(|album| {
            album.as_ref()
                == Some(&Album {
                    artist: "Queen".to_owned(),
                    year: Some(1981),
                })
        }));
    }

    #[test]
    fn albums_that_only_share_a_title_stay_apart() {
        // Repeated numbers: two albums in one folder.
        let dumped = [
            member("a", "Queen", Some(1), None),
            member("a", "ABBA", Some(1), None),
        ];
        assert_eq!(artists(&dumped), [None, None]);
        // No numbers: nothing to tell a compilation from two albums.
        let unnumbered = [
            member("a", "Queen", None, None),
            member("a", "ABBA", None, None),
        ];
        assert_eq!(artists(&unnumbered), [None, None]);
        // Different folders.
        let apart = [
            member("a", "Queen", Some(1), None),
            member("b", "ABBA", Some(2), None),
        ];
        assert_eq!(artists(&apart), [None, None]);
        // A name that merely begins with another is another artist, not a guest.
        for (short, long) in [
            ("Muse", "Museum"),
            ("Air", "Air Supply"),
            ("Queen", "Queen Latifah"),
        ] {
            let words = [
                member("a", short, Some(1), None),
                member("a", long, Some(2), None),
                member("a", short, Some(3), None),
            ];
            let found = artists(&words);
            assert!(
                found.iter().all(|artist| artist.as_deref() != Some(short)),
                "{short} {long}: {found:?}"
            );
        }
        // Repeated numbers keep two albums apart even when one name looks like a guest.
        let both = [
            member("a", "Simon", Some(1), None),
            member("a", "Simon & Garfunkel", Some(1), None),
        ];
        assert_eq!(artists(&both), [None, None]);
    }

    #[test]
    fn an_artist_of_most_tracks_keeps_the_album() {
        let mut mostly: Vec<Member> = (1..=9)
            .map(|track| member("a", "Queen", Some(track), None))
            .collect();
        mostly.push(member("a", "Freddie Mercury", Some(10), None));
        assert!(
            artists(&mostly)
                .iter()
                .all(|a| a.as_deref() == Some("Queen"))
        );

        let guests = [
            member("a", "Santana feat. Rob Thomas", Some(1), None),
            member("a", "Santana feat. Eric Clapton", Some(2), None),
            member("a", "Santana & Everlast", Some(3), None),
        ];
        assert!(
            artists(&guests)
                .iter()
                .all(|a| a.as_deref() == Some("Santana"))
        );

        let band = [
            member("a", "Earth, Wind & Fire", Some(1), None),
            member("a", "Earth, Wind & Fire feat. The Emotions", Some(2), None),
        ];
        assert_eq!(artists(&band)[1].as_deref(), Some("Earth, Wind & Fire"));

        // Two of three is not most of a compilation.
        let two_of_three = [
            member("a", "Anna", Some(1), None),
            member("a", "Anna", Some(2), None),
            member("a", "Boris", Some(3), None),
        ];
        assert_eq!(artists(&two_of_three)[0].as_deref(), Some(VARIOUS_ARTISTS));
    }

    #[test]
    fn a_stated_album_artist_serves_the_files_without_one() {
        let tagged = Member {
            album_artist: Some("Queen".to_owned()),
            ..member("a", "Queen", Some(1), None)
        };
        let members = [
            tagged.clone(),
            member("a", "Anna", Some(2), None),
            member("a", "Boris", Some(3), None),
        ];
        assert_eq!(
            artists(&members),
            [
                Some("Queen".to_owned()),
                Some("Queen".to_owned()),
                Some("Queen".to_owned())
            ]
        );
        // The same numbers again: two albums, not one.
        let two = [tagged, member("a", "Anna", Some(1), None)];
        assert_eq!(artists(&two), [None, None]);
    }

    #[test]
    fn the_artist_of_an_album_is_the_first_one_in_path_order() {
        let members = [
            member("a", "QUEEN", Some(1), None),
            member("a", "Queen", Some(2), None),
        ];
        for _ in 0..20 {
            assert_eq!(artists(&members)[0].as_deref(), Some("QUEEN"));
        }
    }
}

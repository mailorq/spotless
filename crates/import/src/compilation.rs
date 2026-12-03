// SPDX-License-Identifier: GPL-3.0-or-later
//! Files without an album artist tag take their first artist as the album artist, which splits
//! a compilation, or an album with guest artists, into one album per artist. The files of one
//! folder that share an album title are looked at together to find the one artist of it.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// The name a compilation is filed under; the one common in tags themselves.
pub(crate) const VARIOUS_ARTISTS: &str = "Various Artists";

/// A file that states an album and no album artist.
#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub(crate) folder: PathBuf,
    pub(crate) album: String,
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
    let artists: HashSet<&str> = group
        .iter()
        .filter_map(|member| member.artist.as_deref())
        .collect();
    if artists.len() < 2 {
        return None;
    }
    // "Queen" and "Queen feat. Bowie" are one artist with guests.
    let main = artists
        .iter()
        .find(|main| artists.iter().all(|other| begins_with(other, main)));
    let artist = match main {
        Some(main) => (*main).to_owned(),
        // Two albums of one title by different artists dumped into one folder repeat their
        // track numbers; a compilation numbers every track once.
        None if numbered_once(group) => VARIOUS_ARTISTS.to_owned(),
        None => return None,
    };
    let year = group[0].year;
    Some(Album {
        artist,
        year: year.filter(|_| group.iter().all(|member| member.year == year)),
    })
}

/// Whether `name` is `start` or `start` followed by something that does not continue a word.
fn begins_with(name: &str, start: &str) -> bool {
    let mut name = name.chars().flat_map(char::to_lowercase);
    for expected in start.chars().flat_map(char::to_lowercase) {
        if name.next() != Some(expected) {
            return false;
        }
    }
    name.next().is_none_or(|next| !next.is_alphanumeric())
}

fn numbered_once(group: &[&Member]) -> bool {
    let mut seen = HashSet::new();
    group.iter().all(|member| {
        member
            .track
            .is_some_and(|track| seen.insert((member.disc.unwrap_or(1), track)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(folder: &str, artist: &str, track: Option<u32>, year: Option<i32>) -> Member {
        Member {
            folder: PathBuf::from(folder),
            album: "Hits".to_owned(),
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
        // "Muse" does not start "Museum".
        let words = [
            member("a", "Muse", Some(1), None),
            member("a", "Museum", Some(1), None),
        ];
        assert_eq!(artists(&words), [None, None]);
    }
}

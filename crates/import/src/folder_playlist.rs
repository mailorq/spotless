// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::Path;

use spotless_core::{Playlist, TextKind, storable_text};
use spotless_storage::{Library, StorageError};

use crate::session::ImportReport;

/// A run of digits or of other characters in a file name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// The number of digits after leading zeros comes first, so a longer number is greater
    /// however long it is.
    Number(usize, String),
    Text(String),
}

/// Orders paths as a person numbers files: folder by folder, "2" before "10", in any case.
/// The extension only decides between equal names: the digit in "mp3" is no number of a file.
pub(crate) fn listening_order(path: &Path) -> impl Ord + use<> {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase());
    let names: Vec<Vec<Part>> = path
        .with_extension("")
        .components()
        .map(|component| parts(&component.as_os_str().to_string_lossy()))
        .collect();
    (names, extension)
}

fn parts(name: &str) -> Vec<Part> {
    let name = name.to_lowercase();
    name.as_bytes()
        .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
        .map(|run| {
            // A run ends only next to an ASCII digit, so it never cuts a character.
            let run = String::from_utf8_lossy(run);
            if run.starts_with(|first: char| first.is_ascii_digit()) {
                let digits = run.trim_start_matches('0');
                Part::Number(digits.len(), digits.to_owned())
            } else {
                Part::Text(run.into_owned())
            }
        })
        .collect()
}

/// Creates a playlist of what the import of a folder brought or found in the library. There
/// is none when the import stopped, since it would hold an arbitrary part of the folder, or
/// when no file reached the library.
pub fn folder_playlist(
    library: &Library,
    folder: &str,
    report: &ImportReport,
) -> Result<Option<Playlist>, StorageError> {
    if report.stopped.is_some() || report.tracks.is_empty() {
        return Ok(None);
    }
    let name =
        storable_text(folder, TextKind::PlaylistName).unwrap_or_else(|| "Untitled".to_owned());
    library.create_playlist(&name, &report.tracks).map(Some)
}

#[cfg(test)]
mod tests {
    use spotless_core::TrackId;

    use super::*;
    use crate::session::Stop;

    #[test]
    fn files_are_ordered_as_a_person_numbers_them() {
        let expected = [
            "1 Intro.mp3",
            "02 Song.mp3",
            "10 Last.mp3",
            "100000000000000000000000000000000000000001.mp3",
            "CD 2/1.mp3",
            "cd 10/1.mp3",
            "Song.mp3",
            "Song 2.mp3",
            "Song 10.mp3",
            "Track.flac",
            "track.mp3",
            "Track2.mp3",
            "Песня 2.mp3",
            "песня 11.mp3",
        ];
        let mut sorted = expected;
        sorted.reverse();
        sorted.sort_by_key(|path| listening_order(Path::new(path)));
        assert_eq!(sorted, expected);
    }

    #[test]
    fn nothing_is_created_without_a_complete_import() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let stopped = ImportReport {
            tracks: vec![TrackId::generate()],
            stopped: Some(Stop::Cancelled),
            ..ImportReport::default()
        };
        for report in [stopped, ImportReport::default()] {
            assert_eq!(folder_playlist(&library, "Mix", &report).unwrap(), None);
        }
        assert!(library.playlists(10, 0).unwrap().is_empty());
    }
}

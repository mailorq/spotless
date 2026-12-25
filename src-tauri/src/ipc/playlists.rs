// SPDX-License-Identifier: GPL-3.0-or-later
//! Playlists and lists to play as the webview names them.
use std::path::Path;

use serde::{Deserialize, Serialize};
use spotless_core::{
    AddedTracks, Duplicates, Playlist, PlaylistItemId, PlaylistTrack, TrackId, TrackList,
};
use spotless_import::CoverError;
use spotless_ingest::IngestError;
use spotless_storage::{MAX_PLAYLIST_ITEMS, StorageError};

use super::library::cover_name;
use super::{CommandError, TrackSummary, search_query, track_summary};
use crate::journal;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistCard {
    pub id: String,
    pub name: String,
    pub track_count: u32,
    pub cover: Option<String>,
    /// The user chose the cover, so it can be taken away.
    pub own_cover: bool,
}

pub fn playlist_card(playlist: &Playlist) -> PlaylistCard {
    PlaylistCard {
        id: playlist.id.to_string(),
        name: playlist.name.clone(),
        track_count: playlist.item_count,
        cover: cover_name(playlist.cover),
        own_cover: playlist.own_cover,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    /// Tells entries of the same track apart.
    pub item: i64,
    pub track: TrackSummary,
}

pub fn playlist_entry(entry: &PlaylistTrack) -> PlaylistEntry {
    PlaylistEntry {
        item: entry.item.0,
        track: track_summary(&entry.track),
    }
}

/// What became of the playlist an import was asked to make of its folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum FolderPlaylist {
    Created {
        playlist: PlaylistCard,
    },
    /// The import did not finish, or no file reached the library.
    Skipped,
    Failed {
        error: CommandError,
    },
}

pub fn folder_playlist(created: Result<Option<Playlist>, StorageError>) -> FolderPlaylist {
    match created {
        Ok(Some(playlist)) => FolderPlaylist::Created {
            playlist: playlist_card(&playlist),
        },
        Ok(None) => FolderPlaylist::Skipped,
        Err(error) => FolderPlaylist::Failed {
            error: playlist_error(&error),
        },
    }
}

/// What to do with tracks the playlist already holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnDuplicates {
    /// Add nothing and report them, so the interface can ask.
    Ask,
    Skip,
    Add,
}

impl From<OnDuplicates> for Duplicates {
    fn from(choice: OnDuplicates) -> Self {
        match choice {
            OnDuplicates::Ask => Self::Refuse,
            OnDuplicates::Skip => Self::Skip,
            OnDuplicates::Add => Self::Add,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddOutcome {
    pub added: usize,
    pub duplicates: usize,
}

pub fn add_outcome(added: &AddedTracks) -> AddOutcome {
    AddOutcome {
        added: added.items.len(),
        duplicates: added.duplicates,
    }
}

/// The list a view shows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ListSource {
    All,
    Album { id: String },
    Artist { id: String },
    Playlist { id: String },
    Search { query: String },
    NoAlbum,
    NoArtist,
}

pub fn track_list(source: &ListSource) -> Result<TrackList, CommandError> {
    fn parse<T: std::str::FromStr>(id: &str) -> Result<T, CommandError> {
        id.parse().map_err(|_| CommandError::InvalidInput)
    }
    Ok(match source {
        ListSource::All => TrackList::All,
        ListSource::Album { id } => TrackList::Album(parse(id)?),
        ListSource::Artist { id } => TrackList::Artist(parse(id)?),
        ListSource::Playlist { id } => TrackList::Playlist(parse(id)?),
        ListSource::Search { query } => TrackList::Search(search_query(query)?),
        ListSource::NoAlbum => TrackList::NoAlbum,
        ListSource::NoArtist => TrackList::NoArtist,
    })
}

/// The row of a view that playing starts from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListStart {
    pub position: usize,
    pub track_id: String,
}

/// The tracks to put into a playlist; more than fit into one are refused before parsing.
pub fn tracks_to_add(ids: &[String]) -> Result<Vec<TrackId>, CommandError> {
    if ids.len() > MAX_PLAYLIST_ITEMS {
        return Err(CommandError::PlaylistFull);
    }
    ids.iter()
        .map(|id| id.parse().map_err(|_| CommandError::InvalidInput))
        .collect()
}

/// The entries of one playlist to change, which are never more than it can hold.
pub fn playlist_items(ids: &[i64]) -> Result<Vec<PlaylistItemId>, CommandError> {
    if ids.is_empty() || ids.len() > MAX_PLAYLIST_ITEMS {
        return Err(CommandError::InvalidInput);
    }
    Ok(ids.iter().copied().map(PlaylistItemId).collect())
}

pub fn playlist_error(error: &StorageError) -> CommandError {
    match error {
        StorageError::NotFound("playlist") => CommandError::PlaylistMissing,
        StorageError::NotFound(_) => CommandError::ListChanged,
        StorageError::PlaylistTooLarge(_) => CommandError::PlaylistFull,
        StorageError::Invalid(_) => CommandError::PlaylistName,
        error if error.is_disk_full() => CommandError::NoSpace,
        error => {
            journal::failed("a playlist could not be read or written", error);
            CommandError::StorageFailed
        }
    }
}

/// `source` is the picture file the user picked.
pub fn cover_error(error: &CoverError, source: &Path) -> CommandError {
    match error {
        CoverError::Storage(error) => playlist_error(error),
        CoverError::Ingest(IngestError::Rejected(_)) => CommandError::PictureRefused,
        CoverError::Ingest(IngestError::Io { path, .. }) if path == source => {
            CommandError::PictureRefused
        }
        CoverError::Ingest(IngestError::NoSpace) => CommandError::NoSpace,
        CoverError::Ingest(IngestError::Cancelled) => CommandError::StorageFailed,
        CoverError::Ingest(IngestError::Tool(error)) => {
            journal::failed("a cover could not be made", error);
            CommandError::ImportUnavailable
        }
        CoverError::Ingest(error @ IngestError::Io { .. }) => {
            journal::failed("a cover could not be made", error);
            CommandError::StorageFailed
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use spotless_core::{ContentHash, PlaylistId};
    use spotless_ingest::Rejection;

    use super::*;
    use crate::journal::recorder::written;

    #[test]
    fn values_match_what_the_interface_expects() {
        let id = PlaylistId::generate();
        let playlist = Playlist {
            id,
            name: "Mix".into(),
            created_at_ms: 1,
            updated_at_ms: 2,
            item_count: 3,
            cover: Some(ContentHash::from_bytes([0xab; 32])),
            own_cover: true,
        };
        let card = json!({
            "id": id.to_string(), "name": "Mix", "trackCount": 3,
            "cover": "ab".repeat(32), "ownCover": true,
        });
        assert_eq!(
            serde_json::to_value(playlist_card(&playlist)).unwrap(),
            card
        );
        assert_eq!(
            serde_json::to_value(folder_playlist(Ok(Some(playlist)))).unwrap(),
            json!({ "state": "created", "playlist": card })
        );
        let outcome = add_outcome(&AddedTracks {
            items: vec![PlaylistItemId(7)],
            duplicates: 2,
        });
        assert_eq!(
            serde_json::to_value(outcome).unwrap(),
            json!({ "added": 1, "duplicates": 2 })
        );
        assert_eq!(
            serde_json::to_value(folder_playlist(Ok(None))).unwrap(),
            json!({ "state": "skipped" })
        );
        assert_eq!(
            serde_json::to_value(folder_playlist(Err(StorageError::PlaylistTooLarge(1)))).unwrap(),
            json!({ "state": "failed", "error": "playlistFull" })
        );
        for (name, expected) in [
            ("ask", Duplicates::Refuse),
            ("skip", Duplicates::Skip),
            ("add", Duplicates::Add),
        ] {
            let choice: OnDuplicates = serde_json::from_value(json!(name)).unwrap();
            assert_eq!(Duplicates::from(choice), expected);
        }
        for (error, code) in [
            (CommandError::PlaylistMissing, "playlistMissing"),
            (CommandError::ListChanged, "listChanged"),
            (CommandError::PlaylistFull, "playlistFull"),
            (CommandError::PlaylistName, "playlistName"),
            (CommandError::PictureRefused, "pictureRefused"),
        ] {
            assert_eq!(serde_json::to_value(error).unwrap(), code);
        }
    }

    #[test]
    fn a_list_is_named_by_its_kind_and_a_valid_id() {
        let id = PlaylistId::generate();
        let parse =
            |value| serde_json::from_value::<ListSource>(value).map(|source| track_list(&source));
        assert_eq!(parse(json!({ "kind": "all" })).unwrap(), Ok(TrackList::All));
        assert_eq!(
            parse(json!({ "kind": "playlist", "id": id.to_string() })).unwrap(),
            Ok(TrackList::Playlist(id))
        );
        assert_eq!(
            parse(json!({ "kind": "noAlbum" })).unwrap(),
            Ok(TrackList::NoAlbum)
        );
        assert_eq!(
            parse(json!({ "kind": "noArtist" })).unwrap(),
            Ok(TrackList::NoArtist)
        );
        for kind in ["album", "artist", "playlist"] {
            assert_eq!(
                parse(json!({ "kind": kind, "id": "../x" })).unwrap(),
                Err(CommandError::InvalidInput)
            );
        }
        assert!(parse(json!({ "kind": "folder", "id": "x" })).is_err());
        assert!(parse(json!({ "kind": "album" })).is_err());
        let start: ListStart =
            serde_json::from_value(json!({ "position": 4, "trackId": "t" })).unwrap();
        assert_eq!((start.position, start.track_id.as_str()), (4, "t"));
    }

    #[test]
    fn a_picture_that_cannot_be_used_is_told_from_a_failure_of_the_library() {
        let source = Path::new("picture.png");
        let io = |path: &Path| IngestError::Io {
            path: path.to_path_buf(),
            source: std::io::ErrorKind::PermissionDenied.into(),
        };
        written();
        for (error, expected) in [
            (
                IngestError::Rejected(Rejection::Unreadable).into(),
                CommandError::PictureRefused,
            ),
            (io(source).into(), CommandError::PictureRefused),
            (
                io(Path::new("quarantine")).into(),
                CommandError::StorageFailed,
            ),
            (IngestError::NoSpace.into(), CommandError::NoSpace),
            (
                StorageError::NotFound("playlist").into(),
                CommandError::PlaylistMissing,
            ),
        ] {
            assert_eq!(cover_error(&error, source), expected, "{error}");
        }
        assert_eq!(
            written(),
            ["a cover could not be made: Io, PermissionDenied"]
        );
        let error = playlist_error(&StorageError::UnsafeDirectory("Maria".into()));
        assert_eq!(error, CommandError::StorageFailed);
        assert_eq!(
            written(),
            ["a playlist could not be read or written: UnsafeDirectory"]
        );
    }

    #[test]
    fn ids_are_bounded_and_checked() {
        let id = TrackId::generate();
        assert_eq!(tracks_to_add(&[id.to_string()]), Ok(vec![id]));
        assert_eq!(tracks_to_add(&[]), Ok(vec![]));
        assert_eq!(
            tracks_to_add(&["x".into()]),
            Err(CommandError::InvalidInput)
        );
        let too_many = vec![id.to_string(); MAX_PLAYLIST_ITEMS + 1];
        assert_eq!(tracks_to_add(&too_many), Err(CommandError::PlaylistFull));
        assert_eq!(playlist_items(&[3]), Ok(vec![PlaylistItemId(3)]));
        assert_eq!(playlist_items(&[]), Err(CommandError::InvalidInput));
        assert_eq!(
            playlist_items(&vec![1; MAX_PLAYLIST_ITEMS + 1]),
            Err(CommandError::InvalidInput)
        );
    }
}

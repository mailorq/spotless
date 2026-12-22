// SPDX-License-Identifier: GPL-3.0-or-later
//! Stores covers: those of imported files and the ones the user picks for playlists.
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use spotless_core::{ContentHash, Playlist, PlaylistId};
use spotless_ingest::{Ingest, IngestError};
use spotless_sidecar::Cancel;
use spotless_storage::{HeldCover, Library, StorageError, content_hash};

use crate::session::Stop;

#[derive(Debug, thiserror::Error)]
pub enum CoverError {
    #[error(transparent)]
    Ingest(#[from] IngestError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Gives the playlist a cover made from the picture file at `source`, which is only read.
pub fn choose_playlist_cover(
    playlist: PlaylistId,
    source: &Path,
    ingest: &Ingest,
    library: &Library,
    cancel: &Cancel,
) -> Result<Playlist, CoverError> {
    let picture = ingest.picture(source, cancel)?;
    let cover = content_hash(picture.path())?;
    let held = library.hold_cover(&cover);
    let changed = store(&cover, picture.path(), ingest, library, cancel)
        .and_then(|()| Ok(library.set_playlist_cover(playlist, Some(&cover))?));
    drop(held);
    library.discard_unused_covers([cover]);
    changed
}

/// Makes the cover of `picture`, whose hash is `hash`, unless the library has it.
fn store(
    hash: &ContentHash,
    picture: &Path,
    ingest: &Ingest,
    library: &Library,
    cancel: &Cancel,
) -> Result<(), CoverError> {
    if library.has_cover(hash) {
        return Ok(());
    }
    let cover = ingest.cover(picture, cancel)?;
    Ok(library.add_cover(hash, cover.full(), cover.small())?)
}

/// What became of one picture: whether the library has its cover now, or why the import stops.
type Kept = Arc<OnceLock<Result<bool, Stop>>>;

/// The covers of one import. Every file of an album repeats its picture: one worker makes the
/// cover, and the others wait for it. All are held to the end, because the tags of files that
/// are in the library already are changed last.
pub(crate) struct Covers<'a> {
    ingest: &'a Ingest,
    library: &'a Library,
    cancel: &'a Cancel,
    pictures: Mutex<HashMap<ContentHash, (Kept, HeldCover<'a>)>>,
}

impl<'a> Covers<'a> {
    pub(crate) fn new(ingest: &'a Ingest, library: &'a Library, cancel: &'a Cancel) -> Self {
        Self {
            ingest,
            library,
            cancel,
            pictures: Mutex::default(),
        }
    }

    /// Stores the cover made from `picture`; `None` if the picture gives none.
    pub(crate) fn keep(&self, picture: &Path) -> Result<Option<ContentHash>, Stop> {
        let Ok(hash) = content_hash(picture) else {
            return Ok(None);
        };
        let kept = Arc::clone(
            &self
                .pictures
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(hash)
                .or_insert_with(|| (Kept::default(), self.library.hold_cover(&hash)))
                .0,
        );
        let stored = *kept.get_or_init(|| {
            match store(&hash, picture, self.ingest, self.library, self.cancel) {
                Ok(()) => Ok(true),
                Err(CoverError::Ingest(IngestError::Cancelled)) => Err(Stop::Cancelled),
                Err(CoverError::Ingest(IngestError::NoSpace)) => Err(Stop::NoSpace),
                Err(CoverError::Storage(error)) if error.is_disk_full() => Err(Stop::NoSpace),
                // A track is worth more than its picture.
                Err(_) => Ok(false),
            }
        });
        Ok(stored?.then_some(hash))
    }

    /// Removes the covers no track got: that of a copy whose tags lost to another file, or of
    /// an import that stopped.
    pub(crate) fn discard_unused(self) {
        let pictures = self
            .pictures
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        if !pictures.is_empty() {
            let covers: Vec<ContentHash> = pictures.into_keys().collect();
            self.library.discard_unused_covers(covers);
        }
    }
}

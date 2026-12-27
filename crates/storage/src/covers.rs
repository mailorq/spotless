// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers: their files in `covers/`, and which cover a track, an album or a playlist shows
//! (docs/decisions/covers.md).
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension};
use spotless_core::{AlbumId, ContentHash, Track};

use crate::error::{Result, io_error};
use crate::pool::{self, FileState, Pool};
use crate::store::{self, IN_ALBUM_ORDER, parse_optional_column};

/// More than a JPEG of 640 x 640 pixels takes.
const MAX_FILE_BYTES: u64 = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverSize {
    Full,
    /// For rows and cards.
    Small,
}

impl CoverSize {
    const fn suffix(self) -> &'static str {
        match self {
            Self::Full => "",
            Self::Small => "-small",
        }
    }
}

/// The files of the covers, each named after the picture it was made from.
pub(crate) struct Covers {
    dir: PathBuf,
}

impl Covers {
    pub(crate) fn open(root: &Path) -> Result<Self> {
        let covers = Self {
            dir: root.join("covers"),
        };
        pool::ensure_plain_directory(&covers.dir)?;
        Ok(covers)
    }

    fn path(&self, picture: &ContentHash, size: CoverSize) -> PathBuf {
        self.dir
            .join(format!("{}{}.jpg", picture.to_hex(), size.suffix()))
    }

    /// Opens the file of a cover if it looks whole. A library folder can come from anywhere, so
    /// a link in it, which may lead to another machine, and a file too large for a cover are
    /// not opened.
    fn open_whole(&self, picture: &ContentHash, size: CoverSize) -> io::Result<Option<File>> {
        let path = self.path(picture, size);
        let plain = pool::is_plain_directory(&self.dir)
            && matches!(
                pool::file_state(&path),
                Ok(FileState::File {
                    size_bytes: 5..=MAX_FILE_BYTES
                })
            );
        if !plain {
            return Ok(None);
        }
        let mut file = File::open(&path)?;
        let (mut start, mut end) = ([0; 3], [0; 2]);
        file.read_exact(&mut start)?;
        file.seek(SeekFrom::End(-2))?;
        file.read_exact(&mut end)?;
        file.rewind()?;
        // The marks a JPEG file starts and ends with.
        Ok((start == [0xFF, 0xD8, 0xFF] && end == [0xFF, 0xD9]).then_some(file))
    }

    pub(crate) fn read(&self, picture: &ContentHash, size: CoverSize) -> Option<Vec<u8>> {
        let file = self.open_whole(picture, size).ok()??;
        let mut image = Vec::new();
        file.take(MAX_FILE_BYTES).read_to_end(&mut image).ok()?;
        Some(image)
    }

    pub(crate) fn whole_file(&self, picture: &ContentHash, size: CoverSize) -> Option<PathBuf> {
        self.open_whole(picture, size).ok()??;
        Some(self.path(picture, size))
    }

    /// Whether both files are there. Cheaper than looking whether they are whole, for changes
    /// that refer to many covers at once.
    pub(crate) fn holds(&self, picture: &ContentHash) -> bool {
        [CoverSize::Full, CoverSize::Small].iter().all(|size| {
            matches!(
                pool::file_state(&self.path(picture, *size)),
                Ok(FileState::File { .. })
            )
        })
    }

    /// Copies both files in. Two imports may store the same cover at once: they write the
    /// same bytes, and each file appears complete.
    pub(crate) fn store(
        &self,
        pool: &Pool,
        picture: &ContentHash,
        full: &Path,
        small: &Path,
    ) -> Result<()> {
        pool::ensure_plain_directory(&self.dir)?;
        for (source, size) in [(small, CoverSize::Small), (full, CoverSize::Full)] {
            let mut file = File::open(source).map_err(io_error(source))?;
            let staged = pool.stage(&mut file)?;
            pool.place(staged, &self.path(picture, size))?;
        }
        Ok(())
    }

    pub(crate) fn remove(&self, picture: &ContentHash) -> Result<()> {
        pool::ensure_plain_directory(&self.dir)?;
        let small = pool::remove_if_present(&self.path(picture, CoverSize::Small));
        pool::remove_if_present(&self.path(picture, CoverSize::Full)).and(small)
    }
}

/// The covers whose files stay although nothing may refer to them, and by how many each is held.
#[derive(Default)]
pub(crate) struct HeldCovers(Mutex<HashMap<ContentHash, usize>>);

impl HeldCovers {
    fn counts(&self) -> MutexGuard<'_, HashMap<ContentHash, usize>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn hold(&self, picture: &ContentHash) -> HeldCover<'_> {
        *self.counts().entry(*picture).or_default() += 1;
        HeldCover {
            held: self,
            picture: *picture,
        }
    }

    pub(crate) fn contains(&self, picture: &ContentHash) -> bool {
        self.counts().contains_key(picture)
    }
}

/// Keeps the files of a cover until it is dropped.
#[must_use]
pub struct HeldCover<'a> {
    held: &'a HeldCovers,
    picture: ContentHash,
}

impl Drop for HeldCover<'_> {
    fn drop(&mut self) {
        let mut counts = self.held.counts();
        if let Some(count) = counts.get_mut(&self.picture) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.picture);
            }
        }
    }
}

/// The cover of the first track of the album that has one.
pub(crate) fn of_album(connection: &Connection, album: AlbumId) -> Result<Option<ContentHash>> {
    Ok(connection
        .prepare_cached(&format!(
            "SELECT t.cover_hash FROM tracks t \
             WHERE t.album_id = ?1 AND t.cover_hash IS NOT NULL ORDER BY {IN_ALBUM_ORDER} LIMIT 1"
        ))?
        .query_row([album.to_string()], |row| store::parse_column(row, 0))
        .optional()?)
}

/// Gives the tracks without a picture of their own the cover of their album.
pub(crate) fn fill_from_albums(connection: &Connection, tracks: &mut [Track]) -> Result<()> {
    let mut albums: HashMap<AlbumId, Option<ContentHash>> = HashMap::new();
    for track in tracks.iter_mut().filter(|track| track.cover.is_none()) {
        let Some(album) = track.album.as_ref().map(|album| album.id) else {
            continue;
        };
        track.cover = match albums.get(&album) {
            Some(cover) => *cover,
            None => *albums.entry(album).or_insert(of_album(connection, album)?),
        };
    }
    Ok(())
}

/// The cover a playlist shows when the user chose none: that of its first track.
pub(crate) fn of_first_track(
    connection: &Connection,
    playlist: &str,
) -> Result<Option<ContentHash>> {
    let first: Option<(Option<ContentHash>, Option<AlbumId>)> = connection
        .prepare_cached(
            "SELECT t.cover_hash, t.album_id FROM playlist_items i \
             JOIN tracks t ON t.id = i.track_id \
             WHERE i.playlist_id = ?1 ORDER BY i.position, i.id LIMIT 1",
        )?
        .query_row([playlist], |row| {
            Ok((
                parse_optional_column(row, 0)?,
                parse_optional_column(row, 1)?,
            ))
        })
        .optional()?;
    match first {
        Some((Some(cover), _)) => Ok(Some(cover)),
        Some((None, Some(album))) => of_album(connection, album),
        _ => Ok(None),
    }
}

pub(crate) fn in_use(connection: &Connection, picture: &ContentHash) -> Result<bool> {
    Ok(connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM tracks WHERE cover_hash = ?1) \
         OR EXISTS (SELECT 1 FROM playlists WHERE cover_hash = ?1)",
        [picture.to_hex()],
        |row| row.get(0),
    )?)
}

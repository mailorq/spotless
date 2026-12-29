// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers for the interface and those the user picks for playlists (docs/decisions/covers.md).
use std::path::Path;
use std::sync::Arc;

use spotless_core::ContentHash;
use spotless_import::choose_playlist_cover;
use spotless_storage::CoverSize;

use crate::app::App;
use crate::playlists::playlist_id;
use crate::view::{self, CommandError, PlaylistCard};

impl App {
    /// The JPEG file of the cover an address names, if there is one.
    pub fn cover(&self, address: &str) -> Option<Vec<u8>> {
        let (cover, size) = requested(address)?;
        self.library.opened()?.read_cover(&cover, size)
    }

    /// Whether the user can be asked for a picture for the playlist, which takes ffmpeg.
    pub fn can_choose_cover(&self, playlist: &str) -> Result<(), CommandError> {
        playlist_id(playlist)?;
        self.can_import()
    }

    /// Gives the playlist a cover made from the picture the user picked. Its path stays on this
    /// side.
    pub fn choose_cover(
        &self,
        playlist: &str,
        picture: &Path,
    ) -> Result<PlaylistCard, CommandError> {
        let playlist = playlist_id(playlist)?;
        let library = Arc::clone(self.library.get()?);
        // An import may have given the tools up while the user looked for the picture.
        let ingest = self.checker()?;
        // The interface asks for one cover at a time; only one that was loaded again can ask for
        // more.
        let running = self
            .imports
            .cover
            .begin()
            .ok_or(CommandError::ImportRunning)?;
        let chosen = choose_playlist_cover(playlist, picture, &ingest, &library, &running.cancel)
            .map_err(|error| view::cover_error(&error, picture));
        if chosen == Err(CommandError::ImportUnavailable) {
            self.imports.drop_tools();
        }
        Ok(view::playlist_card(&chosen?))
    }

    /// Takes the cover the user chose away.
    pub fn remove_cover(&self, playlist: &str) -> Result<PlaylistCard, CommandError> {
        let playlist = self
            .library()?
            .set_playlist_cover(playlist_id(playlist)?, None)
            .map_err(|error| view::playlist_error(&error))?;
        Ok(view::playlist_card(&playlist))
    }
}

/// Reads `/<hash>` and `/<hash>-small`. Nothing else names a file, so no path of the interface
/// ever reaches the file system.
fn requested(path: &str) -> Option<(ContentHash, CoverSize)> {
    let name = path.strip_prefix('/')?;
    let (hash, size) = match name.strip_suffix("-small") {
        Some(hash) => (hash, CoverSize::Small),
        None => (name, CoverSize::Full),
    };
    Some((hash.parse().ok()?, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_name_of_a_cover_is_a_valid_address() {
        let hash = ContentHash::from_bytes([0xab; 32]);
        let name = hash.to_hex();
        assert_eq!(
            requested(&format!("/{name}")),
            Some((hash, CoverSize::Full))
        );
        assert_eq!(
            requested(&format!("/{name}-small")),
            Some((hash, CoverSize::Small))
        );
        for bad in [
            String::new(),
            "/".into(),
            name.clone(),
            format!("//{name}"),
            format!("/{name}/"),
            format!("/{name}.jpg"),
            format!("/{name}-small-small"),
            format!("/{}", name.to_uppercase()),
            format!("/{}", &name[1..]),
            format!("/{name}0"),
            format!("/../covers/{name}"),
            format!("/%2e%2e%2fcovers%2f{name}"),
            "/..%5c..%5clibrary.db".into(),
            "/C:/Windows/win.ini".into(),
            format!("/{}", "a".repeat(100_000)),
        ] {
            let shown: String = bad.chars().take(90).collect();
            assert_eq!(requested(&bad), None, "{shown}");
        }
    }

    #[test]
    fn a_cover_is_read_by_its_address() {
        let dir = tempfile::tempdir().unwrap();
        let library = spotless_storage::Library::create(dir.path().join("library")).unwrap();
        let cover = ContentHash::from_bytes([7; 32]);
        let images = [1, 2].map(|content| [0xFF, 0xD8, 0xFF, content, 0xFF, 0xD9]);
        let [full, small] = ["full", "small"].map(|name| dir.path().join(name));
        std::fs::write(&full, images[0]).unwrap();
        std::fs::write(&small, images[1]).unwrap();
        library.add_cover(&cover, &full, &small).unwrap();
        let address = |suffix: &str| format!("/{}{suffix}", cover.to_hex());

        let app = App::without_player();
        assert_eq!(app.cover(&address("")), None, "no library is open");
        app.bind(library).unwrap();
        assert_eq!(app.cover(&address("")), Some(images[0].to_vec()));
        assert_eq!(app.cover(&address("-small")), Some(images[1].to_vec()));
        assert_eq!(app.cover(&address(".jpg")), None);
        let missing = ContentHash::from_bytes([8; 32]).to_hex();
        assert_eq!(app.cover(&format!("/{missing}")), None);
        let damaged = app.library().unwrap();
        let damaged = damaged.cover_file(&cover, CoverSize::Small).unwrap();
        std::fs::write(damaged, "").unwrap();
        assert_eq!(app.cover(&address("-small")), None);
    }
}

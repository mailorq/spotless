// SPDX-License-Identifier: GPL-3.0-or-later
//! What a track source writes is found by the same scan as a folder of the user.
use std::fs;
use std::path::Path;

use spotless_core::{Cancel, SourceError, SourceItem, TrackSource};
use spotless_import::{ScanLimits, scan};

/// A source holding one WAV header, enough for the scan to recognize the file type.
struct OneFile;

impl TrackSource for OneFile {
    fn list(&self, reference: &str, _: &Cancel) -> Result<Vec<SourceItem>, SourceError> {
        if reference != "demo" {
            return Err(SourceError::NotFound);
        }
        Ok(vec![SourceItem {
            id: "1".to_owned(),
            title: "Demo Song".to_owned(),
            duration: None,
        }])
    }

    fn fetch(
        &self,
        item: &SourceItem,
        dir: &Path,
        max_bytes: u64,
        _: &Cancel,
    ) -> Result<(), SourceError> {
        let mut wav = b"RIFF\x24\0\0\0WAVEfmt ".to_vec();
        wav.resize(44, 0);
        if wav.len() as u64 > max_bytes {
            return Err(SourceError::TooLarge);
        }
        fs::write(dir.join(format!("{}.wav", item.title)), wav)
            .map_err(|_| SourceError::Unavailable)
    }
}

#[test]
fn a_fetched_file_is_a_candidate_of_the_ordinary_scan() {
    let source: &dyn TrackSource = &OneFile;
    let cancel = Cancel::new();
    assert_eq!(source.list("other", &cancel), Err(SourceError::NotFound));
    let items = source.list("demo", &cancel).unwrap();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        source.fetch(&items[0], dir.path(), 10, &cancel),
        Err(SourceError::TooLarge)
    );
    source
        .fetch(&items[0], dir.path(), 1 << 20, &cancel)
        .unwrap();
    let found = scan(dir.path(), None, &ScanLimits::default(), &cancel).unwrap();
    let names: Vec<_> = found
        .candidates
        .iter()
        .map(|candidate| candidate.relative.as_path())
        .collect();
    assert_eq!(names, [Path::new("Demo Song.wav")]);
}

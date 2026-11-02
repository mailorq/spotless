// SPDX-License-Identifier: GPL-3.0-or-later
//! Imports at the size the stage accepts. They take minutes, so they run on request:
//! `cargo test --release -p spotless-import --test acceptance -- --ignored --nocapture`.
mod common;

use std::fs;
use std::path::Path;
use std::time::Instant;

use common::setup;
use spotless_sidecar::Cancel;

/// A WAV file of 0.6 s, 8 kHz mono 16-bit, whose first sample is `seed`, so no two seeds
/// give the same audio.
fn wav(seed: u32) -> Vec<u8> {
    let samples = 4_800u32;
    let data = samples * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(8_000u32.to_le_bytes());
    wav.extend(16_000u32.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data.to_le_bytes());
    wav.extend(u16::try_from(seed).unwrap().to_le_bytes());
    for index in 1..samples {
        let value = (index.wrapping_mul(seed + 7) % 4_000) as i16 - 2_000;
        wav.extend(value.to_le_bytes());
    }
    wav
}

fn write(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
#[ignore = "imports 10000 files"]
fn ten_thousand_files_are_imported_with_a_report() {
    let Some(setup) = setup() else { return };
    for seed in 0..10_000u32 {
        write(
            &setup.music,
            &format!("{:03}/{seed:05}.wav", seed / 100),
            &wav(seed),
        );
    }
    let started = Instant::now();
    let scan = setup.scan();
    let scanned = started.elapsed();
    assert_eq!(scan.candidates.len(), 10_000);
    let report = setup.run(&scan, &Cancel::new());
    let imported = started.elapsed() - scanned;
    eprintln!(
        "scan {scanned:?}, import {imported:?}, {:?}",
        report.progress
    );
    assert_eq!(report.stopped, None);
    assert_eq!(report.progress.imported, 10_000, "{report:?}");
    assert!(setup.quarantine_is_empty());
}

#[test]
#[ignore = "imports 1000 files"]
fn a_thousand_files_with_broken_tags_do_not_stop_the_import() {
    let Some(setup) = setup() else { return };
    let source = setup.tone(
        "source.mp3",
        &["-c:a", "libmp3lame", "-metadata", "title=Original"],
    );
    let bytes = fs::read(&source).unwrap();
    fs::remove_file(&source).unwrap();
    let tag_len = 10
        + bytes[6..10]
            .iter()
            .fold(0usize, |size, byte| (size << 7) | usize::from(*byte));
    for n in 0..1_000u32 {
        let mut broken = bytes.clone();
        for (index, byte) in broken[10..tag_len].iter_mut().enumerate() {
            *byte = (index as u32).wrapping_mul(n + 3).wrapping_add(n) as u8;
        }
        // Frame sizes that claim more than the tag holds, and a broken tag size.
        if n % 3 == 0 {
            broken[14..18].copy_from_slice(&[0x7F; 4]);
        }
        if n % 5 == 0 {
            broken[6..10].copy_from_slice(&[0x7F; 4]);
        }
        write(&setup.music, &format!("{n:04}.mp3"), &broken);
    }
    let started = Instant::now();
    let report = setup.run(&setup.scan(), &Cancel::new());
    eprintln!("import {:?}, {:?}", started.elapsed(), report.progress);
    assert_eq!(report.stopped, None);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(report.progress.done, report.progress.total);
    assert!(setup.quarantine_is_empty());
}

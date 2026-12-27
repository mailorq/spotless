// SPDX-License-Identifier: GPL-3.0-or-later
//! The builds of ffmpeg and ffprobe the application downloads, one per target (docs/decisions/ffmpeg-on-request.md).

/// A file of a pinned build.
#[derive(Clone, Copy, Debug)]
pub struct PinnedFile {
    /// Its path inside the archive.
    pub archived: &'static str,
    /// Its name in the tool folder.
    pub name: &'static str,
    pub bytes: u64,
    /// Lowercase hex BLAKE3.
    pub blake3: &'static str,
}

/// An archive and the files taken from it. Nothing else of the archive is unpacked.
#[derive(Clone, Copy, Debug)]
pub struct Build {
    pub target: &'static str,
    /// Where the build comes from and under which license, as told to the user.
    pub source: &'static str,
    pub license: &'static str,
    pub url: &'static str,
    pub archive_bytes: u64,
    /// Lowercase hex BLAKE3 of the archive.
    pub archive_blake3: &'static str,
    pub files: &'static [PinnedFile],
}

/// The build for `target`; targets without one cannot import.
pub fn build_for(target: &str) -> Option<&'static Build> {
    BUILDS.iter().find(|build| build.target == target)
}

pub const BUILDS: &[Build] = &[Build {
    target: "x86_64-pc-windows-msvc",
    source: "github.com/FFmpeg-Builds/FFmpeg-Builds",
    license: "LGPL-3.0-or-later",
    url: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip",
    archive_bytes: 82_792_900,
    archive_blake3: "39a6ea31051055a05fd3172dea03649a8c0a150df5b80cd4e3e79a782ebe242d",
    files: WIN64,
}];

macro_rules! pinned {
    ($folder:literal, $name:literal, $bytes:literal, $blake3:literal) => {
        PinnedFile {
            archived: concat!(
                "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1/",
                $folder,
                $name
            ),
            name: $name,
            bytes: $bytes,
            blake3: $blake3,
        }
    };
}

const WIN64: &[PinnedFile] = &[
    pinned!(
        "bin/",
        "ffmpeg.exe",
        575_488,
        "47f5edf9890922157c00adf7dc8be3bb7a65993a6943a64c869dc5fc46bec9eb"
    ),
    pinned!(
        "bin/",
        "ffprobe.exe",
        279_040,
        "61138e790805e33c2bce6ee2559489a095fac7762f0ca6a710ba23b26d9ba4dc"
    ),
    pinned!(
        "bin/",
        "avcodec-63.dll",
        94_888_960,
        "32e2673f4687aeb1e847bab76413277d6ec0b3c880225a6613865dce3eb5337c"
    ),
    pinned!(
        "bin/",
        "avdevice-63.dll",
        4_950_528,
        "9c13465c6eadf53c23b32f7ff76744aa25c803458dd7a0138b7092431c8e64bb"
    ),
    pinned!(
        "bin/",
        "avfilter-12.dll",
        32_261_120,
        "eebee9da269855002ca134249299de8373b2becb81e30bca235855c296fab468"
    ),
    pinned!(
        "bin/",
        "avformat-63.dll",
        22_988_288,
        "5ec5508691bbeaf81b95bb3deeb9a9dae98a7dded2417dbb98ec8faff2b192f9"
    ),
    pinned!(
        "bin/",
        "avutil-61.dll",
        3_055_104,
        "028b9e7d964bffd13f3f48dacb682f1319b899ea16e61e9eb6a1b6bbd0546d0e"
    ),
    pinned!(
        "bin/",
        "swresample-7.dll",
        754_688,
        "323212649f512f2d9964b5812bac1c77ec9d78f801f2650bba71169045c5bfb2"
    ),
    pinned!(
        "bin/",
        "swscale-10.dll",
        2_422_784,
        "c0b0714c8d303daabf478c1fb320858f2d855ae5f4341cded781cafabba1901b"
    ),
    pinned!(
        "",
        "LICENSE.txt",
        7_651,
        "23dacf46965bca95ef0cff7c8c096fce955fbb447c9c16eccb7f9d00b038b4c5"
    ),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_build_holds_both_tools_once_and_full_hashes() {
        for build in BUILDS {
            let suffix = if build.target.contains("windows") {
                ".exe"
            } else {
                ""
            };
            let names: HashSet<&str> = build.files.iter().map(|file| file.name).collect();
            assert_eq!(names.len(), build.files.len(), "{}", build.target);
            for tool in ["ffmpeg", "ffprobe"] {
                assert!(names.contains(format!("{tool}{suffix}").as_str()));
            }
            let hashes = build.files.iter().map(|file| file.blake3);
            for hash in hashes.chain([build.archive_blake3]) {
                assert_eq!(hash.len(), 64, "{hash}");
                assert!(
                    hash.bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
                );
            }
        }
    }
}

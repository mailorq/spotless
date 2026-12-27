// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers made from the pictures of audio files and from picture files (docs/decisions/covers.md).
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use spotless_sidecar::{Cancel, RunLimits, run};

use crate::error::{IngestError, Rejection, io_error};
use crate::pipeline::{Ingest, MAX_PROCESS_ERRORS};
use crate::probe::{MAX_ALLOC, file_url, run_error};
use crate::quarantine::JobDir;

const DECODERS: &str = "png,mjpeg,webp";
/// The sides of the two squares.
const FULL_SIDE: u32 = 640;
const SMALL_SIDE: u32 = 128;
/// Before ffmpeg compares a picture with `-max_pixels` it rounds the width up to a multiple of 64.
/// That adds at most this much to the pixels of a picture as high as a JPEG can be.
const ROUNDED_PIXELS: u64 = 64 * 65_535;
/// More than both files take on the disk.
const MAX_COVER_BYTES: u64 = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PictureFormat {
    Png,
    Jpeg,
    WebP,
}

impl PictureFormat {
    fn detect(head: &[u8]) -> Option<Self> {
        if head.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if head.starts_with(b"\xFF\xD8\xFF") {
            Some(Self::Jpeg)
        } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
            Some(Self::WebP)
        } else {
            None
        }
    }

    const fn demuxer(self) -> &'static str {
        match self {
            Self::Png => "png_pipe",
            Self::Jpeg => "jpeg_pipe",
            Self::WebP => "webp_pipe",
        }
    }
}

/// A copy of a picture file in the quarantine. Dropping it removes the copy.
#[derive(Debug)]
pub struct Picture {
    _job: JobDir,
    path: PathBuf,
}

impl Picture {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The two files of a cover in the quarantine. Dropping it removes them.
#[derive(Debug)]
pub struct Cover {
    _job: JobDir,
    full: PathBuf,
    small: PathBuf,
}

impl Cover {
    pub fn full(&self) -> &Path {
        &self.full
    }

    pub fn small(&self) -> &Path {
        &self.small
    }
}

impl Ingest {
    /// Copies a picture file into the quarantine. Only its size and first bytes are checked;
    /// whether it can be read shows when a cover is made from it.
    pub fn picture(&self, source: &Path, cancel: &Cancel) -> Result<Picture, IngestError> {
        let job = self.job()?;
        let path = job.path().join("picture");
        self.copy_in(source, &path, self.limits.max_picture_bytes, cancel)?;
        picture_format(&path)?;
        Ok(Picture { _job: job, path })
    }

    /// Makes a cover from the picture at `picture`, which must be in the quarantine: a square
    /// from its middle in two sizes, as JPEG without metadata. A smaller picture keeps its
    /// size. The same picture always gives the same bytes.
    pub fn cover(&self, picture: &Path, cancel: &Cancel) -> Result<Cover, IngestError> {
        let format = picture_format(picture)?;
        let _permit = self.permits.acquire(cancel)?;
        let job = self.job()?;
        let space = fs4::available_space(job.path()).map_err(io_error(job.path()))?;
        if space < MAX_COVER_BYTES {
            return Err(IngestError::NoSpace);
        }
        let full = job.path().join("full.jpg");
        let small = job.path().join("small.jpg");
        let args = cover_args(
            picture,
            format,
            self.limits.max_cover_pixels,
            [&full, &small],
        );
        let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
        let limits = RunLimits {
            timeout: self.limits.min_process_timeout,
            max_stdout: MAX_PROCESS_ERRORS,
            max_stderr: MAX_PROCESS_ERRORS,
        };
        let result =
            run(&self.tools.ffmpeg, &args, job.path(), &limits, cancel).map_err(run_error)?;
        let written = [&full, &small]
            .iter()
            .all(|path| fs::symlink_metadata(path).is_ok_and(|file| file.is_file()));
        if !result.status.success() || !written {
            if fs4::available_space(job.path()).is_ok_and(|space| space < MAX_COVER_BYTES) {
                return Err(IngestError::NoSpace);
            }
            return Err(Rejection::Unreadable.into());
        }
        Ok(Cover {
            _job: job,
            full,
            small,
        })
    }
}

fn picture_format(path: &Path) -> Result<PictureFormat, IngestError> {
    let mut head = Vec::new();
    File::open(path)
        .and_then(|file| file.take(12).read_to_end(&mut head))
        .map_err(io_error(path))?;
    PictureFormat::detect(&head).ok_or_else(|| Rejection::UnknownFormat.into())
}

fn cover_args(
    picture: &Path,
    format: PictureFormat,
    max_pixels: u64,
    [full, small]: [&Path; 2],
) -> Vec<OsString> {
    let demuxer = format.demuxer();
    let max_rounded = (max_pixels + ROUNDED_PIXELS).to_string();
    let mut args: Vec<OsString> = [
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-n",
        "-max_alloc",
        MAX_ALLOC,
        "-max_pixels",
        &max_rounded,
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        demuxer,
        "-codec_whitelist",
        DECODERS,
        "-f",
        demuxer,
        "-i",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    args.push(file_url(picture));
    // The square is cut before the scaling, which cannot give a very long picture a side of
    // zero that way; a picture above the limit gets a square of zero, which is refused. The
    // copy filled with white lies under the picture where it is transparent.
    let graph = format!(
        "[0:v:0]crop=w='min(iw,ih)*lte(iw*ih,{max_pixels})':h='min(iw,ih)',\
         scale=w='min({FULL_SIDE},iw)':h=-1:flags=lanczos,format=rgba,split[top][below];\
         [below]drawbox=t=fill:c=white:replace=1[white];\
         [white][top]overlay=format=gbrp,split[full][large];\
         [large]scale=w='min({SMALL_SIDE},iw)':h=-1:flags=lanczos[small]"
    );
    args.extend(["-filter_complex".into(), graph.into()]);
    for (label, path) in [("[full]", full), ("[small]", small)] {
        args.extend(
            [
                "-map",
                label,
                "-frames:v",
                "1",
                "-map_metadata",
                "-1",
                "-fflags",
                "+bitexact",
                "-c:v",
                "mjpeg",
                "-q:v",
                "3",
                "-pix_fmt",
                "yuvj420p",
                "-f",
                "image2",
                "-update",
                "1",
            ]
            .map(OsString::from),
        );
        args.push(file_url(path));
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        let cases: [(&[u8], Option<PictureFormat>); 9] = [
            (b"\x89PNG\r\n\x1a\n\0\0\0\r", Some(PictureFormat::Png)),
            (b"\xFF\xD8\xFF\xE0", Some(PictureFormat::Jpeg)),
            (b"RIFF\x10\0\0\0WEBPVP8 ", Some(PictureFormat::WebP)),
            (b"RIFF\x10\0\0\0WAVEfmt ", None),
            (b"RIFF\x10\0\0\0WEB", None),
            (b"GIF89a", None),
            (b"<svg xmlns=", None),
            (b"#EXTM3U\nfile", None),
            (b"", None),
        ];
        for (head, expected) in cases {
            assert_eq!(PictureFormat::detect(head), expected, "{head:?}");
        }
    }
}

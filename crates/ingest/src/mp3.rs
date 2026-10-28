// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;

use spotless_sidecar::Cancel;

use crate::detect::{Frame, frame, id3_len};

/// Bytes kept ahead of the current position; more than a frame and the header after it.
const AHEAD: usize = 8192;
const CHUNK: usize = 1 << 16;
/// Positions examined between two looks at the cancellation flag.
const CANCEL_STEP: u32 = 1 << 16;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Frames {
    /// Only the frames of the stream remain; this many bytes were dropped.
    Kept(u64),
    /// Consecutive frames of another sample rate or channel count follow: a second stream,
    /// which the player cannot go on into. The file is left as it was.
    Mixed,
}

/// Rewrites the MP3 file at `path` with its leading ID3 tag and the complete MPEG frames of
/// its stream only. ffmpeg's `-c copy` keeps bytes that are not frames: data between frames
/// goes into the next packet and data after the last frame becomes a packet of its own. Such
/// bytes are dropped wherever they are; a frame is taken up again only where two consistent
/// frames follow each other, so data that merely looks like a frame header is not kept.
/// The file is left untouched when nothing was dropped.
pub(crate) fn keep_frames_only(path: &Path, cancel: &Cancel) -> io::Result<Frames> {
    let mut reader = Reader {
        file: File::open(path)?,
        buffer: Vec::with_capacity(CHUNK + AHEAD),
        start: 0,
        eof: false,
    };
    let temp = path.with_extension("frames");
    let mut writer = BufWriter::new(
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?,
    );
    let result = rewrite(&mut reader, &mut writer, cancel).and_then(|dropped| {
        writer.flush()?;
        writer.get_ref().sync_all()?;
        Ok(dropped)
    });
    drop(writer);
    match result {
        Ok(frames @ (Frames::Kept(0) | Frames::Mixed)) => {
            fs::remove_file(&temp)?;
            Ok(frames)
        }
        Ok(frames) => {
            drop(reader);
            fs::rename(&temp, path)?;
            Ok(frames)
        }
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

struct Reader {
    file: File,
    buffer: Vec<u8>,
    start: usize,
    eof: bool,
}

impl Reader {
    /// The unread bytes, at least `AHEAD` of them unless the file ends sooner.
    fn ahead(&mut self) -> io::Result<&[u8]> {
        while !self.eof && self.buffer.len() - self.start < AHEAD {
            if self.start > CHUNK {
                self.buffer.drain(..self.start);
                self.start = 0;
            }
            let old = self.buffer.len();
            self.buffer.resize(old + CHUNK, 0);
            let read = loop {
                match self.file.read(&mut self.buffer[old..]) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    other => break other,
                }
            };
            let read = read.inspect_err(|_| self.buffer.truncate(old))?;
            self.buffer.truncate(old + read);
            self.eof = read == 0;
        }
        Ok(&self.buffer[self.start..])
    }

    fn advance(&mut self, count: usize) {
        self.start += count;
    }
}

fn rewrite(reader: &mut Reader, writer: &mut impl Write, cancel: &Cancel) -> io::Result<Frames> {
    let mut tag = id3_len(reader.ahead()?).unwrap_or(0);
    while tag > 0 {
        let ahead = reader.ahead()?;
        if ahead.is_empty() {
            break;
        }
        let take = ahead.len().min(usize::try_from(tag).unwrap_or(usize::MAX));
        writer.write_all(&ahead[..take])?;
        reader.advance(take);
        tag -= take as u64;
    }

    let mut stream: Option<Frame> = None;
    let mut in_sync = false;
    let mut dropped = 0u64;
    let mut steps = 0u32;
    loop {
        steps = steps.wrapping_add(1);
        if steps.is_multiple_of(CANCEL_STEP) && cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let ahead = reader.ahead()?;
        if ahead.is_empty() {
            return Ok(Frames::Kept(dropped));
        }
        let found = frame(ahead).filter(|found| found.len <= ahead.len());
        let followed = |found: &Frame| {
            frame(&ahead[found.len..]).is_some_and(|next| same_stream(found, &next))
        };
        // Unless the file has ended, at least `AHEAD` bytes are available, so a frame that
        // reaches the end of them ends the file.
        let keep = found.filter(|found| {
            stream.is_none_or(|first| same_stream(&first, found))
                && (in_sync || found.len == ahead.len() || followed(found))
        });
        match keep {
            Some(found) => {
                writer.write_all(&ahead[..found.len])?;
                reader.advance(found.len);
                stream.get_or_insert(found);
                in_sync = true;
            }
            None => {
                if let (Some(first), Some(found)) = (stream, found)
                    && !same_stream(&first, &found)
                    && followed(&found)
                {
                    return Ok(Frames::Mixed);
                }
                reader.advance(1);
                dropped += 1;
                in_sync = false;
            }
        }
    }
}

/// The player stops at a change of sample rate or channel count inside a file, so frames
/// that differ in either belong to another stream. Stereo, joint stereo and dual channel
/// frames all carry two channels and may alternate.
fn same_stream(first: &Frame, other: &Frame) -> bool {
    first.mpeg1 == other.mpeg1 && first.sample_rate == other.sample_rate && first.mono == other.mono
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MPEG-1 layer III, 128 kbit/s, 44.1 kHz, stereo, no padding: 417 bytes per frame.
    const HEADER: [u8; 4] = [0xFF, 0xFB, 0x90, 0x00];
    /// The same at 48 kHz: 384 bytes per frame.
    const OTHER_RATE: [u8; 4] = [0xFF, 0xFB, 0x94, 0x00];
    /// The same in mono, and in joint stereo.
    const MONO: [u8; 4] = [0xFF, 0xFB, 0x90, 0xC0];
    const JOINT_STEREO: [u8; 4] = [0xFF, 0xFB, 0x90, 0x40];

    fn frame_bytes(header: [u8; 4], len: usize, fill: u8) -> Vec<u8> {
        let mut bytes = vec![fill; len];
        bytes[..4].copy_from_slice(&header);
        bytes
    }

    fn frames(count: usize) -> Vec<u8> {
        (0..count)
            .flat_map(|index| frame_bytes(HEADER, 417, u8::try_from(index % 200).unwrap()))
            .collect()
    }

    fn rewritten(bytes: &[u8]) -> (Vec<u8>, Frames) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.mp3");
        fs::write(&path, bytes).unwrap();
        let frames = keep_frames_only(&path, &Cancel::new()).unwrap();
        assert!(!dir.path().join("output.frames").exists());
        (fs::read(&path).unwrap(), frames)
    }

    fn clean(bytes: &[u8]) -> (Vec<u8>, u64) {
        match rewritten(bytes) {
            (kept, Frames::Kept(dropped)) => (kept, dropped),
            (_, Frames::Mixed) => panic!("taken for two streams"),
        }
    }

    #[test]
    fn a_clean_stream_is_left_as_it_is() {
        let mut bytes = b"ID3\x04\x00\x00\x00\x00\x00\x0a".to_vec();
        bytes.extend([0u8; 10]);
        bytes.extend(frames(5));
        assert_eq!(clean(&bytes), (bytes.clone(), 0));
    }

    #[test]
    fn data_between_frames_and_after_the_last_one_is_dropped() {
        let audio = frames(6);
        let mut bytes = audio[..417 * 3].to_vec();
        bytes.extend(b"<html>between</html>");
        bytes.extend(&audio[417 * 3..]);
        bytes.extend(b"<html>after</html>");
        let (kept, dropped) = clean(&bytes);
        assert_eq!(kept, audio);
        assert_eq!(dropped, 20 + 18);
    }

    #[test]
    fn a_frame_with_a_destroyed_header_is_the_only_loss() {
        let mut bytes = frames(8);
        bytes[417 * 4..417 * 4 + 4].fill(0);
        let (kept, dropped) = clean(&bytes);
        assert_eq!(dropped, 417);
        let mut expected = frames(8);
        expected.drain(417 * 4..417 * 5);
        assert_eq!(kept, expected);
    }

    #[test]
    fn a_lone_header_in_foreign_data_is_not_taken_for_a_frame() {
        let audio = frames(4);
        let mut bytes = audio[..417 * 2].to_vec();
        let mut junk = vec![0x55u8; 2000];
        junk[100..104].copy_from_slice(&HEADER);
        bytes.extend(&junk);
        bytes.extend(&audio[417 * 2..]);
        let (kept, dropped) = clean(&bytes);
        assert_eq!(kept, audio);
        assert_eq!(dropped, 2000);
    }

    #[test]
    fn a_lone_frame_of_another_format_and_a_cut_last_frame_are_dropped() {
        let mut bytes = frames(3);
        bytes.extend(frame_bytes(OTHER_RATE, 384, 7));
        bytes.extend(frame_bytes(MONO, 417, 8));
        bytes.extend(frame_bytes(JOINT_STEREO, 417, 9));
        bytes.extend(frames(2));
        bytes.extend(&frames(1)[..200]);
        let (kept, dropped) = clean(&bytes);
        let mut expected = frames(3);
        expected.extend(frame_bytes(JOINT_STEREO, 417, 9));
        expected.extend(frames(2));
        assert!(kept == expected, "kept {} bytes", kept.len());
        assert_eq!(dropped, 384 + 417 + 200);
    }

    #[test]
    fn consecutive_frames_of_another_rate_or_channel_count_are_a_second_stream() {
        for other in [frame_bytes(OTHER_RATE, 384, 7), frame_bytes(MONO, 417, 7)] {
            let mut bytes = frames(3);
            bytes.extend(b"junk");
            bytes.extend(&other);
            bytes.extend(&other);
            bytes.extend(frames(2));
            assert_eq!(rewritten(&bytes), (bytes, Frames::Mixed));
        }
    }

    #[test]
    fn streams_longer_than_the_buffer_are_kept_whole() {
        let audio = frames(2000);
        let mut bytes = audio.clone();
        bytes.extend(b"tail");
        let (kept, dropped) = clean(&bytes);
        assert_eq!(kept, audio);
        assert_eq!(dropped, 4);
    }

    #[test]
    fn a_cancelled_rewrite_leaves_the_file_and_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.mp3");
        let mut bytes = vec![0x55u8; 200_000];
        bytes.extend(frames(3));
        fs::write(&path, &bytes).unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        let error = keep_frames_only(&path, &cancel).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(!dir.path().join("output.frames").exists());
    }
}

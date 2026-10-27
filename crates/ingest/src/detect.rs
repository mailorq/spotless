// SPDX-License-Identifier: GPL-3.0-or-later
use std::io::{self, Read, Seek, SeekFrom};

/// Containers recognized by their first bytes. Anything else is refused before an external
/// tool reads it; the file name and a declared MIME type are never consulted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceFormat {
    Mp3,
    Flac,
    Ogg,
    Wav,
    Mp4,
    Matroska,
}

impl SourceFormat {
    /// The ffmpeg demuxer forced for this container, so ffmpeg never chooses one by probing
    /// the content.
    pub const fn demuxer(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
            Self::Ogg => "ogg",
            Self::Wav => "wav",
            Self::Mp4 => "mov",
            Self::Matroska => "matroska",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detected {
    pub format: SourceFormat,
    /// The container records the exact length of the stream (an MP3 Xing, Info or VBRI frame,
    /// a FLAC sample count, the WAV and MP4 headers), so a shorter stream is a cut file.
    pub exact_length: bool,
    /// The file size the header states (the RIFF size of a WAV file); a smaller file was
    /// cut. ffprobe measures a WAV file by its actual size and cannot tell.
    pub expected_len: Option<u64>,
}

/// Bytes read at the start of a file and again after an ID3 tag.
const HEAD: usize = 16 * 1024;
/// How much zero padding may precede the first MPEG frame.
const MPEG_SEARCH: usize = 4096;
/// MPEG frames in a row that must parse before a file counts as MP3.
const MPEG_FRAMES: usize = 3;
const EBML: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];

/// Recognizes the container of a file from its first bytes (and those after an ID3 tag).
pub fn detect(file: &mut (impl Read + Seek)) -> io::Result<Option<Detected>> {
    let head = read_at(file, 0, HEAD)?;
    let detected = |format, exact_length| {
        Some(Detected {
            format,
            exact_length,
            expected_len: None,
        })
    };
    if head.starts_with(b"fLaC") {
        return Ok(Some(flac(&head)));
    }
    if head.starts_with(b"OggS") {
        return Ok(detected(SourceFormat::Ogg, false));
    }
    if head.len() >= 12
        && (head.starts_with(b"RIFF") || head.starts_with(b"RF64"))
        && &head[8..12] == b"WAVE"
    {
        // A size of zero or of all ones is what streaming writers leave when they cannot seek
        // back; RF64 keeps the real size elsewhere.
        let riff_size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        let expected_len = (head.starts_with(b"RIFF") && riff_size != 0 && riff_size != u32::MAX)
            .then(|| u64::from(riff_size) + 8);
        return Ok(Some(Detected {
            format: SourceFormat::Wav,
            exact_length: true,
            expected_len,
        }));
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return Ok(detected(SourceFormat::Mp4, true));
    }
    if head.starts_with(&EBML) {
        return Ok(detected(SourceFormat::Matroska, false));
    }
    if let Some(tag_len) = id3_len(&head) {
        let rest = read_at(file, tag_len, HEAD)?;
        if rest.starts_with(b"fLaC") {
            return Ok(Some(flac(&rest)));
        }
        return Ok(mpeg(&rest));
    }
    Ok(mpeg(&head))
}

fn read_at(file: &mut (impl Read + Seek), offset: u64, len: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = Vec::with_capacity(len);
    file.take(len as u64).read_to_end(&mut buffer)?;
    Ok(buffer)
}

/// The length of an ID3v2 tag at the start of `head`, header and footer included.
fn id3_len(head: &[u8]) -> Option<u64> {
    let header = head.get(..10)?;
    if &header[..3] != b"ID3" || !(2..=4).contains(&header[3]) || header[4] == 0xFF {
        return None;
    }
    let mut size = 0u64;
    for byte in &header[6..10] {
        if byte & 0x80 != 0 {
            return None;
        }
        size = (size << 7) | u64::from(*byte);
    }
    let footer = if header[5] & 0x10 != 0 { 10 } else { 0 };
    Some(10 + size + footer)
}

/// A FLAC stream whose STREAMINFO records the number of samples has an exact length; zero
/// means the encoder did not know it.
fn flac(head: &[u8]) -> Detected {
    let samples = head.get(8..26).map_or(0, |info| {
        (u64::from(info[13] & 0x0F) << 32)
            | u64::from(u32::from_be_bytes([info[14], info[15], info[16], info[17]]))
    });
    Detected {
        format: SourceFormat::Flac,
        exact_length: samples > 0,
        expected_len: None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    mpeg1: bool,
    sample_rate: u32,
    len: usize,
    mono: bool,
}

const MPEG1_KBPS: [u32; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
const MPEG2_KBPS: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
const SAMPLE_RATES: [u32; 3] = [44_100, 48_000, 32_000];

/// Parses an MPEG audio layer III frame header. Free-format and reserved values are refused.
fn frame(bytes: &[u8]) -> Option<Frame> {
    let &[b0, b1, b2, b3] = bytes.get(..4)? else {
        return None;
    };
    if b0 != 0xFF || b1 & 0xE0 != 0xE0 {
        return None;
    }
    let version = (b1 >> 3) & 0b11;
    let layer = (b1 >> 1) & 0b11;
    let bitrate_index = usize::from(b2 >> 4);
    let rate_index = usize::from((b2 >> 2) & 0b11);
    if version == 1 || layer != 1 || bitrate_index == 0 || bitrate_index == 15 || rate_index == 3 {
        return None;
    }
    let mpeg1 = version == 3;
    let sample_rate = SAMPLE_RATES[rate_index] >> (3 - version).min(2);
    let kbps = if mpeg1 {
        MPEG1_KBPS[bitrate_index]
    } else {
        MPEG2_KBPS[bitrate_index]
    };
    let slots = if mpeg1 { 144_000 } else { 72_000 };
    let len = usize::try_from(slots * kbps / sample_rate).ok()? + usize::from((b2 >> 1) & 1);
    Some(Frame {
        mpeg1,
        sample_rate,
        len,
        mono: b3 >> 6 == 0b11,
    })
}

/// An MP3 stream: several consistent frames in a row at the start of `bytes`. Only zero
/// padding, as encoders leave after an ID3 tag, may come first; any other leading data (an
/// HTML page, an archive) makes the file unknown even if MP3 frames follow.
fn mpeg(bytes: &[u8]) -> Option<Detected> {
    let start = bytes.iter().take(MPEG_SEARCH).position(|byte| *byte != 0)?;
    if !frames_follow(&bytes[start..]) {
        return None;
    }
    let first = frame(&bytes[start..])?;
    Some(Detected {
        format: SourceFormat::Mp3,
        exact_length: has_length_frame(&bytes[start..], first),
        expected_len: None,
    })
}

/// Where the last complete MPEG frame of an MP3 file ends. ffmpeg copies data that follows
/// the last frame as one more packet, so a remuxed file is cut back to this length. Only
/// the four header bytes of each frame are read.
pub(crate) fn mp3_audio_end(file: &mut (impl Read + Seek)) -> io::Result<u64> {
    let len = file.seek(SeekFrom::End(0))?;
    let mut position = id3_len(&read_at(file, 0, 10)?).unwrap_or(0);
    let mut header = [0u8; 4];
    while position + 4 <= len {
        file.seek(SeekFrom::Start(position))?;
        file.read_exact(&mut header)?;
        match frame(&header) {
            Some(next) if position + next.len as u64 <= len => position += next.len as u64,
            _ => break,
        }
    }
    Ok(position.min(len))
}

fn frames_follow(bytes: &[u8]) -> bool {
    let Some(first) = frame(bytes) else {
        return false;
    };
    let mut offset = 0;
    for _ in 0..MPEG_FRAMES {
        match frame(bytes.get(offset..).unwrap_or_default()) {
            Some(next) if next.mpeg1 == first.mpeg1 && next.sample_rate == first.sample_rate => {
                offset += next.len;
            }
            _ => return false,
        }
    }
    true
}

/// A Xing or Info frame (after the side information) or a VBRI frame (at a fixed offset)
/// records the number of frames.
fn has_length_frame(bytes: &[u8], first: Frame) -> bool {
    let side_info = match (first.mpeg1, first.mono) {
        (true, false) => 32,
        (true, true) | (false, false) => 17,
        (false, true) => 9,
    };
    let at = |offset: usize, tag: &[u8]| bytes.get(offset..offset + tag.len()) == Some(tag);
    at(4 + side_info, b"Xing") || at(4 + side_info, b"Info") || at(36, b"VBRI")
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// MPEG-1 layer III, 128 kbit/s, 44.1 kHz, stereo, no padding: 417 bytes per frame.
    const HEADER: [u8; 4] = [0xFF, 0xFB, 0x90, 0x00];

    fn frames(count: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        for _ in 0..count {
            let mut frame = vec![0u8; 417];
            frame[..4].copy_from_slice(&HEADER);
            bytes.extend(frame);
        }
        bytes
    }

    fn id3(body: usize, footer: bool) -> Vec<u8> {
        let size = u32::try_from(body).unwrap();
        let mut tag = b"ID3\x04\x00".to_vec();
        tag.push(if footer { 0x10 } else { 0 });
        for shift in [21, 14, 7, 0] {
            tag.push(u8::try_from((size >> shift) & 0x7F).unwrap());
        }
        tag.extend(vec![0u8; body]);
        if footer {
            tag.extend(b"3DI\x04\x00\x10\x00\x00\x00\x00");
        }
        tag
    }

    fn detect_bytes(bytes: &[u8]) -> Option<Detected> {
        detect(&mut Cursor::new(bytes)).unwrap()
    }

    fn format_of(bytes: &[u8]) -> Option<SourceFormat> {
        detect_bytes(bytes).map(|detected| detected.format)
    }

    #[test]
    fn mp3_needs_several_consistent_frames() {
        assert_eq!(format_of(&frames(4)), Some(SourceFormat::Mp3));
        assert_eq!(format_of(&frames(2)), None);
        let mut changed = frames(4);
        changed[417 + 2] = 0x94; // the second frame switches to 48 kHz
        assert_eq!(format_of(&changed), None);
        let mut layer2 = frames(4);
        for frame in layer2.chunks_mut(417) {
            frame[1] = 0xFD;
        }
        assert_eq!(format_of(&layer2), None);
    }

    #[test]
    fn mp3_frames_may_follow_an_id3_tag_with_or_without_footer() {
        for footer in [false, true] {
            let mut bytes = id3(40_000, footer);
            bytes.extend(frames(4));
            assert_eq!(format_of(&bytes), Some(SourceFormat::Mp3), "{footer}");
        }
        let mut padded = id3(100, false);
        padded.extend(vec![0u8; 300]);
        padded.extend(frames(4));
        assert_eq!(format_of(&padded), Some(SourceFormat::Mp3));
    }

    #[test]
    fn an_mp3_length_frame_makes_the_length_exact() {
        assert!(!detect_bytes(&frames(4)).unwrap().exact_length);
        for (offset, tag) in [(36, b"Xing"), (36, b"Info"), (36, b"VBRI")] {
            let mut bytes = frames(4);
            bytes[offset..offset + 4].copy_from_slice(tag);
            assert!(detect_bytes(&bytes).unwrap().exact_length, "{tag:?}");
        }
    }

    #[test]
    fn the_mp3_audio_ends_after_the_last_complete_frame() {
        let end = |bytes: &[u8]| mp3_audio_end(&mut Cursor::new(bytes)).unwrap();
        let mut bytes = id3(10, false);
        let tag = bytes.len() as u64;
        bytes.extend(frames(3));
        assert_eq!(end(&bytes), tag + 3 * 417);
        bytes.extend(b"<html>appended</html>");
        assert_eq!(end(&bytes), tag + 3 * 417);
        let mut partial = frames(3);
        partial.extend(&HEADER);
        partial.extend([0u8; 100]);
        assert_eq!(end(&partial), 3 * 417);
        assert_eq!(end(b"junk"), 0);
        assert_eq!(end(&id3(500, false)[..20]), 20);
    }

    #[test]
    fn a_wav_header_states_the_file_length() {
        let header = b"RIFF\x24\x10\x00\x00WAVEfmt ";
        assert_eq!(detect_bytes(header).unwrap().expected_len, Some(0x1024 + 8));
        for unknown in [
            &b"RIFF\x00\x00\x00\x00WAVEfmt "[..],
            b"RIFF\xFF\xFF\xFF\xFFWAVEfmt ",
            b"RF64\xFF\xFF\xFF\xFFWAVEds64",
        ] {
            assert_eq!(detect_bytes(unknown).unwrap().expected_len, None);
        }
    }

    #[test]
    fn content_that_only_looks_like_audio_is_unknown() {
        let mut html_first = b"<!doctype html><html><body>".to_vec();
        html_first.extend(frames(4));
        assert_eq!(format_of(&html_first), None);
        let mut zip = b"PK\x03\x04".to_vec();
        zip.extend(frames(4));
        assert_eq!(format_of(&zip), None);
        assert_eq!(
            format_of(b"#EXTM3U\n#EXTINF:1,\nfile:///etc/passwd\n"),
            None
        );
        assert_eq!(format_of(b"RIFF\x24\x00\x00\x00AVI LIST"), None);
        assert_eq!(format_of(&[0xFF, 0xFB, 0x90, 0x00, 1, 2, 3]), None);
        assert_eq!(format_of(b""), None);
    }

    #[test]
    fn container_signatures_are_recognized() {
        assert_eq!(format_of(b"OggS\x00\x02rest"), Some(SourceFormat::Ogg));
        assert_eq!(
            format_of(b"RIFF\x24\x00\x00\x00WAVEfmt "),
            Some(SourceFormat::Wav)
        );
        assert_eq!(
            format_of(b"RF64\xFF\xFF\xFF\xFFWAVEds64"),
            Some(SourceFormat::Wav)
        );
        assert_eq!(
            format_of(b"\x00\x00\x00\x20ftypM4A \x00\x00\x00\x00"),
            Some(SourceFormat::Mp4)
        );
        assert_eq!(
            format_of(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81]),
            Some(SourceFormat::Matroska)
        );
    }

    fn flac_with_samples(samples: u64) -> Vec<u8> {
        let mut bytes = b"fLaC\x00\x00\x00\x22".to_vec();
        let mut info = [0u8; 34];
        info[13] = u8::try_from((samples >> 32) & 0x0F).unwrap();
        info[14..18].copy_from_slice(&u32::try_from(samples & 0xFFFF_FFFF).unwrap().to_be_bytes());
        bytes.extend(info);
        bytes
    }

    #[test]
    fn flac_is_exact_only_when_it_records_its_sample_count() {
        let known = detect_bytes(&flac_with_samples(44_100 * 60)).unwrap();
        assert_eq!(known.format, SourceFormat::Flac);
        assert!(known.exact_length);
        assert!(!detect_bytes(&flac_with_samples(0)).unwrap().exact_length);
        assert!(
            detect_bytes(&flac_with_samples(1 << 35))
                .unwrap()
                .exact_length
        );
        let mut tagged = id3(64, false);
        tagged.extend(flac_with_samples(1000));
        assert_eq!(format_of(&tagged), Some(SourceFormat::Flac));
    }
}

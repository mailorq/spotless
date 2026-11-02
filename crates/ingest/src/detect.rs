// SPDX-License-Identifier: GPL-3.0-or-later
use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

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
    /// The length ffprobe reports is the one the container records (a FLAC sample count, the
    /// WAV and MP4 headers, the Matroska segment duration), so a shorter stream is a cut or
    /// damaged file. ffprobe reports no length for Matroska without that element; for Ogg it
    /// estimates one from the bit rate when the last page is not found.
    pub exact_length: bool,
    /// Where the stream ends by its own record: the frame count of an MP3 Xing, Info or VBRI
    /// frame, the granule position of the last Ogg page. These are read here because ffmpeg
    /// estimates a length from the bit rate instead once data is appended to the file (more
    /// than a sixteenth of an MP3, more than 64 KiB after the last Ogg page).
    pub recorded_end: Option<Duration>,
    /// The file size the header states (the RIFF size of a WAV file); a smaller file was
    /// cut. ffprobe measures a WAV file by its actual size and cannot tell.
    pub expected_len: Option<u64>,
}

/// Bytes read at the start of a file and again after an ID3 tag.
const HEAD: usize = 16 * 1024;
/// How much zero padding may precede the first MPEG frame of a file without a tag.
const MPEG_SEARCH: usize = 4096;
/// Zero padding after an ID3 tag must be shorter than this; ffmpeg's MP3 demuxer looks for
/// the first frame only that far.
const MAX_PADDING: u64 = 64 * 1024;
/// ID3v2 tags in a row that are skipped.
const MAX_TAGS: usize = 8;
/// MPEG frames in a row that must parse before a file counts as MP3.
const MPEG_FRAMES: usize = 3;
const EBML: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];

/// Recognizes the container of a file from its first bytes (and those after an ID3 tag),
/// and reads where an Ogg stream ends from its last page.
pub fn detect(file: &mut (impl Read + Seek)) -> io::Result<Option<Detected>> {
    detect_with(file, true)
}

/// Only the container: unlike `detect` it never looks at the end of an Ogg file, so finding
/// the audio files of a folder costs the first bytes of each.
pub fn detect_format(file: &mut (impl Read + Seek)) -> io::Result<Option<SourceFormat>> {
    Ok(detect_with(file, false)?.map(|detected| detected.format))
}

fn detect_with(file: &mut (impl Read + Seek), find_end: bool) -> io::Result<Option<Detected>> {
    let head = read_at(file, 0, HEAD)?;
    let detected = |format, exact_length| {
        Some(Detected {
            format,
            exact_length,
            recorded_end: None,
            expected_len: None,
        })
    };
    if head.starts_with(b"fLaC") {
        return Ok(Some(flac(&head)));
    }
    if head.starts_with(b"OggS") {
        return Ok(Some(Detected {
            format: SourceFormat::Ogg,
            exact_length: false,
            recorded_end: if find_end {
                crate::ogg::recorded_end(file, &head)?
            } else {
                None
            },
            expected_len: None,
        }));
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
            recorded_end: None,
            expected_len,
        }));
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return Ok(detected(SourceFormat::Mp4, true));
    }
    if head.starts_with(&EBML) {
        return Ok(detected(SourceFormat::Matroska, true));
    }
    if id3_len(&head).is_some() {
        // A tagger may put a new tag in front of the old one instead of replacing it.
        let mut offset = 0;
        let mut rest = head;
        for _ in 0..MAX_TAGS {
            let Some(tag_len) = id3_len(&rest) else {
                break;
            };
            offset += tag_len;
            rest = read_at(file, offset, HEAD)?;
        }
        if rest.starts_with(b"fLaC") {
            return Ok(Some(flac(&rest)));
        }
        let Some(offset) = skip_zeros(file, offset)? else {
            return Ok(None);
        };
        return Ok(mpeg(&read_at(file, offset, HEAD)?));
    }
    Ok(mpeg(&head))
}

/// The offset of the first byte at or after `offset` that is not zero, if fewer than
/// `MAX_PADDING` zeros come first.
fn skip_zeros(file: &mut (impl Read + Seek), offset: u64) -> io::Result<Option<u64>> {
    let mut at = offset;
    loop {
        let chunk = read_at(file, at, HEAD)?;
        let zeros = chunk.iter().take_while(|byte| **byte == 0).count();
        at += zeros as u64;
        if at - offset >= MAX_PADDING {
            return Ok(None);
        }
        if zeros < chunk.len() || chunk.is_empty() {
            return Ok(Some(at));
        }
    }
}

fn read_at(file: &mut (impl Read + Seek), offset: u64, len: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = Vec::with_capacity(len);
    file.take(len as u64).read_to_end(&mut buffer)?;
    Ok(buffer)
}

/// The length of an ID3v2 tag at the start of `head`, header and footer included.
pub(crate) fn id3_len(head: &[u8]) -> Option<u64> {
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
        recorded_end: None,
        expected_len: None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub(crate) mpeg1: bool,
    pub(crate) sample_rate: u32,
    pub(crate) len: usize,
    pub(crate) mono: bool,
}

const MPEG1_KBPS: [u32; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
const MPEG2_KBPS: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
const SAMPLE_RATES: [u32; 3] = [44_100, 48_000, 32_000];

/// Parses an MPEG audio layer III frame header. Free-format and reserved values are refused.
pub(crate) fn frame(bytes: &[u8]) -> Option<Frame> {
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
        exact_length: false,
        recorded_end: recorded_length(&bytes[start..], first),
        expected_len: None,
    })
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

/// The number of frames a Xing or Info frame (after the side information, when its flags say
/// it is there) or a VBRI frame (at a fixed offset) records, as a length.
fn recorded_length(bytes: &[u8], first: Frame) -> Option<Duration> {
    let side_info = match (first.mpeg1, first.mono) {
        (true, false) => 32,
        (true, true) | (false, false) => 17,
        (false, true) => 9,
    };
    let at = |offset: usize, tag: &[u8]| bytes.get(offset..offset + tag.len()) == Some(tag);
    let word = |offset: usize| {
        let bytes = bytes.get(offset..offset + 4)?;
        Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    let xing = 4 + side_info;
    let frames = if at(xing, b"Xing") || at(xing, b"Info") {
        word(xing + 4)
            .filter(|flags| flags & 1 != 0)
            .and_then(|_| word(xing + 8))
    } else if at(36, b"VBRI") {
        word(50)
    } else {
        None
    }?;
    let samples: u64 = if first.mpeg1 { 1152 } else { 576 };
    (frames > 0).then(|| {
        Duration::from_micros(
            u64::from(frames) * samples * 1_000_000 / u64::from(first.sample_rate),
        )
    })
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

    /// A reader that counts the bytes read through it.
    struct Counting {
        inner: Cursor<Vec<u8>>,
        read: u64,
    }

    impl Read for Counting {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let read = self.inner.read(buffer)?;
            self.read += read as u64;
            Ok(read)
        }
    }

    impl Seek for Counting {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            self.inner.seek(position)
        }
    }

    #[test]
    fn the_format_alone_costs_only_the_first_bytes_of_an_ogg_file() {
        // The first page ffmpeg writes in bit-exact mode for Vorbis at 44.1 kHz.
        let first: Vec<u8> = (0..OGG_VORBIS_FIRST.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&OGG_VORBIS_FIRST[at..at + 2], 16).unwrap())
            .collect();
        let mut file = first;
        file.resize(10 << 20, 0x55);
        let mut counting = Counting {
            inner: Cursor::new(file),
            read: 0,
        };
        assert_eq!(
            detect_format(&mut counting).unwrap(),
            Some(SourceFormat::Ogg)
        );
        assert!(counting.read <= HEAD as u64, "{} bytes", counting.read);
        counting.read = 0;
        detect(&mut counting).unwrap();
        assert!(counting.read > 1 << 20, "{} bytes", counting.read);
    }

    const OGG_VORBIS_FIRST: &str = "4f6767530002000000000000000000000000000000006344b36b011e01766f72626973000000000144ac0000000000008038010000000000b801";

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
    fn tags_in_a_row_and_padding_under_64_kib_may_precede_the_frames() {
        let mut tags = id3(100, false);
        tags.extend(id3(20_000, true));
        tags.extend(frames(4));
        assert_eq!(format_of(&tags), Some(SourceFormat::Mp3));

        for (zeros, expected) in [
            (5_000, Some(SourceFormat::Mp3)),
            (65_535, Some(SourceFormat::Mp3)),
            (65_536, None),
        ] {
            let mut padded = id3(100, false);
            padded.extend(vec![0u8; zeros]);
            padded.extend(frames(4));
            assert_eq!(format_of(&padded), expected, "{zeros}");
        }

        let mut junk = id3(100, false);
        junk.extend(vec![0u8; 5_000]);
        junk.extend(b"<html>");
        junk.extend(frames(4));
        assert_eq!(format_of(&junk), None);
    }

    #[test]
    fn an_mp3_length_frame_records_the_length() {
        assert_eq!(detect_bytes(&frames(4)).unwrap().recorded_end, None);
        // 1000 frames of 1152 samples at 44.1 kHz.
        let length = Some(Duration::from_micros(26_122_448));
        for tag in [b"Xing", b"Info"] {
            let mut bytes = frames(4);
            bytes[36..40].copy_from_slice(tag);
            bytes[40..44].copy_from_slice(&1u32.to_be_bytes());
            bytes[44..48].copy_from_slice(&1000u32.to_be_bytes());
            let detected = detect_bytes(&bytes).unwrap();
            assert_eq!(detected.recorded_end, length, "{tag:?}");
            assert!(!detected.exact_length);
            // Without the frame count flag the frame states no length.
            bytes[40..44].copy_from_slice(&6u32.to_be_bytes());
            assert_eq!(detect_bytes(&bytes).unwrap().recorded_end, None);
        }
        let mut vbri = frames(4);
        vbri[36..40].copy_from_slice(b"VBRI");
        vbri[50..54].copy_from_slice(&1000u32.to_be_bytes());
        assert_eq!(detect_bytes(&vbri).unwrap().recorded_end, length);
        vbri[50..54].fill(0);
        assert_eq!(detect_bytes(&vbri).unwrap().recorded_end, None);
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

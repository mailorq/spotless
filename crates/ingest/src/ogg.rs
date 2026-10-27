// SPDX-License-Identifier: GPL-3.0-or-later
use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

/// Bytes at the end of a file searched for its last page; with more data appended than this
/// the file records no usable end.
const TAIL: u64 = 8 << 20;
/// Page headers near the end whose checksum is computed before the search gives up, so a
/// tail full of forged headers costs little.
const MAX_CANDIDATES: usize = 64;
const HEADER: usize = 27;
const CAPTURE: &[u8] = b"OggS";

struct Page<'a> {
    first_of_stream: bool,
    granule: u64,
    serial: u32,
    body: &'a [u8],
    len: usize,
}

/// The page at the start of `bytes`, if it is complete.
fn page(bytes: &[u8]) -> Option<Page<'_>> {
    if bytes.len() < HEADER || !bytes.starts_with(CAPTURE) || bytes[4] != 0 {
        return None;
    }
    let segments = usize::from(bytes[26]);
    let table = bytes.get(HEADER..HEADER + segments)?;
    let len = HEADER + segments + table.iter().map(|&size| usize::from(size)).sum::<usize>();
    Some(Page {
        first_of_stream: bytes[5] & 0x02 != 0,
        granule: u64::from_le_bytes(bytes[6..14].try_into().ok()?),
        serial: u32::from_le_bytes(bytes[14..18].try_into().ok()?),
        body: bytes.get(HEADER + segments..len)?,
        len,
    })
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = (index as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 0x8000_0000 != 0 {
                (value << 1) ^ 0x04C1_1DB7
            } else {
                value << 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
};

/// The page checksum: CRC-32 with polynomial 0x04C11DB7, no reflection, initial value and
/// final XOR zero, over the page with its checksum field read as zeros.
fn intact(page: &[u8]) -> bool {
    let stored = u32::from_le_bytes([page[22], page[23], page[24], page[25]]);
    let computed = page.iter().enumerate().fold(0u32, |crc, (index, &byte)| {
        let byte = if (22..26).contains(&index) { 0 } else { byte };
        (crc << 8) ^ CRC_TABLE[usize::from((crc >> 24) as u8 ^ byte)]
    });
    computed == stored
}

/// The rate of the granule positions of the stream whose identification header is `packet`:
/// the sample rate for Vorbis and FLAC, always 48 kHz for Opus.
fn granule_rate(packet: &[u8]) -> Option<u32> {
    let rate = if packet.starts_with(b"\x01vorbis") {
        u32::from_le_bytes(packet.get(12..16)?.try_into().ok()?)
    } else if packet.starts_with(b"OpusHead") {
        48_000
    } else if packet.starts_with(b"\x7fFLAC") && packet.get(9..13) == Some(b"fLaC") {
        let info = packet.get(17..30)?;
        (u32::from(info[10]) << 12) | (u32::from(info[11]) << 4) | (u32::from(info[12]) >> 4)
    } else {
        return None;
    };
    (rate > 0).then_some(rate)
}

/// Where the stream the file starts with ends, as the granule position of the last intact
/// page states it. A file that ends with another stream (a chained file) records no end for
/// the first one. ffprobe falls back to an estimate from the bit rate once data follows the
/// last page, so the page is looked up here.
pub(crate) fn recorded_end(
    file: &mut (impl Read + Seek),
    head: &[u8],
) -> io::Result<Option<Duration>> {
    let Some(first) = page(head).filter(|first| first.first_of_stream) else {
        return Ok(None);
    };
    let Some(rate) = granule_rate(first.body) else {
        return Ok(None);
    };
    let len = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL)))?;
    let mut tail = Vec::new();
    file.take(TAIL).read_to_end(&mut tail)?;

    let mut end = tail.len();
    let mut candidates = 0;
    while let Some(at) = tail[..end]
        .windows(CAPTURE.len())
        .rposition(|window| window == CAPTURE)
    {
        end = at;
        let Some(last) = page(&tail[at..]) else {
            continue;
        };
        candidates += 1;
        if candidates > MAX_CANDIDATES {
            break;
        }
        // A page on which no packet ends carries no position.
        if !intact(&tail[at..at + last.len]) || last.granule == u64::MAX {
            continue;
        }
        if last.serial != first.serial {
            return Ok(None);
        }
        let micros = u128::from(last.granule) * 1_000_000 / u128::from(rate);
        return Ok(u64::try_from(micros).ok().map(Duration::from_micros));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// The first pages ffmpeg writes in bit-exact mode for Vorbis at 44.1 kHz and for Opus.
    const VORBIS_FIRST: &str = "4f6767530002000000000000000000000000000000006344b36b011e01766f72\
626973000000000144ac0000000000008038010000000000b801";
    const OPUS_FIRST: &str = "4f6767530002000000000000000000000000000000000228b57201134f707573\
486561640101380180bb0000000000";

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    /// A page with the given serial and granule position and a valid checksum.
    fn page_bytes(serial: u32, granule: u64, body: &[u8]) -> Vec<u8> {
        let mut page = CAPTURE.to_vec();
        page.extend([0, 0]);
        page.extend(granule.to_le_bytes());
        page.extend(serial.to_le_bytes());
        page.extend([0; 8]);
        page.push(1);
        page.push(u8::try_from(body.len()).unwrap());
        page.extend(body);
        let crc = page.iter().fold(0u32, |crc, &byte| {
            (crc << 8) ^ CRC_TABLE[usize::from((crc >> 24) as u8 ^ byte)]
        });
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        page
    }

    fn end_of(file: &[u8]) -> Option<Duration> {
        recorded_end(&mut Cursor::new(file), file).unwrap()
    }

    #[test]
    fn checksums_of_pages_ffmpeg_wrote_are_accepted() {
        for hex in [VORBIS_FIRST, OPUS_FIRST] {
            let mut page = bytes(hex);
            assert!(intact(&page));
            page[40] ^= 1;
            assert!(!intact(&page));
        }
    }

    #[test]
    fn the_last_intact_page_of_the_stream_gives_the_end() {
        let mut file = bytes(VORBIS_FIRST);
        file.extend(page_bytes(0, 44_100 * 30, &[1; 50]));
        file.extend(page_bytes(0, 44_100 * 60, &[2; 50]));
        let full = Some(Duration::from_secs(60));
        assert_eq!(end_of(&file), full);

        let mut appended = file.clone();
        appended.extend(b"<html>OggS</html>".repeat(1000));
        assert_eq!(end_of(&appended), full);

        let mut damaged = file.clone();
        let last = damaged.len() - 10;
        damaged[last] ^= 1;
        assert_eq!(end_of(&damaged), Some(Duration::from_secs(30)));

        let mut continued = file.clone();
        continued.extend(page_bytes(0, u64::MAX, &[3; 50]));
        assert_eq!(end_of(&continued), full);
    }

    #[test]
    fn opus_positions_count_at_48_khz() {
        let mut file = bytes(OPUS_FIRST);
        file.extend(page_bytes(0, 48_000 * 10, &[1; 50]));
        assert_eq!(end_of(&file), Some(Duration::from_secs(10)));
    }

    #[test]
    fn a_file_ending_with_another_stream_or_codec_records_no_end() {
        let mut chained = bytes(VORBIS_FIRST);
        chained.extend(page_bytes(0, 44_100 * 20, &[1; 50]));
        chained.extend(page_bytes(7, 48_000 * 20, &[1; 50]));
        assert_eq!(end_of(&chained), None);

        let mut speex = bytes(VORBIS_FIRST);
        speex[28..35].copy_from_slice(b"Speex  ");
        speex.extend(page_bytes(0, 8_000, &[1; 50]));
        assert_eq!(end_of(&speex), None);
    }
}

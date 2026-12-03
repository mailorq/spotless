// SPDX-License-Identifier: GPL-3.0-or-later
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use spotless_core::{AudioCheck, AudioCheckError, AudioContainer, AudioProperties};
use spotless_metadata::{FileTags, interpret};
use spotless_sidecar::{Cancel, RunLimits, Toolset, run};

use crate::detect::{SourceFormat, detect};
use crate::error::{IngestError, Rejection, io_error};
use crate::mp3::{Frames, keep_frames_only};
use crate::policy::{Limits, Plan, StorageMode, lossless, plan, source_format};
use crate::probe::{file_url, input_args, probe, run_error};
use crate::quarantine::{JobDir, Quarantine};

/// How much the measured length may fall short of a length the container records before
/// the file counts as cut: encoder delay and padding account for a few frames.
const TRUNCATION_TOLERANCE: Duration = Duration::from_millis(500);
const MAX_PROCESS_ERRORS: usize = 64 << 10;
/// What ffmpeg logs when reading an input fails before its end.
const DEMUX_ERROR: &[u8] = b"Error during demuxing";
/// What ffmpeg logs when it leaves its output alone, as `-n` does with an existing file.
const OUTPUT_NOT_OPENED: &[u8] = b"Error opening output file";
/// The highest bit rate libmp3lame writes, in bytes per second.
const MP3_MAX_BYTES_PER_SECOND: f64 = 320_000.0 / 8.0;
/// Room for container headers and rounding on top of an estimated output size.
const OUTPUT_SLACK: u64 = 1 << 20;
const COPY_CHUNK: usize = 1 << 16;

/// A checked file in the quarantine, ready to be imported into the library. Dropping it
/// removes the file and its work directory.
#[derive(Debug)]
pub struct Ingested {
    job: JobDir,
    path: PathBuf,
    pub audio: AudioProperties,
    /// The length measured from the stream itself.
    pub duration: Duration,
    /// The stream was converted to MP3, which loses quality; the interface says so.
    pub transcoded: bool,
    /// The tags of the source, which the result does not carry.
    pub tags: FileTags,
}

impl Ingested {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn work_dir(&self) -> &Path {
        self.job.path()
    }
}

/// Checks files from untrusted sources and turns accepted ones into clean pool files.
pub struct Ingest {
    tools: Toolset,
    quarantine: Quarantine,
    check: Arc<dyn AudioCheck>,
    limits: Limits,
    permits: Permits,
}

impl Ingest {
    /// `parallel` bounds how many files are checked at once, and so how many ffmpeg and
    /// ffprobe processes run.
    pub fn new(
        tools: Toolset,
        quarantine: Quarantine,
        check: Arc<dyn AudioCheck>,
        limits: Limits,
        parallel: usize,
    ) -> Self {
        Self {
            tools,
            quarantine,
            check,
            limits,
            permits: Permits::new(parallel.max(1)),
        }
    }

    /// Copies `source` into the quarantine and checks it: the container by its first bytes
    /// (and against `declared` when the source states a type), the streams with ffprobe,
    /// then a remux into a clean container (or a conversion to MP3), a probe of the result
    /// and a decode with the player's decoder. Nothing the source contains besides the one
    /// audio stream reaches the result.
    pub fn ingest_file(
        &self,
        source: &Path,
        declared: Option<SourceFormat>,
        mode: StorageMode,
        cancel: &Cancel,
    ) -> Result<Ingested, IngestError> {
        let _permit = self.permits.acquire(cancel)?;
        let job = self
            .quarantine
            .job()
            .map_err(io_error(PathBuf::from("quarantine")))?;
        let input = job.path().join("input");
        let input_len = self.copy_in(source, &input, cancel)?;

        let detected = File::open(&input)
            .and_then(|mut file| detect(&mut file))
            .map_err(io_error(&input))?
            .ok_or(Rejection::UnknownFormat)?;
        if declared.is_some_and(|declared| declared != detected.format) {
            return Err(Rejection::FormatMismatch.into());
        }
        if detected
            .expected_len
            .is_some_and(|expected| input_len < expected)
        {
            return Err(Rejection::Truncated.into());
        }
        let probed = probe(
            &self.tools.ffprobe,
            &input,
            detected.format,
            job.path(),
            &self.limits,
            cancel,
        )?;
        let plan = plan(detected.format, &probed, &self.limits, mode)?;
        let stream_tags = probed
            .streams
            .iter()
            .filter(|stream| stream.index == plan.stream)
            .flat_map(|stream| &stream.tags);
        let tags = interpret(
            probed
                .tags
                .iter()
                .chain(stream_tags)
                .map(|(key, value)| (key.as_str(), value.as_str())),
        );

        let output = job
            .path()
            .join(format!("output.{}", plan.output.extension()));
        // The result and, later, its copy in the pool must both fit.
        let budget = self.output_budget(&plan, input_len);
        let parent = job.path();
        if fs4::available_space(parent).map_err(io_error(parent))? < budget.saturating_mul(2) {
            return Err(IngestError::NoSpace);
        }
        let demux_failed = self.convert(&input, detected.format, &output, &plan, budget, cancel)?;

        // The result is checked as if it had arrived from outside: one plain stream in the
        // expected container that needs no further conversion.
        let metadata = fs::symlink_metadata(&output).map_err(|_| Rejection::Unreadable)?;
        if !metadata.is_file() {
            return Err(Rejection::Unreadable.into());
        }
        if plan.output == AudioContainer::Mp3 && !plan.transcode {
            let frames = keep_frames_only(&output, cancel).map_err(|error| {
                if error.kind() == io::ErrorKind::Interrupted {
                    IngestError::Cancelled
                } else {
                    io_error(&output)(error)
                }
            })?;
            if frames == Frames::Mixed {
                return Err(Rejection::UnsupportedAudio.into());
            }
        }
        let written = probe(
            &self.tools.ffprobe,
            &output,
            source_format(plan.output),
            job.path(),
            &self.limits,
            cancel,
        )?;
        let stored = self::plan(
            source_format(plan.output),
            &written,
            &self.limits,
            StorageMode::Original,
        )?;
        if stored.output != plan.output || stored.transcode || written.streams.len() != 1 {
            return Err(Rejection::Unreadable.into());
        }
        // The lossless re-encode must not drop bits the source had.
        if !plan.transcode
            && let Some(bits) = plan.bits
            && stored.bits.is_none_or(|stored| stored < bits)
        {
            return Err(Rejection::Unreadable.into());
        }

        // A remux copies packets without decoding them, and damage inside a packet changes no
        // length, so a copied stream is decoded once to its end.
        if !plan.transcode && plan.output != AudioContainer::Flac {
            self.decode_fully(&output, &plan, cancel)?;
        }

        if cancel.is_cancelled() {
            return Err(IngestError::Cancelled);
        }
        let decoded = self
            .check
            .check(&output, plan.output)
            .map_err(|error| match error {
                AudioCheckError::Missing => Rejection::Unreadable,
                AudioCheckError::Unsupported | AudioCheckError::Undecodable => {
                    Rejection::Undecodable
                }
            })?;
        if decoded.duration < self.limits.min_duration {
            return Err(Rejection::TooShort.into());
        }
        if decoded.duration > self.limits.max_duration {
            return Err(Rejection::TooLong.into());
        }
        let stated = detected
            .recorded_end
            .map(|end| end.saturating_sub(plan.start))
            .or(plan.declared.filter(|_| detected.exact_length));
        if stated.is_some_and(|stated| decoded.duration + TRUNCATION_TOLERANCE < stated) {
            return Err(Rejection::Truncated.into());
        }
        // ffmpeg ends an input whose demuxer fails part way (a damaged Ogg page, a chained
        // stream that changes its rate, data appended after the last page) as if it were
        // complete and still exits with 0. Only a stated length shows that nothing was lost.
        if demux_failed && stated.is_none() {
            return Err(Rejection::Unreadable.into());
        }
        // The result must not claim more than it holds, whatever the source stated.
        if written
            .streams
            .first()
            .and_then(|stream| stream.duration)
            .or(written.duration)
            .is_some_and(|recorded| recorded > decoded.duration + TRUNCATION_TOLERANCE)
        {
            return Err(Rejection::Truncated.into());
        }

        let audio = AudioProperties {
            container: plan.output,
            codec: stored.codec.clone(),
            bitrate_kbps: written
                .bit_rate
                .and_then(|bits| u32::try_from(bits / 1000).ok()),
            sample_rate_hz: Some(decoded.sample_rate_hz),
            channels: Some(decoded.channels),
            lossless: lossless(&stored.codec),
        };
        // The decode check does not watch the flag; a cancellation that came while it ran
        // still ends the import.
        if cancel.is_cancelled() {
            return Err(IngestError::Cancelled);
        }
        Ok(Ingested {
            job,
            path: output,
            audio,
            duration: decoded.duration,
            transcoded: plan.transcode,
            tags,
        })
    }

    /// Copies the source into the work directory, stopping at the size limit, and returns
    /// the copied length. The copy is what every later step reads, so a source that changes
    /// meanwhile changes nothing.
    fn copy_in(&self, source: &Path, target: &Path, cancel: &Cancel) -> Result<u64, IngestError> {
        // Opening a FIFO for reading waits for a writer, so anything but a regular file is
        // refused before it is opened.
        if !fs::metadata(source).map_err(io_error(source))?.is_file() {
            return Err(Rejection::Unreadable.into());
        }
        let mut reader = open_unless_written(source)?;
        let metadata = reader.metadata().map_err(io_error(source))?;
        if !metadata.is_file() {
            return Err(Rejection::Unreadable.into());
        }
        if metadata.len() > self.limits.max_bytes {
            return Err(Rejection::TooLarge.into());
        }
        let needed = metadata.len().saturating_mul(2);
        let parent = target.parent().unwrap_or(target);
        if fs4::available_space(parent).map_err(io_error(parent))? < needed {
            return Err(IngestError::NoSpace);
        }
        let mut writer = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .map_err(io_error(target))?;
        let mut buffer = vec![0u8; COPY_CHUNK];
        let mut copied: u64 = 0;
        loop {
            if cancel.is_cancelled() {
                return Err(IngestError::Cancelled);
            }
            let read = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(io_error(source)(error)),
            };
            copied += read as u64;
            if copied > self.limits.max_bytes {
                return Err(Rejection::TooLarge.into());
            }
            writer
                .write_all(&buffer[..read])
                .map_err(io_error(target))?;
        }
        writer.sync_all().map_err(io_error(target))?;
        // A copy or a download that was not locked out shows as a changed size or time.
        let after = reader.metadata().map_err(io_error(source))?;
        if changed_while_copied(&metadata, &after, copied) {
            return Err(Rejection::StillWriting.into());
        }
        Ok(copied)
    }

    /// The size the result may reach: a remux about the size of its input, a FLAC re-encode
    /// at most the size of the plain samples, an MP3 conversion at most 320 kbit/s. A
    /// conversion is often far larger than its input (Opus at 10 kbit/s grows thirty-fold),
    /// so the input size alone says nothing about it.
    fn output_budget(&self, plan: &Plan, input_len: u64) -> u64 {
        let seconds = plan.declared.map(|duration| duration.as_secs_f64());
        let estimate = if plan.transcode {
            // An input that states no length (a live WebM) is taken to be as long as its size
            // allows at the lowest accepted bit rate.
            let seconds = seconds.unwrap_or_else(|| {
                input_len as f64 * 8.0 / (self.limits.min_kbps.max(1) as f64 * 1000.0)
            });
            Some(seconds * MP3_MAX_BYTES_PER_SECOND)
        } else if plan.output == AudioContainer::Flac {
            let bytes_per_sample = f64::from(plan.bits.unwrap_or(32).div_ceil(8));
            seconds.map(|seconds| {
                seconds * f64::from(plan.sample_rate) * f64::from(plan.channels) * bytes_per_sample
            })
        } else {
            Some(input_len as f64)
        };
        let estimate = estimate.map_or(input_len.saturating_mul(4), |bytes| bytes as u64);
        estimate
            .saturating_add(estimate / 50)
            .saturating_add(OUTPUT_SLACK)
            .min(self.limits.max_bytes)
    }

    fn process_limits(&self, plan: &Plan) -> RunLimits {
        let expected = plan.declared.unwrap_or(self.limits.max_duration);
        RunLimits {
            timeout: self
                .limits
                .min_process_timeout
                .max(expected / self.limits.min_speed.max(1)),
            max_stdout: MAX_PROCESS_ERRORS,
            max_stderr: MAX_PROCESS_ERRORS,
        }
    }

    /// Decodes the whole result with ffmpeg; any decode error refuses the file.
    fn decode_fully(&self, path: &Path, plan: &Plan, cancel: &Cancel) -> Result<(), IngestError> {
        let mut args: Vec<OsString> = ["-nostdin", "-hide_banner", "-loglevel", "error", "-xerror"]
            .iter()
            .map(OsString::from)
            .collect();
        args.extend(input_args(path, source_format(plan.output), &self.limits));
        args.extend(["-map", "0:a:0", "-f", "null", "-"].map(OsString::from));
        let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
        let temp = path.parent().unwrap_or(path);
        let result = run(
            &self.tools.ffmpeg,
            &args,
            temp,
            &self.process_limits(plan),
            cancel,
        )
        .map_err(run_error)?;
        if !result.status.success() || contains(&result.stderr, DEMUX_ERROR) {
            return Err(Rejection::Undecodable.into());
        }
        Ok(())
    }

    /// Writes the result and returns whether ffmpeg stopped reading the input on an error.
    fn convert(
        &self,
        input: &Path,
        format: SourceFormat,
        output: &Path,
        plan: &Plan,
        budget: u64,
        cancel: &Cancel,
    ) -> Result<bool, IngestError> {
        // ffmpeg leaves an existing output alone under `-n` and still exits with 0, so a file
        // placed there beforehand would be taken for the result.
        if fs::symlink_metadata(output).is_ok() {
            return Err(io_error(output)(io::ErrorKind::AlreadyExists.into()));
        }
        let args = self.conversion_args(input, format, output, plan, budget);
        self.run_conversion(&args, output, plan, budget, cancel)
    }

    fn conversion_args(
        &self,
        input: &Path,
        format: SourceFormat,
        output: &Path,
        plan: &Plan,
        budget: u64,
    ) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["-nostdin", "-hide_banner", "-loglevel", "error", "-n"]
            .iter()
            .map(OsString::from)
            .collect();
        args.extend(input_args(input, format, &self.limits));
        args.extend(
            [
                "-map".to_owned(),
                format!("0:{}", plan.stream),
                "-map_metadata".into(),
                "-1".into(),
                "-map_chapters".into(),
                "-1".into(),
                "-fflags".into(),
                "+bitexact".into(),
            ]
            .into_iter()
            .map(OsString::from),
        );
        args.extend(codec_args(plan).into_iter().map(OsString::from));
        // ffmpeg stops writing once the output passes this size.
        args.push("-fs".into());
        args.push(budget.to_string().into());
        args.push("-f".into());
        args.push(muxer(plan.output).into());
        args.push(file_url(output));
        args
    }

    fn run_conversion(
        &self,
        args: &[OsString],
        output: &Path,
        plan: &Plan,
        budget: u64,
        cancel: &Cancel,
    ) -> Result<bool, IngestError> {
        let temp = output.parent().unwrap_or(output);
        let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
        let result = run(
            &self.tools.ffmpeg,
            &args,
            temp,
            &self.process_limits(plan),
            cancel,
        )
        .map_err(run_error)?;
        // A file that appears at the output path after the check above is left alone too:
        // ffmpeg reports that it could not open its output and exits with 0 all the same.
        if contains(&result.stderr, OUTPUT_NOT_OPENED) {
            return Err(io_error(output)(io::ErrorKind::AlreadyExists.into()));
        }
        if result.status.success() {
            let written = fs::metadata(output).map_or(0, |metadata| metadata.len());
            if written > budget {
                return Err(Rejection::TooLarge.into());
            }
            // `-xerror` would turn a demuxer failure into an exit code, but it also stops at
            // the decode error of a cut final frame, which the length checks handle.
            return Ok(contains(&result.stderr, DEMUX_ERROR));
        }
        // A full disk makes ffmpeg fail like a broken file would; the space left tells them
        // apart.
        if fs4::available_space(temp).is_ok_and(|space| space < budget) {
            return Err(IngestError::NoSpace);
        }
        Err(Rejection::Unreadable.into())
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn codec_args(plan: &Plan) -> Vec<String> {
    if !plan.transcode {
        // FLAC is decoded and encoded again: that is lossless, keeps the sample format, and
        // unlike a copy cannot carry data appended after the last frame.
        let codec = if plan.output == AudioContainer::Flac {
            "flac"
        } else {
            "copy"
        };
        return vec!["-c:a".into(), codec.into()];
    }
    // libmp3lame takes at most two channels and at most 48 kHz.
    let mut args: Vec<String> = ["-c:a", "libmp3lame", "-q:a", "0"]
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
    if plan.channels > 2 {
        args.extend(["-ac".into(), "2".into()]);
    }
    if plan.sample_rate > 48_000 {
        args.extend(["-ar".into(), "48000".into()]);
    }
    args
}

fn muxer(container: AudioContainer) -> &'static str {
    match container {
        AudioContainer::Mp3 => "mp3",
        AudioContainer::Flac => "flac",
        AudioContainer::Ogg | AudioContainer::Opus => "ogg",
        AudioContainer::M4a => "ipod",
        AudioContainer::Wav => "wav",
    }
}

/// A counting semaphore that gives up when the import is cancelled.
struct Permits {
    free: Mutex<usize>,
    released: Condvar,
}

struct Permit<'a>(&'a Permits);

impl Permits {
    fn new(count: usize) -> Self {
        Self {
            free: Mutex::new(count),
            released: Condvar::new(),
        }
    }

    fn acquire(&self, cancel: &Cancel) -> Result<Permit<'_>, IngestError> {
        let mut free = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if cancel.is_cancelled() {
                return Err(IngestError::Cancelled);
            }
            if *free > 0 {
                *free -= 1;
                return Ok(Permit(self));
            }
            free = self
                .released
                .wait_timeout(free, Duration::from_millis(50))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        self.0.released.notify_one();
    }
}

/// Opens a source for reading. On Windows the open fails while another program has the file
/// open for writing, which is how a copy or a download in progress holds it; other programs
/// may still rename or delete it meanwhile.
#[cfg(windows)]
fn open_unless_written(source: &Path) -> Result<File, IngestError> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(source)
        .map_err(|error| {
            if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) {
                Rejection::StillWriting.into()
            } else {
                io_error(source)(error)
            }
        })
}

#[cfg(not(windows))]
fn open_unless_written(source: &Path) -> Result<File, IngestError> {
    File::open(source).map_err(io_error(source))
}

fn changed_while_copied(before: &fs::Metadata, after: &fs::Metadata, copied: u64) -> bool {
    before.len() != after.len()
        || copied != after.len()
        || before.modified().ok() != after.modified().ok()
}

#[cfg(test)]
mod tests {
    use spotless_core::DecodedAudio;

    use super::*;

    #[test]
    fn a_source_that_changed_while_copied_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source");
        fs::write(&path, b"one").unwrap();
        let before = fs::metadata(&path).unwrap();
        assert!(!changed_while_copied(&before, &before, 3));
        // The copy read another number of bytes than the file holds.
        assert!(changed_while_copied(&before, &before, 2));
        fs::write(&path, b"longer").unwrap();
        assert!(changed_while_copied(
            &before,
            &fs::metadata(&path).unwrap(),
            3
        ));
        let grown = fs::metadata(&path).unwrap();
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        drop(file);
        assert!(changed_while_copied(
            &grown,
            &fs::metadata(&path).unwrap(),
            6
        ));
    }

    struct Refuse;

    impl AudioCheck for Refuse {
        fn check(&self, _: &Path, _: AudioContainer) -> Result<DecodedAudio, AudioCheckError> {
            Err(AudioCheckError::Undecodable)
        }
    }

    #[test]
    fn a_file_waiting_at_the_output_path_is_never_taken_for_the_result() {
        let dir = tempfile::tempdir().unwrap();
        let tools = dir.path().join("tools");
        fs::create_dir(&tools).unwrap();
        for name in ["ffmpeg", "ffprobe"] {
            fs::write(
                tools.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
                b"",
            )
            .unwrap();
        }
        let quarantine = dir.path().join("quarantine");
        fs::create_dir(&quarantine).unwrap();
        let ingest = Ingest::new(
            Toolset::unpinned(&tools).unwrap(),
            Quarantine::open(quarantine).unwrap(),
            Arc::new(Refuse),
            Limits::default(),
            1,
        );
        let job = ingest.quarantine.job().unwrap();
        let input = job.path().join("input");
        fs::write(&input, b"RIFF").unwrap();
        let output = job.path().join("output.wav");
        fs::write(&output, b"planted").unwrap();
        let plan = Plan {
            stream: 0,
            codec: "pcm_s16le".into(),
            output: AudioContainer::Wav,
            transcode: false,
            declared: Some(Duration::from_secs(1)),
            start: Duration::ZERO,
            sample_rate: 44_100,
            channels: 1,
            bits: Some(16),
        };
        let result = ingest.convert(
            &input,
            SourceFormat::Wav,
            &output,
            &plan,
            1 << 20,
            &Cancel::new(),
        );
        assert!(
            matches!(&result, Err(IngestError::Io { source, .. }) if source.kind() == io::ErrorKind::AlreadyExists),
            "{result:?}"
        );
        assert_eq!(fs::read(&output).unwrap(), b"planted");
    }

    /// A WAV file of one second of silence, 8 kHz mono 16-bit.
    fn silence() -> Vec<u8> {
        let data = 16_000u32;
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
        wav.resize(wav.len() + data as usize, 0);
        wav
    }

    #[test]
    fn a_file_that_appears_at_the_output_path_while_ffmpeg_starts_is_not_taken() {
        let names =
            ["ffmpeg", "ffprobe"].map(|name| format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let Some(tools) = std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .find(|dir| names.iter().all(|name| dir.join(name).is_file()))
        }) else {
            assert_ne!(std::env::var("SPOTLESS_REQUIRE_FFMPEG").as_deref(), Ok("1"));
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let quarantine = dir.path().join("quarantine");
        fs::create_dir(&quarantine).unwrap();
        let ingest = Ingest::new(
            Toolset::unpinned(&tools).unwrap(),
            Quarantine::open(quarantine).unwrap(),
            Arc::new(Refuse),
            Limits::default(),
            1,
        );
        let job = ingest.quarantine.job().unwrap();
        let input = job.path().join("input");
        fs::write(&input, silence()).unwrap();
        let output = job.path().join("output.wav");
        let plan = Plan {
            stream: 0,
            codec: "pcm_s16le".into(),
            output: AudioContainer::Wav,
            transcode: false,
            declared: Some(Duration::from_secs(1)),
            start: Duration::ZERO,
            sample_rate: 8_000,
            channels: 1,
            bits: Some(16),
        };
        let args = ingest.conversion_args(&input, SourceFormat::Wav, &output, &plan, 1 << 20);
        let converted = ingest.run_conversion(&args, &output, &plan, 1 << 20, &Cancel::new());
        assert!(matches!(converted, Ok(false)), "{converted:?}");

        // The file shows up after the check in `convert` and before ffmpeg opens its output.
        fs::remove_file(&output).unwrap();
        fs::write(&output, b"planted").unwrap();
        let result = ingest.run_conversion(&args, &output, &plan, 1 << 20, &Cancel::new());
        assert!(
            matches!(&result, Err(IngestError::Io { source, .. }) if source.kind() == io::ErrorKind::AlreadyExists),
            "{result:?}"
        );
        assert_eq!(fs::read(&output).unwrap(), b"planted");
    }
}

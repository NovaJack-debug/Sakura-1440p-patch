//! Optional HD openings. The script, subtitles and native fallback all keep their WMV names.
//! Source Reader can negotiate a software decoder when an asynchronous hardware MFT is absent.
use super::*;
use anyhow::ensure;
use std::os::windows::ffi::OsStrExt;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

const W: usize = 2560;
const H: usize = 1440;
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const START_TIMEOUT: Duration = Duration::from_secs(3);

fn opening(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "movie/01.wmv" => Some("01.mp4"),
        "movie/02.wmv" => Some("02.mp4"),
        _ => None,
    }
}

// Match the launcher's edition_for in both the library and standalone player.
pub(super) fn is_steam_launcher(exe: &Path) -> bool {
    exe.file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("Sakura1440-Steam"))
}

fn opening_path(exe: &Path, file: &str) -> Option<PathBuf> {
    // Steam has its own burnt-in subtitles and effects. Never substitute the
    // shared JP/Mengyi encode if the Steam pack is missing or incomplete.
    if is_steam_launcher(exe) {
        return Some(exe.parent()?.join("OP-1440p60-Steam").join(file));
    }
    Some(exe.parent()?.join("OP-1440p60").join(file))
}

pub(super) fn try_open(
    req: &MovieRequest<'_>,
    subs: Option<&SakuraOpSubtitles>,
) -> Option<Box<dyn MovieSource>> {
    let file = opening(req.name)?;
    let path = opening_path(&std::env::current_exe().ok()?, file)?;
    if !path.parent()?.is_dir() {
        return None;
    }
    // Separate per-pack diagnostics also work when normal engine logging is off.
    let report = |status: &str| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path.with_file_name("playback.log"))
        {
            let _ = writeln!(
                f,
                "{} {file} {status}",
                chrono::Local::now().format("%F %T")
            );
        }
    };
    if !path.is_file() {
        report("original (missing HD file)");
        return None;
    }
    let track = subs.and_then(|s| s.for_movie(&req.name.to_ascii_lowercase()));
    match play(path.clone(), req.audio.clone(), track) {
        Ok(movie) => {
            report("HD 2560x1440 60 fps");
            Some(Box::new(movie))
        }
        Err(e) => {
            report(&format!("original (HD startup failed: {e:#})"));
            None
        }
    }
}

// Every reader and its COM objects are created, used and released on a single worker.
struct Runtime;
impl Runtime {
    fn start() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(error.into());
            }
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn reader(path: &Path, stream: u32) -> Result<IMFSourceReader> {
    let filename: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let src = MFCreateSourceReaderFromURL(PCWSTR(filename.as_ptr()), None)?;
        src.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        src.SetStreamSelection(stream, true)?;
        let ty = MFCreateMediaType()?;
        if stream == VIDEO {
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        } else {
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            ty.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            ty.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        }
        src.SetCurrentMediaType(stream, None, &ty)?;
        check_format(&src, stream)?;
        Ok(src)
    }
}
fn check_format(src: &IMFSourceReader, stream: u32) -> Result<()> {
    unsafe {
        let actual = src.GetCurrentMediaType(stream)?;
        if stream == VIDEO {
            ensure!(
                actual.GetUINT64(&MF_MT_FRAME_SIZE)? == ((W as u64) << 32 | H as u64)
                    && actual.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12
                    && actual.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(W as u32) == W as u32,
                "expected 1440p NV12"
            );
        } else {
            ensure!(
                actual.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? == 48000
                    && actual.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? == 2
                    && actual.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE)? == 16,
                "expected 48 kHz stereo PCM"
            );
        }
        Ok(())
    }
}

fn samples(
    path: &Path,
    stream: u32,
    mut consume: impl FnMut(u32, &[u8]) -> Result<bool>,
) -> Result<()> {
    let _runtime = Runtime::start()?;
    let src = reader(path, stream)?;
    let mut first = None;
    loop {
        let (mut flags, mut pts, mut sample) = (0, 0, None);
        unsafe {
            src.ReadSample(
                stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut pts),
                Some(&mut sample),
            )?;
        }
        ensure!(
            flags & MF_SOURCE_READERF_ERROR.0 as u32 == 0,
            "source reader error"
        );
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            check_format(&src, stream)?;
        }
        if let Some(sample) = sample {
            let time = ((pts - *first.get_or_insert(pts)).max(0) / 10000) as u32;
            let buf = unsafe { sample.ConvertToContiguousBuffer()? };
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
            unsafe {
                buf.Lock(&mut ptr, None, Some(&mut len))?;
            }
            // Only borrow the valid data for the duration of the lock.
            let more = if !ptr.is_null() && len > 0 {
                consume(time, unsafe {
                    std::slice::from_raw_parts(ptr, len as usize)
                })
            } else {
                Ok(true)
            };
            unsafe {
                buf.Unlock()?;
            }
            if !more? {
                break;
            }
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            break;
        }
    }
    Ok(())
}

// These encodes are limited-range BT.709. Process fixed blocks to allow SIMD on x64.
fn rgba(nv12: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        nv12.len() == W * H * 3 / 2,
        "unexpected NV12 size {}",
        nv12.len()
    );
    let (luma, chroma) = nv12.split_at(W * H);
    let mut pixels = vec![0; W * H * 4];
    for (i, row) in pixels.chunks_exact_mut(W * 4).enumerate() {
        let y = &luma[i * W..][..W];
        let uv = &chroma[i / 2 * W..][..W];
        for ((dst, ys), uvs) in row
            .chunks_exact_mut(64)
            .zip(y.chunks_exact(16))
            .zip(uv.chunks_exact(16))
        {
            for x in 0..16 {
                let c = (ys[x] as i32 - 16) * 298 + 128;
                let u = uvs[x & !1] as i32 - 128;
                let v = uvs[x | 1] as i32 - 128;
                dst[4 * x] = ((c + 459 * v) >> 8).clamp(0, 255) as u8;
                dst[4 * x + 1] = ((c - 55 * u - 136 * v) >> 8).clamp(0, 255) as u8;
                dst[4 * x + 2] = ((c + 541 * u) >> 8).clamp(0, 255) as u8;
                dst[4 * x + 3] = 255;
            }
        }
    }
    Ok(pixels)
}

// The Windows AAC transform returns the encoder's priming samples even when
// the track edit list excludes them. Only handle the simple edit used here.
#[cfg(feature = "mp4")]
fn priming_samples(path: &Path) -> Option<usize> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mp4 = mp4::Mp4Reader::read_header(std::io::BufReader::new(file), len).ok()?;
    let track = mp4
        .tracks()
        .values()
        .find(|t| matches!(t.track_type(), Ok(mp4::TrackType::Audio)))?;
    let edits = &track.trak.edts.as_ref()?.elst.as_ref()?.entries;
    if track.timescale() != 48000 || edits.len() != 1 || edits[0].media_time > 4096 {
        return None;
    }
    Some(edits[0].media_time as usize)
}

fn pcm_samples(path: &Path, mut consume: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
    #[cfg(feature = "mp4")]
    let mut skip = priming_samples(path).unwrap_or(0) * 4;
    #[cfg(not(feature = "mp4"))]
    let mut skip = 0usize;
    samples(path, AUDIO, |_, bytes| {
        ensure!(bytes.len() % 4 == 0, "misaligned PCM packet");
        let trim = skip.min(bytes.len());
        skip -= trim;
        if trim == bytes.len() {
            return Ok(true);
        }
        consume(&bytes[trim..])
    })
}

fn soundtrack(path: PathBuf, am: &AudioManager) -> Result<PcmWavControl> {
    ensure!(am.pcm_stream_supported(), "backend cannot stream PCM");
    let (stream, writer) = PcmWavStream::new(48000, 2);
    let control = stream.control();
    let (ready, wait) = crossbeam_channel::bounded(1);
    std::thread::Builder::new()
        .name("op-audio".into())
        .spawn(move || {
            let mut ready = Some(ready);
            let result = pcm_samples(&path, |bytes| {
                let pcm: Vec<_> = bytes
                    .chunks_exact(2)
                    .map(|s| i16::from_le_bytes([s[0], s[1]]))
                    .collect();
                if let Some(signal) = ready.take() {
                    let _ = signal.send(());
                }
                Ok(writer.push(&pcm))
            });
            if let Err(e) = result {
                log::warn!("Sakura OP audio: {e:#}");
            }
        })?;
    wait.recv_timeout(START_TIMEOUT)
        .context("no OP audio samples")?;
    am.load_pcm_stream(AudioStreamId::MOVIE, AudioByteStream::new(Box::new(stream)))?;
    Ok(control)
}

fn play(
    path: PathBuf,
    audio_manager: Option<Arc<AudioManager>>,
    track: Option<SubtitleTrack>,
) -> Result<WmvPlayback> {
    // Reuse the native movie clock, PCM cancellation and skip/EOF handling.
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop = stop_flag.clone();
    let video_path = path.clone();
    let (tx, rx) = crossbeam_channel::bounded(3);
    std::thread::Builder::new()
        .name("op-video".into())
        .spawn(move || {
            let mut subtitles = track.and_then(|track| {
                SubtitleRenderer::start(track, W as u32, H as u32)
                    .map_err(|e| log::warn!("OP subtitles unavailable: {e:#}"))
                    .ok()
            });
            let result = samples(&video_path, VIDEO, |pts_ms, data| {
                if stop.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                let mut rgba = rgba(data)?;
                if let Some(renderer) = subtitles.as_mut() {
                    if let Err(e) = renderer.composite(pts_ms, &mut rgba) {
                        log::warn!("OP subtitles stopped: {e:#}");
                        subtitles = None;
                    }
                }
                Ok(tx.send(WmvRgbaFrame { pts_ms, rgba }).is_ok())
            });
            if let Err(e) = result {
                log::warn!("Sakura OP video: {e:#}");
            }
        })?;
    // Don't report success to MovieState until a frame really decoded. Dropping rx
    // also releases a blocked producer if audio initialization fails.
    let first = rx.recv_timeout(START_TIMEOUT).context("no OP frame")?;
    let audio_control = audio_manager
        .as_ref()
        .map(|a| soundtrack(path, a))
        .transpose()?;
    Ok(WmvPlayback {
        rx,
        pending: Some(first),
        started_at: None,
        base_pts_ms: None,
        last_presented_pts_ms: u32::MAX,
        stop_flag,
        screen_w: W as u32,
        screen_h: H as u32,
        audio_manager,
        audio_data: None,
        audio_control,
        audio_playing: false,
        audio_started: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sakura_openings() {
        assert_eq!(opening("movie/01.wmv"), Some("01.mp4"));
        assert_eq!(opening("MOVIE/02.WMV"), Some("02.mp4"));
        assert_eq!(opening("movie/03.wmv"), None);
        assert_eq!(opening("../movie/01.wmv"), None);
        assert!(rgba(&[0; 10]).is_err());
    }

    #[test]
    fn separate_steam_openings() {
        for file in ["01.mp4", "02.mp4"] {
            let root = Path::new("test");
            for (launcher, pack) in [
                ("Sakura1440-Steam.exe", "OP-1440p60-Steam"),
                ("SAKURA1440-STEAM.EXE", "OP-1440p60-Steam"),
                ("Sakura1440-CN.exe", "OP-1440p60"),
                ("Sakura1440-JP.exe", "OP-1440p60"),
            ] {
                assert_eq!(opening_path(&root.join(launcher), file), Some(root.join(pack).join(file)));
            }
        }
    }

    #[test]
    #[ignore = "requires SAKURA_OP_TEST with the two local encodes"]
    fn decode_both_openings() {
        let root = PathBuf::from(std::env::var_os("SAKURA_OP_TEST").unwrap());
        for n in 1..=2 {
            let path = root.join(format!("Sakura-OP{n}-1440p60.mp4"));
            let full = std::env::var_os("SAKURA_OP_FULL").is_some();
            let expected = if full {
                let counts = std::env::var("SAKURA_OP_FRAME_COUNTS")
                    .unwrap_or_else(|_| "7824,8828".into());
                counts.split(',').nth(n - 1).unwrap().parse::<u32>().unwrap()
            } else {
                120
            };
            let mut frames = 0;
            let start = Instant::now();
            samples(&path, VIDEO, |pts, src| {
                assert!(pts.abs_diff(frames * 1000 / 60) < 2);
                assert_eq!(rgba(src)?.len(), W * H * 4);
                frames += 1;
                Ok(full || frames < expected)
            })
            .unwrap();
            assert_eq!(frames, expected);
            eprintln!("OP{n} decoded {frames} frames in {:?}", start.elapsed());
            #[cfg(feature = "mp4")]
            assert_eq!(priming_samples(&path), Some(1024));
            let mut audio = 0;
            pcm_samples(&path, |bytes| {
                audio += bytes.len();
                Ok(full || audio < 48000 * 4)
            })
            .unwrap();
            assert!(audio >= 48000 * 4);
            if full {
                let delta = (audio as f64 / 192000. - expected as f64 / 60.).abs();
                eprintln!("OP{n} audio duration difference: {delta:.3} s");
                assert!(delta < 0.12);
            }
        }
    }

    #[test]
    #[ignore = "requires FVP_BASE_PATH and a test binary without the HD pack"]
    fn sakura_op_fallback() {
        let vfs = Vfs::default();
        for name in ["movie/01.wmv", "movie/02.wmv"] {
            let req = MovieRequest {
                name,
                mode: MovieMode::LayerNoAudio,
                screen_w: 1280,
                screen_h: 720,
                vfs: &vfs,
                audio: None,
            };
            let mut movie = super::super::open(&req, None, true).unwrap();
            let started = Instant::now();
            loop {
                if let Some(frame) = movie.next_frame().unwrap() {
                    assert_eq!((frame.width, frame.height), (1280, 720));
                    break;
                }
                assert!(started.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            }
            movie.stop();
        }
    }
}

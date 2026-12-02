use std::io::{BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use anyhow::{ensure, Context, Result};

#[derive(Debug)]
pub(super) struct SakuraOpSubtitles {
    pub(super) root: PathBuf,
    pub(super) version_020: bool,
}

impl SakuraOpSubtitles {
    pub(super) fn for_movie(&self, name: &str) -> Option<SubtitleTrack> {
        let filenames: &[&str] = match (name, self.version_020) {
            ("movie/01.wmv", false) => &["vd1.ass", "vd1_v1.ass", "vd1_v2.ass"],
            ("movie/01.wmv", true) => &["vd1_v0.ass", "vd1_v1.ass", "vd1_v2.ass", "vd1.ass"],
            ("movie/02.wmv", _) => &["vd2.ass"],
            _ => return None,
        };

        let directory = self.root.join("subtitle");
        let script = filenames.iter().map(|name| directory.join(name)).find(|p| p.is_file());
        let Some(script) = script else {
            log::warn!("OP subtitles: no ASS track for {name}");
            return None;
        };
        let library = if self.version_020 { "ass.dll" } else { "libass-9.dll" };
        Some(SubtitleTrack {
            script,
            library: self.root.join(library),
            fonts: directory.join("fonts"),
        })
    }
}

pub(super) struct SubtitleTrack {
    script: PathBuf,
    library: PathBuf,
    fonts: PathBuf,
}

struct Mask {
    x: usize,
    y: usize,
    width: usize,
    color: [u8; 4],
    coverage: Vec<u8>,
}

pub(super) struct SubtitleRenderer {
    child: Child,
    request: ChildStdin,
    response: BufReader<ChildStdout>,
    dimensions: (usize, usize),
    masks: Vec<Mask>,
}

impl SubtitleRenderer {
    pub(super) fn start(track: SubtitleTrack, width: u32, height: u32) -> Result<Self> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let helper = std::env::current_exe()?.with_file_name("sakura-op-ass.exe");
        let library = track.library.canonicalize().context("translation's 32-bit libass is missing")?;
        let mut command = Command::new(helper);
        command
            .arg(width.to_string())
            .arg(height.to_string())
            .arg(library)
            .arg(&track.script);
        for name in ["AaGuiqi.ttf", "RyuminPro-Light.otf", "Yu-MinCho-Light.ttf", "HanaMinA.ttf"] {
            command.arg(track.fonts.join(name));
        }
        let mut child = command
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("could not start sakura-op-ass.exe")?;
        // Both pipe handles were requested above and are owned by this renderer.
        let request = child.stdin.take().expect("piped subtitle input");
        let response = BufReader::new(child.stdout.take().expect("piped subtitle output"));
        let mut renderer = Self {
            child,
            request,
            response,
            dimensions: (width as usize, height as usize),
            masks: Vec::new(),
        };
        let mut ready = [0; 4];
        renderer.response.read_exact(&mut ready).context("ASS renderer failed to load the track")?;
        ensure!(&ready == b"SASS", "incompatible ASS helper");
        if let Some(file) = track.script.file_name() {
            log::info!("OP subtitles: loaded {}", file.to_string_lossy());
        }
        Ok(renderer)
    }

    pub(super) fn composite(&mut self, timestamp_ms: u32, rgba: &mut [u8]) -> Result<()> {
        self.request.write_all(&timestamp_ms.to_le_bytes())?;
        let [changed] = read_words(&mut self.response)?;
        if changed == 1 {
            self.read_masks()?;
        } else {
            ensure!(changed == 0, "invalid ASS helper response");
        }

        let (width, _) = self.dimensions;
        for mask in &self.masks {
            let [red, green, blue, transparent] = mask.color;
            let opacity = u32::from(255 - transparent);
            for (row, coverage) in mask.coverage.chunks_exact(mask.width).enumerate() {
                let offset = ((mask.y + row) * width + mask.x) * 4;
                let pixels = &mut rgba[offset..offset + mask.width * 4];
                for (pixel, &coverage) in pixels.chunks_exact_mut(4).zip(coverage) {
                    if coverage == 0 {
                        continue;
                    }
                    let alpha = (u32::from(coverage) * opacity + 127) / 255;
                    for (out, fg) in pixel.iter_mut().zip([red, green, blue]) {
                        *out = ((u32::from(fg) * alpha + u32::from(*out) * (255 - alpha) + 127)
                            / 255) as u8;
                    }
                }
            }
        }
        Ok(())
    }

    fn read_masks(&mut self) -> Result<()> {
        const MAX_BITMAP_BYTES: usize = 64 * 1024 * 1024;
        let (width, height) = self.dimensions;
        self.masks.clear();
        let mut total = 0;
        loop {
            let [x, y, w, h, color] = read_words(&mut self.response)?;
            if w == 0 {
                return Ok(());
            }
            let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
            ensure!(
                x < width && y < height && w <= width - x && h != 0 && h <= height - y,
                "ASS mask is outside the movie frame"
            );
            total += w * h;
            ensure!(total <= MAX_BITMAP_BYTES && self.masks.len() < 16_384, "too many ASS bitmaps");
            let mut coverage = vec![0; w * h];
            self.response.read_exact(&mut coverage)?;
            self.masks.push(Mask { x, y, width: w, color: color.to_be_bytes(), coverage });
        }
    }
}

impl Drop for SubtitleRenderer {
    fn drop(&mut self) {
        // The subtitle worker belongs to this movie. Never keep it alive after skip or EOF.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_words<const N: usize>(input: &mut impl Read) -> Result<[u32; N]> {
    let mut result = [0; N];
    let mut word = [0; 4];
    for value in &mut result {
        input.read_exact(&mut word)?;
        *value = u32::from_le_bytes(word);
    }
    Ok(result)
}

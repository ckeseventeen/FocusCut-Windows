use crate::ffmpeg::FfmpegTools;
use focuscut_core::model::{Project, TrackType};
use focuscut_core::package::ProjectPackage;
use image::{imageops, RgbaImage};
use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

pub enum PrimaryFrameSource {
    None,
    Static(RgbaImage),
    VideoStream(SequentialVideoDecoder),
}

impl PrimaryFrameSource {
    pub fn open(
        pkg: &ProjectPackage,
        project: &Project,
        width: u32,
        height: u32,
        fps: u32,
        tools: Option<&FfmpegTools>,
    ) -> Self {
        let Some(track) = project
            .tracks
            .iter()
            .find(|t| t.track_type == TrackType::MacScreen || t.track_type == TrackType::IosScreen)
        else {
            return Self::None;
        };
        let path = pkg.track_path(track);
        let lower = track.file.to_lowercase();
        if lower.ends_with(".wav") {
            return Self::None;
        }
        if lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".webp")
            || lower.ends_with(".bmp")
        {
            return image::open(&path)
                .ok()
                .map(|im| Self::Static(imageops::resize(&im.to_rgba8(), width, height, imageops::FilterType::Triangle)))
                .unwrap_or(Self::None);
        }
        if let Some(ff) = tools {
            if let Ok(dec) = SequentialVideoDecoder::spawn(ff, &path, width, height, fps) {
                return Self::VideoStream(dec);
            }
        }
        Self::None
    }

    pub fn frame_at(&mut self, source_us: i64) -> Option<&RgbaImage> {
        match self {
            Self::None => None,
            Self::Static(img) => Some(img),
            Self::VideoStream(dec) => dec.frame_at_us(source_us),
        }
    }
}

pub struct SequentialVideoDecoder {
    child: Child,
    stdout: ChildStdout,
    width: u32,
    height: u32,
    frame_step_us: i64,
    frame_buf: Vec<u8>,
    current_index: i64,
    current_image: Option<RgbaImage>,
    eof: bool,
}

impl SequentialVideoDecoder {
    pub fn spawn(
        tools: &FfmpegTools,
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
    ) -> std::io::Result<Self> {
        let safe_fps = fps.max(1);
        let mut child = Command::new(&tools.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-i"])
            .arg(path)
            .args([
                "-vf",
                &format!("fps={safe_fps},scale={width}:{height}"),
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("missing ffmpeg stdout"))?;
        Ok(Self {
            child,
            stdout,
            width,
            height,
            frame_step_us: (1_000_000i64 / safe_fps as i64).max(1),
            frame_buf: vec![0u8; (width * height * 4) as usize],
            current_index: -1,
            current_image: None,
            eof: false,
        })
    }

    pub fn frame_at_us(&mut self, source_us: i64) -> Option<&RgbaImage> {
        let target_index = (source_us.max(0) / self.frame_step_us).max(0);
        while !self.eof && self.current_index < target_index {
            match self.stdout.read_exact(&mut self.frame_buf) {
                Ok(()) => {
                    self.current_index += 1;
                    self.current_image =
                        RgbaImage::from_raw(self.width, self.height, self.frame_buf.clone());
                }
                Err(_) => {
                    self.eof = true;
                    break;
                }
            }
        }
        self.current_image.as_ref()
    }
}

impl Drop for SequentialVideoDecoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

use crate::ffmpeg::FfmpegTools;
use focuscut_core::model::{Project, Track, TrackType};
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
            .find(|t| t.track_type == TrackType::MacScreen)
            .or_else(|| project.tracks.iter().find(|t| t.track_type == TrackType::IosScreen))
        else {
            return Self::None;
        };
        Self::open_track(pkg, track, width, height, fps, tools)
    }

    pub fn open_for_track_type(
        pkg: &ProjectPackage,
        project: &Project,
        track_type: TrackType,
        width: u32,
        height: u32,
        fps: u32,
        tools: Option<&FfmpegTools>,
    ) -> Self {
        let Some(track) = project.tracks.iter().find(|t| t.track_type == track_type) else {
            return Self::None;
        };
        Self::open_track(pkg, track, width, height, fps, tools)
    }

    fn open_track(
        pkg: &ProjectPackage,
        track: &Track,
        width: u32,
        height: u32,
        fps: u32,
        tools: Option<&FfmpegTools>,
    ) -> Self {
        let path = pkg.track_path(track);
        let lower = track.file.to_ascii_lowercase();
        if lower.ends_with(".wav") {
            return Self::None;
        }
        if is_image_ext(&lower) {
            return image::open(&path)
                .ok()
                .map(|im| {
                    Self::Static(imageops::resize(
                        &im.to_rgba8(),
                        width,
                        height,
                        imageops::FilterType::Triangle,
                    ))
                })
                .unwrap_or(Self::None);
        }
        if let Some(ff) = tools {
            if let Ok(dec) =
                SequentialVideoDecoder::spawn(ff, &path, width, height, fps, track.start_offset_us)
            {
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

pub fn is_image_ext(lower_path: &str) -> bool {
    lower_path.ends_with(".png")
        || lower_path.ends_with(".jpg")
        || lower_path.ends_with(".jpeg")
        || lower_path.ends_with(".webp")
        || lower_path.ends_with(".bmp")
}

pub struct SequentialVideoDecoder {
    child: Child,
    stdout: ChildStdout,
    frame_step_us: i64,
    start_offset_us: i64,
    current_index: i64,
    current_image: RgbaImage,
    has_frame: bool,
    eof: bool,
}

impl SequentialVideoDecoder {
    pub fn spawn(
        tools: &FfmpegTools,
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        start_offset_us: i64,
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
            frame_step_us: (1_000_000i64 / safe_fps as i64).max(1),
            start_offset_us,
            current_index: -1,
            current_image: RgbaImage::new(width, height),
            has_frame: false,
            eof: false,
        })
    }

    pub fn frame_at_us(&mut self, source_us: i64) -> Option<&RgbaImage> {
        let track_us = (source_us - self.start_offset_us).max(0);
        let target_index = (track_us / self.frame_step_us).max(0);
        while !self.eof && self.current_index < target_index {
            match self.stdout.read_exact(self.current_image.as_mut()) {
                Ok(()) => {
                    self.current_index += 1;
                    self.has_frame = true;
                }
                Err(_) => {
                    self.eof = true;
                    break;
                }
            }
        }
        self.has_frame.then_some(&self.current_image)
    }
}

impl Drop for SequentialVideoDecoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

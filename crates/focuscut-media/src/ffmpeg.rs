use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FfmpegError {
    #[error("ffmpeg/ffprobe binary not found; install FFmpeg or configure its path in Settings")]
    NotFound(String),
    #[error("ffmpeg command failed: {0}")]
    CommandFailed(String),
    #[error("invalid probe output: {0}")]
    ProbeFailed(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaProbeInfo {
    pub width: u32,
    pub height: u32,
    pub duration_us: i64,
    pub fps: i32,
    pub has_video: bool,
    pub has_audio: bool,
}

#[derive(Debug, Clone)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl FfmpegTools {
    pub fn locate(custom_ffmpeg: Option<&Path>) -> Result<Self, FfmpegError> {
        let exe_name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let probe_name = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };

        let ffmpeg = custom_ffmpeg
            .filter(|p| p.exists())
            .map(PathBuf::from)
            .or_else(|| sidecar_path(exe_name))
            .or_else(|| find_in_path(exe_name))
            .ok_or_else(|| FfmpegError::NotFound(exe_name.into()))?;

        let ffprobe = ffmpeg
            .parent()
            .map(|d| d.join(probe_name))
            .filter(|p| p.exists())
            .or_else(|| sidecar_path(probe_name))
            .or_else(|| find_in_path(probe_name))
            .ok_or_else(|| FfmpegError::NotFound(probe_name.into()))?;

        Ok(Self { ffmpeg, ffprobe })
    }

    pub fn version_line(&self) -> Result<String, FfmpegError> {
        let out = Command::new(&self.ffmpeg).arg("-version").output()?;
        let s = String::from_utf8_lossy(&out.stdout);
        Ok(s.lines().next().unwrap_or("ffmpeg").to_string())
    }

    pub fn detect_h264_encoder(&self) -> String {
        let Ok(out) = Command::new(&self.ffmpeg)
            .args(["-hide_banner", "-encoders"])
            .output()
        else {
            return "libx264".into();
        };
        let text = String::from_utf8_lossy(&out.stdout);
        if cfg!(windows) {
            for candidate in ["h264_nvenc", "h264_qsv", "h264_amf"] {
                if text.contains(candidate) && self.encoder_smoke_ok(candidate) {
                    return candidate.into();
                }
            }
        }
        "libx264".into()
    }

    fn encoder_smoke_ok(&self, encoder: &str) -> bool {
        Command::new(&self.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=128x128:d=0.1",
                "-frames:v",
                "1",
                "-c:v",
                encoder,
                "-f",
                "null",
                "-",
            ])
            .status()
            .is_ok_and(|st| st.success())
    }

    pub fn probe(&self, media_path: &Path) -> Result<MediaProbeInfo, FfmpegError> {
        let out = Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
            ])
            .arg(media_path)
            .output()?;
        if !out.status.success() {
            return Err(FfmpegError::ProbeFailed(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        let val: serde_json::Value = serde_json::from_slice(&out.stdout)
            .map_err(|e| FfmpegError::ProbeFailed(e.to_string()))?;

        let mut width = 0u32;
        let mut height = 0u32;
        let mut fps = 30i32;
        let mut has_video = false;
        let mut has_audio = false;

        if let Some(streams) = val.get("streams").and_then(|v| v.as_array()) {
            for st in streams {
                match st.get("codec_type").and_then(|v| v.as_str()) {
                    Some("video") if !has_video => {
                        has_video = true;
                        width = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                        height = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                        if let Some(r) = st.get("avg_frame_rate").and_then(|v| v.as_str()) {
                            fps = parse_rational_fps(r).unwrap_or(fps);
                        }
                    }
                    Some("audio") => has_audio = true,
                    _ => {}
                }
            }
        }

        let duration_us = val
            .get("format")
            .and_then(|f| f.get("duration"))
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|d| d.is_finite() && *d >= 0.0)
            .map(|d| (d * 1_000_000.0).round() as i64)
            .unwrap_or(0);

        Ok(MediaProbeInfo {
            width,
            height,
            duration_us,
            fps: fps.clamp(1, 240),
            has_video,
            has_audio,
        })
    }

    pub fn extract_wav_48k_pcm24(&self, input: &Path, output_wav: &Path) -> Result<(), FfmpegError> {
        let out = Command::new(&self.ffmpeg)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(input)
            .args(["-vn", "-ar", "48000", "-ac", "1", "-c:a", "pcm_s24le"])
            .arg(output_wav)
            .output()?;
        if !out.status.success() {
            return Err(FfmpegError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        Ok(())
    }

    pub fn decode_video_frame_rgba(
        &self,
        input: &Path,
        source_us: i64,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, FfmpegError> {
        let sec = format!("{:.6}", (source_us.max(0) as f64) / 1_000_000.0);
        let scale = format!("{width}:{height}");
        let out = Command::new(&self.ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-ss", &sec, "-i"])
            .arg(input)
            .args([
                "-frames:v",
                "1",
                "-vf",
                &format!("scale={scale}"),
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-",
            ])
            .output()?;
        if !out.status.success() {
            return Err(FfmpegError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        Ok(out.stdout)
    }
}

fn parse_rational_fps(raw: &str) -> Option<i32> {
    let (num_s, den_s) = raw.split_once('/')?;
    let num: f64 = num_s.parse().ok()?;
    let den: f64 = den_s.parse().ok()?;
    if den <= 0.0 || !num.is_finite() {
        return None;
    }
    Some((num / den).round() as i32)
}

fn sidecar_path(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join(name);
    p.exists().then_some(p)
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

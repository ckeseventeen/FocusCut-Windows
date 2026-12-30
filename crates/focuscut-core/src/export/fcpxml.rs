use crate::constants::AppConstants;
use crate::model::{Project, Segment, SegmentStatus, Timeline, TrackType};
use std::path::Path;

pub struct FcpxmlExporter;

impl FcpxmlExporter {
    pub fn export(project: &Project, timeline: &Timeline, project_root: &Path, event_name: &str) -> String {
        let fps = project.canvas.fps.max(1) as i64;
        let frame_duration = format!("1/{fps}s");
        let source_dur = format_us(project.source_duration_us, fps);

        let primary_video = project
            .tracks
            .iter()
            .find(|t| t.track_type == TrackType::MacScreen)
            .or_else(|| project.tracks.iter().find(|t| t.track_type == TrackType::IosScreen))
            .or_else(|| project.tracks.iter().find(|t| t.track_type == TrackType::Camera));
        let audio_track = project.tracks.iter().find(|t| t.track_type == TrackType::Microphone);
        let primary = primary_video.or(audio_track);
        let primary_uri = primary
            .map(|t| path_to_file_uri(&project_root.join(&t.file)))
            .unwrap_or_else(|| path_to_file_uri(project_root));
        let has_video = primary_video.is_some();
        let separate_audio = match (primary_video, audio_track) {
            (Some(v), Some(a)) if a.file != v.file => Some(a),
            _ => None,
        };
        let primary_has_audio = primary.is_some_and(|t| {
            t.track_type == TrackType::Microphone || t.file.to_ascii_lowercase().ends_with(".wav")
        });

        let keeps: Vec<&Segment> = timeline
            .segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Keep && s.range().is_ordered())
            .collect();

        struct Plan<'a> {
            seg: &'a Segment,
            offset_f: i64,
            start_f: i64,
            dur_f: i64,
        }
        let mut plans = Vec::new();
        let mut cursor_f = 0i64;
        for seg in keeps {
            let start_f = frames_rounded(seg.source_start_us, fps);
            let dur_f = frames_rounded(seg.range().duration_us(), fps).max(1);
            plans.push(Plan {
                seg,
                offset_f: cursor_f,
                start_f,
                dur_f,
            });
            cursor_f += dur_f;
        }
        let total_dur = format_frames(cursor_f, fps);
        let root_name = project_root
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "FocusCut".into());
        let proj_name = project_root
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "FocusCut".into());

        let mut lines = vec![
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_string(),
            "<!DOCTYPE fcpxml>".to_string(),
            "<fcpxml version=\"1.10\">".to_string(),
            "  <resources>".to_string(),
            format!(
                "    <format id=\"r1\" name=\"FFVideoFormat{}p{}\" frameDuration=\"{}\" width=\"{}\" height=\"{}\" colorSpace=\"1-1-1 (Rec. 709)\"/>",
                project.canvas.height, fps, frame_duration, project.canvas.width, project.canvas.height
            ),
            format!(
                "    <asset id=\"r2\" name=\"{}\" start=\"0s\" duration=\"{}\" hasVideo=\"{}\" hasAudio=\"{}\" format=\"r1\">",
                escape_xml(&root_name),
                source_dur,
                i32::from(has_video),
                i32::from(primary_has_audio)
            ),
            format!("      <media-rep kind=\"original-media\" src=\"{}\"/>", escape_xml(&primary_uri)),
            "    </asset>".to_string(),
        ];

        if let Some(a) = separate_audio {
            let audio_uri = path_to_file_uri(&project_root.join(&a.file));
            lines.push(format!(
                "    <asset id=\"r3\" name=\"{}\" start=\"0s\" duration=\"{}\" hasVideo=\"0\" hasAudio=\"1\" audioSources=\"1\" audioChannels=\"1\" audioRate=\"{}\">",
                escape_xml(&a.id),
                source_dur,
                AppConstants::DEFAULT_AUDIO_SAMPLE_RATE
            ));
            lines.push(format!(
                "      <media-rep kind=\"original-media\" src=\"{}\"/>",
                escape_xml(&audio_uri)
            ));
            lines.push("    </asset>".to_string());
        }

        lines.push("  </resources>".into());
        lines.push("  <library>".into());
        lines.push(format!("    <event name=\"{}\">", escape_xml(event_name)));
        lines.push(format!("      <project name=\"{}\">", escape_xml(&proj_name)));
        lines.push(format!(
            "        <sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\">",
            total_dur
        ));
        lines.push("          <spine>".into());

        for p in plans {
            let offset_s = format_frames(p.offset_f, fps);
            let start_s = format_frames(p.start_f, fps);
            let dur_s = format_frames(p.dur_f, fps);
            let name = escape_xml(p.seg.reason.as_deref().unwrap_or(&p.seg.id));
            let nested_zooms: Vec<_> = timeline
                .zooms
                .iter()
                .filter(|z| p.seg.range().contains_range(z.range()))
                .collect();

            if nested_zooms.is_empty() && separate_audio.is_none() {
                lines.push(format!(
                    "            <asset-clip ref=\"r2\" offset=\"{offset_s}\" name=\"{name}\" start=\"{start_s}\" duration=\"{dur_s}\" format=\"r1\"/>"
                ));
            } else {
                lines.push(format!(
                    "            <asset-clip ref=\"r2\" offset=\"{offset_s}\" name=\"{name}\" start=\"{start_s}\" duration=\"{dur_s}\" format=\"r1\">"
                ));
                if let Some(a) = separate_audio {
                    let a_start = format_us((p.seg.source_start_us - a.start_offset_us).max(0), fps);
                    lines.push(format!(
                        "              <asset-clip ref=\"r3\" lane=\"-1\" offset=\"{start_s}\" name=\"{}\" start=\"{a_start}\" duration=\"{dur_s}\"/>",
                        escape_xml(&a.id)
                    ));
                }
                for z in nested_zooms {
                    let ms = format_us(z.source_start_us, fps);
                    let md = format_frames(frames_rounded(z.range().duration_us(), fps).max(1), fps);
                    let lbl = format!("Zoom {:.1}x ({:.2}, {:.2})", z.scale, z.target_point.x, z.target_point.y);
                    lines.push(format!(
                        "              <marker start=\"{ms}\" duration=\"{md}\" value=\"{}\"/>",
                        escape_xml(&lbl)
                    ));
                }
                lines.push("            </asset-clip>".into());
            }
        }

        lines.extend([
            "          </spine>".into(),
            "        </sequence>".into(),
            "      </project>".into(),
            "    </event>".into(),
            "  </library>".into(),
            "</fcpxml>".into(),
        ]);
        format!("{}\n", lines.join("\n"))
    }
}

fn frames_rounded(us: i64, fps: i64) -> i64 {
    if us <= 0 {
        0
    } else {
        ((us as i128 * fps as i128 + 500_000) / 1_000_000) as i64
    }
}

fn format_us(us: i64, fps: i64) -> String {
    format_frames(frames_rounded(us, fps), fps)
}

fn format_frames(frames: i64, fps: i64) -> String {
    if frames <= 0 {
        "0s".into()
    } else {
        format!("{frames}/{fps}s")
    }
}

fn path_to_file_uri(path: &Path) -> String {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        }
    });
    let mut raw = abs.to_string_lossy().replace('\\', "/");
    if let Some(stripped) = raw.strip_prefix("//?/") {
        raw = stripped.to_string();
    }
    let bytes = raw.as_bytes();
    let mut encoded = String::with_capacity(bytes.len() + 16);
    let mut i = 0;
    // Preserve Windows drive colon (e.g. `C:/...`).
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        encoded.push(bytes[0] as char);
        encoded.push(':');
        i = 2;
    }
    for &b in &bytes[i..] {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

mod commands_agent;
mod commands_media;
mod commands_pipeline;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "focuscut-cli", about = "FocusCut Windows headless editing & audit CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate a synthetic 4-track .focuscut sample package
    MakeSample {
        #[arg(long)]
        out: PathBuf,
    },
    /// Inspect project metadata, tracks, and derived status
    Inspect {
        #[arg(long)]
        project: PathBuf,
    },
    /// Validate data/timeline.json (read-only)
    Validate {
        #[arg(long)]
        project: PathBuf,
    },
    /// Measure track start-offset sync against expected.json
    MeasureSync {
        #[arg(long)]
        project: PathBuf,
    },
    /// Measure cut-seam audio peak jumps
    MeasureCuts {
        #[arg(long)]
        project: PathBuf,
    },
    /// Extract silences and generate transcript.json
    Transcribe {
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value = "silence")]
        engine: String,
        #[arg(long, default_value = "zh-CN")]
        language: String,
    },
    /// Run offline silence/filler/script rough cut or online LLM rough cut
    RoughCut {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        offline: bool,
        #[arg(long)]
        fillers: bool,
        #[arg(long)]
        script: bool,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long, default_value = "default")]
        account: String,
    },
    /// Export mp4, gif, fcpxml, or srt
    Export {
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value = "mp4")]
        format: String,
        #[arg(long, default_value = "1080p")]
        preset: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        measure: bool,
        #[arg(long)]
        normalize_loudness: bool,
    },
    /// Export read-only project context with dual SHA-256 fingerprints
    Context {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Validate or submit an Agent edit proposal JSON
    Plan {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        validate: bool,
        #[arg(long)]
        submit: bool,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        apply_all: bool,
    },
    /// Read-only audit of media, EDL, audio splices, zooms, redactions, and fillers
    Audit {
        #[arg(long)]
        project: PathBuf,
    },
    /// Generate cleaned subtitles JSON or .srt
    Subtitles {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        clean: bool,
        #[arg(long)]
        srt: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Generate video chapters JSON or YouTube timestamps
    Chapters {
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value = "json")]
        format: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Detect or trim idle gaps (no mouse activity + no speech)
    Idle {
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value_t = 1500)]
        threshold_ms: i64,
        #[arg(long, default_value_t = 400)]
        keep_ms: i64,
        #[arg(long)]
        apply: bool,
    },
    /// Export a single composited audit frame PNG
    Frame {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        source_ms: Option<i64>,
        #[arg(long)]
        output_ms: Option<i64>,
        #[arg(long)]
        zoom_none: bool,
        #[arg(long)]
        ocr: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Export a multi-frame storyboard contact sheet PNG
    Storyboard {
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value_t = 0)]
        from_ms: i64,
        #[arg(long, default_value_t = 20000)]
        to_ms: i64,
        #[arg(long, default_value_t = 3000)]
        every_ms: i64,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Export a 2-second WAV preview around a cut seam
    CutPreview {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        cut_index: usize,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Append a synthetic click/keystroke/bookmark event and optionally recluster zooms
    DeclareClick {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        t_ms: i64,
        #[arg(long)]
        x: f64,
        #[arg(long)]
        y: f64,
        #[arg(long = "type", default_value = "left_down")]
        event_type: String,
        #[arg(long)]
        key_combo: Option<String>,
        #[arg(long)]
        recluster: bool,
    },
}

pub fn print_json<T: serde::Serialize>(val: &T) -> Result<(), String> {
    let s = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    println!("{s}");
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let code = match cli.command {
        Commands::MakeSample { out } => commands_pipeline::make_sample(&out),
        Commands::Inspect { project } => commands_pipeline::inspect(&project),
        Commands::Validate { project } => commands_pipeline::validate(&project),
        Commands::MeasureSync { project } => commands_pipeline::measure_sync(&project),
        Commands::MeasureCuts { project } => commands_pipeline::measure_cuts(&project),
        Commands::Transcribe { project, engine, language } => {
            commands_pipeline::transcribe(&project, &engine, &language)
        }
        Commands::RoughCut { project, offline, fillers, script, model, endpoint, account } => {
            commands_pipeline::rough_cut(&project, offline, fillers, script, model, endpoint, &account).await
        }
        Commands::Export { project, format, preset, out, measure, normalize_loudness } => {
            commands_pipeline::export(&project, &format, &preset, &out, measure, normalize_loudness)
        }
        Commands::Context { project, out } => commands_agent::context(&project, out.as_deref()),
        Commands::Plan { project, file, validate: _, submit, apply, apply_all } => {
            commands_agent::plan(&project, &file, submit, apply, apply_all)
        }
        Commands::Audit { project } => commands_agent::audit(&project),
        Commands::Subtitles { project, clean, srt, out } => {
            commands_agent::subtitles(&project, clean, srt, out.as_deref())
        }
        Commands::Chapters { project, format, out } => {
            commands_agent::chapters(&project, &format, out.as_deref())
        }
        Commands::Idle { project, threshold_ms, keep_ms, apply } => {
            commands_agent::idle(&project, threshold_ms, keep_ms, apply)
        }
        Commands::Frame { project, source_ms, output_ms, zoom_none, ocr, out } => {
            commands_media::frame(&project, source_ms, output_ms, zoom_none, ocr, out.as_deref())
        }
        Commands::Storyboard { project, from_ms, to_ms, every_ms, out } => {
            commands_media::storyboard(&project, from_ms, to_ms, every_ms, out.as_deref())
        }
        Commands::CutPreview { project, cut_index, out } => {
            commands_media::cut_preview(&project, cut_index, out.as_deref())
        }
        Commands::DeclareClick { project, t_ms, x, y, event_type, key_combo, recluster } => {
            commands_media::declare_click(&project, t_ms, x, y, &event_type, key_combo, recluster)
        }
    };
    ExitCode::from(code)
}

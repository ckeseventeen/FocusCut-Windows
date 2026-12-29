/// All project-wide constants mirrored from macOS FocusCutCore `AppConstants.swift`.
/// Timestamps and durations are strictly `i64` microseconds (D2).
pub struct AppConstants;

impl AppConstants {
    // Capture
    pub const DEFAULT_FRAME_RATE: i32 = 60;
    pub const MOVIE_FRAGMENT_INTERVAL_US: i64 = 2_000_000;

    // Audio
    pub const DEFAULT_AUDIO_SAMPLE_RATE: u32 = 48_000;
    pub const AUDIO_CROSSFADE_US: i64 = 20_000;
    pub const SILENCE_FRAME_WINDOW_US: i64 = 10_000;
    pub const SILENCE_FRAME_HOP_US: i64 = 5_000;
    pub const SILENCE_MIN_DURATION_US: i64 = 140_000;
    pub const SILENCE_GLITCH_MERGE_US: i64 = 20_000;
    pub const SILENCE_THRESHOLD_DBFS: f64 = -38.0;
    pub const SILENCE_MIN_DYNAMIC_RANGE_DB: f64 = 10.0;
    pub const SILENCE_SNAP_SEARCH_RADIUS_US: i64 = 20_000;
    pub const AUTO_CUT_MIN_SILENCE_US: i64 = 900_000;
    pub const BREATH_MIN_US: i64 = 120_000;
    pub const BREATH_MAX_US: i64 = 200_000;
    pub const BREATH_DEFAULT_US: i64 = 160_000;

    // Auto zoom & cursor
    pub const ZOOM_MIN_SCALE: f64 = 1.0;
    pub const ZOOM_MAX_SCALE: f64 = 3.0;
    pub const ZOOM_DEFAULT_SCALE: f64 = 1.6;
    pub const ZOOM_MANUAL_MIN_SCALE: f64 = 1.1;
    pub const ZOOM_SCALE_STEP: f64 = 0.2;
    pub const ZOOM_SCALE_PRESETS: &'static [f64] = &[1.2, 1.4, 1.6, 2.0, 2.4];
    pub const ZOOM_TRANSITION_US: i64 = 450_000;
    pub const ZOOM_CLUSTER_RADIUS: f64 = 0.06;
    pub const ZOOM_CLUSTER_WINDOW_US: i64 = 600_000;
    pub const ZOOM_MIN_GAP_US: i64 = 800_000;
    pub const ZOOM_HOLD_PADDING_US: i64 = 600_000;
    pub const ZOOM_BOOKMARK_DURATION_US: i64 = 2_400_000;
    pub const SPRING_NATURAL_FREQUENCY: f64 = 10.0;
    pub const SPRING_DAMPING_RATIO: f64 = 1.0;
    pub const CURSOR_MAX_DEVIATION: f64 = 0.01;
    pub const CURSOR_CLICK_RIPPLE_DURATION_US: i64 = 350_000;
    pub const KEYSTROKE_DISPLAY_DURATION_US: i64 = 1_400_000;

    // Disk preflight & export
    pub const DEFAULT_PREFLIGHT_DURATION_MINUTES: i64 = 10;
    pub const MINIMUM_RECORDING_DISK_BYTES: u64 = 500_000_000;
    pub const PORTRAIT_MIN_SCALE: f64 = 0.15;
    pub const PORTRAIT_DEFAULT_SCALE: f64 = 0.28;
    pub const PORTRAIT_MAX_SCALE: f64 = 0.60;
    pub const MAC_SCREEN_BYTES_PER_MINUTE: u64 = 900_000_000;
    pub const IOS_SCREEN_BYTES_PER_MINUTE: u64 = 600_000_000;
    pub const CAMERA_BYTES_PER_MINUTE: u64 = 400_000_000;
    pub const MICROPHONE_BYTES_PER_MINUTE: u64 = 30_000_000;
    pub const EXPORT_1080P_BYTES_PER_MINUTE: u64 = 180_000_000;
    pub const EXPORT_4K_BYTES_PER_MINUTE: u64 = 480_000_000;
    pub const EXPORT_GIF_BYTES_PER_MINUTE: u64 = 45_000_000;
    pub const GIF_DEFAULT_FPS: u32 = 15;

    // AI & credentials
    pub const LLM_MAX_CALLS_PER_SESSION: usize = 20;
    pub const LLM_MAX_RETRIES: usize = 2;
    pub const LLM_KEYCHAIN_SERVICE: &'static str = "local.focuscut.llm";
    pub const DEFAULT_LLM_ENDPOINT: &'static str = "https://api.openai.com/v1/chat/completions";
    pub const DEFAULT_LLM_MODEL: &'static str = "gpt-4o-mini";

    // External import
    pub const DEFAULT_IMPORTED_IMAGE_DURATION_US: i64 = 10_000_000;

    // Snapshots
    pub const SNAPSHOT_RETENTION_COUNT: usize = 50;

    // Teleprompter & script alignment
    pub const PROMPTER_DEFAULT_WPM: i32 = 180;
    pub const PROMPTER_HOLD_THRESHOLD_US: i64 = 2_500_000;
    pub const PROMPTER_REENTRY_WINDOW_SENTENCES: usize = 3;
    pub const PROMPTER_MIN_ANCHOR_MATCH_RATIO: f64 = 0.45;
    pub const PROMPTER_HUD_DEFAULT_WIDTH: f64 = 580.0;
    pub const PROMPTER_HUD_DEFAULT_HEIGHT: f64 = 220.0;
    pub const PROMPTER_HUD_MIN_WIDTH: f64 = 420.0;
    pub const PROMPTER_HUD_MAX_WIDTH: f64 = 960.0;
    pub const PROMPTER_HUD_MIN_HEIGHT: f64 = 140.0;
    pub const PROMPTER_HUD_MAX_HEIGHT: f64 = 520.0;
    pub const PROMPTER_DEFAULT_FONT_SIZE: f64 = 16.0;
    pub const PROMPTER_MIN_FONT_SIZE: f64 = 13.0;
    pub const PROMPTER_MAX_FONT_SIZE: f64 = 26.0;
    pub const PROMPTER_SOFT_CLAUSE_MAX_CHARS: usize = 56;

    // Loudness & smart avoidance
    pub const AUDIO_TARGET_LUFS: f64 = -14.0;
    pub const AUDIO_TRUE_PEAK_LIMIT_DBFS: f64 = -1.0;
    pub const ZOOM_PORTRAIT_AVOID_PADDING: f64 = 0.04;

    // Cursor idle fade, portrait shrink & idle gaps
    pub const CURSOR_IDLE_FADE_DELAY_US: i64 = 2_500_000;
    pub const CURSOR_IDLE_FADE_DURATION_US: i64 = 400_000;
    pub const PORTRAIT_ZOOM_SHRINK_SCALE: f64 = 0.72;
    pub const IDLE_GAP_MIN_DURATION_US: i64 = 1_500_000;
    pub const IDLE_GAP_KEEP_PADDING_US: i64 = 400_000;
    pub const IDLE_ACTIVITY_PADDING_US: i64 = 500_000;
    pub const ZOOM_MIN_EFFECTIVE_DURATION_US: i64 = 900_000;
    pub const ZOOM_AUDIT_MAX_RECOMMENDED_SCALE: f64 = 2.2;

    // Subtitles, fillers, chapters & agent guardrails
    pub const SUBTITLE_PAUSE_BREAK_US: i64 = 350_000;
    pub const SUBTITLE_MAX_CJK_CHARS_PER_CUE: usize = 18;
    pub const SUBTITLE_MAX_LATIN_CHARS_PER_CUE: usize = 42;
    pub const SUBTITLE_MAX_CUE_DURATION_US: i64 = 5_000_000;
    pub const CHAPTER_DEFAULT_GAP_US: i64 = 3_000_000;
    pub const PROPOSAL_MAX_AUTO_CUT_US: i64 = 30_000_000;
    pub const STUTTER_REPEAT_MAX_GAP_US: i64 = 600_000;

    // Package format
    pub const SCHEMA_VERSION: i32 = 1;

    // Audio measurement limits
    pub const SYNC_TOLERANCE_US: i64 = 1_000;
    pub const CUT_JUMP_LIMIT_DB: f64 = 3.0;
}

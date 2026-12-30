use crate::constants::AppConstants;
use crate::model::{MouseEvent, MouseEventType};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorSample {
    pub t_us: i64,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CursorState {
    pub x: f64,
    pub y: f64,
    pub click_ripple_progress: Option<f64>,
    pub active_keystroke: Option<String>,
    pub opacity: f64,
}

pub struct CursorSmoother;

impl CursorSmoother {
    pub fn smooth_path(samples: &[CursorSample], max_deviation: f64) -> Vec<CursorSample> {
        if samples.len() < 3 {
            return samples.to_vec();
        }
        let limit = max_deviation.max(0.0);
        let n = samples.len();
        let mut out = Vec::with_capacity(n);
        for (i, origin) in samples.iter().enumerate() {
            if i == 0 || i == n - 1 {
                out.push(*origin);
                continue;
            }
            let p0 = samples[i.saturating_sub(2)];
            let p1 = samples[i - 1];
            let p3 = samples[i + 1];
            let p4 = samples[(i + 2).min(n - 1)];

            let mid_x = (p1.x + p3.x) * 0.5 - ((p0.x - p1.x) + (p4.x - p3.x)) * 0.0625;
            let mid_y = (p1.y + p3.y) * 0.5 - ((p0.y - p1.y) + (p4.y - p3.y)) * 0.0625;
            let mut sx = origin.x * 0.55 + mid_x * 0.45;
            let mut sy = origin.y * 0.55 + mid_y * 0.45;
            let dx = sx - origin.x;
            let dy = sy - origin.y;
            let dist = dx.hypot(dy);
            if dist > limit && dist > 0.0 {
                let ratio = limit / dist;
                sx = origin.x + dx * ratio;
                sy = origin.y + dy * ratio;
            }
            out.push(CursorSample {
                t_us: origin.t_us,
                x: sx.clamp(0.0, 1.0),
                y: sy.clamp(0.0, 1.0),
            });
        }
        out
    }

    pub fn smoothed_samples(events: &[MouseEvent]) -> Vec<CursorSample> {
        let mut raw: Vec<CursorSample> = events
            .iter()
            .filter(|e| {
                matches!(
                    e.event_type,
                    MouseEventType::Move
                        | MouseEventType::LeftDown
                        | MouseEventType::LeftUp
                        | MouseEventType::Scroll
                )
            })
            .map(|e| CursorSample {
                t_us: e.t_us,
                x: e.x,
                y: e.y,
            })
            .collect();
        raw.sort_by_key(|s| s.t_us);
        Self::smooth_path(&raw, AppConstants::CURSOR_MAX_DEVIATION)
    }

    pub fn state(
        at_us: i64,
        events: &[MouseEvent],
        precomputed: Option<&[CursorSample]>,
        idle_fade_enabled: bool,
    ) -> Option<CursorState> {
        let owned;
        let samples = match precomputed {
            Some(s) => s,
            None => {
                owned = Self::smoothed_samples(events);
                &owned
            }
        };
        let mut keystroke = None;
        let mut latest_key_t = -1i64;
        for ev in events {
            if ev.event_type == MouseEventType::KeyDown {
                let elapsed = at_us - ev.t_us;
                if (0..=AppConstants::KEYSTROKE_DISPLAY_DURATION_US).contains(&elapsed)
                    && ev.t_us >= latest_key_t
                {
                    if let Some(combo) = &ev.key_combo {
                        if !combo.is_empty() {
                            latest_key_t = ev.t_us;
                            keystroke = Some(combo.clone());
                        }
                    }
                }
            }
        }

        if samples.is_empty() {
            return keystroke.map(|active_keystroke| CursorState {
                x: 0.5,
                y: 0.5,
                click_ripple_progress: None,
                active_keystroke: Some(active_keystroke),
                opacity: 0.0,
            });
        }
        let (cx, cy) = interpolate(at_us, samples);

        let mut ripple = None;
        for ev in events {
            if ev.event_type == MouseEventType::LeftDown {
                let elapsed = at_us - ev.t_us;
                if (0..=AppConstants::CURSOR_CLICK_RIPPLE_DURATION_US).contains(&elapsed) {
                    ripple = Some(elapsed as f64 / AppConstants::CURSOR_CLICK_RIPPLE_DURATION_US as f64);
                }
            }
        }

        let opacity = if idle_fade_enabled {
            compute_idle_opacity(at_us, events, samples)
        } else {
            1.0
        };

        Some(CursorState {
            x: cx,
            y: cy,
            click_ripple_progress: ripple,
            active_keystroke: keystroke,
            opacity,
        })
    }
}

fn compute_idle_opacity(at_us: i64, events: &[MouseEvent], samples: &[CursorSample]) -> f64 {
    let mut last_active = samples[0].t_us;
    let mut last_moved = samples[0];
    for s in samples {
        if s.t_us > at_us {
            break;
        }
        if (s.x - last_moved.x).hypot(s.y - last_moved.y) >= 0.003 {
            last_active = last_active.max(s.t_us);
            last_moved = *s;
        }
    }
    for ev in events {
        if ev.t_us <= at_us
            && matches!(
                ev.event_type,
                MouseEventType::LeftDown | MouseEventType::LeftUp | MouseEventType::Scroll
            )
        {
            last_active = last_active.max(ev.t_us);
        }
    }
    let idle = at_us - last_active;
    if idle <= AppConstants::CURSOR_IDLE_FADE_DELAY_US {
        return 1.0;
    }
    let ramp = (idle - AppConstants::CURSOR_IDLE_FADE_DELAY_US) as f64
        / AppConstants::CURSOR_IDLE_FADE_DURATION_US.max(1) as f64;
    (1.0 - ramp).clamp(0.0, 1.0)
}

fn interpolate(at_us: i64, samples: &[CursorSample]) -> (f64, f64) {
    if at_us <= samples[0].t_us {
        return (samples[0].x, samples[0].y);
    }
    if at_us >= samples[samples.len() - 1].t_us {
        let last = samples[samples.len() - 1];
        return (last.x, last.y);
    }
    let mut low = 0usize;
    let mut high = samples.len() - 1;
    while low < high {
        let mid = low + (high - low) / 2;
        if samples[mid].t_us <= at_us {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let next = samples[low];
    let prev = samples[low.saturating_sub(1)];
    let span = next.t_us - prev.t_us;
    if span <= 0 {
        return (next.x, next.y);
    }
    let t = (at_us - prev.t_us) as f64 / span as f64;
    (prev.x + (next.x - prev.x) * t, prev.y + (next.y - prev.y) * t)
}

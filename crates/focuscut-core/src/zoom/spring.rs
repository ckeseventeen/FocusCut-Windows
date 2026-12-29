use crate::constants::AppConstants;
use crate::model::{TargetPoint, Zoom};

pub struct SpringInterpolator;

impl SpringInterpolator {
    pub fn evaluate(progress: f64, damping_ratio: f64, natural_frequency: f64) -> f64 {
        if progress <= 0.0 {
            return 0.0;
        }
        if progress >= 1.0 {
            return 1.0;
        }
        let omega = natural_frequency.max(0.1);
        let zeta = damping_ratio.max(0.1);
        let raw = |t: f64| {
            if (zeta - 1.0).abs() < 1e-6 {
                1.0 - (1.0 + omega * t) * (-omega * t).exp()
            } else if zeta < 1.0 {
                let s = (1.0 - zeta * zeta).sqrt();
                let damped = omega * s;
                let decay = (-zeta * omega * t).exp();
                let trig = (damped * t).cos() + (zeta / s) * (damped * t).sin();
                1.0 - decay * trig
            } else {
                let root = (zeta * zeta - 1.0).sqrt();
                let r1 = -omega * (zeta - root);
                let r2 = -omega * (zeta + root);
                let c1 = r2 / (r2 - r1);
                let c2 = -r1 / (r2 - r1);
                1.0 - c1 * (r1 * t).exp() - c2 * (r2 * t).exp()
            }
        };
        let end_val = raw(1.0);
        if end_val.abs() <= 1e-9 {
            progress
        } else {
            raw(progress) / end_val
        }
    }

    pub fn evaluate_default(progress: f64) -> f64 {
        Self::evaluate(
            progress,
            AppConstants::SPRING_DAMPING_RATIO,
            AppConstants::SPRING_NATURAL_FREQUENCY,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvaluatedZoom {
    pub scale: f64,
    pub target: TargetPoint,
}

pub struct ZoomEvaluator;

impl ZoomEvaluator {
    pub fn evaluate(at_us: i64, zooms: &[Zoom]) -> EvaluatedZoom {
        let resting = EvaluatedZoom {
            scale: AppConstants::ZOOM_MIN_SCALE,
            target: TargetPoint { x: 0.5, y: 0.5 },
        };
        let Some(zoom) = zooms.iter().find(|z| z.range().contains_us(at_us)) else {
            return resting;
        };
        let total = (zoom.source_end_us - zoom.source_start_us).max(1);
        let eff = AppConstants::ZOOM_TRANSITION_US.min(total / 2);
        if eff <= 0 {
            return EvaluatedZoom {
                scale: zoom.scale,
                target: zoom.target_point,
            };
        }
        let into = at_us - zoom.source_start_us;
        let out_of = zoom.source_end_us - at_us;
        let linear = (into.min(out_of) as f64 / eff as f64).clamp(0.0, 1.0);
        let factor = SpringInterpolator::evaluate_default(linear);
        EvaluatedZoom {
            scale: AppConstants::ZOOM_MIN_SCALE + (zoom.scale - AppConstants::ZOOM_MIN_SCALE) * factor,
            target: TargetPoint {
                x: 0.5 + (zoom.target_point.x - 0.5) * factor,
                y: 0.5 + (zoom.target_point.y - 0.5) * factor,
            },
        }
    }
}

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MouseEvent {
    pub t_us: i64,
    #[serde(rename = "type")]
    pub event_type: MouseEventType,
    pub x: f64,
    pub y: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_combo: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseEventType {
    #[serde(rename = "move")]
    Move,
    #[serde(rename = "left_down")]
    LeftDown,
    #[serde(rename = "left_up")]
    LeftUp,
    #[serde(rename = "scroll")]
    Scroll,
    #[serde(rename = "key_down")]
    KeyDown,
    #[serde(rename = "zoom_bookmark")]
    ZoomBookmark,
}

impl MouseEventType {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "move" => Some(Self::Move),
            "left_down" => Some(Self::LeftDown),
            "left_up" => Some(Self::LeftUp),
            "scroll" => Some(Self::Scroll),
            "key_down" => Some(Self::KeyDown),
            "zoom_bookmark" => Some(Self::ZoomBookmark),
            _ => None,
        }
    }
}

#[derive(Debug, Error)]
pub enum MouseEventJsonlError {
    #[error("mouse event encoding failed at tUs={t_us}: {reason}")]
    EncodingFailed { t_us: i64, reason: String },
    #[error("malformed mouse_events.jsonl at line {line}: {reason}")]
    MalformedLine { line: usize, reason: String },
}

pub struct MouseEventJsonl;

impl MouseEventJsonl {
    pub fn encode(events: &[MouseEvent]) -> Result<String, MouseEventJsonlError> {
        if events.is_empty() {
            return Ok(String::new());
        }
        let mut lines = Vec::with_capacity(events.len());
        for ev in events {
            let line = serde_json::to_string(ev).map_err(|e| MouseEventJsonlError::EncodingFailed {
                t_us: ev.t_us,
                reason: e.to_string(),
            })?;
            lines.push(line);
        }
        Ok(format!("{}\n", lines.join("\n")))
    }

    pub fn decode(text: &str) -> Result<Vec<MouseEvent>, MouseEventJsonlError> {
        let mut events = Vec::new();
        for (idx, raw) in text.split('\n').enumerate() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let ev: MouseEvent =
                serde_json::from_str(line).map_err(|e| MouseEventJsonlError::MalformedLine {
                    line: idx + 1,
                    reason: e.to_string(),
                })?;
            events.push(ev);
        }
        Ok(events)
    }
}

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WavError {
    #[error("invalid WAV file: {0}")]
    InvalidFormat(String),
    #[error("unsupported bits per sample: {0} (expected 16 or 24)")]
    UnsupportedBitDepth(u16),
    #[error("WAV payload exceeds 4GB RIFF limit ({0} bytes)")]
    FileTooLarge(usize),
}

/// Signed integer PCM WAV representation (16-bit or 24-bit stored in `i32`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmWaveFile {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub samples: Vec<i32>,
}

impl PcmWaveFile {
    pub fn frame_count(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / self.channels as usize
        }
    }

    pub fn full_scale(&self) -> f64 {
        if self.bits_per_sample == 16 {
            32_768.0
        } else {
            8_388_608.0
        }
    }

    pub fn duration_us(&self) -> i64 {
        if self.sample_rate == 0 {
            return 0;
        }
        ((self.frame_count() as i128 * 1_000_000) / self.sample_rate as i128) as i64
    }

    pub fn frame_index_for_us(&self, us: i64) -> usize {
        if us <= 0 || self.sample_rate == 0 {
            return 0;
        }
        ((us as i128 * self.sample_rate as i128) / 1_000_000) as usize
    }

    pub fn peak(&self, start_frame: usize, end_frame: usize) -> i32 {
        let ch = self.channels as usize;
        if ch == 0 || start_frame >= end_frame {
            return 0;
        }
        let e = end_frame.saturating_mul(ch).min(self.samples.len());
        let s = start_frame.saturating_mul(ch).min(e);
        self.samples[s..e]
            .iter()
            .map(|v| v.saturating_abs())
            .max()
            .unwrap_or(0)
    }

    pub fn decode(data: &[u8]) -> Result<Self, WavError> {
        if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
            return Err(WavError::InvalidFormat("missing RIFF/WAVE header".into()));
        }

        let mut offset = 12usize;
        let mut fmt: Option<(u16, u16, u32, u16)> = None;
        let mut pcm_bytes: Option<&[u8]> = None;

        while offset + 8 <= data.len() {
            let chunk_id = &data[offset..offset + 4];
            let chunk_size = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
            let body_start = offset + 8;
            let body_end = body_start.saturating_add(chunk_size).min(data.len());
            if chunk_id == b"fmt " && body_end - body_start >= 16 {
                let audio_format = u16::from_le_bytes(data[body_start..body_start + 2].try_into().unwrap());
                let channels = u16::from_le_bytes(data[body_start + 2..body_start + 4].try_into().unwrap());
                let sample_rate = u32::from_le_bytes(data[body_start + 4..body_start + 8].try_into().unwrap());
                let bits = u16::from_le_bytes(data[body_start + 14..body_start + 16].try_into().unwrap());
                fmt = Some((audio_format, channels, sample_rate, bits));
            } else if chunk_id == b"data" {
                pcm_bytes = Some(&data[body_start..body_end]);
            }
            let Some(next) = body_start
                .checked_add(chunk_size)
                .and_then(|v| v.checked_add(chunk_size % 2))
            else {
                break;
            };
            offset = next;
        }

        let (audio_format, channels, sample_rate, bits_per_sample) =
            fmt.ok_or_else(|| WavError::InvalidFormat("missing fmt chunk".into()))?;
        if audio_format != 1 && audio_format != 0xFFFE {
            return Err(WavError::InvalidFormat(format!(
                "unsupported audio format {audio_format}, expected PCM"
            )));
        }
        if channels == 0 || sample_rate == 0 {
            return Err(WavError::InvalidFormat("invalid channel count or sample rate".into()));
        }
        let raw = pcm_bytes.ok_or_else(|| WavError::InvalidFormat("missing data chunk".into()))?;

        let samples = match bits_per_sample {
            16 => raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as i32)
                .collect(),
            24 => raw
                .as_chunks::<3>()
                .0
                .iter()
                .map(|b| {
                    let v = (b[0] as i32) | ((b[1] as i32) << 8) | ((b[2] as i32) << 16);
                    if (v & 0x0080_0000) != 0 {
                        v | !0x00FF_FFFF
                    } else {
                        v
                    }
                })
                .collect(),
            other => return Err(WavError::UnsupportedBitDepth(other)),
        };

        Ok(Self {
            sample_rate,
            channels,
            bits_per_sample,
            samples,
        })
    }

    pub fn try_encode(&self) -> Result<Vec<u8>, WavError> {
        let bytes_per_sample = if self.bits_per_sample == 16 { 2usize } else { 3usize };
        let data_size = self
            .samples
            .len()
            .checked_mul(bytes_per_sample)
            .ok_or(WavError::FileTooLarge(usize::MAX))?;
        let riff_size = (data_size as u64)
            .checked_add(36)
            .ok_or(WavError::FileTooLarge(data_size))?;
        if riff_size > u32::MAX as u64 {
            return Err(WavError::FileTooLarge(data_size));
        }
        let block_align = self.channels as u32 * bytes_per_sample as u32;
        let byte_rate = self.sample_rate * block_align;
        let mut out = Vec::with_capacity(44 + data_size);

        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(riff_size as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&self.channels.to_le_bytes());
        out.extend_from_slice(&self.sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&(block_align as u16).to_le_bytes());
        out.extend_from_slice(&(if self.bits_per_sample == 16 { 16u16 } else { 24u16 }).to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data_size as u32).to_le_bytes());

        if self.bits_per_sample == 16 {
            for &s in &self.samples {
                let c = s.clamp(-32_768, 32_767) as i16;
                out.extend_from_slice(&c.to_le_bytes());
            }
        } else {
            for &s in &self.samples {
                let c = s.clamp(-8_388_608, 8_388_607);
                out.push((c & 0xFF) as u8);
                out.push(((c >> 8) & 0xFF) as u8);
                out.push(((c >> 16) & 0xFF) as u8);
            }
        }
        Ok(out)
    }

    pub fn encode(&self) -> Vec<u8> {
        self.try_encode()
            .expect("WAV payload exceeds 4GB RIFF limit; use try_encode() for fallible encoding")
    }
}

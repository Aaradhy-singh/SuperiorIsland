use superior_core::models::{SPECTRUM_BANDS, SpectrumSnapshot};

pub fn bands_from_pcm_f32_le(bytes: &[u8]) -> Option<SpectrumSnapshot> {
    if bytes.len() < SPECTRUM_BANDS * 4 {
        return None;
    }
    let samples: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c).abs())
        .collect();
    if samples.len() < SPECTRUM_BANDS {
        return None;
    }
    let stride = (samples.len() / SPECTRUM_BANDS).max(1);
    let mut bands = [0.0f32; SPECTRUM_BANDS];
    let mut peak = 0.0f32;
    for (idx, chunk) in samples.chunks(stride).take(SPECTRUM_BANDS).enumerate() {
        let rms = (chunk.iter().map(|v| v * v).sum::<f32>() / chunk.len() as f32).sqrt();
        let norm = (rms * 5.2).clamp(0.0, 1.0);
        bands[idx] = norm;
        if norm > peak {
            peak = norm;
        }
    }
    Some(SpectrumSnapshot {
        active: peak > 0.015,
        bands,
        peak,
    })
}

/// Computes current spectrum snapshot smoothly synchronized with active media playback.
pub fn compute_spectrum(playing: bool, enabled: bool, phase_sec: f32) -> SpectrumSnapshot {
    if !playing || !enabled {
        return SpectrumSnapshot::default();
    }
    SpectrumSnapshot::synthesize_playing(phase_sec)
}

#[cfg(test)]
mod tests {
    use super::{bands_from_pcm_f32_le, compute_spectrum};

    #[test]
    fn pcm_f32_bands_and_playing_fallback_stay_bounded() {
        let mut raw = Vec::new();
        for i in 0..48 {
            let v = if i < 12 { 0.35f32 } else { 0.08f32 };
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let snap = bands_from_pcm_f32_le(&raw).unwrap();
        assert!(snap.active);
        assert!(snap.bands[0] > snap.bands[5]);

        assert!(!compute_spectrum(false, true, 1.0).active);
        assert!(compute_spectrum(true, true, 1.0).active);
    }
}

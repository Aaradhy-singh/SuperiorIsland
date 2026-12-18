use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX,
    WAVEFORMATEXTENSIBLE, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::core::GUID;

pub const SPECTRUM_BANDS: usize = 12;
const FFT_SIZE: usize = 512;
const WAVE_FORMAT_PCM_TAG: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumSnapshot {
    pub active: bool,
    pub bands: [f32; SPECTRUM_BANDS],
    pub peak: f32,
}

impl Default for SpectrumSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            bands: [0.0; SPECTRUM_BANDS],
            peak: 0.0,
        }
    }
}

enum WorkerCommand {
    SetActive(bool),
    Shutdown,
}

pub struct SpectrumClient {
    sender: Sender<WorkerCommand>,
    desired_active: Arc<AtomicBool>,
    snapshot: Arc<Mutex<SpectrumSnapshot>>,
}

impl SpectrumClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let desired_active = Arc::new(AtomicBool::new(false));
        let snapshot = Arc::new(Mutex::new(SpectrumSnapshot::default()));
        let worker_snapshot = Arc::clone(&snapshot);

        let worker = crate::modules::spawn_isolated_worker(
            "spectrum",
            "superior-spectrum",
            notify_hwnd,
            notify_message,
            move || {
                let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let mut active = false;
                let mut capture: Option<LoopbackCapture> = None;
                let mut smoothed = [0.0f32; SPECTRUM_BANDS];
                let mut ring = vec![0.0f32; FFT_SIZE];

                loop {
                    let cmd = if active {
                        match receiver.recv_timeout(Duration::from_millis(28)) {
                            Ok(cmd) => Some(cmd),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match receiver.recv() {
                            Ok(cmd) => Some(cmd),
                            Err(_) => break,
                        }
                    };

                    if let Some(cmd) = cmd {
                        match cmd {
                            WorkerCommand::SetActive(next) => {
                                active = next;
                                if !active {
                                    capture = None;
                                    smoothed = [0.0; SPECTRUM_BANDS];
                                    ring.fill(0.0);
                                    crate::modules::publish_if_changed(
                                        &worker_snapshot,
                                        SpectrumSnapshot::default(),
                                        notify_hwnd,
                                        notify_message,
                                    );
                                    continue;
                                }
                            }
                            WorkerCommand::Shutdown => break,
                        }
                    }

                    if !active || !com_ok {
                        continue;
                    }

                    if capture.is_none() {
                        capture = LoopbackCapture::open().ok();
                    }

                    let mut target = [0.0f32; SPECTRUM_BANDS];
                    let mut sample_rate = 48_000u32;
                    let mut got_audio = false;

                    if let Some(cap) = capture.as_mut() {
                        sample_rate = cap.sample_rate;
                        match cap.drain_into(&mut ring) {
                            Ok(has_signal) => got_audio = has_signal,
                            Err(_) => {
                                // Endpoint reset or device removed: re-open next tick.
                                capture = None;
                            }
                        }
                    }

                    if got_audio {
                        target = compute_bands_from_mono(&ring, sample_rate);
                    }

                    let mut peak = 0.0f32;
                    for (cur, dst) in smoothed.iter_mut().zip(target.iter()) {
                        let alpha = if *dst > *cur { 0.58 } else { 0.22 };
                        *cur += (*dst - *cur) * alpha;
                        if *cur < 0.01 {
                            *cur = 0.0;
                        }
                        peak = peak.max(*cur);
                    }

                    crate::modules::publish_if_changed(
                        &worker_snapshot,
                        SpectrumSnapshot {
                            active: true,
                            bands: smoothed,
                            peak,
                        },
                        notify_hwnd,
                        notify_message,
                    );
                }

                drop(capture);
                if com_ok {
                    unsafe { CoUninitialize() };
                }
            },
        );

        (
            Self {
                sender,
                desired_active,
                snapshot,
            },
            worker,
        )
    }

    pub fn set_active(&self, active: bool) {
        let prev = self.desired_active.swap(active, Ordering::SeqCst);
        if prev != active {
            let _ = self.sender.send(WorkerCommand::SetActive(active));
        }
    }

    pub fn snapshot(&self) -> SpectrumSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

#[derive(Clone, Copy)]
enum SampleFormat {
    Float32,
    Pcm16,
}

struct LoopbackCapture {
    audio_client: IAudioClient,
    capture_client: IAudioCaptureClient,
    sample_rate: u32,
    channels: usize,
    format: SampleFormat,
}

impl LoopbackCapture {
    fn open() -> windows::core::Result<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let mix_ptr = audio_client.GetMixFormat()?;
            if mix_ptr.is_null() {
                return Err(windows::core::Error::from_win32());
            }

            let mix = std::ptr::read_unaligned(mix_ptr);
            let sample_rate = mix.nSamplesPerSec.max(8_000);
            let channels = mix.nChannels.max(1) as usize;
            let format = detect_sample_format(mix_ptr, &mix);

            let init_res = audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                200_000,
                0,
                mix_ptr,
                None,
            );
            CoTaskMemFree(Some(mix_ptr.cast()));
            init_res?;

            let Some(format) = format else {
                return Err(windows::core::Error::from_win32());
            };
            let capture_client: IAudioCaptureClient = audio_client.GetService()?;
            audio_client.Start()?;

            Ok(Self {
                audio_client,
                capture_client,
                sample_rate,
                channels,
                format,
            })
        }
    }

    fn drain_into(&mut self, ring: &mut [f32]) -> windows::core::Result<bool> {
        let mut any_non_silent = false;
        unsafe {
            loop {
                let next_frames = self.capture_client.GetNextPacketSize()?;
                if next_frames == 0 {
                    break;
                }
                let mut data_ptr = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                self.capture_client.GetBuffer(
                    &mut data_ptr,
                    &mut frames,
                    &mut flags,
                    None,
                    None,
                )?;

                let silent =
                    (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();
                if silent {
                    push_silence(ring, frames as usize);
                } else {
                    any_non_silent = true;
                    push_interleaved_samples(
                        ring,
                        data_ptr,
                        frames as usize,
                        self.channels,
                        self.format,
                    );
                }
                self.capture_client.ReleaseBuffer(frames)?;
            }
        }
        Ok(any_non_silent)
    }
}

impl Drop for LoopbackCapture {
    fn drop(&mut self) {
        unsafe {
            let _ = self.audio_client.Stop();
        }
    }
}

unsafe fn detect_sample_format(
    ptr: *const WAVEFORMATEX,
    base: &WAVEFORMATEX,
) -> Option<SampleFormat> {
    if base.wFormatTag == WAVE_FORMAT_IEEE_FLOAT_TAG && base.wBitsPerSample == 32 {
        return Some(SampleFormat::Float32);
    }
    if base.wFormatTag == WAVE_FORMAT_PCM_TAG && base.wBitsPerSample == 16 {
        return Some(SampleFormat::Pcm16);
    }
    if base.wFormatTag == WAVE_FORMAT_EXTENSIBLE_TAG {
        let ext = unsafe { std::ptr::read_unaligned(ptr.cast::<WAVEFORMATEXTENSIBLE>()) };
        let subformat = ext.SubFormat;
        if subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && base.wBitsPerSample == 32 {
            return Some(SampleFormat::Float32);
        }
        if subformat == KSDATAFORMAT_SUBTYPE_PCM && base.wBitsPerSample == 16 {
            return Some(SampleFormat::Pcm16);
        }
    }
    None
}

fn push_silence(ring: &mut [f32], frames: usize) {
    let n = ring.len();
    if frames >= n {
        ring.fill(0.0);
    } else if frames > 0 {
        ring.copy_within(frames.., 0);
        ring[n - frames..].fill(0.0);
    }
}

unsafe fn push_interleaved_samples(
    ring: &mut [f32],
    data_ptr: *const u8,
    frames: usize,
    channels: usize,
    format: SampleFormat,
) {
    let take = frames.min(ring.len());
    let skip_frames = frames - take;
    if take == 0 {
        return;
    }

    let n = ring.len();
    ring.copy_within(take.., 0);
    let dst = &mut ring[n - take..];

    match format {
        SampleFormat::Float32 => {
            let src =
                unsafe { std::slice::from_raw_parts(data_ptr.cast::<f32>(), frames * channels) };
            for (i, out) in dst.iter_mut().enumerate() {
                let base = (skip_frames + i) * channels;
                let sum: f32 = src[base..base + channels].iter().copied().sum();
                *out = sum / channels as f32;
            }
        }
        SampleFormat::Pcm16 => {
            let src =
                unsafe { std::slice::from_raw_parts(data_ptr.cast::<i16>(), frames * channels) };
            for (i, out) in dst.iter_mut().enumerate() {
                let base = (skip_frames + i) * channels;
                let sum: f32 = src[base..base + channels]
                    .iter()
                    .map(|&s| s as f32 / 32768.0)
                    .sum();
                *out = sum / channels as f32;
            }
        }
    }
}

/// Computes `SPECTRUM_BANDS` logarithmically spaced magnitudes (`0.0..=1.0`) from mono samples.
pub fn compute_bands_from_mono(samples: &[f32], sample_rate: u32) -> [f32; SPECTRUM_BANDS] {
    let mut re = [0.0f32; FFT_SIZE];
    let mut im = [0.0f32; FFT_SIZE];

    let usable = samples.len().min(FFT_SIZE);
    let start = samples.len().saturating_sub(usable);
    let mut energy = 0.0f32;
    for (i, &sample) in samples[start..].iter().enumerate() {
        let hann = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE as f32 - 1.0)).cos());
        let w = sample * hann;
        re[i] = w;
        energy += sample * sample;
    }

    if energy < 1e-9 {
        return [0.0; SPECTRUM_BANDS];
    }

    fft_in_place(&mut re, &mut im);

    let nyquist = (sample_rate.max(8_000) as f32) * 0.5;
    let bin_hz = sample_rate.max(8_000) as f32 / FFT_SIZE as f32;
    let f_min = 55.0f32;
    let f_max = 14_000.0f32.min(nyquist * 0.92).max(f_min * 2.0);
    let ratio = f_max / f_min;

    let mut bands = [0.0f32; SPECTRUM_BANDS];
    for (idx, band) in bands.iter_mut().enumerate() {
        let lo_hz = f_min * ratio.powf(idx as f32 / SPECTRUM_BANDS as f32);
        let hi_hz = f_min * ratio.powf((idx + 1) as f32 / SPECTRUM_BANDS as f32);
        let b_lo = ((lo_hz / bin_hz).floor() as usize).clamp(1, FFT_SIZE / 2 - 1);
        let b_hi = ((hi_hz / bin_hz).ceil() as usize).clamp(b_lo + 1, FFT_SIZE / 2);

        let mut max_mag = 0.0f32;
        for b in b_lo..b_hi {
            let mag = (re[b] * re[b] + im[b] * im[b]).sqrt() / (FFT_SIZE as f32 * 0.25);
            if mag > max_mag {
                max_mag = mag;
            }
        }
        // Subtle high-frequency tilt compensation so treble reads clearly beside bass.
        let tilt = 1.0 + (idx as f32 / SPECTRUM_BANDS as f32) * 0.7;
        let scaled = ((1.0 + max_mag * tilt * 14.0).ln() / 15.0_f32.ln()).clamp(0.0, 1.0);
        *band = scaled;
    }
    bands
}

fn fft_in_place(re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
    let mut j = 0usize;
    for i in 1..FFT_SIZE {
        let mut bit = FFT_SIZE >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= FFT_SIZE {
        let half = len / 2;
        let angle = -2.0 * PI / len as f32;
        let (wlen_im, wlen_re) = angle.sin_cos();
        for start in (0..FFT_SIZE).step_by(len) {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let u_re = re[start + k];
                let u_im = im[start + k];
                let v_re = re[start + k + half] * w_re - im[start + k + half] * w_im;
                let v_im = re[start + k + half] * w_im + im[start + k + half] * w_re;
                re[start + k] = u_re + v_re;
                im[start + k] = u_im + v_im;
                re[start + k + half] = u_re - v_re;
                im[start + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{FFT_SIZE, PI, SPECTRUM_BANDS, compute_bands_from_mono};

    #[test]
    fn silence_produces_zero_bands() {
        let silence = [0.0f32; FFT_SIZE];
        assert_eq!(
            compute_bands_from_mono(&silence, 48_000),
            [0.0; SPECTRUM_BANDS]
        );
    }

    #[test]
    fn bass_and_treble_sines_land_in_expected_bands() {
        let sr = 48_000.0f32;
        let mut bass = [0.0f32; FFT_SIZE];
        let mut treble = [0.0f32; FFT_SIZE];
        for i in 0..FFT_SIZE {
            let t = i as f32 / sr;
            bass[i] = (2.0 * PI * 180.0 * t).sin() * 0.6;
            treble[i] = (2.0 * PI * 6_000.0 * t).sin() * 0.6;
        }

        let bass_bands = compute_bands_from_mono(&bass, 48_000);
        let treble_bands = compute_bands_from_mono(&treble, 48_000);

        let bass_low: f32 = bass_bands[0..4].iter().sum();
        let bass_high: f32 = bass_bands[8..12].iter().sum();
        assert!(
            bass_low > bass_high * 2.0,
            "expected bass energy in lower bands: {bass_bands:?}"
        );

        let treble_low: f32 = treble_bands[0..4].iter().sum();
        let treble_high: f32 = treble_bands[8..12].iter().sum();
        assert!(
            treble_high > treble_low * 2.0,
            "expected treble energy in upper bands: {treble_bands:?}"
        );
    }
}

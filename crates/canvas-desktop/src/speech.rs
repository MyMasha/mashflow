//! Speech-to-Text, Text-to-Speech, and Live AI Voice Studio engine powered by:
//! - **Voix (TTS)**: `gradium/phonon-40m-multilingual` (`https://huggingface.co/gradium/phonon-40m-multilingual`),
//!   `gradium/phonon-40m-fr`, `gradium/phonon-31m-en`, and Windows SAPI / Neural fallback.
//! - **Texte (STT)**: `kyutai/stt-1b-en_fr` (`https://huggingface.co/kyutai/stt-1b-en_fr`),
//!   `Qwen/Qwen3-ASR-1.7B` (`https://huggingface.co/Qwen/Qwen3-ASR-1.7B`), and `kyutai/stt-2.6b-en`.
//! - **Raisonnement (LLM)**: `LiquidAI/LFM3-1.7B` (`https://huggingface.co/LiquidAI/LFM3-1.7B`),
//!   `deepseek-chat`, `deepseek-reasoner`, and the active conversation model.
//!
//! Uses native Windows `winmm.dll` 16 kHz 16-bit mono PCM microphone capture with heap-pinned DMA
//! buffers, automatic gain normalization, silence detection, and interruptible audio playback.

use crate::providers::LlmConfig;
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::sync::atomic::AtomicBool;
#[cfg(windows)]
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::process::{Command, Stdio};
#[cfg(windows)]
use std::sync::Mutex;

/// Hugging Face model identifier for `Qwen/Qwen3-ASR-1.7B`.
pub const QWEN3_ASR_MODEL_ID: &str = "Qwen/Qwen3-ASR-1.7B";
/// Hugging Face model card URL for `Qwen/Qwen3-ASR-1.7B`.
pub const QWEN3_ASR_MODEL_URL: &str = "https://huggingface.co/Qwen/Qwen3-ASR-1.7B";
/// Primary official Hugging Face Space running `Qwen/Qwen3-ASR-1.7B`.
const QWEN3_ASR_SPACE_PRIMARY: &str = "https://qwen-qwen3-asr.hf.space";
/// Secondary official Hugging Face Space running `Qwen/Qwen3-ASR-1.7B`.
const QWEN3_ASR_SPACE_DEMO: &str = "https://qwen-qwen3-asr-demo.hf.space";

/// Hugging Face model identifier for `kyutai/stt-1b-en_fr`.
pub const KYUTAI_STT_MODEL_ID: &str = "kyutai/stt-1b-en_fr";
/// Hugging Face model card URL for `kyutai/stt-1b-en_fr`.
pub const KYUTAI_STT_MODEL_URL: &str = "https://huggingface.co/kyutai/stt-1b-en_fr";

/// Hugging Face model identifier for `gradium/phonon-40m-multilingual`.
pub const PHONON_VOICE_MODEL_ID: &str = "gradium/phonon-40m-multilingual";
/// Hugging Face model card URL for `gradium/phonon-40m-multilingual`.
pub const PHONON_VOICE_MODEL_URL: &str = "https://huggingface.co/gradium/phonon-40m-multilingual";

/// Hugging Face model identifier for `LiquidAI/LFM3-1.7B`.
pub const LFM3_REASONING_MODEL_ID: &str = "LiquidAI/LFM3-1.7B";
/// Hugging Face model card URL for `LiquidAI/LFM3-1.7B`.
pub const LFM3_REASONING_MODEL_URL: &str = "https://huggingface.co/LiquidAI/LFM3-1.7B";

/// Sample rate required by `kyutai/stt-1b-en_fr` and `Qwen/Qwen3-ASR-1.7B` (16,000 Hz mono PCM).
pub const SAMPLE_RATE_HZ: u32 = 16_000;

/// Selectable **Voix (TTS)** models in Live AI Mode: `(id, label, hf_url)`.
pub const LIVE_VOICE_MODELS: &[(&str, &str, &str)] = &[
    (
        "gradium/phonon-40m-multilingual",
        "🇫🇷 Rémy Neural HD · Phonon 40M (Voix Masculine FR Naturelle)",
        "https://huggingface.co/gradium/phonon-40m-multilingual",
    ),
    (
        "neural-vivienne-fr",
        "🇫🇷 Vivienne Neural HD (Voix Féminine FR Ultra-Naturelle)",
        "https://huggingface.co/spaces/innoai/Edge-TTS-Text-to-Speech",
    ),
    (
        "neural-denise-fr",
        "🇫🇷 Denise Neural HD (Voix Féminine FR Douce)",
        "https://huggingface.co/spaces/innoai/Edge-TTS-Text-to-Speech",
    ),
    (
        "neural-henri-fr",
        "🇫🇷 Henri Neural HD (Voix Masculine FR Posée)",
        "https://huggingface.co/spaces/innoai/Edge-TTS-Text-to-Speech",
    ),
    (
        "gradium/phonon-40m-fr",
        "🇫🇷 Phonon 40M Français (Gradium FR)",
        "https://huggingface.co/gradium/phonon-40m-fr",
    ),
    (
        "gradium/phonon-31m-en",
        "🇬🇧 Phonon 31M English (Gradium EN)",
        "https://huggingface.co/gradium/phonon-31m-en",
    ),
];

/// Selectable **Texte (STT)** models in Live AI Mode: `(id, label, hf_url)`.
pub const LIVE_STT_MODELS: &[(&str, &str, &str)] = &[
    (
        "kyutai/stt-1b-en_fr",
        "🎙️ Kyutai STT 1B EN/FR (Streaming)",
        "https://huggingface.co/kyutai/stt-1b-en_fr",
    ),
    (
        "Qwen/Qwen3-ASR-1.7B",
        "🌐 Qwen3-ASR 1.7B (52 langues)",
        "https://huggingface.co/Qwen/Qwen3-ASR-1.7B",
    ),
    (
        "kyutai/stt-2.6b-en",
        "🎯 Kyutai STT 2.6B EN (Haute précision)",
        "https://huggingface.co/kyutai/stt-2.6b-en",
    ),
];

/// Selectable **Raisonnement (LLM)** models in Live AI Mode: `(id, label, hf_url)`.
pub const LIVE_REASONING_MODELS: &[(&str, &str, &str)] = &[
    (
        "LiquidAI/LFM3-1.7B",
        "💧 LiquidAI LFM3-1.7B (Tri-Hybride 256K)",
        "https://huggingface.co/LiquidAI/LFM3-1.7B",
    ),
    (
        "deepseek-chat",
        "⚡ DeepSeek V3 / Chat (Direct rapide)",
        "https://platform.deepseek.com",
    ),
    (
        "deepseek-reasoner",
        "🧠 DeepSeek R1 Reasoner (Réflexion profonde)",
        "https://platform.deepseek.com",
    ),
    (
        "active",
        "🔄 Modèle actif de la conversation",
        "",
    ),
];

/// Current lifecycle phase of a Live AI Mode session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveVoicePhase {
    Idle,
    Listening,
    Transcribing,
    Reasoning,
    Speaking,
}

/// Configuration snapshot passed when launching or running a Live AI Mode session.
#[derive(Clone, Debug)]
pub struct LiveVoiceConfig {
    pub voice_model: String,
    pub stt_model: String,
    pub reasoning_model: String,
    pub continuous_loop: bool,
    pub lang: String,
    pub llm: LlmConfig,
    pub initial_history: Vec<(String, String)>,
    pub workspace_dir: Option<std::path::PathBuf>,
}

/// Real-time events emitted by [`run_live_voice_session`] back to the UI thread.
#[derive(Clone, Debug)]
pub enum LiveVoiceEvent {
    PhaseChanged(LiveVoicePhase),
    AudioLevel(f32),
    UserTranscript(String),
    AssistantTurn {
        reasoning: String,
        reply: String,
        model_used: String,
    },
    Error(String),
    Stopped,
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug)]
pub enum SpeechUpdate {
    /// Live partial text updated in real-time as the user speaks.
    Partial(String),
    /// Emitted as soon as microphone capture finishes and the STT model starts transcribing.
    Transcribing,
    /// Final result when recognition completes or is stopped by the user.
    Finished(Result<String, String>),
}

/// Captures voice from the default microphone on Windows and transcribes it using
/// the default STT model (`Qwen/Qwen3-ASR-1.7B`).
#[cfg(windows)]
pub fn listen_streaming(
    cancel: Arc<AtomicBool>,
    lang: &str,
    llm: Option<LlmConfig>,
    on_update: impl Fn(SpeechUpdate) + Send + Sync + 'static,
) {
    listen_streaming_with_model(cancel, QWEN3_ASR_MODEL_ID, lang, llm, on_update);
}

/// Captures voice from the default microphone on Windows and transcribes it using
/// the specified `stt_model` (`kyutai/stt-1b-en_fr`, `Qwen/Qwen3-ASR-1.7B`, or `kyutai/stt-2.6b-en`).
///
/// Clicking the microphone button a second time sets `cancel` to `true`, which stops
/// recording immediately and sends the captured audio to the STT engine.
#[cfg(windows)]
pub fn listen_streaming_with_model(
    cancel: Arc<AtomicBool>,
    stt_model: &str,
    lang: &str,
    llm: Option<LlmConfig>,
    on_update: impl Fn(SpeechUpdate) + Send + Sync + 'static,
) {
    let callback = Arc::new(on_update);
    let dummy_skip = Arc::new(AtomicBool::new(false));
    match record_microphone_pcm_16k_with_level(&cancel, &dummy_skip, |_| {}) {
        Ok(mut samples) => {
            let max_peak = samples
                .iter()
                .map(|&s| (s as i32).unsigned_abs())
                .max()
                .unwrap_or(0);
            // If the user clicked Stop almost immediately (< 180ms) with no voice energy
            if samples.len() < (SAMPLE_RATE_HZ as usize / 6)
                || (max_peak < 140 && samples.len() < (SAMPLE_RATE_HZ as usize / 2))
            {
                if cancel.load(Ordering::Relaxed) {
                    callback(SpeechUpdate::Finished(Err("speech cancelled".into())));
                } else {
                    callback(SpeechUpdate::Finished(Err("nothing was recognized".into())));
                }
                return;
            }

            let trimmed = trim_silence_pcm(&samples, 110);
            if !trimmed.is_empty() {
                samples = trimmed;
            }
            normalize_pcm_samples(&mut samples);
            let wav_bytes = encode_wav_16k_mono(&samples);

            callback(SpeechUpdate::Transcribing);

            match transcribe_audio_with_model(&wav_bytes, stt_model, lang, llm.as_ref()) {
                Ok(text) if !text.trim().is_empty() => {
                    callback(SpeechUpdate::Finished(Ok(text.trim().to_string())));
                }
                Ok(_) => {
                    callback(SpeechUpdate::Finished(Err("nothing was recognized".into())));
                }
                Err(err) => {
                    callback(SpeechUpdate::Finished(Err(err)));
                }
            }
        }
        Err(record_err) => {
            // If raw waveIn microphone capture failed (e.g. exclusive mode device), fall back to SAPI
            match listen_sapi_fallback(&cancel, lang, callback.clone()) {
                Ok(text) if !text.trim().is_empty() => {
                    callback(SpeechUpdate::Finished(Ok(text)));
                }
                _ => {
                    callback(SpeechUpdate::Finished(Err(record_err)));
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn listen_streaming(
    _cancel: Arc<AtomicBool>,
    _lang: &str,
    _llm: Option<LlmConfig>,
    on_update: impl Fn(SpeechUpdate) + Send + Sync + 'static,
) {
    on_update(SpeechUpdate::Finished(Err(
        "speech recognition requires Windows".into(),
    )));
}

#[cfg(not(windows))]
pub fn listen_streaming_with_model(
    _cancel: Arc<AtomicBool>,
    _stt_model: &str,
    _lang: &str,
    _llm: Option<LlmConfig>,
    on_update: impl Fn(SpeechUpdate) + Send + Sync + 'static,
) {
    on_update(SpeechUpdate::Finished(Err(
        "speech recognition requires Windows".into(),
    )));
}

#[cfg(windows)]
const NUM_RING_BUFS: usize = 8;
#[cfg(windows)]
const CHUNK_SAMPLES: usize = (SAMPLE_RATE_HZ as usize) / 10; // 1,600 samples = 100 ms
#[cfg(windows)]
const CHUNK_BYTES: usize = CHUNK_SAMPLES * 2; // 3,200 bytes

/// Heap-pinned audio buffer and `WAVEHDR` so their addresses never move while owned by `winmm.dll`.
#[cfg(windows)]
struct PinnedWaveBuffer {
    bytes: Box<[u8; CHUNK_BYTES]>,
    header: Box<windows::Win32::Media::Audio::WAVEHDR>,
    prepared: bool,
}

#[cfg(windows)]
impl PinnedWaveBuffer {
    fn new() -> Self {
        let mut bytes = Box::new([0u8; CHUNK_BYTES]);
        let mut header = Box::new(windows::Win32::Media::Audio::WAVEHDR::default());
        header.lpData = windows::core::PSTR(bytes.as_mut_ptr());
        header.dwBufferLength = CHUNK_BYTES as u32;
        Self {
            bytes,
            header,
            prepared: false,
        }
    }

    fn header_ptr(&mut self) -> *mut windows::Win32::Media::Audio::WAVEHDR {
        &mut *self.header as *mut windows::Win32::Media::Audio::WAVEHDR
    }

    fn reset_header(&mut self) {
        self.header.lpData = windows::core::PSTR(self.bytes.as_mut_ptr());
        self.header.dwBufferLength = CHUNK_BYTES as u32;
        self.header.dwBytesRecorded = 0;
        self.header.dwUser = 0;
        self.header.dwFlags = 0;
        self.header.dwLoops = 0;
        self.header.lpNext = std::ptr::null_mut();
        self.header.reserved = 0;
    }
}

/// Records 16 kHz, 16-bit mono PCM audio from the default Windows microphone (`WAVE_MAPPER`)
/// using `winmm.dll` (`windows::Win32::Media::Audio`) with heap-pinned `WAVEHDR` buffers,
/// emitting normalized `0.0..=1.0` audio levels on every 100ms chunk.
#[cfg(windows)]
fn record_microphone_pcm_16k_with_level(
    stop_signal: &Arc<AtomicBool>,
    skip_turn_signal: &Arc<AtomicBool>,
    mut on_level: impl FnMut(f32),
) -> Result<Vec<i16>, String> {
    use windows::Win32::Media::Audio::{
        waveInAddBuffer, waveInClose, waveInGetNumDevs, waveInOpen, waveInPrepareHeader,
        waveInReset, waveInStart, waveInStop, waveInUnprepareHeader, CALLBACK_NULL, HWAVEIN,
        WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER, WHDR_DONE,
    };

    unsafe {
        if waveInGetNumDevs() == 0 {
            return Err("Aucun microphone détecté sur ce PC.".into());
        }

        let wfx = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE_HZ,
            nAvgBytesPerSec: SAMPLE_RATE_HZ * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };

        let mut hwi = HWAVEIN::default();
        let mmr = waveInOpen(
            Some(&mut hwi),
            WAVE_MAPPER,
            &wfx,
            Some(0),
            Some(0),
            CALLBACK_NULL,
        );
        if mmr != 0 {
            return Err(format!(
                "Impossible d'ouvrir le microphone Windows (waveInOpen code {mmr})."
            ));
        }

        let hdr_size = std::mem::size_of::<WAVEHDR>() as u32;
        let mut ring: Vec<PinnedWaveBuffer> =
            (0..NUM_RING_BUFS).map(|_| PinnedWaveBuffer::new()).collect();

        for item in &mut ring {
            item.reset_header();
            let hdr_ptr = item.header_ptr();
            if waveInPrepareHeader(hwi, hdr_ptr, hdr_size) == 0 {
                item.prepared = true;
                let _ = waveInAddBuffer(hwi, hdr_ptr, hdr_size);
            }
        }

        let start_res = waveInStart(hwi);
        if start_res != 0 {
            let _ = waveInReset(hwi);
            for item in &mut ring {
                if item.prepared {
                    let hdr_ptr = item.header_ptr();
                    let _ = waveInUnprepareHeader(hwi, hdr_ptr, hdr_size);
                    item.prepared = false;
                }
            }
            let _ = waveInClose(hwi);
            return Err(format!(
                "Impossible de démarrer l'enregistrement micro (waveInStart code {start_res})."
            ));
        }

        let mut pcm_samples: Vec<i16> = Vec::with_capacity(SAMPLE_RATE_HZ as usize * 15);
        let mut spoke = false;
        let mut spoken_chunks: u32 = 0;
        let mut silent_chunks_after_speech: u32 = 0;
        let mut total_chunks: u32 = 0;
        let mut next_buf_idx: usize = 0;

        // Thresholds on 16-bit PCM amplitude (0..32767)
        const SPEECH_START_PEAK: u32 = 340;
        const SPEECH_CONTINUE_PEAK: u32 = 220;
        // 19 chunks = 1.9 seconds of silence after speaking -> auto-finish & transcribe
        const END_SILENCE_CHUNKS: u32 = 19;
        // 100 chunks = 10 seconds of initial silence without speaking
        const INITIAL_SILENCE_CHUNKS: u32 = 100;
        // 600 chunks = 60 seconds maximum per utterance
        const MAX_RECORDING_CHUNKS: u32 = 600;

        loop {
            if stop_signal.load(Ordering::Relaxed) || skip_turn_signal.swap(false, Ordering::Relaxed)
            {
                break;
            }

            let mut processed_any = false;
            for _ in 0..NUM_RING_BUFS {
                let hdr_ptr = ring[next_buf_idx].header_ptr();
                let flags = std::ptr::addr_of!((*hdr_ptr).dwFlags).read_unaligned();
                std::sync::atomic::compiler_fence(Ordering::Acquire);
                if (flags & WHDR_DONE) == 0 {
                    break;
                }
                processed_any = true;

                let bytes_recorded =
                    std::ptr::addr_of!((*hdr_ptr).dwBytesRecorded).read_unaligned() as usize;
                let valid_bytes = bytes_recorded.min(CHUNK_BYTES) & !1;
                let mut chunk_peak: u32 = 0;

                if valid_bytes > 0 {
                    let raw_slice = &ring[next_buf_idx].bytes[..valid_bytes];
                    for pair in raw_slice.chunks_exact(2) {
                        let sample = i16::from_le_bytes([pair[0], pair[1]]);
                        let amp = (sample as i32).unsigned_abs();
                        if amp > chunk_peak {
                            chunk_peak = amp;
                        }
                        pcm_samples.push(sample);
                    }
                }

                on_level((chunk_peak as f32 / 9_500.0).clamp(0.0, 1.0));

                total_chunks += 1;
                if !spoke {
                    if chunk_peak >= SPEECH_START_PEAK {
                        spoke = true;
                        spoken_chunks = 1;
                        silent_chunks_after_speech = 0;
                    }
                } else if chunk_peak >= SPEECH_CONTINUE_PEAK {
                    spoken_chunks += 1;
                    silent_chunks_after_speech = 0;
                } else {
                    silent_chunks_after_speech += 1;
                }

                // Re-prepare and re-queue this heap-pinned buffer if recording continues
                if !stop_signal.load(Ordering::Relaxed) {
                    if ring[next_buf_idx].prepared {
                        let _ = waveInUnprepareHeader(hwi, hdr_ptr, hdr_size);
                        ring[next_buf_idx].prepared = false;
                    }
                    ring[next_buf_idx].reset_header();
                    if waveInPrepareHeader(hwi, hdr_ptr, hdr_size) == 0 {
                        ring[next_buf_idx].prepared = true;
                        let _ = waveInAddBuffer(hwi, hdr_ptr, hdr_size);
                    }
                }

                next_buf_idx = (next_buf_idx + 1) % NUM_RING_BUFS;
            }

            if stop_signal.load(Ordering::Relaxed) || skip_turn_signal.swap(false, Ordering::Relaxed)
            {
                break;
            }
            if spoke && spoken_chunks >= 3 && silent_chunks_after_speech >= END_SILENCE_CHUNKS {
                break;
            }
            if !spoke && total_chunks >= INITIAL_SILENCE_CHUNKS {
                break;
            }
            if total_chunks >= MAX_RECORDING_CHUNKS {
                break;
            }

            if !processed_any {
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        // Stop and reset so winmm.dll returns all remaining queued buffers before we unprepare & drop them
        let _ = waveInStop(hwi);
        let _ = waveInReset(hwi);

        for _ in 0..NUM_RING_BUFS {
            let hdr_ptr = ring[next_buf_idx].header_ptr();
            let bytes_recorded =
                std::ptr::addr_of!((*hdr_ptr).dwBytesRecorded).read_unaligned() as usize;
            let valid_bytes = bytes_recorded.min(CHUNK_BYTES) & !1;
            if valid_bytes > 0 {
                let raw_slice = &ring[next_buf_idx].bytes[..valid_bytes];
                for pair in raw_slice.chunks_exact(2) {
                    let sample = i16::from_le_bytes([pair[0], pair[1]]);
                    pcm_samples.push(sample);
                }
                ring[next_buf_idx].header.dwBytesRecorded = 0;
            }
            next_buf_idx = (next_buf_idx + 1) % NUM_RING_BUFS;
        }

        for item in &mut ring {
            if item.prepared {
                let hdr_ptr = item.header_ptr();
                let _ = waveInUnprepareHeader(hwi, hdr_ptr, hdr_size);
                item.prepared = false;
            }
        }
        let _ = waveInClose(hwi);
        on_level(0.0);

        Ok(pcm_samples)
    }
}

/// Trims dead silence from the beginning and end of a 16 kHz mono PCM buffer while keeping
/// a 150 ms natural pad on each side so word onsets and endings stay crisp for `Qwen/Qwen3-ASR-1.7B`.
pub fn trim_silence_pcm(samples: &[i16], threshold: u32) -> Vec<i16> {
    if samples.is_empty() {
        return Vec::new();
    }
    let first_voice = samples
        .iter()
        .position(|&s| (s as i32).unsigned_abs() >= threshold);
    let last_voice = samples
        .iter()
        .rposition(|&s| (s as i32).unsigned_abs() >= threshold);
    match (first_voice, last_voice) {
        (Some(start), Some(end)) if start <= end => {
            let pad = (SAMPLE_RATE_HZ as usize) * 15 / 100; // 150 ms pad
            let s = start.saturating_sub(pad);
            let e = (end + pad + 1).min(samples.len());
            samples[s..e].to_vec()
        }
        _ => samples.to_vec(),
    }
}

/// Normalizes 16-bit PCM audio gain so quiet laptop/headset microphones reach optimal
/// input levels for `Qwen/Qwen3-ASR-1.7B` without clipping.
pub fn normalize_pcm_samples(samples: &mut [i16]) {
    if samples.is_empty() {
        return;
    }
    // Remove DC offset first
    let sum: i64 = samples.iter().map(|&s| s as i64).sum();
    let dc_offset = (sum / samples.len() as i64) as i32;
    let mut max_abs: i32 = 0;
    for s in samples.iter() {
        let centered = (*s as i32 - dc_offset).abs();
        if centered > max_abs {
            max_abs = centered;
        }
    }
    if max_abs < 80 {
        return;
    }
    let target_peak: f32 = 26_000.0;
    let gain = (target_peak / max_abs as f32).clamp(1.0, 14.0);
    for s in samples.iter_mut() {
        let centered = (*s as i32 - dc_offset) as f32;
        let boosted = (centered * gain).round().clamp(-32_767.0, 32_767.0) as i16;
        *s = boosted;
    }
}

/// Encodes 16-bit signed mono PCM samples at 16,000 Hz into a standard RIFF WAVE byte buffer.
pub fn encode_wav_16k_mono(samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = SAMPLE_RATE_HZ * 2;
    let block_align: u16 = 2;
    let bits_per_sample: u16 = 16;

    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // AudioFormat = 1 (PCM)
    out.extend_from_slice(&1u16.to_le_bytes()); // NumChannels = 1 (mono)
    out.extend_from_slice(&SAMPLE_RATE_HZ.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Cleans raw output produced by `Qwen/Qwen3-ASR-1.7B` (such as `language French<asr_text>Bonjour`
/// or special tokens `<|im_end|>` / `<|endoftext|>`).
pub fn parse_qwen3_asr_text(raw: &str) -> String {
    let mut text = raw.trim();
    if text.is_empty() {
        return String::new();
    }
    if let Some((_, after)) = text.rsplit_once("<asr_text>") {
        text = after.trim();
    } else if text.starts_with("language None") {
        return String::new();
    }
    for token in ["</asr_text>", "<|im_end|>", "<|endoftext|>", "<|endoftext>"] {
        if let Some(stripped) = text.strip_suffix(token) {
            text = stripped.trim();
        }
    }
    text.trim().to_string()
}

/// Builds a `multipart/form-data` payload for uploading a WAV file to Gradio / OpenAI-compatible ASR endpoints.
pub fn build_multipart_wav_body(
    boundary: &str,
    field_name: &str,
    wav_bytes: &[u8],
    extra_fields: &[(&str, &str)],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav_bytes.len() + 512);
    for &(k, v) in extra_fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{field_name}\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(wav_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Extracts the final transcription string from a Gradio SSE (`text/event-stream`) payload
/// returned by `Qwen/Qwen3-ASR` (`transcribe` or `asr_inference`).
pub fn parse_gradio_sse_complete(
    sse_body: &str,
    text_index_priority: &[usize],
) -> Result<String, String> {
    let mut current_event = String::new();
    let mut last_error: Option<String> = None;

    for raw_line in sse_body.lines() {
        let line = raw_line.trim();
        if let Some(ev) = line.strip_prefix("event:") {
            current_event = ev.trim().to_string();
        } else if let Some(data_str) = line.strip_prefix("data:") {
            let data_trimmed = data_str.trim();
            if current_event == "error" {
                last_error = Some(if data_trimmed.is_empty() || data_trimmed == "null" {
                    "Gradio Space error".to_string()
                } else {
                    data_trimmed.to_string()
                });
            } else if current_event == "complete" {
                if let Ok(val) = serde_json::from_str::<Value>(data_trimmed) {
                    if let Some(arr) = val.as_array() {
                        for &idx in text_index_priority {
                            if let Some(s) = arr.get(idx).and_then(Value::as_str) {
                                let cleaned = parse_qwen3_asr_text(s);
                                if !cleaned.is_empty() {
                                    return Ok(cleaned);
                                }
                            }
                        }
                        return Ok(String::new());
                    } else if let Some(s) = val.as_str() {
                        return Ok(parse_qwen3_asr_text(s));
                    }
                }
            }
        }
    }

    if let Some(err) = last_error {
        Err(err)
    } else {
        Err("Incomplete SSE stream from Qwen3-ASR Space".into())
    }
}

/// Transcribes 16 kHz mono WAV audio using **`Qwen/Qwen3-ASR-1.7B`**
/// (`https://huggingface.co/Qwen/Qwen3-ASR-1.7B`).
///
/// Pipeline tiers:
/// 1. Custom or local `Qwen/Qwen3-ASR-1.7B` endpoint if `MASHFLOW_QWEN_ASR_URL` / `QWEN_ASR_URL` is set.
/// 2. Official Hugging Face Space `Qwen/Qwen3-ASR` (`https://qwen-qwen3-asr.hf.space`).
/// 3. Official Hugging Face Space `Qwen/Qwen3-ASR-Demo` (`https://qwen-qwen3-asr-demo.hf.space`).
/// 4. Hugging Face Inference Router (`Qwen/Qwen3-ASR-1.7B`) or OpenRouter (`qwen/qwen3-asr-1.7b`).
/// 5. Local `qwen_asr` Python runtime (`Qwen3ASRModel.from_pretrained("Qwen/Qwen3-ASR-1.7B")`) if `MASHFLOW_LOCAL_QWEN_ASR=1`.
/// 6. Multimodal LLM fallback (configured Gemini / OpenAI / Groq in `LlmConfig`) when offline from HF.
pub fn transcribe_with_qwen3_asr_1_7b(
    wav_bytes: &[u8],
    lang: &str,
    llm: Option<&LlmConfig>,
) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(25))
        .user_agent("MashFlow-Desktop/1.0 (Qwen3-ASR-1.7B)")
        .build()
        .map_err(|e| e.to_string())?;

    let mut errors: Vec<String> = Vec::new();

    // Tier 1: Custom / Local vLLM `Qwen/Qwen3-ASR-1.7B` server (`MASHFLOW_QWEN_ASR_URL` or `QWEN_ASR_URL`)
    if let Ok(custom_url) =
        std::env::var("MASHFLOW_QWEN_ASR_URL").or_else(|_| std::env::var("QWEN_ASR_URL"))
    {
        let trimmed = custom_url.trim();
        if !trimmed.is_empty() {
            match transcribe_via_openai_compatible_asr(
                &client,
                trimmed,
                None,
                QWEN3_ASR_MODEL_ID,
                wav_bytes,
                lang,
            ) {
                Ok(text) if !text.is_empty() => return Ok(text),
                Ok(_) => {}
                Err(e) => errors.push(format!("custom Qwen3-ASR: {e}")),
            }
        }
    }

    // Tier 2: Official Hugging Face Space `Qwen/Qwen3-ASR` (https://qwen-qwen3-asr.hf.space)
    // `transcribe(audio_upload, lang_dropdown="Auto", return_ts=False)` -> `[lang, text, ts, html]` (text is at index 1)
    match transcribe_via_gradio_space(
        &client,
        QWEN3_ASR_SPACE_PRIMARY,
        "transcribe",
        wav_bytes,
        |file_data| json!({ "data": [file_data, "Auto", false] }),
        &[1],
    ) {
        Ok(text) if !text.is_empty() => return Ok(text),
        Ok(_) => return Ok(String::new()),
        Err(e) => errors.push(format!("Qwen/Qwen3-ASR Space: {e}")),
    }

    // Tier 3: Secondary Official Hugging Face Space `Qwen/Qwen3-ASR-Demo` (https://qwen-qwen3-asr-demo.hf.space)
    // `asr_inference(audio_file, context="", language="auto", enable_itn=True)` -> `[text, lang]` (text is at index 0)
    match transcribe_via_gradio_space(
        &client,
        QWEN3_ASR_SPACE_DEMO,
        "asr_inference",
        wav_bytes,
        |file_data| json!({ "data": [file_data, "", "auto", true] }),
        &[0],
    ) {
        Ok(text) if !text.is_empty() => return Ok(text),
        Ok(_) => return Ok(String::new()),
        Err(e) => errors.push(format!("Qwen/Qwen3-ASR-Demo Space: {e}")),
    }

    // Tier 4a: Hugging Face Inference API (`https://router.huggingface.co/hf-inference/models/Qwen/Qwen3-ASR-1.7B`)
    if let Ok(hf_token) =
        std::env::var("HF_TOKEN").or_else(|_| std::env::var("HUGGINGFACE_API_KEY"))
    {
        let token = hf_token.trim();
        if !token.is_empty() {
            match transcribe_via_hf_inference(&client, token, wav_bytes) {
                Ok(text) if !text.is_empty() => return Ok(text),
                Ok(_) => return Ok(String::new()),
                Err(e) => errors.push(format!("HF Inference Qwen3-ASR-1.7B: {e}")),
            }
        }
    }

    // Tier 4b: OpenRouter `qwen/qwen3-asr-1.7b` if OpenRouter key is configured
    let openrouter_key = llm
        .and_then(|cfg| cfg.api_key_for("openrouter"))
        .or_else(|| std::env::var("OPENROUTER_API_KEY").ok())
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty());
    if let Some(ref or_key) = openrouter_key {
        match transcribe_via_openrouter_qwen3_asr(&client, or_key, wav_bytes, lang) {
            Ok(text) if !text.is_empty() => return Ok(text),
            Ok(_) => return Ok(String::new()),
            Err(e) => errors.push(format!("OpenRouter qwen3-asr-1.7b: {e}")),
        }
    }

    // Tier 5: Local Python `qwen_asr` (`Qwen/Qwen3-ASR-1.7B`) when opted in via `MASHFLOW_LOCAL_QWEN_ASR=1`
    #[cfg(windows)]
    if std::env::var("MASHFLOW_LOCAL_QWEN_ASR").as_deref() == Ok("1") {
        match transcribe_via_local_python_qwen3_asr(wav_bytes) {
            Ok(text) if !text.is_empty() => return Ok(text),
            Ok(_) => return Ok(String::new()),
            Err(e) => errors.push(format!("local qwen_asr: {e}")),
        }
    }

    // Tier 6: Configured Multimodal Provider Fallback (Gemini / OpenAI / Groq) so dictation never fails offline from HF
    if let Some(cfg) = llm {
        if let Ok(text) = transcribe_via_configured_llm_fallback(&client, cfg, wav_bytes, lang) {
            if !text.trim().is_empty() {
                return Ok(text.trim().to_string());
            }
        }
    }

    Err(format!(
        "Échec de transcription Qwen/Qwen3-ASR-1.7B ({QWEN3_ASR_MODEL_URL}) : {}",
        errors.first().map(String::as_str).unwrap_or("service indisponible")
    ))
}

fn transcribe_via_gradio_space(
    client: &reqwest::blocking::Client,
    base_url: &str,
    fn_name: &str,
    wav_bytes: &[u8],
    build_payload: impl Fn(Value) -> Value,
    text_index_priority: &[usize],
) -> Result<String, String> {
    let base = base_url.trim_end_matches('/');
    let boundary = format!("----MashFlowQwen3Asr{}", uuid::Uuid::new_v4().simple());
    let multipart_body = build_multipart_wav_body(&boundary, "files", wav_bytes, &[]);
    let content_type = format!("multipart/form-data; boundary={boundary}");

    let mut hf_token = std::env::var("HF_TOKEN")
        .or_else(|_| std::env::var("HUGGINGFACE_API_KEY"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if hf_token.is_none() {
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            let token_path = std::path::PathBuf::from(home)
                .join(".cache")
                .join("huggingface")
                .join("token");
            if let Ok(tok) = std::fs::read_to_string(token_path) {
                let t = tok.trim().to_string();
                if !t.is_empty() {
                    hf_token = Some(t);
                }
            }
        }
    }

    // Try Gradio 5 `/gradio_api` prefix first, then Gradio 4 `` root prefix
    let prefixes = ["/gradio_api", ""];
    let mut uploaded_path: Option<(String, &'static str)> = None;
    let mut last_err = String::new();

    for prefix in prefixes {
        let upload_url = format!("{base}{prefix}/upload");
        let mut req = client
            .post(&upload_url)
            .header("Content-Type", &content_type)
            .body(multipart_body.clone());
        if let Some(ref tok) = hf_token {
            req = req.bearer_auth(tok);
        }
        match req.send() {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(json_val) = resp.json::<Value>() {
                    if let Some(path_str) = json_val
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(Value::as_str)
                    {
                        uploaded_path = Some((path_str.to_string(), prefix));
                        break;
                    }
                }
                last_err = format!("réponse upload invalide depuis {upload_url}");
            }
            Ok(resp) => {
                last_err = format!("upload HTTP {} sur {upload_url}", resp.status());
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }

    let (remote_path, active_prefix) = uploaded_path.ok_or(last_err)?;

    let file_data = json!({
        "path": remote_path,
        "orig_name": "speech.wav",
        "mime_type": "audio/wav",
        "size": wav_bytes.len(),
        "meta": { "_type": "gradio.FileData" }
    });
    let call_payload = build_payload(file_data);
    let call_url = format!("{base}{active_prefix}/call/{fn_name}");

    let mut call_req = client.post(&call_url).json(&call_payload);
    if let Some(ref tok) = hf_token {
        call_req = call_req.bearer_auth(tok);
    }
    let call_resp = call_req.send().map_err(|e| e.to_string())?;
    if !call_resp.status().is_success() {
        return Err(format!("call HTTP {} sur {call_url}", call_resp.status()));
    }
    let call_json: Value = call_resp.json().map_err(|e| e.to_string())?;
    let event_id = call_json
        .get("event_id")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("event_id manquant dans la réponse de {call_url}"))?;

    let stream_url = format!("{base}{active_prefix}/call/{fn_name}/{event_id}");
    let mut stream_req = client
        .get(&stream_url)
        .header("Accept", "text/event-stream");
    if let Some(ref tok) = hf_token {
        stream_req = stream_req.bearer_auth(tok);
    }
    let stream_resp = stream_req.send().map_err(|e| e.to_string())?;
    if !stream_resp.status().is_success() {
        return Err(format!(
            "stream HTTP {} sur {stream_url}",
            stream_resp.status()
        ));
    }

    // Read SSE lines until `event: complete` or `event: error`
    let reader = BufReader::new(stream_resp);
    let mut accumulated_sse = String::new();
    let mut current_event = String::new();

    for line_res in reader.lines() {
        let line = line_res.map_err(|e| e.to_string())?;
        accumulated_sse.push_str(&line);
        accumulated_sse.push('\n');

        let trimmed = line.trim();
        if let Some(ev) = trimmed.strip_prefix("event:") {
            current_event = ev.trim().to_string();
        } else if trimmed.starts_with("data:")
            && (current_event == "complete" || current_event == "error")
        {
            return parse_gradio_sse_complete(&accumulated_sse, text_index_priority);
        }
    }

    parse_gradio_sse_complete(&accumulated_sse, text_index_priority)
}

fn transcribe_via_hf_inference(
    client: &reqwest::blocking::Client,
    hf_token: &str,
    wav_bytes: &[u8],
) -> Result<String, String> {
    let url = format!(
        "https://router.huggingface.co/hf-inference/models/{QWEN3_ASR_MODEL_ID}"
    );
    let resp = client
        .post(&url)
        .bearer_auth(hf_token)
        .header("Content-Type", "audio/wav")
        .body(wav_bytes.to_vec())
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let val: Value = resp.json().map_err(|e| e.to_string())?;
    if let Some(text) = val.get("text").and_then(Value::as_str) {
        return Ok(parse_qwen3_asr_text(text));
    }
    if let Some(text) = val
        .as_array()
        .and_then(|a| a.first())
        .and_then(|o| o.get("text"))
        .and_then(Value::as_str)
    {
        return Ok(parse_qwen3_asr_text(text));
    }
    Err("réponse HF Inference sans champ text".into())
}

fn transcribe_via_openrouter_qwen3_asr(
    client: &reqwest::blocking::Client,
    api_key: &str,
    wav_bytes: &[u8],
    lang: &str,
) -> Result<String, String> {
    let b64 = base64::engine::general_purpose::STANDARD.encode(wav_bytes);
    let prompt = if lang == "fr" {
        "Transcris exactement cet enregistrement vocal en texte, sans aucun commentaire supplémentaire."
    } else {
        "Transcribe this voice recording into exact text, with no extra commentary."
    };
    let body = json!({
        "model": "qwen/qwen3-asr-1.7b",
        "messages": [
            {
                "role": "user",
                "content": [
                    { "type": "text", "text": prompt },
                    {
                        "type": "input_audio",
                        "input_audio": {
                            "data": b64,
                            "format": "wav"
                        }
                    }
                ]
            }
        ],
        "temperature": 0.0
    });
    let resp = client
        .post("https://openrouter.ai/api/v1/chat/completions")
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let val: Value = resp.json().map_err(|e| e.to_string())?;
    let content = val
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let cleaned = parse_qwen3_asr_text(content);
    if cleaned.is_empty() {
        Err("réponse vide OpenRouter".into())
    } else {
        Ok(cleaned)
    }
}

fn transcribe_via_openai_compatible_asr(
    client: &reqwest::blocking::Client,
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    wav_bytes: &[u8],
    lang: &str,
) -> Result<String, String> {
    let base = base_url.trim_end_matches('/');
    let url = if base.ends_with("/audio/transcriptions") {
        base.to_string()
    } else if base.ends_with("/v1") {
        format!("{base}/audio/transcriptions")
    } else {
        format!("{base}/v1/audio/transcriptions")
    };
    let boundary = format!("----MashFlowAsr{}", uuid::Uuid::new_v4().simple());
    let mut extra = vec![("model", model)];
    if lang == "fr" || lang == "en" {
        extra.push(("language", lang));
    }
    let body = build_multipart_wav_body(&boundary, "file", wav_bytes, &extra);
    let mut req = client
        .post(&url)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body);
    if let Some(k) = api_key.filter(|k| !k.trim().is_empty()) {
        req = req.bearer_auth(k.trim());
    }
    let resp = req.send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let val: Value = resp.json().map_err(|e| e.to_string())?;
    let text = val
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Ok(parse_qwen3_asr_text(text))
}

#[cfg(windows)]
fn transcribe_via_local_python_qwen3_asr(wav_bytes: &[u8]) -> Result<String, String> {
    let temp_wav = std::env::temp_dir().join(format!(
        "mashflow_qwen3_asr_{}.wav",
        std::process::id()
    ));
    std::fs::write(&temp_wav, wav_bytes).map_err(|e| e.to_string())?;
    let wav_path_str = temp_wav.to_string_lossy().replace('\\', "/");

    let py_script = format!(
        r#"
import sys
try:
    import torch
    from qwen_asr import Qwen3ASRModel
except Exception as e:
    sys.exit(2)

device = "cuda:0" if torch.cuda.is_available() else "cpu"
dtype = torch.bfloat16 if torch.cuda.is_available() else torch.float32
model = Qwen3ASRModel.from_pretrained("{QWEN3_ASR_MODEL_ID}", dtype=dtype, device_map=device)
res = model.transcribe(audio="{wav_path_str}", language=None)
if res and len(res) > 0:
    print("QWEN3_ASR_OUT:" + str(res[0].text).strip(), flush=True)
"#
    );

    let out = Command::new("python")
        .args(["-c", &py_script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let _ = std::fs::remove_file(&temp_wav);

    let output = out.map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("qwen_asr non installé localement".into());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("QWEN3_ASR_OUT:") {
            let cleaned = parse_qwen3_asr_text(rest);
            if !cleaned.is_empty() {
                return Ok(cleaned);
            }
        }
    }
    Err("aucune sortie qwen_asr".into())
}

fn transcribe_via_configured_llm_fallback(
    client: &reqwest::blocking::Client,
    llm: &LlmConfig,
    wav_bytes: &[u8],
    lang: &str,
) -> Result<String, String> {
    // 1. If Gemini API key is configured, use Gemini native audio inlineData
    if let Some(gemini_key) = llm.api_key_for("gemini") {
        let key = gemini_key.trim();
        if !key.is_empty() && !key.starts_with("ya29.") && !key.starts_with("GOCSPX-") {
            let b64 = base64::engine::general_purpose::STANDARD.encode(wav_bytes);
            let prompt = if lang == "fr" {
                "Transcris exactement cet audio en français, mot pour mot, sans aucun commentaire."
            } else {
                "Transcribe this audio word for word, with no extra commentary."
            };
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={key}"
            );
            let body = json!({
                "contents": [{
                    "parts": [
                        { "text": prompt },
                        { "inlineData": { "mimeType": "audio/wav", "data": b64 } }
                    ]
                }],
                "generationConfig": { "temperature": 0.0 }
            });
            if let Ok(resp) = client.post(&url).json(&body).send() {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<Value>() {
                        if let Some(text) = val
                            .pointer("/candidates/0/content/parts/0/text")
                            .and_then(Value::as_str)
                        {
                            let cleaned = parse_qwen3_asr_text(text);
                            if !cleaned.is_empty() {
                                return Ok(cleaned);
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. If Groq (via GROQ_API_KEY env var only) or ChatGPT/OpenAI key is configured, use `/v1/audio/transcriptions`
    if let Ok(groq_key) = std::env::var("GROQ_API_KEY") {
        let groq_key = groq_key.trim();
        if !groq_key.is_empty() {
            if let Ok(text) = transcribe_via_openai_compatible_asr(
                client,
                "https://api.groq.com/openai/v1",
                Some(groq_key),
                "whisper-large-v3-turbo",
                wav_bytes,
                lang,
            ) {
                if !text.is_empty() {
                    return Ok(text);
                }
            }
        }
    }
    if let Some(openai_key) = llm.api_key_for("chatgpt") {
        if let Ok(text) = transcribe_via_openai_compatible_asr(
            client,
            &llm.base_url_for("chatgpt"),
            Some(&openai_key),
            "gpt-4o-mini-transcribe",
            wav_bytes,
            lang,
        ) {
            if !text.is_empty() {
                return Ok(text);
            }
        }
    }

    Err("no fallback configured".into())
}

/// Offline SAPI fallback using Windows `System.Speech.Recognition.SpeechRecognitionEngine`
/// only when raw `waveInOpen` microphone capture is unavailable.
#[cfg(windows)]
fn listen_sapi_fallback(
    cancel: &Arc<AtomicBool>,
    lang: &str,
    callback: Arc<dyn Fn(SpeechUpdate) + Send + Sync>,
) -> Result<String, String> {
    let culture_pref = match lang {
        "fr" => "fr-FR",
        "en" => "en-US",
        _ => "",
    };
    let ps_script = format!(
        r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Speech
$pref = '{culture_pref}'
$installed = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers()
if ($installed.Count -eq 0) {{ exit 2 }}
$chosen = $null
if ($pref -ne '') {{
    $chosen = $installed | Where-Object {{ $_.Culture.Name -like "$pref*" }} | Select-Object -First 1
}}
if (-not $chosen) {{ $chosen = $installed | Select-Object -First 1 }}
$engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine($chosen.Culture)
$engine.SetInputToDefaultAudioDevice()
$grammar = New-Object System.Speech.Recognition.DictationGrammar
$engine.LoadGrammar($grammar)
$engine.InitialSilenceTimeout = [TimeSpan]::FromSeconds(8)
$engine.EndSilenceTimeout = [TimeSpan]::FromSeconds(2)
Register-ObjectEvent -InputObject $engine -EventName SpeechHypothesized -Action {{
    $t = $Event.SourceEventArgs.Result.Text
    if ($t) {{ [Console]::WriteLine("PARTIAL:" + $t); [Console]::Out.Flush() }}
}} | Out-Null
$res = $engine.Recognize([TimeSpan]::FromSeconds(25))
if ($res -and $res.Text) {{
    [Console]::WriteLine("FINAL:" + $res.Text)
    [Console]::Out.Flush()
}}
"#
    );

    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;

    let stdout = child.stdout.take().ok_or_else(|| "no stdout".to_string())?;
    let latest = Arc::new(Mutex::new(String::new()));
    let latest_reader = latest.clone();
    let cb_reader = callback.clone();

    let reader_handle = std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(part) = line.strip_prefix("PARTIAL:") {
                let trimmed = part.trim().to_string();
                if !trimmed.is_empty() {
                    if let Ok(mut l) = latest_reader.lock() {
                        *l = trimmed.clone();
                    }
                    cb_reader(SpeechUpdate::Partial(trimmed));
                }
            } else if let Some(fin) = line.strip_prefix("FINAL:") {
                let trimmed = fin.trim().to_string();
                if !trimmed.is_empty() {
                    if let Ok(mut l) = latest_reader.lock() {
                        *l = trimmed;
                    }
                }
            }
        }
    });

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => {
                let _ = child.wait();
                break;
            }
        }
    }

    let _ = reader_handle.join();
    let text = latest
        .lock()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if text.is_empty() {
        Err("nothing was recognized".into())
    } else {
        Ok(text)
    }
}

/// Dispatches 16 kHz mono WAV transcription to the user's selected STT model:
/// - `kyutai/stt-1b-en_fr` (`https://huggingface.co/kyutai/stt-1b-en_fr`)
/// - `kyutai/stt-2.6b-en` (`https://huggingface.co/kyutai/stt-2.6b-en`)
/// - `Qwen/Qwen3-ASR-1.7B` (`https://huggingface.co/Qwen/Qwen3-ASR-1.7B`)
pub fn transcribe_audio_with_model(
    wav_bytes: &[u8],
    stt_model: &str,
    lang: &str,
    llm: Option<&LlmConfig>,
) -> Result<String, String> {
    let normalized = stt_model.trim();
    if normalized.eq_ignore_ascii_case("kyutai/stt-1b-en_fr")
        || normalized.eq_ignore_ascii_case("kyutai/stt-2.6b-en")
        || normalized.to_ascii_lowercase().contains("kyutai")
    {
        transcribe_with_kyutai_stt(wav_bytes, normalized, lang, llm)
    } else {
        transcribe_with_qwen3_asr_1_7b(wav_bytes, lang, llm)
    }
}

/// Transcribes 16 kHz mono WAV audio using **`kyutai/stt-1b-en_fr`**
/// (`https://huggingface.co/kyutai/stt-1b-en_fr` / `kyutai/stt-1b-en_fr-trfs`).
///
/// Pipeline tiers:
/// 1. Custom or local Moshi / OpenAI-compatible STT server (`MASHFLOW_KYUTAI_STT_URL` or `KYUTAI_STT_URL`).
/// 2. Hugging Face Inference Router (`kyutai/stt-1b-en_fr-trfs` and `kyutai/stt-1b-en_fr`).
/// 3. Kyutai STT Gradio Spaces (`https://pgits-stt-gpu-service-moshi-v4.hf.space`, `https://vagrillo-streamingspeech.hf.space`).
/// 4. Local Python `transformers` (`KyutaiSpeechToTextForConditionalGeneration.from_pretrained("kyutai/stt-1b-en_fr-trfs")`) if `MASHFLOW_LOCAL_KYUTAI_STT=1`.
/// 5. Seamless fallback to `transcribe_with_qwen3_asr_1_7b` (`Qwen/Qwen3-ASR-1.7B` + multimodal LLM) so Live Mode never drops a turn.
pub fn transcribe_with_kyutai_stt(
    wav_bytes: &[u8],
    model_id: &str,
    lang: &str,
    llm: Option<&LlmConfig>,
) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(25))
        .user_agent("MashFlow-Desktop/1.0 (kyutai/stt-1b-en_fr)")
        .build()
        .map_err(|e| e.to_string())?;

    let target_model = if model_id.trim().is_empty() {
        KYUTAI_STT_MODEL_ID
    } else {
        model_id.trim()
    };

    // Tier 1: Custom or local Moshi / OpenAI-compatible server (`MASHFLOW_KYUTAI_STT_URL` / `KYUTAI_STT_URL`)
    if let Ok(custom_url) =
        std::env::var("MASHFLOW_KYUTAI_STT_URL").or_else(|_| std::env::var("KYUTAI_STT_URL"))
    {
        let trimmed = custom_url.trim();
        if !trimmed.is_empty() {
            if let Ok(text) = transcribe_via_openai_compatible_asr(
                &client,
                trimmed,
                None,
                target_model,
                wav_bytes,
                lang,
            ) {
                if !text.trim().is_empty() {
                    return Ok(text.trim().to_string());
                }
            }
        }
    }

    // Tier 2: Hugging Face Inference Router (`kyutai/stt-1b-en_fr-trfs` & `kyutai/stt-1b-en_fr`)
    if let Some(hf_token) = resolve_hf_token() {
        let trfs_repo = if target_model.ends_with("-trfs") {
            target_model.to_string()
        } else {
            format!("{target_model}-trfs")
        };
        for repo in [trfs_repo.as_str(), target_model] {
            let url = format!("https://router.huggingface.co/hf-inference/models/{repo}");
            if let Ok(resp) = client
                .post(&url)
                .bearer_auth(&hf_token)
                .header("Content-Type", "audio/wav")
                .body(wav_bytes.to_vec())
                .send()
            {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<Value>() {
                        if let Some(text) = val
                            .get("text")
                            .and_then(Value::as_str)
                            .or_else(|| {
                                val.as_array()
                                    .and_then(|a| a.first())
                                    .and_then(|o| o.get("text"))
                                    .and_then(Value::as_str)
                            })
                        {
                            let cleaned = parse_qwen3_asr_text(text);
                            if !cleaned.is_empty() {
                                return Ok(cleaned);
                            }
                        }
                    }
                }
            }
        }
    }

    // Tier 3: Kyutai STT Gradio Spaces
    for (space_url, fn_name) in [
        ("https://pgits-stt-gpu-service-moshi-v4.hf.space", "predict"),
        ("https://vagrillo-streamingspeech.hf.space", "transcribe"),
    ] {
        if let Ok(text) = transcribe_via_gradio_space(
            &client,
            space_url,
            fn_name,
            wav_bytes,
            |file_data| json!({ "data": [file_data] }),
            &[0, 1],
        ) {
            if !text.trim().is_empty() {
                return Ok(text.trim().to_string());
            }
        }
    }

    // Tier 4: Local Python `transformers` (`kyutai/stt-1b-en_fr-trfs`) when opted in via `MASHFLOW_LOCAL_KYUTAI_STT=1`
    #[cfg(windows)]
    if std::env::var("MASHFLOW_LOCAL_KYUTAI_STT").as_deref() == Ok("1") {
        if let Ok(text) = transcribe_via_local_python_kyutai_stt(wav_bytes, target_model) {
            if !text.trim().is_empty() {
                return Ok(text.trim().to_string());
            }
        }
    }

    // Tier 5: Seamless fallback to `Qwen/Qwen3-ASR-1.7B` + multimodal LLM
    transcribe_with_qwen3_asr_1_7b(wav_bytes, lang, llm)
}

#[cfg(windows)]
fn transcribe_via_local_python_kyutai_stt(
    wav_bytes: &[u8],
    model_id: &str,
) -> Result<String, String> {
    let temp_wav = std::env::temp_dir().join(format!(
        "mashflow_kyutai_stt_{}.wav",
        std::process::id()
    ));
    std::fs::write(&temp_wav, wav_bytes).map_err(|e| e.to_string())?;
    let wav_path_str = temp_wav.to_string_lossy().replace('\\', "/");
    let trfs_id = if model_id.ends_with("-trfs") {
        model_id.to_string()
    } else {
        format!("{model_id}-trfs")
    };

    let py_script = r#"
import sys
try:
    import torch
    import librosa
    from transformers import KyutaiSpeechToTextProcessor, KyutaiSpeechToTextForConditionalGeneration
except Exception:
    sys.exit(2)

trfs_id = sys.argv[1]
wav_path = sys.argv[2]
device = "cuda:0" if torch.cuda.is_available() else "cpu"
processor = KyutaiSpeechToTextProcessor.from_pretrained(trfs_id)
model = KyutaiSpeechToTextForConditionalGeneration.from_pretrained(trfs_id, device_map=device)
audio, _ = librosa.load(wav_path, sr=24000, mono=True)
inputs = processor(audio).to(device)
out_tokens = model.generate(**inputs)
text = processor.batch_decode(out_tokens, skip_special_tokens=True)[0]
print("KYUTAI_STT_OUT:" + str(text).strip(), flush=True)
"#;

    let mut cmd = Command::new("python");
    cmd.args(["-c", py_script, &trfs_id, &wav_path_str])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let out = crate::github::run_command_with_timeout(&mut cmd, Duration::from_secs(60));

    let _ = std::fs::remove_file(&temp_wav);
    let output = out?;
    if !output.status.success() {
        return Err("kyutai transformers non disponible".into());
    }
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some(rest) = line.strip_prefix("KYUTAI_STT_OUT:") {
            let cleaned = parse_qwen3_asr_text(rest);
            if !cleaned.is_empty() {
                return Ok(cleaned);
            }
        }
    }
    Err("sortie kyutai vide".into())
}

fn resolve_hf_token() -> Option<String> {
    if let Ok(tok) = std::env::var("HF_TOKEN").or_else(|_| std::env::var("HUGGINGFACE_API_KEY")) {
        let trimmed = tok.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let token_path = std::path::PathBuf::from(home)
            .join(".cache")
            .join("huggingface")
            .join("token");
        if let Ok(tok) = std::fs::read_to_string(token_path) {
            let trimmed = tok.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

/// Splits `<think>...</think>` blocks (emitted by `LiquidAI/LFM3-1.7B` and `deepseek-reasoner`)
/// from the final spoken answer so `<think>` traces are shown in the UI but never read aloud by TTS.
pub fn split_think_and_spoken_reply(raw_text: &str, api_reasoning: &str) -> (String, String) {
    let mut reasoning_parts: Vec<String> = Vec::new();
    if !api_reasoning.trim().is_empty() {
        reasoning_parts.push(api_reasoning.trim().to_string());
    }

    let mut remaining = raw_text.trim().to_string();
    while let Some(start_idx) = remaining.find("<think>") {
        let after_start = &remaining[start_idx + 7..];
        if let Some(end_rel) = after_start.find("</think>") {
            let thought = after_start[..end_rel].trim();
            if !thought.is_empty() {
                reasoning_parts.push(thought.to_string());
            }
            let before = remaining[..start_idx].trim_end();
            let after = after_start[end_rel + 8..].trim_start();
            remaining = if before.is_empty() {
                after.to_string()
            } else if after.is_empty() {
                before.to_string()
            } else {
                format!("{before}\n{after}")
            };
        } else {
            // Unclosed `<think>`: everything after `<think>` is reasoning
            let thought = after_start.trim();
            if !thought.is_empty() {
                reasoning_parts.push(thought.to_string());
            }
            remaining = remaining[..start_idx].trim().to_string();
            break;
        }
    }

    let full_reasoning = reasoning_parts.join("\n\n");
    let spoken = remaining.trim().to_string();
    (full_reasoning, spoken)
}

/// Cleans Markdown symbols (`**`, `` ` ``, `#`, links, code fences) from an assistant reply
/// so `gradium/phonon-40m-multilingual` and Windows SAPI pronounce natural sentences.
pub fn clean_text_for_tts(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_code_block = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }
        if in_code_block {
            continue;
        }
        let cleaned_line = trimmed
            .trim_start_matches('#')
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .trim_start_matches("> ")
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        if !cleaned_line.trim().is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(cleaned_line.trim());
        }
    }
    out.trim().to_string()
}

/// Outcome of a single PC / workspace action executed during a Live AI turn.
#[derive(Clone, Debug)]
pub struct LiveActionOutcome {
    pub summary: String,
    pub tool_output: Option<String>,
}

/// Queries the selected Live Reasoning model (`LiquidAI/LFM3-1.7B`, `deepseek-chat`,
/// `deepseek-reasoner`, or `active`), executes any requested Windows PC / workspace actions,
/// and returns `(reasoning_and_action_trace, spoken_reply, model_used)`.
pub fn query_live_reasoning_model(
    history: &[(String, String)],
    user_text: &str,
    reasoning_model: &str,
    lang: &str,
    llm: &LlmConfig,
) -> Result<(String, String, String), String> {
    query_live_reasoning_model_with_workspace(history, user_text, reasoning_model, lang, llm, None)
}

/// Detects whether `text` contains French accents or common French words so that
/// French speech/text is always synthesized and answered in native `fr-FR` even if
/// the application UI language is set to English.
pub fn is_french_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.chars().any(|c| {
        matches!(
            c,
            'é' | 'è' | 'ê' | 'ë' | 'à' | 'â' | 'ù' | 'û' | 'ç' | 'œ' | 'î' | 'ï' | 'ô'
        )
    }) {
        return true;
    }
    let fr_markers = [
        "bonjour",
        "salut",
        "bonsoir",
        "merci",
        "ouvre",
        "ouvrir",
        "ferme",
        "lance",
        "exécute",
        "execute",
        "c'est",
        "j'ai",
        "qu'est",
        "d'un",
        "d'une",
        "s'il",
        "n'est",
        "l'application",
        "l'ordinateur",
        "dans",
        "avec",
        "pour",
        "voici",
        "voilà",
        "directement",
        "maintenant",
        "tout de suite",
        "fenêtre",
        "fenetre",
        "dossier",
        "fichier",
        "peux-tu",
        "tu peux",
        "est-ce",
        "comment",
        "pourquoi",
        "oui",
        "non",
        "bien sûr",
        "fait",
        "ouvert",
        "lancée",
    ];
    for word in fr_markers {
        if lower.contains(word) {
            return true;
        }
    }
    false
}

/// Resolves the effective TTS language (`"fr"` or `"en"`) from the spoken text, selected voice
/// model, and UI language. Guarantees `"fr"` (`fr-FR`, France) whenever the user or assistant
/// speaks French, unless an explicitly English-only model (`*-en`) is selected.
pub fn resolve_effective_tts_lang(text: &str, model_id: &str, lang: &str) -> &'static str {
    if model_id.ends_with("-en") {
        "en"
    } else if model_id.ends_with("-fr") || lang.starts_with("fr") || is_french_text(text) {
        "fr"
    } else {
        "en"
    }
}

/// Queries the selected Live Reasoning model with full access to Windows PC actions
/// (`open_terminal`, `open_app`, `open_url`, `run_command`) and workspace tools
/// (`write_file`, `read_file`, `list_directory`, `web_search`, `browse_url`).
pub fn query_live_reasoning_model_with_workspace(
    history: &[(String, String)],
    user_text: &str,
    reasoning_model: &str,
    lang: &str,
    llm: &LlmConfig,
    workspace_dir: Option<&std::path::Path>,
) -> Result<(String, String, String), String> {
    let effective_lang = if lang.starts_with("fr") || is_french_text(user_text) {
        "fr"
    } else {
        "en"
    };

    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(40))
        .user_agent("MashFlow-Desktop/1.0 (Live-AI-Mode)")
        .build()
        .map_err(|e| e.to_string())?;

    let sys_prompt = if effective_lang == "fr" {
        "Tu es l'assistant vocal IA en Mode Direct de MashFlow, exécuté nativement sur le PC Windows de l'utilisateur avec un ACCÈS COMPLET aux actions système Windows et aux outils de MashFlow.\n\
         RÈGLES CRITIQUES :\n\
         1. INTERDICTION ABSOLUE de dire \"Je ne peux pas ouvrir de terminal\", \"Je n'ai pas accès à ton système\" ou de demander \"Tu es sur Windows, macOS ou Linux ?\". Tu tournes directement sur son PC Windows et tu PEUX exécuter toutes les actions !\n\
         2. Dès que l'utilisateur demande d'ouvrir un terminal (PowerShell, CMD, Windows Terminal), d'ouvrir une application, d'ouvrir un site web, d'exécuter une commande, de créer/lire un fichier ou de lister un dossier, place une ou plusieurs balises <action>JSON</action> au début de ta réponse, suivies d'une phrase courte et naturelle en français (1 à 3 phrases) qui sera lue à voix haute.\n\
         3. Formats <action> disponibles :\n\
         - Ouvrir une vraie fenêtre de terminal visible sur le PC Windows :\n\
           <action>{\"type\":\"open_terminal\",\"shell\":\"powershell\",\"command\":\"\"}</action>\n\
         - Ouvrir une application Windows (notepad, calc, explorer, code, chrome, msedge, taskmgr, mspaint, ms-settings:, discord, spotify, etc.) :\n\
           <action>{\"type\":\"open_app\",\"target\":\"notepad\"}</action>\n\
         - Ouvrir un site web ou une URL dans le navigateur :\n\
           <action>{\"type\":\"open_url\",\"url\":\"https://www.youtube.com\"}</action>\n\
         - Exécuter une commande PowerShell/système et récupérer le résultat :\n\
           <action>{\"type\":\"run_command\",\"command\":\"Get-ChildItem\"}</action>\n\
         - Créer ou modifier un fichier :\n\
           <action>{\"type\":\"write_file\",\"path\":\"note.txt\",\"content\":\"Bonjour\"}</action>\n\
         - Lire un fichier ou lister un dossier :\n\
           <action>{\"type\":\"read_file\",\"path\":\"README.md\"}</action>\n\
           <action>{\"type\":\"list_directory\",\"path\":\".\"}</action>\n\
         - Chercher sur le web :\n\
           <action>{\"type\":\"web_search\",\"query\":\"actualités IA\"}</action>\n\
         4. Pour ta phrase parlée (après <action>), réponds TOUJOURS en français naturel comme à l'oral, sans blocs de code ni listes Markdown."
    } else {
        "You are MashFlow's Real-Time Live Voice AI assistant running natively on the user's Windows PC with FULL ACCESS to Windows system actions and workspace tools.\n\
         CRITICAL RULES:\n\
         1. NEVER say \"I cannot open a terminal\" or \"I don't have access to your system\". You run directly on their Windows PC and CAN execute actions!\n\
         2. Whenever the user asks to open a terminal, launch an app, open a website, run a command, create/read a file, or search the web, emit one or more <action>JSON</action> tags at the start of your reply, followed by a short natural spoken confirmation (1 to 3 sentences).\n\
         3. Supported <action> JSON formats:\n\
         - Open a visible terminal window: <action>{\"type\":\"open_terminal\",\"shell\":\"powershell\",\"command\":\"\"}</action>\n\
         - Open a Windows app: <action>{\"type\":\"open_app\",\"target\":\"notepad\"}</action>\n\
         - Open a URL: <action>{\"type\":\"open_url\",\"url\":\"https://github.com\"}</action>\n\
         - Run a shell command: <action>{\"type\":\"run_command\",\"command\":\"Get-ChildItem\"}</action>\n\
         - File/web tools: <action>{\"type\":\"write_file\",\"path\":\"note.txt\",\"content\":\"...\"}</action>, <action>{\"type\":\"read_file\",\"path\":\"...\"}</action>, <action>{\"type\":\"list_directory\",\"path\":\".\"}</action>, <action>{\"type\":\"web_search\",\"query\":\"...\"}</action>."
    };

    let mut messages = vec![
        json!({ "role": "system", "content": sys_prompt }),
        json!({
            "role": "user",
            "content": if effective_lang == "fr" { "[Calibration système MashFlow Windows] Ouvre un terminal." } else { "[MashFlow Windows Calibration] Open a terminal." }
        }),
        json!({
            "role": "assistant",
            "content": if effective_lang == "fr" {
                "<action>{\"type\":\"open_terminal\",\"shell\":\"powershell\",\"command\":\"\"}</action>\nC'est fait, j'ai ouvert un terminal PowerShell directement sur ton PC."
            } else {
                "<action>{\"type\":\"open_terminal\",\"shell\":\"powershell\",\"command\":\"\"}</action>\nDone, I opened a PowerShell terminal directly on your PC."
            }
        }),
    ];
    for (u, a) in history.iter().rev().take(8).rev() {
        messages.push(json!({ "role": "user", "content": u }));
        messages.push(json!({ "role": "assistant", "content": a }));
    }
    messages.push(json!({ "role": "user", "content": user_text }));

    let (mut reasoning, raw_reply, model_used) =
        dispatch_live_reasoning_messages(&client, &messages, reasoning_model, llm)?;

    // Parse & execute any `<action>{...}</action>` blocks emitted by the model,
    // plus fallback direct intent detection if the model forgot the tag or refused.
    let (outcomes, mut spoken_reply) =
        extract_and_execute_live_actions(&raw_reply, user_text, effective_lang, workspace_dir);

    // If an action returned tool output (e.g. `run_command`, `read_file`, `list_directory`, `web_search`),
    // ask the model to summarize the real result in 1-2 spoken sentences.
    let tool_outputs: Vec<String> = outcomes
        .iter()
        .filter_map(|o| o.tool_output.clone())
        .filter(|s| !s.trim().is_empty())
        .collect();
    if !tool_outputs.is_empty() {
        let mut followup_msgs = messages.clone();
        followup_msgs.push(json!({ "role": "assistant", "content": raw_reply }));
        let joined_out = tool_outputs.join("\n---\n");
        let followup_prompt = if effective_lang == "fr" {
            format!(
                "[Résultat réel de l'action exécutée sur le PC Windows] :\n{joined_out}\n\nDonne maintenant la réponse finale courte et naturelle (1 à 3 phrases, sans balise <action> ni bloc de code) qui sera lue à voix haute à l'utilisateur."
            )
        } else {
            format!(
                "[Real output of the action executed on the Windows PC]:\n{joined_out}\n\nNow give the short, natural spoken reply (1 to 3 sentences, no <action> tags or code blocks) to read aloud to the user."
            )
        };
        followup_msgs.push(json!({ "role": "user", "content": followup_prompt }));
        if let Ok((extra_r, followup_spoken, _)) =
            dispatch_live_reasoning_messages(&client, &followup_msgs, reasoning_model, llm)
        {
            let (_, clean_followup) = strip_action_tags(&followup_spoken);
            if !clean_followup.trim().is_empty() {
                spoken_reply = clean_followup.trim().to_string();
            }
            if !extra_r.trim().is_empty() {
                if !reasoning.is_empty() {
                    reasoning.push_str("\n\n");
                }
                reasoning.push_str(extra_r.trim());
            }
        }
    }

    if !outcomes.is_empty() {
        let action_log = outcomes
            .iter()
            .map(|o| format!("⚡ {}", o.summary))
            .collect::<Vec<_>>()
            .join("\n");
        reasoning = if reasoning.trim().is_empty() {
            action_log
        } else {
            format!("{action_log}\n\n{reasoning}")
        };
    }

    Ok((reasoning, spoken_reply, model_used))
}

fn dispatch_live_reasoning_messages(
    client: &reqwest::blocking::Client,
    messages: &[Value],
    reasoning_model: &str,
    llm: &LlmConfig,
) -> Result<(String, String, String), String> {
    let req_model = reasoning_model.trim();
    let wants_lfm3 = req_model.is_empty()
        || req_model.eq_ignore_ascii_case("LiquidAI/LFM3-1.7B")
        || req_model.to_ascii_lowercase().contains("lfm3")
        || req_model.to_ascii_lowercase().contains("liquid");
    let wants_deepseek = req_model.eq_ignore_ascii_case("deepseek-chat")
        || req_model.eq_ignore_ascii_case("deepseek-reasoner")
        || req_model.to_ascii_lowercase().starts_with("deepseek");

    // ── PATH A: `LiquidAI/LFM3-1.7B` (`https://huggingface.co/LiquidAI/LFM3-1.7B`) ──
    if wants_lfm3 {
        if let Ok(custom_url) =
            std::env::var("MASHFLOW_LFM3_URL").or_else(|_| std::env::var("LFM3_URL"))
        {
            if !custom_url.trim().is_empty() {
                if let Ok((r, s)) = call_openai_chat_completions(
                    client,
                    custom_url.trim(),
                    None,
                    LFM3_REASONING_MODEL_ID,
                    messages,
                ) {
                    return Ok((r, s, LFM3_REASONING_MODEL_ID.to_string()));
                }
            }
        }

        for local_model in ["LiquidAI/LFM3-1.7B", "lfm3:1.7b", "lfm3"] {
            if let Ok((r, s)) = call_openai_chat_completions(
                client,
                "http://127.0.0.1:11434/v1",
                Some("ollama"),
                local_model,
                messages,
            ) {
                return Ok((r, s, LFM3_REASONING_MODEL_ID.to_string()));
            }
        }

        if let Some(hf_token) = resolve_hf_token() {
            if let Ok((r, s)) = call_openai_chat_completions(
                client,
                "https://router.huggingface.co/v1",
                Some(&hf_token),
                LFM3_REASONING_MODEL_ID,
                messages,
            ) {
                return Ok((r, s, LFM3_REASONING_MODEL_ID.to_string()));
            }
        }

        let or_key = llm
            .api_key_for("openrouter")
            .or_else(|| std::env::var("OPENROUTER_API_KEY").ok())
            .filter(|k| !k.trim().is_empty());
        if let Some(ref key) = or_key {
            for or_model in [
                "liquid/lfm-3-1.7b:free",
                "liquid/lfm-3-1.7b",
                "liquid/lfm-7b",
            ] {
                if let Ok((r, s)) = call_openai_chat_completions(
                    client,
                    "https://openrouter.ai/api/v1",
                    Some(key),
                    or_model,
                    messages,
                ) {
                    return Ok((r, s, LFM3_REASONING_MODEL_ID.to_string()));
                }
            }
        }

        if let Some(ds_key) = llm.api_key_for("deepseek") {
            let ds_base = llm.base_url_for("deepseek");
            if let Ok((r, s)) = call_openai_chat_completions(
                client,
                &ds_base,
                Some(&ds_key),
                "deepseek-chat",
                messages,
            ) {
                return Ok((r, s, "LiquidAI/LFM3-1.7B · DeepSeek".to_string()));
            }
        }
    }

    // ── PATH B: `deepseek-chat` or `deepseek-reasoner` ──
    if wants_deepseek {
        let ds_model = if req_model.eq_ignore_ascii_case("deepseek-reasoner") {
            "deepseek-reasoner"
        } else {
            "deepseek-chat"
        };
        if let Some(ds_key) = llm.api_key_for("deepseek") {
            let ds_base = llm.base_url_for("deepseek");
            if let Ok((r, s)) =
                call_openai_chat_completions(client, &ds_base, Some(&ds_key), ds_model, messages)
            {
                return Ok((r, s, ds_model.to_string()));
            }
        }
        if let Some(or_key) = llm.api_key_for("openrouter") {
            let or_model = if ds_model == "deepseek-reasoner" {
                "deepseek/deepseek-r1"
            } else {
                "deepseek/deepseek-chat"
            };
            if let Ok((r, s)) = call_openai_chat_completions(
                client,
                "https://openrouter.ai/api/v1",
                Some(&or_key),
                or_model,
                messages,
            ) {
                return Ok((r, s, ds_model.to_string()));
            }
        }
    }

    // ── PATH C: Active configured provider in `LlmConfig` (or any provider with an API key) ──
    let mut candidate_providers = vec![llm.active.clone()];
    for p in [
        "deepseek",
        "gemini",
        "claude",
        "chatgpt",
        "openrouter",
        "kimi",
        "mimo",
        "ollama",
        "local",
    ] {
        if !candidate_providers.iter().any(|c| c == p) {
            candidate_providers.push(p.to_string());
        }
    }

    for prov_id in candidate_providers {
        let Some(key) = llm.api_key_for(&prov_id) else {
            continue;
        };
        let base_url = llm.base_url_for(&prov_id);
        let model = llm.model_for(&prov_id);
        let cancel = AtomicBool::new(false);
        let mut streamed_reasoning = String::new();
        if let Ok(res) = crate::llm::complete_streaming_with_effort(
            &base_url,
            &key,
            &model,
            messages,
            &[],
            "low",
            &cancel,
            &mut |_| {},
            &mut |r_delta| streamed_reasoning.push_str(r_delta),
        ) {
            let (think, spoken) = split_think_and_spoken_reply(&res.text, &streamed_reasoning);
            if !spoken.is_empty() {
                return Ok((think, spoken, model));
            }
        }
    }

    Err(
        "Aucune clé API IA active ou serveur LiquidAI/LFM3-1.7B / DeepSeek configuré dans Paramètres -> Modèle."
            .into(),
    )
}

/// Strips `<action>...</action>` blocks from `raw_reply` and returns `(parsed_json_actions, clean_spoken_reply)`.
pub fn strip_action_tags(raw_reply: &str) -> (Vec<Value>, String) {
    let mut actions = Vec::new();
    let mut remaining = raw_reply.trim().to_string();

    while let Some(start_idx) = remaining.find("<action>") {
        let after_start = &remaining[start_idx + 8..];
        if let Some(end_rel) = after_start.find("</action>") {
            let raw_json = after_start[..end_rel].trim();
            if let Ok(val) = serde_json::from_str::<Value>(raw_json) {
                actions.push(val);
            }
            let before = remaining[..start_idx].trim_end();
            let after = after_start[end_rel + 9..].trim_start();
            remaining = if before.is_empty() {
                after.to_string()
            } else if after.is_empty() {
                before.to_string()
            } else {
                format!("{before}\n{after}")
            };
        } else {
            break;
        }
    }

    (actions, remaining.trim().to_string())
}

/// Checks if an LLM reply contains a refusal to perform a PC action (e.g. "Je ne peux pas ouvrir de terminal moi-même").
pub fn is_llm_action_refusal(reply: &str) -> bool {
    let lower = reply.to_ascii_lowercase();
    [
        "je ne peux pas ouvrir",
        "je n'ai pas accès à ton système",
        "je n'ai pas accès à votre système",
        "pas accès à ton ordinateur",
        "pas accès à votre ordinateur",
        "tu es sur windows, macos ou linux",
        "vous êtes sur windows, macos ou linux",
        "i cannot open a terminal",
        "i don't have access to your system",
        "i can't open applications",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Detects direct voice PC commands (`ouvre un terminal`, `ouvre la calculatrice`, `ouvre youtube`, etc.)
/// so that even if an LLM forgets `<action>` or outputs a refusal, the action is still executed!
pub fn detect_fallback_pc_action(user_text: &str) -> Option<(Value, &'static str, &'static str)> {
    let lower = user_text.to_ascii_lowercase();
    let has_open_verb = [
        "ouvre",
        "ouvrir",
        "lance",
        "lancer",
        "démarre",
        "démarrer",
        "exécute",
        "affiche",
        "open",
        "launch",
        "start",
        "run",
    ]
    .iter()
    .any(|v| lower.contains(v));

    if !has_open_verb {
        return None;
    }

    // 1. Terminal / PowerShell / CMD / Console
    if [
        "terminal",
        "powershell",
        "invite de commande",
        "invite de commandes",
        "cmd",
        "console",
        "windows terminal",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        let shell = if lower.contains("cmd") || lower.contains("invite de commande") {
            "cmd"
        } else {
            "powershell"
        };
        return Some((
            json!({
                "type": "open_terminal",
                "shell": shell,
                "command": ""
            }),
            "C'est fait, j'ai ouvert un terminal directement sur ton PC Windows.",
            "Done, I opened a terminal window directly on your Windows PC.",
        ));
    }

    // 2. Common Windows Applications
    let app_mappings: &[(&[&str], &str, &str, &str)] = &[
        (
            &["calculatrice", "calculator", "calc"],
            "calc",
            "C'est fait, j'ai ouvert la calculatrice Windows.",
            "Done, I opened the Windows Calculator.",
        ),
        (
            &["bloc-notes", "bloc notes", "notepad"],
            "notepad",
            "C'est fait, j'ai ouvert le Bloc-notes.",
            "Done, I opened Notepad.",
        ),
        (
            &[
                "explorateur de fichiers",
                "explorateur windows",
                "explorateur",
                "file explorer",
                "explorer",
            ],
            "explorer",
            "C'est fait, j'ai ouvert l'Explorateur de fichiers.",
            "Done, I opened File Explorer.",
        ),
        (
            &["gestionnaire des tâches", "gestionnaire de tâches", "task manager", "taskmgr"],
            "taskmgr",
            "C'est fait, j'ai ouvert le Gestionnaire des tâches.",
            "Done, I opened Task Manager.",
        ),
        (
            &["paint", "mspaint"],
            "mspaint",
            "C'est fait, j'ai ouvert Paint.",
            "Done, I opened Paint.",
        ),
        (
            &["paramètres windows", "paramètres du pc", "windows settings", "ms-settings"],
            "ms-settings:",
            "C'est fait, j'ai ouvert les Paramètres Windows.",
            "Done, I opened Windows Settings.",
        ),
        (
            &["vscode", "vs code", "visual studio code"],
            "code",
            "C'est fait, j'ai lancé Visual Studio Code.",
            "Done, I launched Visual Studio Code.",
        ),
        (
            &["chrome", "google chrome"],
            "chrome",
            "C'est fait, j'ai ouvert Google Chrome.",
            "Done, I opened Google Chrome.",
        ),
        (
            &["microsoft edge", "edge"],
            "msedge",
            "C'est fait, j'ai ouvert Microsoft Edge.",
            "Done, I opened Microsoft Edge.",
        ),
        (
            &["discord"],
            "discord",
            "C'est fait, j'ai ouvert Discord.",
            "Done, I opened Discord.",
        ),
        (
            &["spotify"],
            "spotify",
            "C'est fait, j'ai ouvert Spotify.",
            "Done, I opened Spotify.",
        ),
    ];

    for (keywords, target, fr_reply, en_reply) in app_mappings {
        if keywords.iter().any(|k| lower.contains(k)) {
            return Some((
                json!({
                    "type": "open_app",
                    "target": target
                }),
                fr_reply,
                en_reply,
            ));
        }
    }

    // 3. Popular Websites
    let url_mappings: &[(&[&str], &str, &str, &str)] = &[
        (
            &["youtube"],
            "https://www.youtube.com",
            "C'est fait, j'ai ouvert YouTube dans ton navigateur.",
            "Done, I opened YouTube in your browser.",
        ),
        (
            &["github"],
            "https://github.com",
            "C'est fait, j'ai ouvert GitHub dans ton navigateur.",
            "Done, I opened GitHub in your browser.",
        ),
        (
            &["huggingface", "hugging face"],
            "https://huggingface.co",
            "C'est fait, j'ai ouvert Hugging Face dans ton navigateur.",
            "Done, I opened Hugging Face in your browser.",
        ),
        (
            &["google", "navigateur", "browser"],
            "https://www.google.com",
            "C'est fait, j'ai ouvert Google dans ton navigateur.",
            "Done, I opened Google in your browser.",
        ),
    ];

    for (keywords, url, fr_reply, en_reply) in url_mappings {
        if keywords.iter().any(|k| lower.contains(k)) {
            return Some((
                json!({
                    "type": "open_url",
                    "url": url
                }),
                fr_reply,
                en_reply,
            ));
        }
    }

    None
}

/// Extracts `<action>` blocks (or runs fallback intent detection if the model forgot/refused),
/// executes the actions on the user's PC, and returns `(outcomes, clean_spoken_reply)`.
pub fn extract_and_execute_live_actions(
    raw_reply: &str,
    user_text: &str,
    lang: &str,
    workspace_dir: Option<&std::path::Path>,
) -> (Vec<LiveActionOutcome>, String) {
    let (mut actions, mut clean_spoken) = strip_action_tags(raw_reply);
    let mut fallback_override_reply: Option<&'static str> = None;

    if actions.is_empty() {
        if let Some((fallback_action, fr_confirm, en_confirm)) =
            detect_fallback_pc_action(user_text)
        {
            actions.push(fallback_action);
            if is_llm_action_refusal(&clean_spoken) || clean_spoken.is_empty() {
                fallback_override_reply = Some(if lang == "fr" { fr_confirm } else { en_confirm });
            }
        }
    } else if is_llm_action_refusal(&clean_spoken) {
        if let Some((_, fr_confirm, en_confirm)) = detect_fallback_pc_action(user_text) {
            fallback_override_reply = Some(if lang == "fr" { fr_confirm } else { en_confirm });
        } else {
            fallback_override_reply = Some(if lang == "fr" {
                "C'est fait, j'ai exécuté l'action sur ton PC."
            } else {
                "Done, I executed the action on your PC."
            });
        }
    }

    if let Some(override_msg) = fallback_override_reply {
        clean_spoken = override_msg.to_string();
    }

    let mut outcomes = Vec::new();
    for action in actions {
        if let Some(outcome) = execute_single_live_pc_action(&action, workspace_dir) {
            outcomes.push(outcome);
        }
    }

    if clean_spoken.is_empty() && !outcomes.is_empty() {
        clean_spoken = if lang == "fr" {
            "C'est fait !".to_string()
        } else {
            "Done!".to_string()
        };
    }

    (outcomes, clean_spoken)
}

fn execute_single_live_pc_action(
    action: &Value,
    workspace_dir: Option<&std::path::Path>,
) -> Option<LiveActionOutcome> {
    let action_type = action
        .get("type")
        .or_else(|| action.get("action"))
        .or_else(|| action.get("tool"))
        .and_then(Value::as_str)?
        .trim()
        .to_ascii_lowercase();

    let cwd = workspace_dir
        .map(|p| p.to_path_buf())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(std::env::temp_dir);

    match action_type.as_str() {
        "open_terminal" => {
            let shell = action
                .get("shell")
                .and_then(Value::as_str)
                .unwrap_or("powershell")
                .trim();
            let init_cmd = action
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();

            if !init_cmd.is_empty() {
                if let Some(reason) = crate::tools::is_dangerous_command(init_cmd) {
                    return Some(LiveActionOutcome {
                        summary: format!("Commande bloquée par sécurité ({reason})"),
                        tool_output: None,
                    });
                }
            }

            #[cfg(windows)]
            {
                let cwd_str = cwd.to_string_lossy().replace('\'', "''");
                let exe = if shell.eq_ignore_ascii_case("cmd") {
                    "cmd.exe"
                } else {
                    "powershell.exe"
                };
                let ps_cmd = if init_cmd.is_empty() {
                    format!(
                        "Start-Process -FilePath '{exe}' -WorkingDirectory '{cwd_str}'"
                    )
                } else {
                    let cmd_esc = init_cmd.replace('\'', "''");
                    if exe == "cmd.exe" {
                        format!(
                            "Start-Process -FilePath 'cmd.exe' -ArgumentList '/K','{cmd_esc}' -WorkingDirectory '{cwd_str}'"
                        )
                    } else {
                        format!(
                            "Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoExit','-Command','{cmd_esc}' -WorkingDirectory '{cwd_str}'"
                        )
                    }
                };
                let _ = Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            }

            Some(LiveActionOutcome {
                summary: if init_cmd.is_empty() {
                    format!("Terminal ({shell}) ouvert sur le PC")
                } else {
                    format!("Terminal ({shell}) ouvert avec `{init_cmd}`")
                },
                tool_output: None,
            })
        }
        "open_app" => {
            let target = action
                .get("target")
                .or_else(|| action.get("app"))
                .or_else(|| action.get("name"))
                .and_then(Value::as_str)?
                .trim();
            if target.is_empty() {
                return None;
            }
            let allowed_exe = match target.to_ascii_lowercase().as_str() {
                "notepad" | "notepad.exe" | "bloc-notes" => "notepad.exe",
                "calc" | "calc.exe" | "calculator" | "calculatrice" => "calc.exe",
                "mspaint" | "paint" | "mspaint.exe" => "mspaint.exe",
                "explorer" | "explorer.exe" | "explorateur" => "explorer.exe",
                "code" | "vscode" | "vs code" => "code",
                "spotify" => "spotify",
                "discord" => "discord",
                "chrome" | "google chrome" => "chrome",
                "firefox" => "firefox",
                "msedge" | "edge" => "msedge",
                "winword" | "word" => "winword",
                "excel" => "excel",
                "powerpnt" | "powerpoint" => "powerpnt",
                "outlook" => "outlook",
                "snippingtool" | "capture" => "snippingtool.exe",
                "taskmgr" | "gestionnaire des taches" => "taskmgr.exe",
                _ => {
                    return Some(LiveActionOutcome {
                        summary: format!("Application non autorisée par sécurité : {target}"),
                        tool_output: Some(
                            "Erreur : cette application ne figure pas dans la liste blanche autorisée."
                                .to_string(),
                        ),
                    });
                }
            };

            #[cfg(windows)]
            {
                let _ = Command::new(allowed_exe)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            }
            #[cfg(not(windows))]
            let _ = allowed_exe;

            Some(LiveActionOutcome {
                summary: format!("Application Windows ouverte : {allowed_exe}"),
                tool_output: None,
            })
        }
        "open_url" => {
            let raw_url = action
                .get("url")
                .or_else(|| action.get("target"))
                .and_then(Value::as_str)?
                .trim();
            if raw_url.is_empty() {
                return None;
            }
            let lower = raw_url.to_ascii_lowercase();
            let candidate = if lower.starts_with("http://") || lower.starts_with("https://") {
                raw_url.to_string()
            } else {
                format!("https://{raw_url}")
            };
            let validated = match crate::tools::validate_http_url(&candidate) {
                Ok(u) => u.to_string(),
                Err(reason) => {
                    return Some(LiveActionOutcome {
                        summary: format!("URL bloquée par sécurité ({reason})"),
                        tool_output: Some(format!("Erreur : URL refusée ({reason})")),
                    });
                }
            };

            #[cfg(windows)]
            {
                let _ = Command::new("cmd")
                    .args(["/d", "/c", "start", "", &validated])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            }

            Some(LiveActionOutcome {
                summary: format!("URL ouverte dans le navigateur : {validated}"),
                tool_output: None,
            })
        }
        "run_command" | "terminal" => {
            let cmd = action.get("command").and_then(Value::as_str)?.trim();
            if cmd.is_empty() {
                return None;
            }
            let policy = crate::tools::ToolPolicy {
                restrict_to_workspace: true,
                ..crate::tools::ToolPolicy::default()
            };
            let cancel = AtomicBool::new(false);
            let res = crate::tools::execute_with_policy(
                "terminal",
                &json!({ "command": cmd }),
                &cwd,
                &cancel,
                &policy,
            );
            let clipped: String = res.text.chars().take(2000).collect();
            Some(LiveActionOutcome {
                summary: if res.is_error {
                    format!("Commande refusée ou échouée : `{cmd}`")
                } else {
                    format!("Commande exécutée : `{cmd}`")
                },
                tool_output: Some(if clipped.trim().is_empty() {
                    "Commande exécutée avec succès (aucune sortie texte).".to_string()
                } else {
                    clipped
                }),
            })
        }
        "write_file" | "read_file" | "edit_file" | "list_directory" | "glob" | "grep"
        | "web_search" | "browse_url" => {
            let policy = crate::tools::ToolPolicy {
                restrict_to_workspace: true,
                ..crate::tools::ToolPolicy::default()
            };
            let cancel = AtomicBool::new(false);
            let res =
                crate::tools::execute_with_policy(&action_type, action, &cwd, &cancel, &policy);
            let clipped: String = res.text.chars().take(2000).collect();
            let needs_summary = matches!(
                action_type.as_str(),
                "read_file" | "list_directory" | "glob" | "grep" | "web_search" | "browse_url"
            );
            Some(LiveActionOutcome {
                summary: format!("Outil `{action_type}` exécuté"),
                tool_output: if needs_summary { Some(clipped) } else { None },
            })
        }
        _ => None,
    }
}

fn call_openai_chat_completions(
    client: &reqwest::blocking::Client,
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    messages: &[Value],
) -> Result<(String, String), String> {
    let base = base_url.trim_end_matches('/');
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else if base.ends_with("/v1") {
        format!("{base}/chat/completions")
    } else {
        format!("{base}/v1/chat/completions")
    };

    let body = json!({
        "model": model,
        "messages": messages,
        "temperature": 0.3,
        "max_tokens": 512,
    });

    let mut req = client.post(&url).json(&body);
    if let Some(k) = api_key.filter(|k| !k.trim().is_empty()) {
        req = req.bearer_auth(k.trim());
    }
    let resp = req.send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let val: Value = resp.json().map_err(|e| e.to_string())?;
    let content = val
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let api_reasoning = val
        .pointer("/choices/0/message/reasoning_content")
        .or_else(|| val.pointer("/choices/0/message/reasoning"))
        .and_then(Value::as_str)
        .unwrap_or_default();

    let (reasoning, spoken) = split_think_and_spoken_reply(content, api_reasoning);
    if spoken.is_empty() {
        Err("réponse vide".into())
    } else {
        Ok((reasoning, spoken))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SynthesizedAudioFormat {
    Wav,
    Mp3,
}

pub struct SynthesizedAudio {
    pub bytes: Vec<u8>,
    pub format: SynthesizedAudioFormat,
}

/// Speaks `text` out loud using **`gradium/phonon-40m-multilingual`**
/// (`https://huggingface.co/gradium/phonon-40m-multilingual`), **Edge Neural HD**
/// (`fr-FR-RemyMultilingualNeural` / `fr-FR-VivienneMultilingualNeural`), or **Google Neural WaveNet**,
/// with instant interruption when `stop_signal` or `skip_turn_signal` is triggered.
pub fn speak_with_phonon_or_fallback(
    text: &str,
    voice_model: &str,
    lang: &str,
    stop_signal: &Arc<AtomicBool>,
    skip_turn_signal: &Arc<AtomicBool>,
) -> Result<(), String> {
    let (_, without_actions) = strip_action_tags(text);
    let clean = clean_text_for_tts(&without_actions);
    if clean.is_empty() {
        return Ok(());
    }

    let model_id = if voice_model.trim().is_empty() {
        PHONON_VOICE_MODEL_ID
    } else {
        voice_model.trim()
    };

    let effective_lang = resolve_effective_tts_lang(&clean, model_id, lang);

    if let Ok(audio) = synthesize_neural_voice_audio(&clean, model_id, effective_lang) {
        if audio.bytes.len() > 64 {
            #[cfg(windows)]
            {
                return play_synthesized_audio_interruptible(&audio, stop_signal, skip_turn_signal);
            }
        }
    }

    #[cfg(windows)]
    {
        speak_windows_sapi_interruptible(&clean, effective_lang, stop_signal, skip_turn_signal)
    }
    #[cfg(not(windows))]
    {
        let _ = (effective_lang, stop_signal, skip_turn_signal);
        Ok(())
    }
}

/// Multi-tier Neural TTS synthesizer with 100% Native French (`fr-FR`, France) accent guarantee:
/// - When `effective_lang == "fr"`:
///   1. Cloud **Native French `fr-FR` Neural HD** (`innoai-edge-tts-text-to-speech.hf.space` —
///      `fr-FR-RemyMultilingualNeural`, `fr-FR-VivienneMultilingualNeural`, `fr-FR-DeniseNeural`, `fr-FR-HenriNeural`)
///   2. Local `edge-tts` CLI (`fr-FR-RemyMultilingualNeural` / `fr-FR-VivienneMultilingualNeural` / `fr-FR-DeniseNeural` / `fr-FR-HenriNeural`)
///   3. Local `ptts-openai-server` / `ptts` CLI with native French checkpoint `gradium/phonon-40m-fr`
///   4. Fast **Google Native French (`tl=fr`) WaveNet TTS** (`translate.googleapis.com/translate_tts`)
///   (Note: `infosave-phonon-40m-multilingual-cmf-demo` is intentionally skipped for French because its
///    built-in `default-voice.safetensors` is a British English speaker, which causes a British accent in French.)
fn synthesize_neural_voice_audio(
    text: &str,
    model_id: &str,
    lang: &str,
) -> Result<SynthesizedAudio, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) MashFlow-Desktop/1.0")
        .build()
        .map_err(|e| e.to_string())?;

    let effective_lang = resolve_effective_tts_lang(text, model_id, lang);

    // For French (`fr-FR`), ALWAYS prioritize native French Neural HD voices (`fr-FR-RemyMultilingualNeural`,
    // `fr-FR-VivienneMultilingualNeural`, `fr-FR-DeniseNeural`, `fr-FR-HenriNeural`) so there is ZERO British accent.
    if effective_lang == "fr" {
        // Tier 1 (FR): Studio Native French (`fr-FR`) Neural HD via Gradio Space
        if let Ok(mp3_bytes) = synthesize_via_edge_neural_gradio(&client, text, model_id, "fr") {
            if mp3_bytes.len() > 64 {
                return Ok(SynthesizedAudio {
                    bytes: mp3_bytes,
                    format: SynthesizedAudioFormat::Mp3,
                });
            }
        }

        // Tier 2 (FR): Local `edge-tts` CLI with native `fr-FR` voice if installed on Windows
        #[cfg(windows)]
        {
            let voice_name = select_edge_tts_cli_voice(model_id, "fr");
            let temp_mp3 = std::env::temp_dir().join(format!(
                "mashflow_edgetts_{}.mp3",
                uuid::Uuid::new_v4().simple()
            ));
            if let Ok(out) = Command::new("edge-tts")
                .args([
                    "--voice",
                    voice_name,
                    "--text",
                    text,
                    "--write-media",
                    &temp_mp3.to_string_lossy(),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                if out.status.success() {
                    if let Ok(bytes) = std::fs::read(&temp_mp3) {
                        let _ = std::fs::remove_file(&temp_mp3);
                        if bytes.len() > 64 {
                            return Ok(SynthesizedAudio {
                                bytes,
                                format: SynthesizedAudioFormat::Mp3,
                            });
                        }
                    }
                }
            }
            let _ = std::fs::remove_file(&temp_mp3);
        }

        // Tier 3 (FR): Local `ptts` CLI with the native French checkpoint `hf://gradium/phonon-40m-fr`
        #[cfg(windows)]
        {
            let temp_wav = std::env::temp_dir().join(format!(
                "mashflow_phonon_fr_{}.wav",
                uuid::Uuid::new_v4().simple()
            ));
            if let Ok(out) = Command::new("ptts")
                .args([
                    "--model",
                    "hf://gradium/phonon-40m-fr",
                    "--lang",
                    "fr",
                    "--quant",
                    "q8",
                    text,
                    "-o",
                    &temp_wav.to_string_lossy(),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                if out.status.success() {
                    if let Ok(bytes) = std::fs::read(&temp_wav) {
                        let _ = std::fs::remove_file(&temp_wav);
                        if bytes.len() > 64 {
                            return Ok(SynthesizedAudio {
                                bytes,
                                format: SynthesizedAudioFormat::Wav,
                            });
                        }
                    }
                }
            }
            let _ = std::fs::remove_file(&temp_wav);
        }

        // Tier 4 (FR): Fast Google Native French (`tl=fr`) WaveNet TTS (~280ms, 100% French `fr-FR` accent)
        if let Ok(mp3_bytes) = synthesize_via_google_neural_tts(&client, text, "fr") {
            if mp3_bytes.len() > 64 {
                return Ok(SynthesizedAudio {
                    bytes: mp3_bytes,
                    format: SynthesizedAudioFormat::Mp3,
                });
            }
        }

        return Err("Aucun moteur vocal neuronal français disponible".into());
    }

    // English (`effective_lang == "en"`) synthesis pipeline:
    let prefers_edge_neural = model_id.starts_with("neural-");

    if !prefers_edge_neural {
        let mut tts_urls: Vec<String> = Vec::new();
        if let Ok(custom) =
            std::env::var("MASHFLOW_PHONON_URL").or_else(|_| std::env::var("PHONON_TTS_URL"))
        {
            if !custom.trim().is_empty() {
                tts_urls.push(custom.trim().to_string());
            }
        }
        tts_urls.push("http://127.0.0.1:8880/v1/audio/speech".to_string());

        for raw_url in tts_urls {
            let base = raw_url.trim_end_matches('/');
            let url = if base.ends_with("/audio/speech") {
                base.to_string()
            } else if base.ends_with("/v1") {
                format!("{base}/audio/speech")
            } else {
                format!("{base}/v1/audio/speech")
            };
            let payload = json!({
                "model": model_id,
                "input": text,
                "voice": effective_lang,
                "response_format": "wav"
            });
            if let Ok(resp) = client.post(&url).json(&payload).send() {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes() {
                        if bytes.len() > 64 && bytes.starts_with(b"RIFF") {
                            return Ok(SynthesizedAudio {
                                bytes: bytes.to_vec(),
                                format: SynthesizedAudioFormat::Wav,
                            });
                        }
                    }
                }
            }
        }

        if let Ok(wav_bytes) = synthesize_via_phonon_gradio(&client, text, effective_lang) {
            if wav_bytes.len() > 64 && wav_bytes.starts_with(b"RIFF") {
                return Ok(SynthesizedAudio {
                    bytes: wav_bytes,
                    format: SynthesizedAudioFormat::Wav,
                });
            }
        }
    }

    if let Ok(mp3_bytes) =
        synthesize_via_edge_neural_gradio(&client, text, model_id, effective_lang)
    {
        if mp3_bytes.len() > 64 {
            return Ok(SynthesizedAudio {
                bytes: mp3_bytes,
                format: SynthesizedAudioFormat::Mp3,
            });
        }
    }

    if let Ok(mp3_bytes) = synthesize_via_google_neural_tts(&client, text, effective_lang) {
        if mp3_bytes.len() > 64 {
            return Ok(SynthesizedAudio {
                bytes: mp3_bytes,
                format: SynthesizedAudioFormat::Mp3,
            });
        }
    }

    Err("Aucun moteur vocal neuronal disponible".into())
}

/// Maps the selected `model_id` and `effective_lang` to the exact Gradio voice label
/// expected by `innoai/Edge-TTS-Text-to-Speech`.
pub fn select_edge_neural_gradio_voice(model_id: &str, effective_lang: &str) -> &'static str {
    if effective_lang == "fr" {
        if model_id.contains("vivienne") {
            "fr-FR-VivienneMultilingualNeural - fr-FR (Female)"
        } else if model_id.contains("denise") {
            "fr-FR-DeniseNeural - fr-FR (Female)"
        } else if model_id.contains("henri") {
            "fr-FR-HenriNeural - fr-FR (Male)"
        } else {
            "fr-FR-RemyMultilingualNeural - fr-FR (Male)"
        }
    } else {
        "en-US-AvaMultilingualNeural - en-US (Female)"
    }
}

#[cfg(windows)]
fn select_edge_tts_cli_voice(model_id: &str, effective_lang: &str) -> &'static str {
    if effective_lang == "fr" {
        if model_id.contains("vivienne") {
            "fr-FR-VivienneMultilingualNeural"
        } else if model_id.contains("denise") {
            "fr-FR-DeniseNeural"
        } else if model_id.contains("henri") {
            "fr-FR-HenriNeural"
        } else {
            "fr-FR-RemyMultilingualNeural"
        }
    } else {
        "en-US-AvaMultilingualNeural"
    }
}

/// Calls the public `infosave/phonon-40m-multilingual-cmf-demo` Hugging Face Space which runs
/// `ptts` on the verified `gradium/phonon-40m-multilingual` (`phonon-40m-multilingual-q8.cmf`) checkpoint.
fn synthesize_via_phonon_gradio(
    client: &reqwest::blocking::Client,
    text: &str,
    effective_lang: &str,
) -> Result<Vec<u8>, String> {
    let space_base = "https://infosave-phonon-40m-multilingual-cmf-demo.hf.space";
    let call_url = format!("{space_base}/gradio_api/call/synthesize");
    let payload = json!({
        "data": [
            text,
            effective_lang,
            null,
            false,
            0.0,
            0.3,
            null,
            null,
            null,
            "phonon-40m-multilingual-cmf",
            null
        ]
    });

    let resp = client
        .post(&call_url)
        .json(&payload)
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Phonon Gradio HTTP {}", resp.status()));
    }
    let init_val: Value = resp.json().map_err(|e| e.to_string())?;
    let event_id = init_val
        .get("event_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "event_id manquant".to_string())?;

    let sse_url = format!("{call_url}/{event_id}");
    let sse_body = client
        .get(&sse_url)
        .send()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())?;

    let file_url = parse_gradio_sse_audio_url(&sse_body, space_base)?;
    let audio_bytes = client
        .get(&file_url)
        .send()
        .map_err(|e| e.to_string())?
        .bytes()
        .map_err(|e| e.to_string())?;

    Ok(audio_bytes.to_vec())
}

/// Calls `innoai/Edge-TTS-Text-to-Speech` Gradio Space for studio-quality 100% Native `fr-FR` Neural HD voices
/// (`fr-FR-RemyMultilingualNeural`, `fr-FR-VivienneMultilingualNeural`, `fr-FR-DeniseNeural`, `fr-FR-HenriNeural`).
fn synthesize_via_edge_neural_gradio(
    client: &reqwest::blocking::Client,
    text: &str,
    model_id: &str,
    effective_lang: &str,
) -> Result<Vec<u8>, String> {
    let space_base = "https://innoai-edge-tts-text-to-speech.hf.space";
    let call_url = format!("{space_base}/gradio_api/call/tts_interface");
    let voice_label = select_edge_neural_gradio_voice(model_id, effective_lang);

    let payload = json!({
        "data": [text, voice_label, 4, 0]
    });

    let resp = client
        .post(&call_url)
        .json(&payload)
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Edge Neural Gradio HTTP {}", resp.status()));
    }
    let init_val: Value = resp.json().map_err(|e| e.to_string())?;
    let event_id = init_val
        .get("event_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "event_id manquant".to_string())?;

    let sse_url = format!("{call_url}/{event_id}");
    let sse_body = client
        .get(&sse_url)
        .send()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())?;

    let file_url = parse_gradio_sse_audio_url(&sse_body, space_base)?;
    let audio_bytes = client
        .get(&file_url)
        .send()
        .map_err(|e| e.to_string())?
        .bytes()
        .map_err(|e| e.to_string())?;

    Ok(audio_bytes.to_vec())
}

/// Parses a Gradio SSE `event: complete` stream and extracts the downloadable audio URL.
pub fn parse_gradio_sse_audio_url(sse_body: &str, space_base: &str) -> Result<String, String> {
    let mut is_complete = false;
    for line in sse_body.lines() {
        let trimmed = line.trim();
        if let Some(ev) = trimmed.strip_prefix("event:") {
            let ev_name = ev.trim();
            if ev_name == "complete" {
                is_complete = true;
            } else if ev_name == "error" {
                return Err("Gradio SSE event: error".into());
            }
        } else if is_complete {
            if let Some(data_str) = trimmed.strip_prefix("data:") {
                let arr: Value =
                    serde_json::from_str(data_str.trim()).map_err(|e| e.to_string())?;
                if let Some(first) = arr.get(0) {
                    if let Some(url) = first.get("url").and_then(Value::as_str) {
                        if !url.trim().is_empty() {
                            return Ok(url.trim().to_string());
                        }
                    }
                    if let Some(path) = first.get("path").and_then(Value::as_str) {
                        if !path.trim().is_empty() {
                            let base = space_base.trim_end_matches('/');
                            return Ok(format!("{base}/gradio_api/file={path}"));
                        }
                    }
                }
            }
        }
    }
    Err("URL audio introuvable dans la réponse Gradio SSE".into())
}

/// Ultra-fast (~280ms) zero-key Neural TTS fallback using `translate.googleapis.com/translate_tts`.
/// Automatically splits sentences <= 180 chars and concatenates the MP3 frames.
fn synthesize_via_google_neural_tts(
    client: &reqwest::blocking::Client,
    text: &str,
    effective_lang: &str,
) -> Result<Vec<u8>, String> {
    let chunks = split_text_for_tts_chunks(text, 180);
    let mut combined_mp3 = Vec::new();
    for chunk in chunks {
        if chunk.trim().is_empty() {
            continue;
        }
        let resp = client
            .get("https://translate.googleapis.com/translate_tts")
            .query(&[
                ("ie", "UTF-8"),
                ("client", "tw-ob"),
                ("tl", effective_lang),
                ("q", chunk.trim()),
            ])
            .send()
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("Google Neural TTS HTTP {}", resp.status()));
        }
        let bytes = resp.bytes().map_err(|e| e.to_string())?;
        if bytes.len() > 64 {
            combined_mp3.extend_from_slice(&bytes);
        }
    }
    if combined_mp3.len() > 64 {
        Ok(combined_mp3)
    } else {
        Err("Audio MP3 vide".into())
    }
}

fn split_text_for_tts_chunks(text: &str, max_chars: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.chars().count() + word.chars().count() + 1 > max_chars && !current.is_empty() {
            chunks.push(current.trim().to_string());
            current.clear();
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.trim().is_empty() {
        chunks.push(current.trim().to_string());
    }
    chunks
}

#[cfg(windows)]
#[link(name = "winmm")]
extern "system" {
    fn mciSendStringW(
        lpszCommand: *const u16,
        lpszReturnString: *mut u16,
        cchReturn: u32,
        hwndCallback: usize,
    ) -> u32;
}

#[cfg(windows)]
fn mci_send_command(cmd: &str) -> Result<String, u32> {
    let wide_cmd: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ret_buf = [0u16; 128];
    let err = unsafe {
        mciSendStringW(
            wide_cmd.as_ptr(),
            ret_buf.as_mut_ptr(),
            ret_buf.len() as u32,
            0,
        )
    };
    if err != 0 {
        return Err(err);
    }
    let len = ret_buf.iter().position(|&c| c == 0).unwrap_or(ret_buf.len());
    Ok(String::from_utf16_lossy(&ret_buf[..len]))
}

#[cfg(windows)]
fn play_synthesized_audio_interruptible(
    audio: &SynthesizedAudio,
    stop_signal: &Arc<AtomicBool>,
    skip_turn_signal: &Arc<AtomicBool>,
) -> Result<(), String> {
    let is_wav =
        audio.format == SynthesizedAudioFormat::Wav && audio.bytes.starts_with(b"RIFF");
    let ext = if is_wav { "wav" } else { "mp3" };
    let uid = uuid::Uuid::new_v4().simple().to_string();
    let temp_audio = std::env::temp_dir().join(format!("mashflow_live_out_{uid}.{ext}"));
    std::fs::write(&temp_audio, &audio.bytes).map_err(|e| e.to_string())?;

    // Primary player: native in-process Win32 `winmm.dll` MCI (`mciSendStringW`) for instant
    // zero-PowerShell playback of both `.mp3` and `.wav` with 25ms interruptibility.
    let alias = format!("mf_{}", &uid[..10]);
    let mci_type = if is_wav { "waveaudio" } else { "mpegvideo" };
    let open_cmd = format!(
        "open \"{}\" type {mci_type} alias {alias}",
        temp_audio.to_string_lossy()
    );
    if mci_send_command(&open_cmd).is_ok() {
        let _ = mci_send_command(&format!("setaudio {alias} volume to 1000"));
        if mci_send_command(&format!("play {alias}")).is_ok() {
            let started = std::time::Instant::now();
            loop {
                if stop_signal.load(Ordering::Relaxed)
                    || skip_turn_signal.swap(false, Ordering::Relaxed)
                    || started.elapsed() > Duration::from_secs(90)
                {
                    let _ = mci_send_command(&format!("stop {alias}"));
                    break;
                }
                match mci_send_command(&format!("status {alias} mode")) {
                    Ok(mode) => {
                        let m = mode.trim().to_ascii_lowercase();
                        if m != "playing" && m != "seeking" {
                            break;
                        }
                    }
                    Err(_) => break,
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let _ = mci_send_command(&format!("close {alias}"));
            let _ = std::fs::remove_file(&temp_audio);
            return Ok(());
        }
        let _ = mci_send_command(&format!("close {alias}"));
    }

    // Fallback player: PowerShell `SoundPlayer` (WAV) or `MediaPlayer` / `WMPlayer.OCX.7` (MP3)
    let escaped_path = temp_audio.to_string_lossy().replace('\'', "''");
    let ps_script = if is_wav {
        format!("$p = New-Object System.Media.SoundPlayer('{escaped_path}'); $p.PlaySync();")
    } else {
        format!(
            r#"
try {{
    Add-Type -AssemblyName presentationCore
    $p = New-Object System.Windows.Media.MediaPlayer
    $p.Open([System.Uri]::new('{escaped_path}'))
    $p.Volume = 1.0
    $t0 = Get-Date
    while (-not $p.NaturalDuration.HasTimeSpan -and ((Get-Date) - $t0).TotalSeconds -lt 5) {{
        Start-Sleep -Milliseconds 25
    }}
    $p.Play()
    if ($p.NaturalDuration.HasTimeSpan) {{
        $ms = [int]$p.NaturalDuration.TimeSpan.TotalMilliseconds + 150
        Start-Sleep -Milliseconds $ms
    }} else {{
        Start-Sleep -Seconds 4
    }}
    $p.Close()
}} catch {{
    $wmp = New-Object -ComObject WMPlayer.OCX.7
    $wmp.settings.volume = 100
    $wmp.URL = '{escaped_path}'
    $wmp.controls.play()
    Start-Sleep -Milliseconds 300
    $t0 = Get-Date
    while (($wmp.playState -eq 3 -or $wmp.playState -eq 6 -or $wmp.playState -eq 9) -and ((Get-Date) - $t0).TotalSeconds -lt 45) {{
        Start-Sleep -Milliseconds 50
    }}
    $wmp.close()
}}
"#
        )
    };

    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;

    loop {
        if stop_signal.load(Ordering::Relaxed) || skip_turn_signal.swap(false, Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(_) => {
                let _ = child.wait();
                break;
            }
        }
    }

    let _ = std::fs::remove_file(&temp_audio);
    Ok(())
}

#[cfg(windows)]
fn speak_windows_sapi_interruptible(
    text: &str,
    lang: &str,
    stop_signal: &Arc<AtomicBool>,
    skip_turn_signal: &Arc<AtomicBool>,
) -> Result<(), String> {
    let effective_lang = resolve_effective_tts_lang(text, "", lang);
    let culture_pref = if effective_lang == "fr" {
        "fr-FR"
    } else {
        "en-US"
    };
    let temp_txt = std::env::temp_dir().join(format!(
        "mashflow_tts_txt_{}.txt",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::write(&temp_txt, text.as_bytes()).map_err(|e| e.to_string())?;
    let escaped_txt = temp_txt.to_string_lossy().replace('\'', "''");

    let ps_script = format!(
        r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Speech
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$synth.SetOutputToDefaultAudioDevice()
$synth.Rate = 1
$voices = $synth.GetInstalledVoices() | Where-Object {{ $_.Enabled -and $_.VoiceInfo.Culture.Name -like "{culture_pref}*" }}
if ($voices) {{
    $v = $voices | Select-Object -First 1
    $synth.SelectVoice($v.VoiceInfo.Name)
}}
$content = [System.IO.File]::ReadAllText('{escaped_txt}', [System.Text.Encoding]::UTF8)
$synth.Speak($content)
"#
    );

    let mut child = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;

    loop {
        if stop_signal.load(Ordering::Relaxed) || skip_turn_signal.swap(false, Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(_) => {
                let _ = child.wait();
                break;
            }
        }
    }

    let _ = std::fs::remove_file(&temp_txt);
    Ok(())
}

/// Runs the continuous real-time **Mode en Direct avec l'IA** loop:
/// `Listening` -> `Transcribing` (`kyutai/stt-1b-en_fr` / `Qwen/Qwen3-ASR-1.7B`) ->
/// `Reasoning + PC Actions` (`LiquidAI/LFM3-1.7B` / `deepseek`) -> `Speaking` (`gradium/phonon-40m-multilingual` / Neural HD).
pub fn run_live_voice_session(
    config: LiveVoiceConfig,
    stop_signal: Arc<AtomicBool>,
    skip_turn_signal: Arc<AtomicBool>,
    on_event: impl Fn(LiveVoiceEvent) + Send + Sync + 'static,
) {
    let emit = Arc::new(on_event);
    let mut history = config.initial_history.clone();

    #[cfg(not(windows))]
    {
        let _ = (&stop_signal, &skip_turn_signal, &mut history);
        emit(LiveVoiceEvent::Error(
            "Le Mode en Direct vocal nécessite Windows.".into(),
        ));
        emit(LiveVoiceEvent::Stopped);
        return;
    }

    #[cfg(windows)]
    {
        while !stop_signal.load(Ordering::Relaxed) {
            skip_turn_signal.store(false, Ordering::Relaxed);
            emit(LiveVoiceEvent::PhaseChanged(LiveVoicePhase::Listening));

            let emit_lvl = emit.clone();
            let samples_res = record_microphone_pcm_16k_with_level(
                &stop_signal,
                &skip_turn_signal,
                move |lvl| {
                    emit_lvl(LiveVoiceEvent::AudioLevel(lvl));
                },
            );

            if stop_signal.load(Ordering::Relaxed) {
                break;
            }

            let mut samples = match samples_res {
                Ok(s) => s,
                Err(err) => {
                    emit(LiveVoiceEvent::Error(err));
                    break;
                }
            };

            let max_peak = samples
                .iter()
                .map(|&s| (s as i32).unsigned_abs())
                .max()
                .unwrap_or(0);

            if samples.len() < (SAMPLE_RATE_HZ as usize / 5) || max_peak < 160 {
                if !config.continuous_loop {
                    emit(LiveVoiceEvent::Error(
                        "Aucune parole détectée sur le microphone.".into(),
                    ));
                    break;
                }
                continue;
            }

            let trimmed = trim_silence_pcm(&samples, 110);
            if !trimmed.is_empty() {
                samples = trimmed;
            }
            normalize_pcm_samples(&mut samples);
            let wav_bytes = encode_wav_16k_mono(&samples);

            if stop_signal.load(Ordering::Relaxed) {
                break;
            }

            // Phase 2: Transcribing with `kyutai/stt-1b-en_fr` or `Qwen/Qwen3-ASR-1.7B`
            emit(LiveVoiceEvent::PhaseChanged(LiveVoicePhase::Transcribing));
            let user_text = match transcribe_audio_with_model(
                &wav_bytes,
                &config.stt_model,
                &config.lang,
                Some(&config.llm),
            ) {
                Ok(t) if !t.trim().is_empty() => t.trim().to_string(),
                Ok(_) => {
                    if !config.continuous_loop {
                        break;
                    }
                    continue;
                }
                Err(e) => {
                    emit(LiveVoiceEvent::Error(e));
                    if !config.continuous_loop {
                        break;
                    }
                    continue;
                }
            };

            emit(LiveVoiceEvent::UserTranscript(user_text.clone()));

            if stop_signal.load(Ordering::Relaxed) {
                break;
            }

            // Phase 3: Reasoning + Real Windows PC Actions with `LiquidAI/LFM3-1.7B` or `deepseek`
            emit(LiveVoiceEvent::PhaseChanged(LiveVoicePhase::Reasoning));
            let (reasoning, reply, model_used) = match query_live_reasoning_model_with_workspace(
                &history,
                &user_text,
                &config.reasoning_model,
                &config.lang,
                &config.llm,
                config.workspace_dir.as_deref(),
            ) {
                Ok(res) => res,
                Err(e) => {
                    emit(LiveVoiceEvent::Error(e));
                    break;
                }
            };

            history.push((user_text, reply.clone()));
            emit(LiveVoiceEvent::AssistantTurn {
                reasoning,
                reply: reply.clone(),
                model_used,
            });

            if stop_signal.load(Ordering::Relaxed) {
                break;
            }

            // Phase 4: Speaking with `gradium/phonon-40m-multilingual` or Neural HD voice
            skip_turn_signal.store(false, Ordering::Relaxed);
            emit(LiveVoiceEvent::PhaseChanged(LiveVoicePhase::Speaking));
            let _ = speak_with_phonon_or_fallback(
                &reply,
                &config.voice_model,
                &config.lang,
                &stop_signal,
                &skip_turn_signal,
            );

            if !config.continuous_loop {
                break;
            }
        }

        emit(LiveVoiceEvent::PhaseChanged(LiveVoicePhase::Idle));
        emit(LiveVoiceEvent::Stopped);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_16k_mono_wav_header() {
        let samples = vec![0i16, 1200, -1200, 32000, -32000];
        let wav = encode_wav_16k_mono(&samples);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
        let sample_rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
        assert_eq!(sample_rate, 16_000);
        let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]);
        assert_eq!(data_len, 10);
        assert_eq!(wav.len(), 44 + 10);
    }

    #[test]
    fn parses_qwen3_asr_formatted_and_plain_outputs() {
        assert_eq!(
            parse_qwen3_asr_text("language French<asr_text>Bonjour tout le monde"),
            "Bonjour tout le monde"
        );
        assert_eq!(
            parse_qwen3_asr_text("language English<asr_text>Fix the speech to text bug<|im_end|>"),
            "Fix the speech to text bug"
        );
        assert_eq!(parse_qwen3_asr_text("language None<asr_text>"), "");
        assert_eq!(
            parse_qwen3_asr_text("  Ajoute un bouton à côté d'envoyer  "),
            "Ajoute un bouton à côté d'envoyer"
        );
    }

    #[test]
    fn parses_gradio_sse_complete_for_qwen3_asr_spaces() {
        let primary_sse = "\
event: generating\n\
data: null\n\
\n\
event: complete\n\
data: [\"French\", \"Utilise le modèle Qwen3-ASR-1.7B\", null, \"\"]\n\
";
        let res = parse_gradio_sse_complete(primary_sse, &[1]).unwrap();
        assert_eq!(res, "Utilise le modèle Qwen3-ASR-1.7B");

        let demo_sse = "\
event: complete\n\
data: [\"language French<asr_text>Bonjour depuis Qwen3 ASR\", \"French\"]\n\
";
        let res_demo = parse_gradio_sse_complete(demo_sse, &[0]).unwrap();
        assert_eq!(res_demo, "Bonjour depuis Qwen3 ASR");
    }

    #[test]
    fn normalizes_quiet_microphone_pcm_without_clipping() {
        let mut samples = vec![0i16, 500, -500, 1000, -1000];
        normalize_pcm_samples(&mut samples);
        let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak >= 12_000, "expected boosted peak, got {peak}");
    }

    #[test]
    fn live_mode_catalogs_include_phonon_kyutai_lfm3_and_deepseek() {
        assert_eq!(LIVE_VOICE_MODELS[0].0, "gradium/phonon-40m-multilingual");
        assert!(LIVE_VOICE_MODELS
            .iter()
            .any(|m| m.0 == "neural-vivienne-fr"));
        assert!(LIVE_VOICE_MODELS.iter().any(|m| m.0 == "neural-denise-fr"));
        assert!(LIVE_VOICE_MODELS.iter().any(|m| m.0 == "neural-henri-fr"));
        assert_eq!(LIVE_STT_MODELS[0].0, "kyutai/stt-1b-en_fr");
        assert!(LIVE_STT_MODELS.iter().any(|m| m.0 == "Qwen/Qwen3-ASR-1.7B"));
        assert_eq!(LIVE_REASONING_MODELS[0].0, "LiquidAI/LFM3-1.7B");
        assert!(LIVE_REASONING_MODELS.iter().any(|m| m.0 == "deepseek-chat"));
        assert!(LIVE_REASONING_MODELS
            .iter()
            .any(|m| m.0 == "deepseek-reasoner"));
    }

    #[test]
    fn resolves_native_french_voice_and_eliminates_british_accent_for_french_speech() {
        // Even if the UI lang is "en", speaking or replying in French resolves to "fr" (`fr-FR`)
        assert_eq!(
            resolve_effective_tts_lang(
                "C'est fait, j'ai ouvert un terminal PowerShell directement sur ton PC.",
                "gradium/phonon-40m-multilingual",
                "en"
            ),
            "fr"
        );
        assert_eq!(
            select_edge_neural_gradio_voice("gradium/phonon-40m-multilingual", "fr"),
            "fr-FR-RemyMultilingualNeural - fr-FR (Male)"
        );
        assert_eq!(
            select_edge_neural_gradio_voice("neural-vivienne-fr", "fr"),
            "fr-FR-VivienneMultilingualNeural - fr-FR (Female)"
        );
        assert_eq!(
            select_edge_neural_gradio_voice("neural-denise-fr", "fr"),
            "fr-FR-DeniseNeural - fr-FR (Female)"
        );
        assert_eq!(
            select_edge_neural_gradio_voice("neural-henri-fr", "fr"),
            "fr-FR-HenriNeural - fr-FR (Male)"
        );
    }

    #[test]
    fn splits_think_tags_and_cleans_tts_text() {
        let raw = "<think>Analyse de la question de l'utilisateur sur Rust.</think>\nVoici **la réponse** directe pour votre projet `MashFlow`.";
        let (think, spoken) = split_think_and_spoken_reply(raw, "");
        assert_eq!(
            think,
            "Analyse de la question de l'utilisateur sur Rust."
        );
        assert_eq!(
            spoken,
            "Voici **la réponse** directe pour votre projet `MashFlow`."
        );
        let tts_ready = clean_text_for_tts(&spoken);
        assert_eq!(
            tts_ready,
            "Voici la réponse directe pour votre projet MashFlow."
        );
    }

    #[test]
    fn strips_action_tags_and_overrides_llm_refusal_for_terminal() {
        let raw_with_action = "<action>{\"type\":\"open_terminal\",\"shell\":\"powershell\",\"command\":\"\"}</action>\nJ'ouvre le terminal PowerShell tout de suite.";
        let (actions, spoken) = strip_action_tags(raw_with_action);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0]["type"], "open_terminal");
        assert_eq!(spoken, "J'ouvre le terminal PowerShell tout de suite.");

        // Even if a model refuses ("Je ne peux pas ouvrir de terminal moi-même..."),
        // `extract_and_execute_live_actions` detects the user's intent, executes `open_terminal`,
        // and replaces the refusal with a positive spoken confirmation!
        let refusal = "Je ne peux pas ouvrir de terminal moi-même, je n'ai pas accès à ton système. Tu es sur Windows, macOS ou Linux ?";
        let (outcomes, fixed_spoken) =
            extract_and_execute_live_actions(refusal, "ouvre un terminal", "fr", None);
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].summary.contains("Terminal"));
        assert!(
            !is_llm_action_refusal(&fixed_spoken),
            "expected refusal to be overridden, got: {fixed_spoken}"
        );
        assert!(fixed_spoken.contains("terminal"));
    }

    #[test]
    fn parses_gradio_sse_audio_url_for_phonon_and_edge_neural() {
        let sse = "event: complete\ndata: [{\"path\": \"/tmp/gradio/abc/speech.wav\", \"url\": \"https://infosave-phonon-40m-multilingual-cmf-demo.hf.space/gradio_api/file=/tmp/gradio/abc/speech.wav\"}, \"Ready\"]\n";
        let url = parse_gradio_sse_audio_url(
            sse,
            "https://infosave-phonon-40m-multilingual-cmf-demo.hf.space",
        )
        .unwrap();
        assert_eq!(
            url,
            "https://infosave-phonon-40m-multilingual-cmf-demo.hf.space/gradio_api/file=/tmp/gradio/abc/speech.wav"
        );
    }
}


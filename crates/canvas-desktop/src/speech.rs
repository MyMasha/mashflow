//! Speech-to-Text engine powered by `Qwen/Qwen3-ASR-1.7B`
//! (`https://huggingface.co/Qwen/Qwen3-ASR-1.7B`) with native Windows `winmm.dll`
//! 16 kHz 16-bit mono PCM microphone capture, heap-pinned DMA buffers, automatic gain
//! normalization, silence detection, manual stop-and-transcribe, and multi-tier fallback.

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

/// Hugging Face model identifier for the speech-to-text engine.
pub const QWEN3_ASR_MODEL_ID: &str = "Qwen/Qwen3-ASR-1.7B";
/// Hugging Face model card URL for `Qwen/Qwen3-ASR-1.7B`.
pub const QWEN3_ASR_MODEL_URL: &str = "https://huggingface.co/Qwen/Qwen3-ASR-1.7B";
/// Primary official Hugging Face Space running `Qwen/Qwen3-ASR-1.7B`.
const QWEN3_ASR_SPACE_PRIMARY: &str = "https://qwen-qwen3-asr.hf.space";
/// Secondary official Hugging Face Space running `Qwen/Qwen3-ASR-1.7B`.
const QWEN3_ASR_SPACE_DEMO: &str = "https://qwen-qwen3-asr-demo.hf.space";
/// Sample rate required by `Qwen/Qwen3-ASR-1.7B` (16,000 Hz mono PCM).
pub const SAMPLE_RATE_HZ: u32 = 16_000;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug)]
pub enum SpeechUpdate {
    /// Live partial text updated in real-time as the user speaks.
    Partial(String),
    /// Emitted as soon as microphone capture finishes and `Qwen/Qwen3-ASR-1.7B` starts transcribing.
    Transcribing,
    /// Final result when recognition completes or is stopped by the user.
    Finished(Result<String, String>),
}

/// Captures voice from the default microphone on Windows and transcribes it using
/// `Qwen/Qwen3-ASR-1.7B` (`https://huggingface.co/Qwen/Qwen3-ASR-1.7B`).
///
/// Clicking the microphone button a second time sets `cancel` to `true`, which stops
/// recording immediately and sends the captured audio to `Qwen/Qwen3-ASR-1.7B`.
#[cfg(windows)]
pub fn listen_streaming(
    cancel: Arc<AtomicBool>,
    lang: &str,
    llm: Option<LlmConfig>,
    on_update: impl Fn(SpeechUpdate) + Send + Sync + 'static,
) {
    let callback = Arc::new(on_update);
    match record_microphone_pcm_16k(&cancel) {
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

            match transcribe_with_qwen3_asr_1_7b(&wav_bytes, lang, llm.as_ref()) {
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
/// using `winmm.dll` (`windows::Win32::Media::Audio`) with heap-pinned `WAVEHDR` buffers.
///
/// Recording stops automatically after ~2.3 seconds of silence following speech, or immediately
/// when the user clicks the microphone button a second time (`stop_signal` = `true`).
#[cfg(windows)]
fn record_microphone_pcm_16k(stop_signal: &Arc<AtomicBool>) -> Result<Vec<i16>, String> {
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
        const SPEECH_START_PEAK: u32 = 350;
        const SPEECH_CONTINUE_PEAK: u32 = 230;
        // 23 chunks = 2.3 seconds of silence after speaking -> auto-finish & transcribe
        const END_SILENCE_CHUNKS: u32 = 23;
        // 100 chunks = 10 seconds of initial silence without speaking
        const INITIAL_SILENCE_CHUNKS: u32 = 100;
        // 600 chunks = 60 seconds maximum per utterance
        const MAX_RECORDING_CHUNKS: u32 = 600;

        loop {
            if stop_signal.load(Ordering::Relaxed) {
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

            if stop_signal.load(Ordering::Relaxed) {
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

    // 2. If Groq or OpenAI key is configured, use `/v1/audio/transcriptions`
    if let Some(groq_key) = llm.api_key_for("groq") {
        if let Ok(text) = transcribe_via_openai_compatible_asr(
            client,
            "https://api.groq.com/openai/v1",
            Some(&groq_key),
            "whisper-large-v3-turbo",
            wav_bytes,
            lang,
        ) {
            if !text.is_empty() {
                return Ok(text);
            }
        }
    }
    if let Some(openai_key) = llm.api_key_for("openai") {
        if let Ok(text) = transcribe_via_openai_compatible_asr(
            client,
            &llm.base_url_for("openai"),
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
}

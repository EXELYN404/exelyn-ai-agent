use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use regex::Regex;
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, RwLock};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

const TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const EDGE_VOICE: &str = "id-ID-GadisNeural";
const WINDOWS_EPOCH_OFFSET_SECONDS: u64 = 11_644_473_600;
const SEC_MS_GEC_VERSION: &str = "2-143.0.3650.75";
const COPYRIGHT_PREFIX: &[u8] = b"Copyright (C) Microsoft Corporation. All rights reserved.";
const CS64_COEFFICIENTS: [(u32, u32); 14] = [
    (0xE82E91B1, 0xB32700D0),
    (0x44DE24C6, 0x88DFF51D),
    (0x3BEB65BC, 0x29514038),
    (0xC89C5933, 0xB328CBDF),
    (0x8D1EC211, 0xD405B4D5),
    (0x314EF5D5, 0x26E55F3C),
    (0xE92491B1, 0x607801C6),
    (0xF0A5B9D5, 0x82B2C1FB),
    (0x06064CF3, 0xFA51A3DA),
    (0xDA79FA60, 0x207CC464),
    (0xBED20560, 0x3C3C74F3),
    (0x89F9C9F8, 0xD2D14B61),
    (0x35FA38C6, 0xBB04A2C1),
    (0xCB49E3C6, 0xC5626167),
];
const CS64_FACTOR: u32 = 0x82893933;
const CS64_ADJUSTMENT0: u32 = 0xF2F90B1A;
const CS64_ADJUSTMENT1: u32 = 0x0B1A0000;

#[derive(Clone)]
pub struct VoiceEngine {
    enabled: Arc<AtomicBool>,
    voice: Arc<RwLock<String>>,
    gate: Arc<Mutex<()>>,
}

impl VoiceEngine {
    pub fn new(enabled: bool, voice: impl Into<String>) -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(enabled)),
            voice: Arc::new(RwLock::new(voice.into())),
            gate: Arc::new(Mutex::new(())),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub async fn set_voice(&self, voice: impl Into<String>) {
        *self.voice.write().await = voice.into();
    }

    pub async fn synthesize(&self, text: &str) -> Result<Vec<u8>> {
        let clean = clean_for_speech(text);
        if clean.trim().is_empty() {
            anyhow::bail!("nothing to speak after filtering the reply");
        }
        let voice = self.voice.read().await.clone();
        edge_synthesize(&clean, &voice).await
    }

    /// Queue a reply for speech without blocking the caller. Sentences are
    /// filtered and synthesized in order by one background worker.
    pub fn say(&self, text: &str) {
        if !self.enabled() || text.trim().is_empty() {
            return;
        }
        let sentences = split_sentences(&clean_for_speech(text));
        if sentences.is_empty() {
            return;
        }
        let engine = self.clone();
        tokio::spawn(async move {
            let _gate = engine.gate.lock().await;
            for sentence in sentences {
                if !engine.enabled() {
                    break;
                }
                match engine.synthesize(&sentence).await {
                    Ok(audio) => {
                        if let Err(error) = play_mp3(&audio).await {
                            eprintln!("voice playback: {error:#}");
                        }
                    }
                    Err(error) => eprintln!("edge tts: {error:#}"),
                }
            }
        });
    }
}

pub fn clean_for_speech(text: &str) -> String {
    static FENCED: OnceLock<Regex> = OnceLock::new();
    static URL: OnceLock<Regex> = OnceLock::new();
    static IMAGE: OnceLock<Regex> = OnceLock::new();
    static LINK: OnceLock<Regex> = OnceLock::new();
    static INLINE: OnceLock<Regex> = OnceLock::new();
    static BULLET: OnceLock<Regex> = OnceLock::new();
    static MARKUP: OnceLock<Regex> = OnceLock::new();
    static SPACE: OnceLock<Regex> = OnceLock::new();

    let fenced = FENCED.get_or_init(|| Regex::new(r"(?s)```.*?```|~~~.*?~~~").unwrap());
    let url = URL.get_or_init(|| Regex::new(r"https?://\S+|www\.\S+").unwrap());
    let image = IMAGE.get_or_init(|| Regex::new(r"!\[[^\]]*\]\([^)]*\)").unwrap());
    let link = LINK.get_or_init(|| Regex::new(r"\[([^\]]+)\]\([^)]*\)").unwrap());
    let inline = INLINE.get_or_init(|| Regex::new(r"`([^`]*)`").unwrap());
    let bullet = BULLET.get_or_init(|| Regex::new(r"(?m)^\s*(?:[-+*]|\d+[.)])\s+").unwrap());
    let markup = MARKUP.get_or_init(|| Regex::new(r"[*_#>|~`]+").unwrap());
    let space = SPACE.get_or_init(|| Regex::new(r"\s+").unwrap());

    let mut out = fenced.replace_all(text, " ").into_owned();
    out = image.replace_all(&out, " ").into_owned();
    out = link.replace_all(&out, "$1").into_owned();
    out = url.replace_all(&out, " ").into_owned();
    out = inline.replace_all(&out, "$1").into_owned();
    out = bullet.replace_all(&out, "").into_owned();
    out = markup.replace_all(&out, " ").into_owned();
    out = space.replace_all(&out, " ").into_owned();
    out.trim().chars().take(6000).collect()
}

pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    for (index, character) in text.char_indices() {
        if matches!(character, '.' | '!' | '?' | '\n' | '。' | '！' | '？') {
            let piece = text[start..=index].trim();
            if piece.chars().count() >= 12 {
                out.push(piece.to_string());
            }
            start = index + character.len_utf8();
        }
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

/// Returns complete sentences and the unfinished remainder for streaming text.
pub fn take_sentences(buffer: &str) -> (Vec<String>, String) {
    let mut sentences = Vec::new();
    let mut start = 0;
    for (index, character) in buffer.char_indices() {
        if matches!(character, '.' | '!' | '?' | '\n' | '。' | '！' | '？') {
            let piece = buffer[start..=index].trim();
            if piece.chars().count() >= 8 {
                sentences.push(piece.to_string());
                start = index + character.len_utf8();
            }
        }
    }
    (sentences, buffer[start..].to_string())
}

/// Streaming markdown filter for speech. It removes fenced blocks and inline
/// code even when a fence is split across model deltas, so a code sample never
/// reaches Edge TTS.
#[derive(Default)]
pub struct SpeechFilter {
    prose: String,
    marker: char,
    marker_run: usize,
    in_fence: bool,
    in_inline: bool,
    skip_fence_line: bool,
}

impl SpeechFilter {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn push(&mut self, delta: &str) -> Vec<String> {
        for character in delta.chars() {
            self.consume(character);
        }
        self.drain()
    }

    pub fn finish(&mut self) -> Vec<String> {
        let mut sentences = self.drain();
        let tail = self.prose.trim();
        if !tail.is_empty() {
            sentences.push(tail.to_string());
        }
        self.prose.clear();
        sentences
    }

    fn consume(&mut self, character: char) {
        if self.in_fence {
            if self.skip_fence_line {
                if character == '\n' {
                    self.skip_fence_line = false;
                }
                return;
            }
            if character == '`' || character == '~' {
                if self.marker_run == 0 || character == self.marker {
                    self.marker = character;
                    self.marker_run += 1;
                } else {
                    self.marker = character;
                    self.marker_run = 1;
                }
                if self.marker_run >= 3 {
                    self.in_fence = false;
                    self.marker_run = 0;
                    self.skip_fence_line = true;
                }
            } else {
                self.marker_run = 0;
            }
            return;
        }

        if self.in_inline {
            if character == self.marker {
                self.marker_run += 1;
            } else {
                self.marker_run = 0;
            }
            if self.marker_run > 0 {
                self.in_inline = false;
                self.marker_run = 0;
            }
            return;
        }

        if character == '`' {
            if self.marker_run == 0 || character == self.marker {
                self.marker = character;
                self.marker_run += 1;
            }
            if self.marker_run >= 3 {
                self.in_fence = true;
                self.marker_run = 0;
                self.skip_fence_line = true;
            }
            return;
        }
        if character == '~' && self.marker_run > 0 && self.marker == '~' {
            self.marker_run += 1;
            if self.marker_run >= 3 {
                self.in_fence = true;
                self.marker_run = 0;
                self.skip_fence_line = true;
            }
            return;
        }

        if self.marker_run > 0 {
            // One or two backticks opened an inline span; skip its content.
            self.in_inline = true;
            self.marker_run = 0;
            return;
        }

        self.prose.push(character);
    }

    fn drain(&mut self) -> Vec<String> {
        let (sentences, rest) = take_sentences(&self.prose);
        self.prose = rest;
        sentences
    }
}

fn edge_timestamp() -> String {
    Utc::now()
        .format("%a %b %d %Y %H:%M:%S GMT+0000 (Coordinated Universal Time)")
        .to_string()
}

fn sec_ms_gec() -> Result<String> {
    let unix_seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock before unix epoch")?
        .as_secs();
    let rounded = (unix_seconds + WINDOWS_EPOCH_OFFSET_SECONDS) / 300 * 300;
    let ticks = rounded * 10_000_000;
    Ok(generate_sec_ms_gec_v2_from_ticks(
        ticks,
        TRUSTED_CLIENT_TOKEN,
    ))
}

// Sec-MS-GEC v2 token derivation follows the MIT-licensed edge-tts-rust
// implementation of Microsoft's rotating read-aloud token.
fn generate_sec_ms_gec_v2_from_ticks(ticks: u64, token: &str) -> String {
    let str_to_hash = format!("{ticks}{token}");
    let mut hasher = Sha256::new();
    hasher.update(COPYRIGHT_PREFIX);
    hasher.update(str_to_hash.as_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    let (w0, w1) = cs64_digest(str_to_hash.as_bytes(), &digest);
    let mut cs64 = [0u8; 8];
    cs64[..4].copy_from_slice(&w0.to_le_bytes());
    cs64[4..].copy_from_slice(&w1.to_le_bytes());
    format!("{}-{}", hex_upper(&cs64), hex_upper(&digest))
}

fn hex_upper(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn rol16(value: u32) -> u32 {
    value.rotate_left(16)
}

fn words_le4_even(data: &[u8]) -> Vec<u32> {
    if data.is_empty() {
        return Vec::new();
    }
    let pad_len = (4 - data.len() % 4) % 4;
    let full_len = data.len() - data.len() % 4;
    let mut words = Vec::with_capacity((data.len() + pad_len) / 4 + 1);
    let (chunks, _) = data[..full_len].as_chunks::<4>();
    for chunk in chunks {
        words.push(u32::from_le_bytes(*chunk));
    }
    if pad_len > 0 {
        let mut tail = [0u8; 4];
        tail[..data.len() - full_len].copy_from_slice(&data[full_len..]);
        words.push(u32::from_le_bytes(tail));
    }
    if words.len() % 2 != 0 {
        words.push(0);
    }
    words
}

fn cs64_digest(data: &[u8], digest: &[u8; 32]) -> (u32, u32) {
    let key_a = u32::from_le_bytes(digest[0..4].try_into().unwrap()) | 1;
    let key_b = u32::from_le_bytes(digest[4..8].try_into().unwrap()) | 1;
    let factors = [
        key_a.wrapping_mul(CS64_FACTOR),
        key_b.wrapping_mul(CS64_FACTOR),
    ];
    let mut terms = Vec::with_capacity(14 + (data.len() + 8) / 4);
    let mut offsets = Vec::with_capacity(14 + (data.len() + 8) / 4);
    for (index, &(coefficient, offset)) in CS64_COEFFICIENTS.iter().enumerate() {
        terms.push(coefficient.wrapping_mul(factors[index % 2]));
        offsets.push(offset);
    }
    let mut prepended = Vec::with_capacity(1 + data.len());
    prepended.push(0);
    prepended.extend_from_slice(data);
    for (index, word) in words_le4_even(&prepended).into_iter().enumerate() {
        let key = if index % 2 == 0 { key_a } else { key_b };
        let mut term = word.wrapping_mul(key);
        let multiplier = if index % 2 == 0 {
            0xEF0569FB
        } else {
            0xC31713DB
        };
        let mut offset = rol16(word).wrapping_mul(multiplier);
        if index == 0 {
            term = term.wrapping_add(CS64_ADJUSTMENT0.wrapping_mul(factors[0]));
            offset = offset.wrapping_add(CS64_ADJUSTMENT1);
        }
        terms.push(term);
        offsets.push(offset);
    }
    let mut swap_acc = 0u32;
    let mut swap_last = 0u32;
    let mut state = 0u32;
    let mut acc = 0u32;
    for index in (0..terms.len()).step_by(2) {
        let x = terms[index];
        let y = terms[index + 1];
        let t = rol16(offsets[index].wrapping_add(x));
        let q = t.wrapping_mul(0x76F50F34);
        swap_acc = swap_acc.wrapping_add(rol16(q).wrapping_mul(0xC3EFEA97).wrapping_add(q));
        let t = rol16(offsets[index + 1].wrapping_add(y));
        let q = t.wrapping_mul(0x1881CE3C);
        swap_last = rol16(q).wrapping_mul(0x35BD1EC9).wrapping_add(q);
        swap_acc = swap_acc.wrapping_add(swap_last);
        state = state.wrapping_mul(key_a).wrapping_add(x);
        state = rol16(state).wrapping_mul(0xCF98B111);
        state = rol16(state).wrapping_mul(0x87085B9F);
        state = rol16(state).wrapping_mul(0x12CEB96D);
        state = rol16(state).wrapping_mul(0x257E1D83);
        acc = acc.wrapping_add(state);
        let t = state.wrapping_mul(key_b).wrapping_add(y);
        let t = rol16(t).wrapping_mul(0xA27416F5);
        let t = rol16(t).wrapping_mul(0xD38396FF);
        state = rol16(rol16(t).wrapping_mul(0x7C932B89)).wrapping_mul(0xBFA49F69);
        acc = acc.wrapping_add(state);
    }
    (swap_last ^ state, swap_acc ^ acc)
}

async fn edge_synthesize(text: &str, voice: &str) -> Result<Vec<u8>> {
    let voice = if voice.trim().is_empty() {
        EDGE_VOICE
    } else {
        voice.trim()
    };
    let request_id = uuid::Uuid::new_v4().to_string().replace('-', "");
    let connection_id = uuid::Uuid::new_v4().to_string();
    let gec = sec_ms_gec()?;
    let url = format!(
        "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1?TrustedClientToken={TRUSTED_CLIENT_TOKEN}&ConnectionId={connection_id}&Sec-MS-GEC={gec}&Sec-MS-GEC-Version={SEC_MS_GEC_VERSION}"
    );
    let mut request = url.into_client_request()?;
    request.headers_mut().insert(
        "Origin",
        HeaderValue::from_static("chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold"),
    );
    request.headers_mut().insert(
        "User-Agent",
        HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0"),
    );
    request.headers_mut().insert(
        "Accept-Encoding",
        HeaderValue::from_static("gzip, deflate, br, zstd"),
    );
    request.headers_mut().insert(
        "Accept-Language",
        HeaderValue::from_static("en-US,en;q=0.9"),
    );
    request.headers_mut().insert(
        "Cookie",
        HeaderValue::from_str(&format!("muid={};", uuid::Uuid::new_v4().simple()))
            .context("muid header")?,
    );
    request
        .headers_mut()
        .insert("Pragma", HeaderValue::from_static("no-cache"));
    request
        .headers_mut()
        .insert("Cache-Control", HeaderValue::from_static("no-cache"));

    let (mut socket, _) = tokio::time::timeout(
        Duration::from_secs(20),
        tokio_tungstenite::connect_async(request),
    )
    .await
    .map_err(|_| anyhow!("Edge TTS connection timed out"))??;
    let date = edge_timestamp();
    let config = format!(
        "X-Timestamp:{date}\r\nContent-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n{{\"context\":{{\"synthesis\":{{\"audio\":{{\"metadataoptions\":{{\"sentenceBoundaryEnabled\":\"false\",\"wordBoundaryEnabled\":\"false\"}},\"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"}}}}}}}}"
    );
    socket.send(Message::Text(config.into())).await?;

    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;");
    let ssml = format!(
        "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='id-ID'><voice name='{voice}'><prosody pitch='+0Hz' rate='+0%' volume='+0%'>{escaped}</prosody></voice></speak>"
    );
    let request = format!(
        "X-RequestId:{request_id}\r\nContent-Type:application/ssml+xml\r\nX-Timestamp:{date}\r\nPath:ssml\r\n\r\n{ssml}"
    );
    socket.send(Message::Text(request.into())).await?;

    let mut audio = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            anyhow::bail!("Edge TTS synthesis timed out");
        }
        let Some(message) = tokio::time::timeout(remaining, socket.next())
            .await
            .map_err(|_| anyhow!("Edge TTS synthesis timed out"))?
        else {
            break;
        };
        let message = message?;
        match message {
            Message::Text(text) => {
                if text.contains("Path:turn.end") {
                    break;
                }
            }
            Message::Binary(bytes) => {
                if bytes.len() < 2 {
                    continue;
                }
                let header_len = u16::from_be_bytes([bytes[0], bytes[1]]) as usize;
                if bytes.len() < 2 + header_len {
                    continue;
                }
                let header = String::from_utf8_lossy(&bytes[2..2 + header_len]);
                if header.contains("Path:audio") {
                    audio.extend_from_slice(&bytes[2 + header_len..]);
                }
            }
            Message::Close(frame) => {
                anyhow::bail!(
                    "Edge TTS closed the stream{}",
                    frame
                        .map(|frame| format!(": {}", frame.reason))
                        .unwrap_or_default()
                );
            }
            _ => {}
        }
    }
    if audio.is_empty() {
        anyhow::bail!("Edge TTS returned no audio");
    }
    Ok(audio)
}

/// Convert Edge's MP3 output to OGG/Opus when ffmpeg is available. Telegram
/// only displays a real voice note for OGG/Opus; MP3 is the fallback.
pub async fn to_voice_ogg(mp3: &[u8]) -> Option<Vec<u8>> {
    let dir = crate::config::home_root().join("voice");
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let stem = uuid::Uuid::new_v4().to_string();
    let input = dir.join(format!("{stem}.mp3"));
    let output = dir.join(format!("{stem}.ogg"));
    tokio::fs::write(&input, mp3).await.ok()?;
    let status = tokio::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(&input)
        .args(["-c:a", "libopus", "-b:a", "48k"])
        .arg(&output)
        .status()
        .await;
    let result = match status {
        Ok(status) if status.success() => tokio::fs::read(&output).await.ok(),
        _ => None,
    };
    let _ = tokio::fs::remove_file(&input).await;
    let _ = tokio::fs::remove_file(&output).await;
    result
}

pub async fn play_mp3(bytes: &[u8]) -> Result<()> {
    let dir = crate::config::home_root().join("voice");
    tokio::fs::create_dir_all(&dir).await?;
    let path: PathBuf = dir.join(format!("reply-{}.mp3", uuid::Uuid::new_v4()));
    tokio::fs::write(&path, bytes).await?;
    let result = play_path(&path).await;
    let _ = tokio::fs::remove_file(&path).await;
    result
}

async fn play_path(path: &std::path::Path) -> Result<()> {
    let candidates: [(&str, &[&str]); 4] = [
        ("mpv", &["--no-video", "--really-quiet"]),
        ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
        ("paplay", &[]),
        ("aplay", &["-q"]),
    ];
    for (program, args) in candidates {
        let mut command = tokio::process::Command::new(program);
        command.args(args).arg(path);
        match command.status().await {
            Ok(status) if status.success() => return Ok(()),
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| format!("run {program}")),
        }
    }
    anyhow::bail!("no audio player available; install mpv, ffplay, paplay or aplay")
}

pub fn default_voice() -> &'static str {
    EDGE_VOICE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_removes_code_urls_and_markdown() {
        let input =
            "Halo **dunia**!\n```rust\nfn main() {}\n```\nLihat https://example.com dan `kode`.";
        let clean = clean_for_speech(input);
        assert!(!clean.contains("fn main"));
        assert!(!clean.contains("https://"));
        assert!(!clean.contains("**"));
        assert!(clean.contains("Halo dunia"));
    }

    #[test]
    fn sentence_split_keeps_streaming_tail() {
        let (done, rest) = take_sentences("Ini kalimat pertama yang cukup panjang. Ini kalimat");
        assert_eq!(done.len(), 1);
        assert!(done[0].contains("pertama"));
        assert!(rest.contains("kalimat"));
    }

    #[test]
    fn speech_filter_skips_fenced_code_across_stream_chunks() {
        let mut filter = SpeechFilter::default();
        let mut spoken = Vec::new();
        for chunk in [
            "Ini penjelasan yang cukup panjang. ```rust\n",
            "fn main() { println!(\"jangan dibaca!\"); }\n",
            "```\nKalimat terakhir juga cukup panjang.",
        ] {
            spoken.extend(filter.push(chunk));
        }
        spoken.extend(filter.finish());

        let text = spoken.join(" ");
        assert!(text.contains("Ini penjelasan"));
        assert!(text.contains("Kalimat terakhir"));
        assert!(!text.contains("fn main"));
        assert!(!text.contains("jangan dibaca"));
    }

    #[test]
    fn speech_filter_skips_inline_code() {
        let mut filter = SpeechFilter::default();
        let mut spoken = filter.push("Gunakan `cargo test --all` untuk memeriksa semuanya. ");
        spoken.extend(filter.finish());

        let text = spoken.join(" ");
        assert!(text.contains("Gunakan"));
        assert!(text.contains("untuk memeriksa"));
        assert!(!text.contains("cargo test"));
    }

    #[test]
    fn plain_sentences_are_split() {
        let chunks =
            split_sentences("Satu kalimat yang cukup panjang. Dua kalimat juga cukup panjang!");
        assert_eq!(chunks.len(), 2);
    }

    #[tokio::test]
    #[ignore = "requires network access to Edge TTS"]
    async fn edge_network_synthesizes_mp3() {
        let engine = VoiceEngine::new(true, "id-ID-GadisNeural");
        let audio = engine
            .synthesize("Halo, saya EXELYN. Tes suara berhasil.")
            .await
            .unwrap();
        assert!(audio.len() > 1000, "unexpected audio size {}", audio.len());
        assert!(
            &audio[..3] == b"ID3" || audio[0] == 0xFF,
            "not an MP3 stream"
        );
    }

    #[test]
    fn gec_matches_the_upstream_v2_vector() {
        let value =
            generate_sec_ms_gec_v2_from_ticks(134_096_736_000_000_000, TRUSTED_CLIENT_TOKEN);
        assert_eq!(
            value,
            "29BB10BB2F450BA1-7A10868740BC35BCEB3A98C1F1260EE31CF8B1ECEB7E9D5CEF2CAAC7BB70551C"
        );
    }
}

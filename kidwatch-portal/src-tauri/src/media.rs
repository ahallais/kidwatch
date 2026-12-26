//! Pictures, stickers and voice messages of the chat, with a cache on disk so that each file is
//! downloaded once. A cached file is used for 60 days after its download, then removed.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use amr_nb::{rfc4867, Decoder, Dtx, Encoder, Mode, RxFrameType, L_FRAME, MAX_SERIAL_SIZE};
use base64::Engine;
use serde::Serialize;
use tauri::{Manager, State as TState};

use crate::{AppState, UiError, R};

const KEEP: Duration = Duration::from_secs(60 * 24 * 3600);

/// A file for the page: `data` is base64.
#[derive(Serialize)]
pub(crate) struct Media {
    mime: &'static str,
    data: String,
}

fn fail(m: impl Into<String>) -> UiError {
    UiError { message: m.into(), auth: false }
}

fn cache_dir(app: &tauri::AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_cache_dir().ok()?.join("media");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn fresh(path: &Path) -> bool {
    let age = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
    age.is_some_and(|a| a < KEEP)
}

/// Removes the cached files older than 60 days. Run at start and once a day.
pub(crate) fn purge(app: &tauri::AppHandle) {
    let Some(dir) = cache_dir(app) else { return };
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        if !fresh(&e.path()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub(crate) async fn purge_daily(app: tauri::AppHandle) {
    loop {
        purge(&app);
        tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    }
}

/// A file of the chat. `kind`: `image` (key = `image_key` or `small_image_key`), `voice`
/// (`voice_key`; comes back as WAV, which every web view plays) or `sticker` (`bitmap_url`).
#[tauri::command]
pub(crate) async fn media(app: tauri::AppHandle, st: TState<'_, AppState>, kind: String, key: String) -> R<Media> {
    if !matches!(kind.as_str(), "image" | "voice" | "sticker") || key.is_empty() {
        return Err(fail("unknown kind of file"));
    }
    // Keys are made of letters, digits, `_` and `-`; anything else (an address) is hashed.
    let safe = key.len() <= 120 && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let name = format!("{kind}-{}", if safe { key.clone() } else { kidwatch_api::crypto::md5_hex(&key) });
    let file = cache_dir(&app).map(|d| d.join(name));

    let cached = file.as_deref().filter(|f| fresh(f)).and_then(|f| std::fs::read(f).ok()).filter(|b| !b.is_empty());
    let bytes = match cached {
        Some(b) => b,
        None => {
            let b = {
                let c = st.client.lock().await;
                match kind.as_str() {
                    "image" => c.fetch_image(&key).await?,
                    "voice" => c.fetch_voice(&key).await?,
                    _ => c.fetch_url(&key).await?,
                }
            };
            if let Some(f) = &file {
                // Written beside, then renamed: a half-written file is never read back.
                let tmp = f.with_extension("part");
                if std::fs::write(&tmp, &b).and_then(|_| std::fs::rename(&tmp, f)).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
            b
        }
    };

    let (mime, bytes) = if kind == "voice" {
        ("audio/wav", amr_to_wav(&bytes).ok_or_else(|| fail("this voice message cannot be read"))?)
    } else {
        (kidwatch_api::image_mime(&bytes).ok_or_else(|| fail("this picture cannot be read"))?, bytes)
    };
    Ok(Media { mime, data: base64::engine::general_purpose::STANDARD.encode(bytes) })
}

/// AMR-NB file to WAV (8 kHz, 16 bit, mono).
fn amr_to_wav(amr: &[u8]) -> Option<Vec<u8>> {
    let mut dec = Decoder::new();
    let mut pcm = Vec::new();
    for frame in rfc4867::read_storage(amr).ok()? {
        let mut out = [0i16; L_FRAME];
        match frame {
            Ok(f) => dec.decode(f.frame_type, f.mode, &f.bits, &mut out),
            // A frame of another codec: silence of the same length.
            Err(rfc4867::Error::UnsupportedFrameType(_)) => dec.decode(RxFrameType::NoData, Mode::MR475, &[0; MAX_SERIAL_SIZE], &mut out),
            // Cut short: play what came before.
            Err(_) => break,
        }
        pcm.extend(out.iter().flat_map(|s| s.to_le_bytes()));
    }
    if pcm.is_empty() {
        return None;
    }
    let n = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend(b"RIFF");
    wav.extend((36 + n).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(1u16.to_le_bytes()); // mono
    wav.extend(8000u32.to_le_bytes());
    wav.extend(16000u32.to_le_bytes()); // bytes per second
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(n.to_le_bytes());
    wav.extend(pcm);
    Some(wav)
}

/// The watch plays at most this much of a voice message.
const VOICE_MAX_SAMPLES: usize = 15 * 8000;

/// Sound (8 kHz, mono) to an AMR-NB file like the phone app records: 5.15 kbit/s.
pub(crate) fn pcm_to_amr(pcm: &[i16]) -> Option<Vec<u8>> {
    let mut pcm = pcm[..pcm.len().min(VOICE_MAX_SAMPLES)].to_vec();
    if pcm.len() < L_FRAME {
        return None;
    }
    pcm.resize(pcm.len().div_ceil(L_FRAME) * L_FRAME, 0);
    let mut enc = Encoder::new(Dtx::Off);
    let frames: Vec<rfc4867::Frame> = pcm.chunks_exact(L_FRAME).map(|c| enc.encode(Mode::MR515, c.try_into().unwrap())).collect();
    rfc4867::write_storage(&frames).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn amr_from_sound() {
        // One second of a 440 Hz tone, there and back.
        let pcm: Vec<i16> = (0..8000).map(|i| ((i as f32 * 440.0 * 6.2832 / 8000.0).sin() * 8000.0) as i16).collect();
        let amr = super::pcm_to_amr(&pcm).unwrap();
        assert_eq!(kidwatch_api::amr_duration_ms(&amr), Some(1000));
        assert_eq!(super::amr_to_wav(&amr).unwrap().len(), 44 + 16000);
        assert!(super::pcm_to_amr(&[0; 20]).is_none());
        // Cut at 15 s.
        assert_eq!(kidwatch_api::amr_duration_ms(&super::pcm_to_amr(&vec![0; 20 * 8000]).unwrap()), Some(15000));
    }

    #[test]
    fn wav_from_amr() {
        // Header and two "no data" frames (type 15): 2 × 160 samples.
        let amr = b"#!AMR\n\x7c\x7c";
        let wav = super::amr_to_wav(amr).unwrap();
        assert_eq!(wav.len(), 44 + 2 * 160 * 2);
        assert_eq!(&wav[..4], b"RIFF");
        assert!(super::amr_to_wav(b"nope").is_none());
    }
}

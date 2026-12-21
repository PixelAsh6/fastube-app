//! Symphonia decoding into in-memory buffers.
//! Tracks are downloaded fully before decoding (a 3 minute Opus song is
//! around 3-5 MB), which keeps gapless staging trivial and seeking instant.
//! Opus decoding needs the libopus binding and is a follow-up; v1 decodes
//! AAC/MP4, MP3, FLAC and PCM.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use symphonia::core::audio::GenericAudioBufferRef;
use symphonia::core::codecs::audio::{
    AudioCodecParameters, AudioDecoderOptions, CODEC_ID_NULL_AUDIO,
};
use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::error::AudioError;

pub struct DecodedTrack {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration: Duration,
}

/// Decode an audio file into interleaved f32 samples at its own sample rate.
pub fn decode_file(path: &Path) -> Result<DecodedTrack, AudioError> {
    let file = File::open(path)?;
    decode_source(Box::new(file))
}

/// Decode an in-memory buffer.
pub fn decode_bytes(bytes: Vec<u8>, hint_ext: &str) -> Result<DecodedTrack, AudioError> {
    decode_source(Box::new(std::io::Cursor::new(bytes))).map_err(|e| e.with_hint(hint_ext))
}

fn decode_source(
    source: Box<dyn symphonia::core::io::MediaSource>,
) -> Result<DecodedTrack, AudioError> {
    let mss = MediaSourceStream::new(source, Default::default());
    let hint = Hint::new();
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(format!("probe failed: {e}")))?;

    // first track that is decodable audio (not a cover-art or data track)
    let audio: AudioCodecParameters = format
        .tracks()
        .iter()
        .find_map(|t| {
            let a = t.codec_params.as_ref()?.audio()?;
            (a.codec != CODEC_ID_NULL_AUDIO).then(|| a.clone())
        })
        .ok_or_else(|| AudioError::Decode("no audio track".into()))?;

    let sample_rate = audio.sample_rate.unwrap_or(48_000);
    let channels = audio
        .channels
        .as_ref()
        .map(|c| c.count() as u16)
        .unwrap_or(2);
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&audio, &AudioDecoderOptions::default())
        .map_err(|e| AudioError::Decode(format!("decoder: {e}")))?;

    let mut samples = Vec::new();
    loop {
        match format.next_packet() {
            Ok(Some(packet)) => match decoder.decode(&packet) {
                Ok(buf) => samples.extend_from_slice(&interleaved_f32(&buf)),
                Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
                Err(e) => return Err(AudioError::Decode(format!("decode: {e}"))),
            },
            Ok(None) => break,
            Err(symphonia::core::errors::Error::IoError(io))
                if io.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(symphonia::core::errors::Error::ResetRequired) => break,
            Err(e) => return Err(AudioError::Decode(format!("packet: {e}"))),
        }
    }
    if samples.is_empty() {
        return Err(AudioError::Decode("no samples decoded".into()));
    }
    let frame = channels.max(1) as usize;
    let frames = samples.len() / frame;
    Ok(DecodedTrack {
        samples,
        sample_rate,
        channels,
        duration: Duration::from_secs_f64(frames as f64 / sample_rate as f64),
    })
}

/// Any decoded audio buffer as interleaved f32.
fn interleaved_f32(buf: &GenericAudioBufferRef<'_>) -> Vec<f32> {
    let len = buf.byte_len_as::<f32>();
    let mut bytes = vec![0u8; len];
    buf.copy_bytes_interleaved_as::<f32, _>(&mut bytes);
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_ne_bytes(*b))
        .collect()
}

/// Average the channels down to mono for the mixer; stereo separation comes
/// back in a later phase with a proper stereo pipeline.
pub fn mono_mix(track: &DecodedTrack) -> Vec<f32> {
    let frame = track.channels.max(1) as usize;
    if frame == 1 {
        return track.samples.clone();
    }
    track
        .samples
        .chunks_exact(frame)
        .map(|ch| {
            let sum: f32 = ch.iter().sum();
            sum / frame as f32
        })
        .collect()
}

// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
// http://www.apache.org/licenses/LICENSE-2.0
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
// Alternatively, this file is available under the MIT License:
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! WAV reading and writing: 16-bit and 24-bit PCM, plus RF64.
//!
//! The reader accepts `RIFF`, `RF64` and `BW64` containers, skips unknown
//! chunks, understands `WAVE_FORMAT_EXTENSIBLE` and resolves the 64-bit sizes
//! of an RF64 stream from its `ds64` chunk. The writer emits the plain `RIFF`
//! layout, or the RF64 layout with a `ds64` chunk.
//!
//! Quantisation is symmetric and deterministic: a sample `x` is stored as
//! `round(x * scale)` with `scale = 32767` for 16-bit and `8_388_607` for
//! 24-bit, and read back with the same scale.

use crate::audio::{buffer::AudioBuffer, error::AudioError};

/// Sample encoding of a WAV stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcmFormat {
    /// Signed 16-bit little-endian PCM.
    Pcm16,
    /// Signed 24-bit little-endian PCM.
    Pcm24,
}

impl PcmFormat {
    /// Bits per sample.
    pub fn bits(self) -> u16 {
        match self {
            PcmFormat::Pcm16 => 16,
            PcmFormat::Pcm24 => 24,
        }
    }

    /// Bytes per sample.
    pub fn bytes(self) -> usize {
        (self.bits() / 8) as usize
    }

    /// Full-scale integer used for quantisation.
    pub fn scale(self) -> f64 {
        match self {
            PcmFormat::Pcm16 => 32_767.0,
            PcmFormat::Pcm24 => 8_388_607.0,
        }
    }

    /// Format matching a bit depth, if supported.
    pub fn from_bits(bits: u16) -> Option<Self> {
        match bits {
            16 => Some(PcmFormat::Pcm16),
            24 => Some(PcmFormat::Pcm24),
            _ => None,
        }
    }
}

/// Stream layout of a WAV file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavSpec {
    /// Sample rate in hertz.
    pub sample_rate: u32,
    /// Channel count.
    pub channels: u16,
    /// Sample encoding.
    pub format: PcmFormat,
}

impl WavSpec {
    /// Bytes per frame.
    pub fn block_align(&self) -> usize {
        self.channels as usize * self.format.bytes()
    }
}

/// Header information recovered by [`probe_wav`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WavInfo {
    /// Stream layout.
    pub spec: WavSpec,
    /// Number of frames in the data chunk.
    pub frames: usize,
    /// `true` when the container was RF64 or BW64.
    pub rf64: bool,
    /// Byte offset of the first sample.
    pub data_offset: usize,
    /// Size of the data chunk in bytes.
    pub data_bytes: u64,
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_tag(out: &mut Vec<u8>, tag: &[u8; 4]) {
    out.extend_from_slice(tag);
}

fn quantize(value: f32, format: PcmFormat) -> i32 {
    let scale = format.scale();
    let scaled = (value as f64 * scale).round();
    if !scaled.is_finite() {
        return 0;
    }
    scaled.clamp(-scale, scale) as i32
}

fn encode_samples(
    spec: WavSpec,
    audio: &AudioBuffer,
) -> Result<Vec<u8>, AudioError> {
    if spec.channels as usize != audio.channel_count() {
        return Err(AudioError::ShapeMismatch {
            expected: format!("{} channels", spec.channels),
            got: format!("{} channels", audio.channel_count()),
        });
    }
    if spec.sample_rate != audio.sample_rate() {
        return Err(AudioError::ShapeMismatch {
            expected: format!("{} Hz", spec.sample_rate),
            got: format!("{} Hz", audio.sample_rate()),
        });
    }
    let frames = audio.frames();
    let mut data = Vec::with_capacity(frames * spec.block_align());
    for frame in 0..frames {
        for channel in audio.channels() {
            let value = quantize(channel[frame], spec.format);
            match spec.format {
                PcmFormat::Pcm16 => push_u16(&mut data, value as i16 as u16),
                PcmFormat::Pcm24 => {
                    let bytes = value.to_le_bytes();
                    data.extend_from_slice(&bytes[..3]);
                }
            }
        }
    }
    Ok(data)
}

fn write_container(spec: WavSpec, data: &[u8], rf64: bool) -> Vec<u8> {
    let block_align = spec.block_align() as u16;
    let byte_rate = spec.sample_rate.saturating_mul(block_align as u32);
    let frames = (data.len() / spec.block_align()) as u64;
    let mut out = Vec::with_capacity(data.len() + 96);

    if rf64 {
        push_tag(&mut out, b"RF64");
        push_u32(&mut out, u32::MAX);
        push_tag(&mut out, b"WAVE");
        push_tag(&mut out, b"ds64");
        push_u32(&mut out, 28);
        // riff size: everything after the first eight bytes.
        push_u64(&mut out, 0); // patched below
        push_u64(&mut out, data.len() as u64);
        push_u64(&mut out, frames);
        push_u32(&mut out, 0); // no chunk size table
    } else {
        push_tag(&mut out, b"RIFF");
        push_u32(&mut out, (36 + data.len()) as u32);
        push_tag(&mut out, b"WAVE");
    }

    push_tag(&mut out, b"fmt ");
    push_u32(&mut out, 16);
    push_u16(&mut out, 1); // WAVE_FORMAT_PCM
    push_u16(&mut out, spec.channels);
    push_u32(&mut out, spec.sample_rate);
    push_u32(&mut out, byte_rate);
    push_u16(&mut out, block_align);
    push_u16(&mut out, spec.format.bits());

    push_tag(&mut out, b"data");
    if rf64 {
        push_u32(&mut out, u32::MAX);
    } else {
        push_u32(&mut out, data.len() as u32);
    }
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }

    if rf64 {
        let riff_size = (out.len() - 8) as u64;
        out[20..28].copy_from_slice(&riff_size.to_le_bytes());
    }
    out
}

/// Encode `audio` as a plain `RIFF` WAV stream.
pub fn write_wav(
    spec: WavSpec,
    audio: &AudioBuffer,
) -> Result<Vec<u8>, AudioError> {
    let data = encode_samples(spec, audio)?;
    Ok(write_container(spec, &data, false))
}

/// Encode `audio` as an RF64 stream with a `ds64` chunk.
pub fn write_rf64(
    spec: WavSpec,
    audio: &AudioBuffer,
) -> Result<Vec<u8>, AudioError> {
    let data = encode_samples(spec, audio)?;
    Ok(write_container(spec, &data, true))
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, AudioError> {
    let slice = bytes.get(offset..offset + 2).ok_or_else(|| {
        AudioError::InvalidWav("truncated 16-bit field".to_string())
    })?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, AudioError> {
    let slice = bytes.get(offset..offset + 4).ok_or_else(|| {
        AudioError::InvalidWav("truncated 32-bit field".to_string())
    })?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, AudioError> {
    let slice = bytes.get(offset..offset + 8).ok_or_else(|| {
        AudioError::InvalidWav("truncated 64-bit field".to_string())
    })?;
    let mut raw = [0u8; 8];
    raw.copy_from_slice(slice);
    Ok(u64::from_le_bytes(raw))
}

struct Parsed {
    info: WavInfo,
    data_start: usize,
}

/// Parse the container header without decoding samples.
fn parse(bytes: &[u8]) -> Result<Parsed, AudioError> {
    if bytes.len() < 12 {
        return Err(AudioError::InvalidWav(
            "stream is shorter than a RIFF header".to_string(),
        ));
    }
    let magic = &bytes[0..4];
    let rf64 = match magic {
        b"RIFF" => false,
        b"RF64" | b"BW64" => true,
        other => {
            return Err(AudioError::InvalidWav(format!(
                "unknown container magic {:?}",
                String::from_utf8_lossy(other)
            )));
        }
    };
    if &bytes[8..12] != b"WAVE" {
        return Err(AudioError::InvalidWav(
            "container is not a WAVE stream".to_string(),
        ));
    }

    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut ds64_data: Option<u64> = None;
    let mut data_range: Option<(usize, u64)> = None;
    let mut offset = 12usize;

    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let declared = read_u32(bytes, offset + 4)? as u64;
        let body = offset + 8;
        let mut size = declared;
        if declared == u64::from(u32::MAX) && id == b"data" {
            size = ds64_data.ok_or_else(|| {
                AudioError::InvalidWav(
                    "data chunk size is 0xFFFFFFFF but no ds64 chunk was found"
                        .to_string(),
                )
            })?;
        }
        let end = (body as u64).checked_add(size).ok_or_else(|| {
            AudioError::InvalidWav(
                "chunk size overflows the stream".to_string(),
            )
        })?;
        if end > bytes.len() as u64 {
            return Err(AudioError::InvalidWav(format!(
                "chunk {:?} extends past the end of the stream",
                String::from_utf8_lossy(id)
            )));
        }
        let end = end as usize;

        match id {
            b"fmt " => {
                if size < 16 {
                    return Err(AudioError::InvalidWav(
                        "fmt chunk is shorter than 16 bytes".to_string(),
                    ));
                }
                let mut tag = read_u16(bytes, body)?;
                let channels = read_u16(bytes, body + 2)?;
                let rate = read_u32(bytes, body + 4)?;
                let bits = read_u16(bytes, body + 14)?;
                if tag == 0xFFFE {
                    if size < 40 {
                        return Err(AudioError::InvalidWav(
                            "extensible fmt chunk is shorter than 40 bytes"
                                .to_string(),
                        ));
                    }
                    tag = read_u16(bytes, body + 24)?;
                }
                fmt = Some((tag, channels, rate, bits));
            }
            b"ds64" => {
                if size < 28 {
                    return Err(AudioError::InvalidWav(
                        "ds64 chunk is shorter than 28 bytes".to_string(),
                    ));
                }
                ds64_data = Some(read_u64(bytes, body + 8)?);
            }
            b"data" => {
                data_range = Some((body, size));
            }
            _ => {}
        }

        offset = end + (size as usize % 2);
    }

    let (tag, channels, rate, bits) = fmt.ok_or_else(|| {
        AudioError::InvalidWav("stream has no fmt chunk".to_string())
    })?;
    let (data_offset, data_bytes) = data_range.ok_or_else(|| {
        AudioError::InvalidWav("stream has no data chunk".to_string())
    })?;

    if tag != 1 {
        return Err(AudioError::UnsupportedFormat(format!(
            "format tag {tag} is not PCM"
        )));
    }
    let format = PcmFormat::from_bits(bits).ok_or_else(|| {
        AudioError::UnsupportedFormat(format!("{bits}-bit PCM"))
    })?;
    if channels == 0 {
        return Err(AudioError::InvalidWav(
            "channel count is zero".to_string(),
        ));
    }
    if rate == 0 {
        return Err(AudioError::InvalidWav("sample rate is zero".to_string()));
    }
    let spec = WavSpec {
        sample_rate: rate,
        channels,
        format,
    };
    let block = spec.block_align() as u64;
    if data_bytes % block != 0 {
        return Err(AudioError::InvalidWav(format!(
            "data chunk of {data_bytes} bytes is not a whole number of \
             {block}-byte frames"
        )));
    }

    Ok(Parsed {
        info: WavInfo {
            spec,
            frames: (data_bytes / block) as usize,
            rf64,
            data_offset,
            data_bytes,
        },
        data_start: data_offset,
    })
}

/// Read the header of a WAV stream without decoding samples.
pub fn probe_wav(bytes: &[u8]) -> Result<WavInfo, AudioError> {
    parse(bytes).map(|parsed| parsed.info)
}

/// Decode a WAV or RF64 stream into a planar buffer.
pub fn read_wav(bytes: &[u8]) -> Result<AudioBuffer, AudioError> {
    let parsed = parse(bytes)?;
    let spec = parsed.info.spec;
    let block = spec.block_align();
    let frames = parsed.info.frames;
    let scale = spec.format.scale();
    let mut channels: Vec<Vec<f32>> = (0..spec.channels as usize)
        .map(|_| Vec::with_capacity(frames))
        .collect();
    let data = &bytes[parsed.data_start
        ..parsed.data_start + parsed.info.data_bytes as usize];
    for frame in 0..frames {
        let base = frame * block;
        for (index, channel) in channels.iter_mut().enumerate() {
            let at = base + index * spec.format.bytes();
            let value = match spec.format {
                PcmFormat::Pcm16 => {
                    let raw = i16::from_le_bytes([data[at], data[at + 1]]);
                    raw as f64
                }
                PcmFormat::Pcm24 => {
                    let low = data[at] as i32;
                    let mid = data[at + 1] as i32;
                    let high = data[at + 2] as i8 as i32;
                    ((high << 16) | (mid << 8) | low) as f64
                }
            };
            channel.push((value / scale) as f32);
        }
    }
    AudioBuffer::new(spec.sample_rate, channels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize, format: PcmFormat) -> AudioBuffer {
        let mut left = Vec::with_capacity(frames);
        let mut right = Vec::with_capacity(frames);
        for i in 0..frames {
            let t = i as f32 / 64.0;
            left.push((t * std::f32::consts::TAU).sin() * 0.5);
            right.push((t * std::f32::consts::TAU).cos() * -0.25);
        }
        let _ = format;
        AudioBuffer::stereo(8_000, left, right).expect("valid")
    }

    fn spec(format: PcmFormat) -> WavSpec {
        WavSpec {
            sample_rate: 8_000,
            channels: 2,
            format,
        }
    }

    #[test]
    fn pcm16_round_trip() {
        let audio = tone(128, PcmFormat::Pcm16);
        let bytes = write_wav(spec(PcmFormat::Pcm16), &audio).expect("writes");
        assert_eq!(&bytes[0..4], b"RIFF");
        let info = probe_wav(&bytes).expect("probes");
        assert_eq!(info.frames, 128);
        assert!(!info.rf64);
        assert_eq!(info.data_bytes, 128 * 4);
        let back = read_wav(&bytes).expect("reads");
        assert_eq!(back.frames(), 128);
        for channel in 0..2 {
            let original = audio.channel(channel).expect("channel");
            let decoded = back.channel(channel).expect("channel");
            for (a, b) in original.iter().zip(decoded) {
                assert!((a - b).abs() < 1.0 / 32_767.0 + f32::EPSILON);
            }
        }
    }

    #[test]
    fn pcm24_round_trip() {
        let audio = tone(96, PcmFormat::Pcm24);
        let bytes = write_wav(spec(PcmFormat::Pcm24), &audio).expect("writes");
        let back = read_wav(&bytes).expect("reads");
        for channel in 0..2 {
            let original = audio.channel(channel).expect("channel");
            let decoded = back.channel(channel).expect("channel");
            for (a, b) in original.iter().zip(decoded) {
                assert!((a - b).abs() < 1.0 / 8_388_607.0 + f32::EPSILON);
            }
        }
    }

    #[test]
    fn rf64_round_trip() {
        let audio = tone(64, PcmFormat::Pcm24);
        let bytes = write_rf64(spec(PcmFormat::Pcm24), &audio).expect("writes");
        assert_eq!(&bytes[0..4], b"RF64");
        assert_eq!(&bytes[12..16], b"ds64");
        let info = probe_wav(&bytes).expect("probes");
        assert!(info.rf64);
        assert_eq!(info.frames, 64);
        assert_eq!(info.data_bytes, 64 * 6);
        let back = read_wav(&bytes).expect("reads");
        assert_eq!(back.frames(), 64);
    }

    #[test]
    fn writer_rejects_mismatched_spec() {
        let audio = tone(8, PcmFormat::Pcm16);
        let mut wrong = spec(PcmFormat::Pcm16);
        wrong.channels = 1;
        assert!(write_wav(wrong, &audio).is_err());
        let mut wrong = spec(PcmFormat::Pcm16);
        wrong.sample_rate = 44_100;
        assert!(write_wav(wrong, &audio).is_err());
    }

    #[test]
    fn reader_rejects_bad_streams() {
        assert!(read_wav(&[]).is_err());
        assert!(read_wav(b"RIFF____WAVE").is_err());
        assert!(read_wav(b"XXXX0000WAVE").is_err());
        let audio = tone(8, PcmFormat::Pcm16);
        let mut bytes = write_wav(spec(PcmFormat::Pcm16), &audio).expect("ok");
        // Corrupt the sample rate to zero.
        bytes[24..28].copy_from_slice(&0u32.to_le_bytes());
        assert!(read_wav(&bytes).is_err());
    }

    #[test]
    fn reader_skips_unknown_chunks_and_rejects_formats() {
        let audio = tone(8, PcmFormat::Pcm16);
        let base = write_wav(spec(PcmFormat::Pcm16), &audio).expect("ok");
        // Insert a LIST chunk right after the fmt chunk.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&base[0..36]);
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(b"INFO");
        bytes.extend_from_slice(&base[36..]);
        let back = read_wav(&bytes).expect("reads");
        assert_eq!(back.frames(), 8);

        let mut float = base.clone();
        float[20..22].copy_from_slice(&3u16.to_le_bytes());
        assert!(matches!(
            read_wav(&float),
            Err(AudioError::UnsupportedFormat(_))
        ));

        let mut eight_bit = base.clone();
        eight_bit[34..36].copy_from_slice(&8u16.to_le_bytes());
        assert!(matches!(
            read_wav(&eight_bit),
            Err(AudioError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn odd_data_length_is_padded() {
        let audio = AudioBuffer::mono(8_000, vec![0.25; 3]).expect("valid");
        let one_channel = WavSpec {
            sample_rate: 8_000,
            channels: 1,
            format: PcmFormat::Pcm24,
        };
        let bytes = write_wav(one_channel, &audio).expect("writes");
        assert_eq!(bytes.len() % 2, 0);
        let back = read_wav(&bytes).expect("reads");
        assert_eq!(back.frames(), 3);
    }
}

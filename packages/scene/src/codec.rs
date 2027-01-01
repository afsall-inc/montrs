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

//! Byte-level plumbing shared by the `.mrsmesh` and `.mrstex` containers:
//! the optional compression stage, the versioned and checksummed container
//! header, section framing and bounds-checked readers and writers.
//!
//! `montrs-scene` has no external compression dependency, so the stage is a
//! small, deterministic byte-oriented run-length coder ("pack bits" style):
//! a token byte carries a 7-bit count and a flag bit that selects between a
//! literal run and a repeated byte. The coder is lossless, allocation
//! bounded on decode, and produces identical output for identical input on
//! every platform.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Compression applied to a container payload.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum Compression {
    /// Store the payload verbatim.
    #[default]
    None,
    /// Run-length encode the payload (see module docs).
    PackBits,
}

impl Compression {
    /// Wire tag stored in a container header.
    pub fn tag(self) -> u16 {
        match self {
            Compression::None => 0,
            Compression::PackBits => 1,
        }
    }

    /// Wire tag to compression mode; `None` for an unknown tag.
    pub fn from_tag(tag: u16) -> Option<Self> {
        match tag {
            0 => Some(Compression::None),
            1 => Some(Compression::PackBits),
            _ => None,
        }
    }
}

/// Errors produced while decoding a compressed payload or a container.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ContainerError {
    /// The blob does not start with the expected magic bytes.
    #[error("not a MontRS scene container (bad magic bytes)")]
    BadMagic,
    /// The container version is not supported by this build.
    #[error("unsupported container version {0}")]
    UnsupportedVersion(u16),
    /// The compression tag is not recognised.
    #[error("unknown compression tag {0}")]
    UnknownCompression(u16),
    /// The blob (or a byte stream inside it) ended early.
    #[error("truncated: needed {needed} byte(s), {found} available")]
    Truncated {
        /// Bytes required.
        needed: usize,
        /// Bytes available.
        found: usize,
    },
    /// The payload does not hash to the checksum stored in the header.
    #[error(
        "payload checksum mismatch: header says {expected:#010x}, payload \
         hashes to {found:#010x}"
    )]
    ChecksumMismatch {
        /// Checksum from the header.
        expected: u32,
        /// Checksum computed over the payload.
        found: u32,
    },
    /// The payload is structurally invalid.
    #[error("malformed container payload: {0}")]
    Malformed(String),
    /// A decoded stream would exceed the caller's size limit.
    #[error("decoded payload would exceed the {limit} byte limit")]
    LimitExceeded {
        /// Maximum output size the caller permitted.
        limit: usize,
    },
}

impl ContainerError {
    fn truncated(needed: usize, found: usize) -> Self {
        ContainerError::Truncated { needed, found }
    }
}

/// Largest run (literal or repeated) a single token can describe.
const MAX_RUN: usize = 128;

/// Compress `data` with the given mode.
pub fn compress(data: &[u8], mode: Compression) -> Vec<u8> {
    match mode {
        Compression::None => data.to_vec(),
        Compression::PackBits => pack_bits(data),
    }
}

/// Decompress `data` with the given mode, refusing to produce more than
/// `max_output` bytes.
pub fn decompress(
    data: &[u8],
    mode: Compression,
    max_output: usize,
) -> Result<Vec<u8>, ContainerError> {
    match mode {
        Compression::None => {
            if data.len() > max_output {
                return Err(ContainerError::LimitExceeded {
                    limit: max_output,
                });
            }
            Ok(data.to_vec())
        }
        Compression::PackBits => unpack_bits(data, max_output),
    }
}

fn pack_bits(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 2 + 8);
    let mut i = 0usize;
    while i < data.len() {
        let mut run = 1usize;
        while i + run < data.len() && data[i + run] == data[i] && run < MAX_RUN
        {
            run += 1;
        }
        if run >= 3 {
            out.push(0x80 | (run as u8 - 1));
            out.push(data[i]);
            i += run;
            continue;
        }
        let start = i;
        let mut len = 0usize;
        while i < data.len() && len < MAX_RUN {
            if i + 2 < data.len()
                && data[i] == data[i + 1]
                && data[i] == data[i + 2]
            {
                break;
            }
            i += 1;
            len += 1;
        }
        out.push(len as u8 - 1);
        out.extend_from_slice(&data[start..start + len]);
    }
    out
}

fn unpack_bits(
    data: &[u8],
    max_output: usize,
) -> Result<Vec<u8>, ContainerError> {
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        let token = data[i];
        i += 1;
        let count = usize::from(token & 0x7F) + 1;
        if out.len() + count > max_output {
            return Err(ContainerError::LimitExceeded { limit: max_output });
        }
        if token & 0x80 != 0 {
            let Some(byte) = data.get(i) else {
                return Err(ContainerError::truncated(1, 0));
            };
            i += 1;
            out.extend(std::iter::repeat_n(*byte, count));
        } else {
            let Some(chunk) = data.get(i..i + count) else {
                return Err(ContainerError::truncated(count, data.len() - i));
            };
            out.extend_from_slice(chunk);
            i += count;
        }
    }
    Ok(out)
}

/// Length of the fixed container header: magic, version, compression tag,
/// payload length and payload checksum.
pub const CONTAINER_HEADER_LEN: usize = 8 + 2 + 2 + 4 + 4;

/// A parsed container header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainerHeader {
    /// Format version.
    pub version: u16,
    /// Compression applied to the payload.
    pub compression: Compression,
    /// Payload length in bytes, as stored (before decompression).
    pub payload_len: u32,
    /// CRC-32 of the payload, as stored (before decompression).
    pub checksum: u32,
}

/// Wrap `payload` in a container header and compress it.
///
/// The checksum covers the stored (possibly compressed) payload, so a
/// corrupted blob is rejected before any decompression happens.
pub fn seal_container(
    magic: &[u8; 8],
    version: u16,
    compression: Compression,
    payload: &[u8],
) -> Result<Vec<u8>, ContainerError> {
    let stored = compress(payload, compression);
    let len = u32::try_from(stored.len()).map_err(|_| {
        ContainerError::Malformed("payload exceeds 4 GiB".into())
    })?;
    let mut out = Vec::with_capacity(CONTAINER_HEADER_LEN + stored.len());
    out.extend_from_slice(magic);
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&compression.tag().to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&crate::checksum::crc32(&stored).to_le_bytes());
    out.extend_from_slice(&stored);
    Ok(out)
}

/// Parse a container header and verify magic, version and checksum.
///
/// Returns the header and the decompressed payload.
pub fn open_container(
    bytes: &[u8],
    magic: &[u8; 8],
    supported_version: u16,
) -> Result<(ContainerHeader, Vec<u8>), ContainerError> {
    let header = read_container_header(bytes, magic)?;
    if header.version != supported_version {
        return Err(ContainerError::UnsupportedVersion(header.version));
    }
    let stored = &bytes[CONTAINER_HEADER_LEN..];
    if stored.len() != header.payload_len as usize {
        return Err(ContainerError::truncated(
            header.payload_len as usize,
            stored.len(),
        ));
    }
    let found = crate::checksum::crc32(stored);
    if found != header.checksum {
        return Err(ContainerError::ChecksumMismatch {
            expected: header.checksum,
            found,
        });
    }
    let payload = decompress(stored, header.compression, MAX_PAYLOAD_LEN)?;
    Ok((header, payload))
}

/// Hard cap on a decompressed payload (256 MiB).
pub const MAX_PAYLOAD_LEN: usize = 256 * 1024 * 1024;

/// Parse only the header of a container blob.
pub fn read_container_header(
    bytes: &[u8],
    magic: &[u8; 8],
) -> Result<ContainerHeader, ContainerError> {
    if bytes.len() < CONTAINER_HEADER_LEN {
        return Err(ContainerError::truncated(
            CONTAINER_HEADER_LEN,
            bytes.len(),
        ));
    }
    if &bytes[..8] != magic {
        return Err(ContainerError::BadMagic);
    }
    let mut reader = ByteReader::new(&bytes[8..CONTAINER_HEADER_LEN]);
    let version = reader.u16()?;
    let tag = reader.u16()?;
    let compression = Compression::from_tag(tag)
        .ok_or(ContainerError::UnknownCompression(tag))?;
    let payload_len = reader.u32()?;
    let checksum = reader.u32()?;
    Ok(ContainerHeader {
        version,
        compression,
        payload_len,
        checksum,
    })
}

/// Append a tagged section to a payload.
pub fn write_section(out: &mut ByteWriter, tag: &[u8; 4], data: &[u8]) {
    out.bytes(tag);
    out.u32(data.len() as u32);
    out.bytes(data);
}

/// Split a payload into its tagged sections.
///
/// Section order is irrelevant; duplicate tags are rejected.
pub fn read_sections(
    payload: &[u8],
) -> Result<BTreeMap<[u8; 4], Vec<u8>>, ContainerError> {
    let mut out = BTreeMap::new();
    let mut reader = ByteReader::new(payload);
    while !reader.is_empty() {
        let tag = reader.array4()?;
        let len = reader.u32()? as usize;
        let data = reader.read_bytes(len)?.to_vec();
        let key = [tag[0], tag[1], tag[2], tag[3]];
        if out.insert(key, data).is_some() {
            return Err(ContainerError::Malformed(format!(
                "duplicate section {:?}",
                String::from_utf8_lossy(&key)
            )));
        }
    }
    Ok(out)
}

/// Little-endian byte writer.
#[derive(Clone, Debug, Default)]
pub struct ByteWriter {
    buf: Vec<u8>,
}

impl ByteWriter {
    /// An empty writer.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty writer with room for `capacity` bytes.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
        }
    }

    /// Bytes written so far.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// `true` when nothing has been written.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Append raw bytes.
    pub fn bytes(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// Append one byte.
    pub fn u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    /// Append a signed byte.
    pub fn i8(&mut self, value: i8) {
        self.buf.push(value as u8);
    }

    /// Append a little-endian `u16`.
    pub fn u16(&mut self, value: u16) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    /// Append a little-endian `u32`.
    pub fn u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    /// Append a little-endian `u64`.
    pub fn u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    /// Append a little-endian `f32`.
    pub fn f32(&mut self, value: f32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    /// Append a length-prefixed UTF-8 string.
    pub fn string(&mut self, value: &str) {
        self.u32(value.len() as u32);
        self.bytes(value.as_bytes());
    }

    /// Pad with zeros until the length is a multiple of `alignment`.
    pub fn align(&mut self, alignment: usize) {
        if alignment == 0 {
            return;
        }
        while !self.buf.len().is_multiple_of(alignment) {
            self.buf.push(0);
        }
    }

    /// The written bytes.
    pub fn finish(self) -> Vec<u8> {
        self.buf
    }

    /// The bytes written so far.
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }
}

/// Bounds-checked little-endian byte reader.
#[derive(Clone, Debug)]
pub struct ByteReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    /// Read from `data`.
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    /// Current offset.
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Bytes left to read.
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /// `true` when the reader is exhausted.
    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    /// Read `len` bytes.
    pub fn read_bytes(
        &mut self,
        len: usize,
    ) -> Result<&'a [u8], ContainerError> {
        let end = self.pos.checked_add(len).ok_or_else(|| {
            ContainerError::Malformed("length overflow".into())
        })?;
        if end > self.data.len() {
            return Err(ContainerError::truncated(len, self.remaining()));
        }
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    /// Skip `len` bytes.
    pub fn skip(&mut self, len: usize) -> Result<(), ContainerError> {
        self.read_bytes(len).map(|_| ())
    }

    /// Read four bytes as an array.
    pub fn array4(&mut self) -> Result<[u8; 4], ContainerError> {
        let bytes = self.read_bytes(4)?;
        Ok([bytes[0], bytes[1], bytes[2], bytes[3]])
    }

    /// Read one byte.
    pub fn u8(&mut self) -> Result<u8, ContainerError> {
        Ok(self.read_bytes(1)?[0])
    }

    /// Read a signed byte.
    pub fn i8(&mut self) -> Result<i8, ContainerError> {
        Ok(self.u8()? as i8)
    }

    /// Read a little-endian `u16`.
    pub fn u16(&mut self) -> Result<u16, ContainerError> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    /// Read a little-endian `u32`.
    pub fn u32(&mut self) -> Result<u32, ContainerError> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Read a little-endian `u64`.
    pub fn u64(&mut self) -> Result<u64, ContainerError> {
        let b = self.read_bytes(8)?;
        let mut arr = [0u8; 8];
        arr.copy_from_slice(b);
        Ok(u64::from_le_bytes(arr))
    }

    /// Read a little-endian `f32`.
    pub fn f32(&mut self) -> Result<f32, ContainerError> {
        Ok(f32::from_bits(self.u32()?))
    }

    /// Read a length-prefixed UTF-8 string.
    pub fn string(&mut self) -> Result<String, ContainerError> {
        let len = self.u32()? as usize;
        let bytes = self.read_bytes(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|e| {
            ContainerError::Malformed(format!("invalid UTF-8: {e}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(data: &[u8]) {
        for mode in [Compression::None, Compression::PackBits] {
            let packed = compress(data, mode);
            let back = decompress(&packed, mode, 1 << 20).expect("decodes");
            assert_eq!(back, data, "mode {mode:?}");
        }
    }

    #[test]
    fn roundtrips_mixed_content() {
        roundtrip(b"");
        roundtrip(b"a");
        roundtrip(b"ab");
        roundtrip(b"aaa");
        roundtrip(b"aaab");
        roundtrip(b"baaa");
        roundtrip(&[0u8; 1000]);
        let mut mixed = Vec::new();
        for i in 0..500u32 {
            mixed.extend_from_slice(&(i % 7).to_le_bytes());
            mixed.extend(std::iter::repeat_n(0xFFu8, (i % 5) as usize));
        }
        roundtrip(&mixed);
    }

    #[test]
    fn runs_compress() {
        let data = vec![7u8; 4096];
        let packed = compress(&data, Compression::PackBits);
        assert!(packed.len() < 128, "packed {} bytes", packed.len());
        assert_eq!(
            decompress(&packed, Compression::PackBits, 4096).unwrap(),
            data
        );
    }

    #[test]
    fn truncation_is_reported() {
        let packed = compress(&[1u8; 16], Compression::PackBits);
        assert_eq!(
            decompress(&packed[..1], Compression::PackBits, 1024),
            Err(ContainerError::Truncated {
                needed: 1,
                found: 0
            })
        );
        let literal = compress(b"abcdef", Compression::PackBits);
        assert!(matches!(
            decompress(&literal[..2], Compression::PackBits, 1024),
            Err(ContainerError::Truncated { .. })
        ));
    }

    #[test]
    fn output_limit_is_enforced() {
        let packed = compress(&[3u8; 512], Compression::PackBits);
        assert_eq!(
            decompress(&packed, Compression::PackBits, 64),
            Err(ContainerError::LimitExceeded { limit: 64 })
        );
        assert!(decompress(&packed, Compression::PackBits, 512).is_ok());
    }

    #[test]
    fn tags_roundtrip_and_reject_unknown() {
        for mode in [Compression::None, Compression::PackBits] {
            assert_eq!(Compression::from_tag(mode.tag()), Some(mode));
        }
        assert_eq!(Compression::from_tag(9), None);
    }

    #[test]
    fn container_header_roundtrips() {
        const MAGIC: [u8; 8] = *b"TESTTEST";
        let payload = b"payload payload payload".to_vec();
        for mode in [Compression::None, Compression::PackBits] {
            let blob = seal_container(&MAGIC, 1, mode, &payload).unwrap();
            let (header, out) = open_container(&blob, &MAGIC, 1).unwrap();
            assert_eq!(header.version, 1);
            assert_eq!(header.compression, mode);
            assert_eq!(out, payload);
        }
    }

    #[test]
    fn container_rejects_bad_magic_version_and_checksum() {
        const MAGIC: [u8; 8] = *b"TESTTEST";
        let blob =
            seal_container(&MAGIC, 1, Compression::None, b"hello").unwrap();
        assert_eq!(
            open_container(&blob, b"OTHERMAG", 1).unwrap_err(),
            ContainerError::BadMagic
        );
        assert_eq!(
            open_container(&blob, &MAGIC, 2).unwrap_err(),
            ContainerError::UnsupportedVersion(1)
        );
        let mut corrupt = blob.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0xFF;
        assert!(matches!(
            open_container(&corrupt, &MAGIC, 1),
            Err(ContainerError::ChecksumMismatch { .. })
        ));
        assert!(matches!(
            open_container(&blob[..6], &MAGIC, 1),
            Err(ContainerError::Truncated { .. })
        ));
    }

    #[test]
    fn sections_roundtrip_and_reject_duplicates() {
        let mut writer = ByteWriter::new();
        write_section(&mut writer, b"AAAA", b"first");
        write_section(&mut writer, b"BBBB", b"second");
        let payload = writer.finish();
        let sections = read_sections(&payload).unwrap();
        assert_eq!(
            sections.get(b"AAAA").map(Vec::as_slice),
            Some(&b"first"[..])
        );
        assert_eq!(
            sections.get(b"BBBB").map(Vec::as_slice),
            Some(&b"second"[..])
        );

        let mut dup = ByteWriter::new();
        write_section(&mut dup, b"AAAA", b"one");
        write_section(&mut dup, b"AAAA", b"two");
        assert!(matches!(
            read_sections(&dup.finish()),
            Err(ContainerError::Malformed(_))
        ));
    }

    #[test]
    fn writer_and_reader_agree() {
        let mut writer = ByteWriter::new();
        writer.u8(1);
        writer.i8(-2);
        writer.u16(0x1234);
        writer.u32(0xDEAD_BEEF);
        writer.u64(0x0123_4567_89AB_CDEF);
        writer.f32(0.5);
        writer.string("héllo");
        writer.align(4);
        let bytes = writer.finish();

        let mut reader = ByteReader::new(&bytes);
        assert_eq!(reader.u8().unwrap(), 1);
        assert_eq!(reader.i8().unwrap(), -2);
        assert_eq!(reader.u16().unwrap(), 0x1234);
        assert_eq!(reader.u32().unwrap(), 0xDEAD_BEEF);
        assert_eq!(reader.u64().unwrap(), 0x0123_4567_89AB_CDEF);
        assert_eq!(reader.f32().unwrap(), 0.5);
        assert_eq!(reader.string().unwrap(), "héllo");
        assert_eq!(reader.remaining(), 2);
        assert_eq!(reader.read_bytes(2).unwrap(), &[0, 0]);
        assert!(reader.is_empty());
        assert!(matches!(reader.u8(), Err(ContainerError::Truncated { .. })));
    }
}

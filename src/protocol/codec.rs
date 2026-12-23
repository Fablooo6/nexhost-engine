//! Binary codec: VarInt/VarLong encoding, packet framing.

use crate::error::{EngineError, ProtocolError, Result};
use bytes::{Buf, BufMut, BytesMut};

pub const MAX_PACKET_SIZE: usize = 16 * 1024 * 1024; // 16 MB

const MAX_VARINT_BYTES: usize = 5;
const MAX_VARLONG_BYTES: usize = 10;

/// Reads a VarInt from a buffer.
pub fn read_varint(buf: &mut impl Buf) -> Result<i32> {
    let mut result: i32 = 0;
    for i in 0..MAX_VARINT_BYTES {
        if !buf.has_remaining() {
            return Err(EngineError::from(ProtocolError::UnexpectedEof));
        }
        let byte = buf.get_u8();
        result |= ((byte & 0x7F) as i32) << (i * 7);
        if byte & 0x80 == 0 {
            return Ok(result);
        }
    }
    Err(EngineError::from(ProtocolError::InvalidVarInt(
        "too many bytes".to_string(),
    )))
}

/// Writes a VarInt to a buffer.
pub fn write_varint(buf: &mut impl BufMut, value: i32) {
    let mut val = value as u32;
    loop {
        if (val & !0x7F) == 0 {
            buf.put_u8(val as u8);
            return;
        }
        buf.put_u8((val & 0x7F | 0x80) as u8);
        val >>= 7;
    }
}

/// Reads a VarLong from a buffer.
pub fn read_varlong(buf: &mut impl Buf) -> Result<i64> {
    let mut result: i64 = 0;
    for i in 0..MAX_VARLONG_BYTES {
        if !buf.has_remaining() {
            return Err(EngineError::from(ProtocolError::UnexpectedEof));
        }
        let byte = buf.get_u8();
        result |= ((byte & 0x7F) as i64) << (i * 7);
        if byte & 0x80 == 0 {
            return Ok(result);
        }
    }
    Err(EngineError::from(ProtocolError::InvalidVarLong(
        "too many bytes".to_string(),
    )))
}

/// Writes a VarLong to a buffer.
pub fn write_varlong(buf: &mut impl BufMut, value: i64) {
    let mut val = value as u64;
    loop {
        if (val & !0x7F) == 0 {
            buf.put_u8(val as u8);
            return;
        }
        buf.put_u8((val & 0x7F | 0x80) as u8);
        val >>= 7;
    }
}

/// Reads a packet frame: [length: VarInt][packet_id: VarInt][data].
/// Returns (packet_id, data_bytes).
pub fn read_packet_frame(buf: &mut impl Buf) -> Result<(i32, BytesMut)> {
    let length = read_varint(buf)? as usize;
    if length > MAX_PACKET_SIZE {
        return Err(EngineError::from(ProtocolError::PacketTooLarge(
            length,
            MAX_PACKET_SIZE,
        )));
    }
    if buf.remaining() < length {
        return Err(EngineError::from(ProtocolError::UnexpectedEof));
    }
    let mut data = bytes::BytesMut::with_capacity(length);
    data.extend_from_slice(&buf.copy_to_bytes(length));
    let packet_id = read_varint(&mut data)?;
    Ok((packet_id, data))
}

/// Writes a packet frame: [length: VarInt][packet_id: VarInt][data].
pub fn write_packet_frame(buf: &mut impl BufMut, packet_id: i32, data: &[u8]) {
    let mut frame = bytes::BytesMut::new();
    write_varint(&mut frame, packet_id);
    frame.extend_from_slice(data);
    let length = frame.len() as i32;
    let mut final_buf = bytes::BytesMut::new();
    write_varint(&mut final_buf, length);
    final_buf.extend_from_slice(&frame);
    buf.put(final_buf.freeze());
}

/// Returns the number of bytes needed to encode a VarInt.
pub fn varint_size(value: i32) -> usize {
    let mut val = value as u32;
    let mut size = 1;
    while (val & !0x7F) != 0 {
        val >>= 7;
        size += 1;
    }
    size
}


/// Writes a length-prefixed string (VarInt length + UTF-8 bytes).
pub fn write_prefixed_string(buf: &mut impl BufMut, s: &str) {
    write_varint(buf, s.len() as i32);
    buf.put_slice(s.as_bytes());
}

/// Reads a length-prefixed string (VarInt length + UTF-8 bytes).
pub fn read_prefixed_string(data: &mut impl Buf) -> Result<String> {
    let len = read_varint(data)? as usize;
    if data.remaining() < len {
        return Err(EngineError::from(ProtocolError::UnexpectedEof));
    }
    let bytes: Vec<u8> = data.copy_to_bytes(len).to_vec();
    std::str::from_utf8(&bytes)
        .map_err(|_| EngineError::from(ProtocolError::InvalidUtf8))
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_varint_roundtrip() {
        let values = [0, 1, 127, 128, 255, 256, 16383, 16384, 100000, i32::MAX, i32::MIN, -1];
        for &v in &values {
            let mut buf = bytes::BytesMut::new();
            write_varint(&mut buf, v);
            let mut reader = &buf[..];
            let decoded = read_varint(&mut reader).unwrap();
            assert_eq!(v, decoded, "roundtrip failed for {}", v);
            assert!(!reader.has_remaining(), "extra bytes for {}", v);
        }
    }

    #[test]
    fn test_varlong_roundtrip() {
        let values = [0, 1, 127, 128, i64::MAX, i64::MIN, -1];
        for &v in &values {
            let mut buf = bytes::BytesMut::new();
            write_varlong(&mut buf, v);
            let mut reader = &buf[..];
            let decoded = read_varlong(&mut reader).unwrap();
            assert_eq!(v, decoded, "roundtrip failed for {}", v);
            assert!(!reader.has_remaining(), "extra bytes for {}", v);
        }
    }

    #[test]
    fn test_packet_frame_roundtrip() {
        let packet_id: i32 = 42;
        let data = b"hello world";
        let mut buf = bytes::BytesMut::new();
        write_packet_frame(&mut buf, packet_id, data);
        let mut reader = &buf[..];
        let (id, payload) = read_packet_frame(&mut reader).unwrap();
        assert_eq!(id, packet_id);
        assert_eq!(&payload[..], data);
        assert!(!reader.has_remaining());
    }
}

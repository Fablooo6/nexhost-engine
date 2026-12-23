//! Einfacher Minecraft-Status-Bot zum Testen des NexHost-Servers.
//! Verbindet sich, führt Handshake + StatusRequest + StatusPing durch.
//! Keine Verschlüsselung nötig (Status-Flow ist unverschlüsselt).
//! Usage: cargo run --example status_bot

use bytes::{BufMut, BytesMut};
use std::io::Write;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn write_varint(buf: &mut BytesMut, mut value: i32) {
    loop {
        if (value & !0x7F) == 0 {
            buf.put_u8(value as u8);
            return;
        }
        buf.put_u8(((value & 0x7F) | 0x80) as u8);
        value >>= 7;
    }
}

fn write_prefixed_string(buf: &mut BytesMut, s: &str) {
    let bytes = s.as_bytes();
    write_varint(buf, bytes.len() as i32);
    buf.extend_from_slice(bytes);
}

async fn read_varint(socket: &mut TcpStream, buf: &mut [u8; 1]) -> Result<i32, Box<dyn std::error::Error>> {
    let mut result: i32 = 0;
    let mut shift = 0;
    loop {
        let n = socket.read(buf).await?;
        if n == 0 {
            return Err("connection closed".into());
        }
        let byte = buf[0];
        result |= ((byte & 0x7F) as i32) << shift;
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift > 35 {
            return Err("varint too long".into());
        }
    }
}

async fn read_exact(socket: &mut TcpStream, buf: &mut [u8]) -> Result<(), Box<dyn std::error::Error>> {
    socket.read_exact(buf).await?;
    Ok(())
}

async fn send_frame(socket: &mut TcpStream, packet_id: i32, payload: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut frame = BytesMut::new();
    write_varint(&mut frame, (1 + payload.len()) as i32);
    write_varint(&mut frame, packet_id);
    frame.extend_from_slice(payload);
    socket.write_all(&frame).await?;
    Ok(())
}

async fn read_frame(socket: &mut TcpStream) -> Result<(i32, Vec<u8>), Box<dyn std::error::Error>> {
    let mut len_buf = [0u8; 1];
    let length = read_varint(socket, &mut len_buf).await? as usize;
    let mut frame_data = vec![0u8; length];
    read_exact(socket, &mut frame_data).await?;
    let mut offset = 0;
    let mut id_shift = 0;
    let mut id: i32 = 0;
    loop {
        let byte = frame_data[offset];
        offset += 1;
        id |= ((byte & 0x7F) as i32) << id_shift;
        if (byte & 0x80) == 0 {
            break;
        }
        id_shift += 7;
    }
    let payload = frame_data[offset..].to_vec();
    Ok((id, payload))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("Connecting to localhost:25565...");
    let mut socket = TcpStream::connect("127.0.0.1:25565").await?;
    println!("Connected!");

    // === Handshake (next_state = 1 for Status) ===
    let mut handshake = BytesMut::new();
    write_varint(&mut handshake, 763); // protocol version
    write_prefixed_string(&mut handshake, "127.0.0.1");
    handshake.put_u16(25565);
    write_varint(&mut handshake, 1); // next_state = Status
    send_frame(&mut socket, 0x00, &handshake).await?;
    println!("Sent Handshake");

    // === Status Request ===
    send_frame(&mut socket, 0x00, &[]).await?;
    println!("Sent StatusRequest");

    // Read StatusResponse
    let (id, payload) = read_frame(&mut socket).await?;
    println!("Received packet id=0x{:02x}, len={}", id, payload.len());
    if id == 0x00 {
        // Read prefixed string (JSON)
        let mut offset = 0;
        let mut shift = 0;
        let mut json_len: i32 = 0;
        loop {
            let byte = payload[offset];
            offset += 1;
            json_len |= ((byte & 0x7F) as i32) << shift;
            if (byte & 0x80) == 0 { break; }
            shift += 7;
        }
        let json = String::from_utf8_lossy(&payload[offset..offset + json_len as usize]);
        println!("StatusResponse: {}", json);
    }

    // === Status Ping ===
    let mut ping_payload = BytesMut::new();
    ping_payload.put_i64(42);
    send_frame(&mut socket, 0x01, &ping_payload).await?;
    println!("Sent StatusPing");

    // Read StatusPong
    let (id, payload) = read_frame(&mut socket).await?;
    println!("Received packet id=0x{:02x}, len={}", id, payload.len());
    if id == 0x01 && payload.len() >= 8 {
        let pong_payload = i64::from_be_bytes([payload[0], payload[1], payload[2], payload[3], payload[4], payload[5], payload[6], payload[7]]);
        println!("StatusPong payload: {}", pong_payload);
    }

    println!("Status bot test completed successfully!");
    Ok(())
}
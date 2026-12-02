//! Wire format shared by the server and the player.
//!
//! Length-prefixed JSON control messages over TCP, audio datagrams over UDP.

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

/// TCP control port of the server.
pub const SERVER_PORT: u16 = 59110;
/// UDP port players listen on for server announcements.
pub const DISCOVERY_PORT: u16 = 59210;
/// Stream format sent on the wire: 48 kHz stereo.
pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;
/// One packet of audio: 5 ms = 240 frames = 960 bytes of 16-bit stereo.
pub const PACKET_FRAMES: usize = 240;
/// One Opus frame = one packet (5 ms).
pub const OPUS_FRAME: usize = PACKET_FRAMES;
/// One uncompressed packet: 5 ms of 16-bit stereo (960 bytes).
pub const PCM_FRAME: usize = PACKET_FRAMES;
pub const DEFAULT_BITRATE: i32 = 128_000;
pub const BITRATES: [i32; 6] = [64_000, 96_000, 128_000, 192_000, 256_000, 320_000];

pub const AUDIO_MAGIC: u8 = 0xA7;
pub const AUDIO_HEADER: usize = 8;
pub const DISCOVERY_MAGIC: &[u8; 5] = b"RGLS1";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Codec {
    Opus,
    Pcm,
}

impl Codec {
    pub fn byte(self) -> u8 {
        match self {
            Codec::Opus => 0,
            Codec::Pcm => 1,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type")]
pub enum Ctrl {
    Hello {
        name: String,
        os: String,
        version: String,
        udp_port: u16,
        codec: Codec,
        bitrate: i32,
    },
    Welcome {
        name: String,
        os: String,
        rate: u32,
        channels: u8,
    },
    Config {
        codec: Codec,
        bitrate: i32,
    },
    Ping {
        t: u64,
    },
    Pong {
        t: u64,
    },
    Bye,
}

pub fn write_msg(w: &mut impl Write, m: &Ctrl) -> io::Result<()> {
    let body = serde_json::to_vec(m).map_err(io::Error::other)?;
    let mut buf = Vec::with_capacity(body.len() + 4);
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    buf.extend_from_slice(&body);
    w.write_all(&buf)?;
    w.flush()
}

pub fn read_msg(r: &mut impl Read) -> io::Result<Ctrl> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    if n > 64 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
    }
    let mut body = vec![0u8; n];
    r.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Audio datagram header: magic, codec, sequence number (u32 LE), frames per channel (u16 LE).
pub fn write_audio_header(buf: &mut [u8], codec: Codec, seq: u32, frames: u16) {
    buf[0] = AUDIO_MAGIC;
    buf[1] = codec.byte();
    buf[2..6].copy_from_slice(&seq.to_le_bytes());
    buf[6..8].copy_from_slice(&frames.to_le_bytes());
}

#[allow(dead_code)]
pub struct AudioHeader {
    pub codec: Codec,
    pub seq: u32,
    pub frames: u16,
}

pub fn read_audio_header(buf: &[u8]) -> Option<AudioHeader> {
    if buf.len() < AUDIO_HEADER || buf[0] != AUDIO_MAGIC {
        return None;
    }
    let codec = match buf[1] {
        0 => Codec::Opus,
        1 => Codec::Pcm,
        _ => return None,
    };
    Some(AudioHeader {
        codec,
        seq: u32::from_le_bytes([buf[2], buf[3], buf[4], buf[5]]),
        frames: u16::from_le_bytes([buf[6], buf[7]]),
    })
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Announce {
    pub id: u64,
    pub name: String,
    pub os: String,
    pub port: u16,
}

pub fn os_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

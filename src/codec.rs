//! Thin safe wrappers around the pure-Rust libopus port.

use crate::proto::{CHANNELS, OPUS_FRAME, SAMPLE_RATE};
use unsafe_libopus as op;

// Only the bitrate is set, so the encoder keeps libopus's default complexity (10).

pub struct Encoder(*mut op::OpusEncoder);
// SAFETY: an OpusEncoder is plain owned memory, only used from one thread at a time.
unsafe impl Send for Encoder {}

impl Encoder {
    pub fn new(bitrate: i32) -> Option<Self> {
        unsafe {
            let mut err = 0;
            let e = op::opus_encoder_create(
                SAMPLE_RATE as i32,
                CHANNELS as i32,
                op::OPUS_APPLICATION_AUDIO,
                &mut err,
            );
            if e.is_null() || err != 0 {
                return None;
            }
            op::opus_encoder_ctl!(e, op::OPUS_SET_BITRATE_REQUEST, bitrate);
            Some(Self(e))
        }
    }

    /// Encodes one interleaved stereo frame of `OPUS_FRAME` samples per channel. The input is
    /// converted to 16-bit before encoding.
    pub fn encode(&mut self, pcm: &[f32], out: &mut [u8]) -> Option<usize> {
        debug_assert_eq!(pcm.len(), OPUS_FRAME * CHANNELS);
        let mut s16 = [0i16; OPUS_FRAME * CHANNELS];
        for (d, v) in s16.iter_mut().zip(pcm) {
            *d = (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        }
        let n = unsafe {
            op::opus_encode(
                self.0,
                s16.as_ptr(),
                OPUS_FRAME as i32,
                out.as_mut_ptr(),
                out.len() as i32,
            )
        };
        (n > 0).then_some(n as usize)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { op::opus_encoder_destroy(self.0) }
    }
}

pub struct Decoder(*mut op::OpusDecoder);
// SAFETY: see Encoder.
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut err = 0;
            let d = op::opus_decoder_create(SAMPLE_RATE as i32, CHANNELS as i32, &mut err);
            if d.is_null() || err != 0 {
                return None;
            }
            Some(Self(d))
        }
    }

    /// Decodes a packet into `out` (interleaved stereo). Returns frames per channel.
    pub fn decode(&mut self, packet: &[u8], out: &mut [f32]) -> Option<usize> {
        let n = unsafe {
            op::opus_decode_float(
                self.0,
                packet.as_ptr(),
                packet.len() as i32,
                out.as_mut_ptr(),
                (out.len() / CHANNELS) as i32,
                0,
            )
        };
        (n > 0).then_some(n as usize)
    }

    /// Packet-loss concealment: synthesises one missing frame.
    pub fn conceal(&mut self, out: &mut [f32]) -> Option<usize> {
        let n = unsafe {
            op::opus_decode_float(
                self.0,
                std::ptr::null(),
                0,
                out.as_mut_ptr(),
                OPUS_FRAME as i32,
                0,
            )
        };
        (n > 0).then_some(n as usize)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { op::opus_decoder_destroy(self.0) }
    }
}

package com.phonespeaketh.player;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.DataInputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;

/** The desktop app's wire format (app/src/proto.rs): same ports, packets and messages. */
final class Protocol {
    static final int SERVER_PORT = 59110;
    static final int DISCOVERY_PORT = 59210;
    static final int SAMPLE_RATE = 48000;
    static final int CHANNELS = 2;
    /** One packet = 5 ms = 240 frames = 960 bytes of 16-bit stereo */
    static final int PACKET_FRAMES = 240;
    static final int AUDIO_MAGIC = 0xA7;
    static final int AUDIO_HEADER = 8;
    static final byte[] DISCOVERY_MAGIC = "RGLS1".getBytes(StandardCharsets.US_ASCII);
    static final int DEFAULT_BITRATE = 128000;
    static final int[] BITRATES = {64000, 96000, 128000, 192000, 256000, 320000};
    static final String VERSION = "0.1.0";

    static final String OPUS = "Opus";
    static final String PCM = "Pcm";

    private Protocol() {}

    static void write(OutputStream out, JSONObject msg) throws IOException {
        byte[] body = msg.toString().getBytes(StandardCharsets.UTF_8);
        byte[] buf = new byte[body.length + 4];
        int n = body.length;
        buf[0] = (byte) n;
        buf[1] = (byte) (n >>> 8);
        buf[2] = (byte) (n >>> 16);
        buf[3] = (byte) (n >>> 24);
        System.arraycopy(body, 0, buf, 4, n);
        synchronized (out) {
            out.write(buf);
            out.flush();
        }
    }

    static JSONObject read(DataInputStream in) throws IOException {
        byte[] len = new byte[4];
        in.readFully(len);
        int n = (len[0] & 0xff) | (len[1] & 0xff) << 8 | (len[2] & 0xff) << 16 | (len[3] & 0xff) << 24;
        if (n < 0 || n > 64 * 1024) throw new IOException("message too large");
        byte[] body = new byte[n];
        in.readFully(body);
        try {
            return new JSONObject(new String(body, StandardCharsets.UTF_8));
        } catch (JSONException e) {
            throw new IOException(e);
        }
    }

    static JSONObject hello(String name, int udpPort, String codec, int bitrate) {
        try {
            return new JSONObject()
                    .put("type", "Hello")
                    .put("name", name)
                    .put("os", "android")
                    .put("version", VERSION)
                    .put("udp_port", udpPort)
                    .put("codec", codec)
                    .put("bitrate", bitrate);
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    static JSONObject config(String codec, int bitrate) {
        try {
            return new JSONObject().put("type", "Config").put("codec", codec).put("bitrate", bitrate);
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    static JSONObject ping(long t) {
        try {
            return new JSONObject().put("type", "Ping").put("t", t);
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    static JSONObject bye() {
        try {
            return new JSONObject().put("type", "Bye");
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }
}

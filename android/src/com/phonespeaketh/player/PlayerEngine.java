package com.phonespeaketh.player;

import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.media.MediaCodec;
import android.media.MediaFormat;
import android.os.Process;
import android.os.SystemClock;

import org.json.JSONObject;

import java.io.BufferedInputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;

/**
 * Connects to a PhoneSpeaketh server, receives 5 ms audio packets, decodes them and plays them.
 * Mirrors the desktop player (app/src/player.rs).
 */
final class PlayerEngine {
    enum State { IDLE, CONNECTING, STREAMING, RETRYING }

    /** No audio for this long means the connection is lost; then retry every RETRY_MS. */
    static final long STALL_MS = 3000;
    static final long RETRY_MS = 1500;
    static final float LOSS_HIGH = 5f, LOSS_WARN = 0.5f, LATENCY_HIGH_MS = 150f;

    static final class Status {
        State state = State.IDLE;
        String address = "";
        String serverName = "";
        String serverOs = "";
        String error;
        float latencyAvg, latencyMax, bufferMs, lossPct, kbps;
        long underflows, discarded, outOfOrder;
        final List<String> issues = new ArrayList<>();
    }

    // Settings (changed from the UI thread).
    volatile String name = "Phone";
    volatile int minMs = 0, maxMs = 100;
    volatile float gain = 1f;
    volatile String codec = Protocol.OPUS;
    volatile int bitrate = Protocol.DEFAULT_BITRATE;

    private final Object lock = new Object();
    private Status status = new Status();
    private volatile String target;
    private Thread sessionThread;
    private volatile Session session;
    private volatile boolean changed = true;

    // --- packet queue shared with the playback thread ---
    private final ArrayDeque<short[]> queue = new ArrayDeque<>();
    private final ArrayDeque<short[]> pool = new ArrayDeque<>();
    private final JitterQueue jitter = new JitterQueue();
    private volatile long underflows;
    private volatile int maxQueued;

    Status status() {
        synchronized (lock) {
            Status s = status;
            Status c = new Status();
            c.state = s.state; c.address = s.address; c.serverName = s.serverName; c.serverOs = s.serverOs;
            c.error = s.error; c.latencyAvg = s.latencyAvg; c.latencyMax = s.latencyMax; c.bufferMs = s.bufferMs;
            c.lossPct = s.lossPct; c.kbps = s.kbps; c.underflows = s.underflows; c.discarded = s.discarded;
            c.outOfOrder = s.outOfOrder; c.issues.addAll(s.issues);
            return c;
        }
    }

    boolean takeChanged() {
        boolean c = changed;
        changed = false;
        return c;
    }

    synchronized void connect(String address) {
        target = address.trim();
        Session s = session;
        if (s != null) s.close();
        if (sessionThread == null || !sessionThread.isAlive()) {
            sessionThread = new Thread(this::run, "player");
            sessionThread.start();
        }
    }

    synchronized void disconnect() {
        target = null;
        Session s = session;
        if (s != null) s.close();
        if (sessionThread != null) sessionThread.interrupt();
        synchronized (lock) {
            status = new Status();
        }
        changed = true;
    }

    boolean active() {
        return target != null;
    }

    void applyCodec() {
        Session s = session;
        if (s != null) s.sendConfig();
    }

    private void setState(State st, String err) {
        synchronized (lock) {
            status.state = st;
            if (err != null || st == State.STREAMING) status.error = err;
        }
        changed = true;
    }

    private void run() {
        String last = null;
        while (true) {
            String addr = target;
            if (addr == null) return;
            boolean first = !addr.equals(last);
            last = addr;
            synchronized (lock) {
                if (first) {
                    status = new Status();
                    status.address = addr;
                }
                status.state = first ? State.CONNECTING : State.RETRYING;
            }
            changed = true;
            Session s = new Session(addr);
            session = s;
            String err = s.run();
            session = null;
            if (target == null) return;
            if (!addr.equals(target)) continue; // switched server
            setState(State.RETRYING, err);
            try {
                Thread.sleep(RETRY_MS);
            } catch (InterruptedException e) {
                if (target == null) return;
            }
        }
    }

    // -----------------------------------------------------------------------------------------

    private final class Session {
        final String addr;
        volatile boolean closed;
        Socket tcp;
        DatagramSocket udp;
        OutputStream out;
        AudioTrack track;
        Thread playback;
        MediaCodec opus;
        final MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        final ArrayDeque<Float> rtts = new ArrayDeque<>();

        Session(String addr) {
            this.addr = addr;
        }

        void close() {
            closed = true;
            try {
                if (out != null) Protocol.write(out, Protocol.bye());
            } catch (Exception ignored) {
            }
            try {
                if (tcp != null) tcp.close();
            } catch (Exception ignored) {
            }
            if (udp != null) udp.close();
        }

        void sendConfig() {
            try {
                if (out != null) Protocol.write(out, Protocol.config(codec, bitrate));
            } catch (Exception ignored) {
            }
        }

        /** Runs until the connection ends; returns the reason, or null when closed on purpose. */
        String run() {
            try {
                InetSocketAddress sa = resolve(addr);
                if (sa == null) return "This address can't be resolved, is it valid?";
                tcp = new Socket();
                tcp.setTcpNoDelay(true);
                tcp.connect(sa, 3000);
                udp = new DatagramSocket(0);
                udp.setReceiveBufferSize(1 << 20);
                udp.setSoTimeout(100);
                out = tcp.getOutputStream();
                DataInputStream in = new DataInputStream(new BufferedInputStream(tcp.getInputStream()));
                Protocol.write(out, Protocol.hello(name, udp.getLocalPort(), codec, bitrate));
                tcp.setSoTimeout(3000);
                JSONObject w = Protocol.read(in);
                if (!"Welcome".equals(w.optString("type"))) return "The server didn't answer";
                tcp.setSoTimeout(0);
                synchronized (lock) {
                    status.serverName = w.optString("name");
                    status.serverOs = w.optString("os");
                    status.error = null;
                    status.state = State.CONNECTING;
                }
                changed = true;
                Thread ctrl = new Thread(() -> readControl(in), "player-ctrl");
                ctrl.setDaemon(true);
                ctrl.start();
                startPlayback();
                return receive(sa.getAddress());
            } catch (IOException e) {
                return closed ? null : "Can't reach " + addr + ": " + e.getMessage();
            } finally {
                closed = true;
                if (playback != null) playback.interrupt();
                try {
                    if (playback != null) playback.join(500);
                } catch (InterruptedException ignored) {
                }
                if (track != null) track.release();
                if (opus != null) {
                    try {
                        opus.release();
                    } catch (Exception ignored) {
                    }
                }
                try {
                    if (tcp != null) tcp.close();
                } catch (IOException ignored) {
                }
                if (udp != null) udp.close();
                synchronized (queue) {
                    queue.clear();
                }
            }
        }

        void readControl(DataInputStream in) {
            try {
                while (!closed) {
                    JSONObject m = Protocol.read(in);
                    if ("Pong".equals(m.optString("type"))) {
                        float rtt = System.currentTimeMillis() - m.optLong("t");
                        synchronized (rtts) {
                            rtts.addLast(Math.max(0f, rtt));
                            if (rtts.size() > 30) rtts.removeFirst();
                        }
                    }
                }
            } catch (IOException ignored) {
            }
            closed = true;
        }

        void startPlayback() {
            int min = AudioTrack.getMinBufferSize(Protocol.SAMPLE_RATE, AudioFormat.CHANNEL_OUT_STEREO,
                    AudioFormat.ENCODING_PCM_16BIT);
            track = new AudioTrack.Builder()
                    .setAudioAttributes(new AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_MEDIA)
                            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                            .build())
                    .setAudioFormat(new AudioFormat.Builder()
                            .setSampleRate(Protocol.SAMPLE_RATE)
                            .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                            .build())
                    .setBufferSizeInBytes(Math.max(min, Protocol.PACKET_FRAMES * 4 * 4))
                    .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                    .setTransferMode(AudioTrack.MODE_STREAM)
                    .build();
            track.play();
            jitter.reset();
            playback = new Thread(this::playLoop, "player-out");
            playback.start();
        }

        /** Writes one 5 ms packet at a time; zeros when nothing is queued. */
        void playLoop() {
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO);
            short[] silence = new short[Protocol.PACKET_FRAMES * Protocol.CHANNELS];
            boolean starved = false;
            while (!closed && !Thread.currentThread().isInterrupted()) {
                short[] p = null;
                if (!jitter.paused) {
                    synchronized (queue) {
                        p = queue.pollFirst();
                    }
                }
                if (p == null) {
                    if (!jitter.paused && !starved) {
                        starved = true;
                        underflows++;
                    }
                    track.write(silence, 0, silence.length);
                    continue;
                }
                starved = false;
                float g = gain;
                if (g != 1f) {
                    for (int i = 0; i < p.length; i++) {
                        int v = Math.round(p[i] * g);
                        p[i] = (short) Math.max(-32768, Math.min(32767, v));
                    }
                }
                track.write(p, 0, p.length);
                synchronized (queue) {
                    if (pool.size() < 64) pool.addLast(p);
                }
            }
        }

        void enqueue(short[] samples, int count) {
            // Split into 5 ms packets, each admitted by the queue rules.
            int per = Protocol.PACKET_FRAMES * Protocol.CHANNELS;
            for (int off = 0; off + per <= count; off += per) {
                synchronized (queue) {
                    int queued = queue.size();
                    if (!jitter.admit(queued, minMs, maxMs)) continue;
                    short[] p = pool.pollFirst();
                    if (p == null) p = new short[per];
                    System.arraycopy(samples, off, p, 0, per);
                    queue.addLast(p);
                    if (queued + 1 > maxQueued) maxQueued = queued + 1;
                }
            }
        }

        MediaCodec openOpus() {
            try {
                MediaFormat f = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS,
                        Protocol.SAMPLE_RATE, Protocol.CHANNELS);
                ByteBuffer head = ByteBuffer.allocate(19).order(ByteOrder.LITTLE_ENDIAN);
                head.put("OpusHead".getBytes()).put((byte) 1).put((byte) Protocol.CHANNELS)
                        .putShort((short) 312).putInt(Protocol.SAMPLE_RATE).putShort((short) 0).put((byte) 0);
                head.flip();
                f.setByteBuffer("csd-0", head);
                f.setByteBuffer("csd-1", ns(312L * 1_000_000_000L / Protocol.SAMPLE_RATE));
                f.setByteBuffer("csd-2", ns(80_000_000L));
                MediaCodec c = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS);
                c.configure(f, null, null, 0);
                c.start();
                return c;
            } catch (Exception e) {
                return null;
            }
        }

        ByteBuffer ns(long v) {
            ByteBuffer b = ByteBuffer.allocate(8).order(ByteOrder.nativeOrder());
            b.putLong(v).flip();
            return b;
        }

        /** Feeds one Opus packet and collects whatever PCM the decoder has ready. */
        int decodeOpus(byte[] buf, int off, int len, long pts, short[] pcm) {
            int idx = opus.dequeueInputBuffer(2000);
            if (idx >= 0) {
                ByteBuffer ib = opus.getInputBuffer(idx);
                ib.clear();
                ib.put(buf, off, len);
                opus.queueInputBuffer(idx, 0, len, pts, 0);
            }
            int got = 0;
            while (true) {
                int o = opus.dequeueOutputBuffer(info, got == 0 ? 2000 : 0);
                if (o < 0) break;
                ByteBuffer ob = opus.getOutputBuffer(o);
                if (ob != null && info.size > 0) {
                    ob.position(info.offset);
                    ob.order(ByteOrder.nativeOrder());
                    int n = Math.min(info.size / 2, pcm.length - got);
                    ob.asShortBuffer().get(pcm, got, n);
                    got += n;
                }
                opus.releaseOutputBuffer(o, false);
            }
            return got;
        }

        String receive(InetAddress server) throws IOException {
            byte[] buf = new byte[4096];
            DatagramPacket dp = new DatagramPacket(buf, buf.length);
            short[] pcm = new short[48000];
            long expected = -1;
            long lastPacket = SystemClock.elapsedRealtime();
            long lastPing = 0, lastStats = SystemClock.elapsedRealtime(), winStart = lastStats;
            long winGot = 0, winLost = 0, bytes = 0, ooo = 0, oooAt = 0, underAt = 0, underSeen = underflows;
            long pts = 0;
            boolean streaming = false;
            while (!closed) {
                try {
                    dp.setLength(buf.length);
                    udp.receive(dp);
                    int n = dp.getLength();
                    if ((server.isLoopbackAddress() || dp.getAddress().equals(server))
                            && n >= Protocol.AUDIO_HEADER && (buf[0] & 0xff) == Protocol.AUDIO_MAGIC) {
                        lastPacket = SystemClock.elapsedRealtime();
                        bytes += n;
                        if (!streaming) {
                            streaming = true;
                            setState(State.STREAMING, null);
                        }
                        int codecByte = buf[1];
                        long seq = (buf[2] & 0xffL) | (buf[3] & 0xffL) << 8 | (buf[4] & 0xffL) << 16 | (buf[5] & 0xffL) << 24;
                        boolean accept = true;
                        long missing = 0;
                        if (expected >= 0) {
                            int d = (int) (seq - expected);
                            if (d < 0) {
                                ooo++;
                                oooAt = lastPacket;
                                accept = false;
                            } else {
                                missing = d;
                            }
                        }
                        if (accept) {
                            if (missing > 0 && missing < 1000) winLost += missing;
                            winGot++;
                            expected = (seq + 1) & 0xffffffffL;
                            int count;
                            if (codecByte == 0) {
                                if (opus == null) opus = openOpus();
                                if (opus == null) {
                                    // No Opus decoder on this phone: ask for uncompressed audio.
                                    codec = Protocol.PCM;
                                    sendConfig();
                                    count = 0;
                                } else {
                                    count = decodeOpus(buf, Protocol.AUDIO_HEADER, n - Protocol.AUDIO_HEADER, pts, pcm);
                                    pts += 5000;
                                }
                            } else {
                                count = (n - Protocol.AUDIO_HEADER) / 2;
                                for (int i = 0; i < count; i++) {
                                    int o = Protocol.AUDIO_HEADER + i * 2;
                                    pcm[i] = (short) ((buf[o] & 0xff) | (buf[o + 1] << 8));
                                }
                            }
                            if (count > 0) enqueue(pcm, count);
                        }
                    }
                } catch (SocketTimeoutException ignored) {
                }
                long now = SystemClock.elapsedRealtime();
                if (closed) break;
                if (now - lastPacket > STALL_MS) return "No audio received";
                if (now - lastPing >= 1000) {
                    lastPing = now;
                    try {
                        Protocol.write(out, Protocol.ping(System.currentTimeMillis()));
                    } catch (IOException e) {
                        return "Connection lost";
                    }
                }
                if (now - lastStats >= 500) {
                    float dt = (now - lastStats) / 1000f;
                    lastStats = now;
                    if (underflows != underSeen) {
                        underSeen = underflows;
                        underAt = now;
                    }
                    float avg = 0, max = 0;
                    synchronized (rtts) {
                        for (float r : rtts) {
                            avg += r;
                            max = Math.max(max, r);
                        }
                        if (!rtts.isEmpty()) avg /= rtts.size();
                    }
                    int queued;
                    synchronized (queue) {
                        queued = queue.size();
                    }
                    float bufferMs = queued * 5f;
                    // Estimate: half the round trip + queue + AudioTrack buffer + one packet.
                    float trackMs = track.getBufferSizeInFrames() * 1000f / Protocol.SAMPLE_RATE;
                    float base = bufferMs + trackMs + 5f;
                    float loss = (winGot + winLost) > 0 ? winLost * 100f / (winGot + winLost) : 0f;
                    if (now - winStart > 5000) {
                        winGot /= 2;
                        winLost /= 2;
                        winStart = now;
                    }
                    synchronized (lock) {
                        status.bufferMs = bufferMs;
                        status.latencyAvg = avg / 2 + base;
                        status.latencyMax = max / 2 + base;
                        status.lossPct = loss;
                        status.kbps = bytes * 8f / 1000f / dt;
                        status.underflows = underflows;
                        status.discarded = jitter.discarded;
                        status.outOfOrder = ooo;
                        status.issues.clear();
                        if (loss >= LOSS_HIGH) status.issues.add("High packet loss");
                        else if (loss >= LOSS_WARN) status.issues.add("Packet loss");
                        if (oooAt > 0 && now - oooAt < 5000) status.issues.add("Out of order packets");
                        if (status.latencyAvg > LATENCY_HIGH_MS) status.issues.add("High latency");
                        if (underAt > 0 && now - underAt < 5000) status.issues.add("Missed audio (underflow)");
                    }
                    bytes = 0;
                    changed = true;
                }
            }
            return null;
        }
    }

    static InetSocketAddress resolve(String addr) {
        String a = addr.trim();
        if (a.isEmpty()) return null;
        int port = Protocol.SERVER_PORT;
        int colon = a.lastIndexOf(':');
        if (colon > 0 && a.indexOf(':') == colon) {
            try {
                port = Integer.parseInt(a.substring(colon + 1));
                a = a.substring(0, colon);
            } catch (NumberFormatException ignored) {
            }
        }
        try {
            return new InetSocketAddress(InetAddress.getByName(a), port);
        } catch (Exception e) {
            return null;
        }
    }
}

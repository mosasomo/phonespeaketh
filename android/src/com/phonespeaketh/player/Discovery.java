package com.phonespeaketh.player;

import android.content.Context;
import android.net.wifi.WifiManager;
import android.os.SystemClock;

import org.json.JSONObject;

import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetSocketAddress;
import java.net.SocketTimeoutException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Listens for the servers' once-a-second broadcast (desktop app: server.rs announce_loop). */
final class Discovery {
    /** Servers unseen for this long drop off the list (same as the desktop player). */
    static final long TTL_MS = 4000;

    static final class Found {
        long id;
        String name, os, address;
        long seen;
    }

    private final Context ctx;
    private final Map<Long, Found> found = new LinkedHashMap<>();
    private Thread thread;
    private volatile boolean running;
    private volatile boolean changed;
    private WifiManager.MulticastLock mlock;

    Discovery(Context ctx) {
        this.ctx = ctx.getApplicationContext();
    }

    synchronized void start() {
        if (running) return;
        running = true;
        WifiManager wm = (WifiManager) ctx.getSystemService(Context.WIFI_SERVICE);
        if (wm != null) {
            // Many phones drop broadcast packets unless an app holds this lock.
            if (mlock == null) {
                mlock = wm.createMulticastLock("phonespeaketh-discovery");
                mlock.setReferenceCounted(false);
            }
            mlock.acquire();
        }
        // A thread told to stop moments ago is still in its last 1 s wait: keep using it.
        if (thread != null && thread.isAlive()) return;
        thread = new Thread(this::loop, "discovery");
        thread.setDaemon(true);
        thread.start();
    }

    /** Only listens while the screen shows the list, to save battery. */
    synchronized void stop() {
        running = false;
        if (mlock != null && mlock.isHeld()) mlock.release();
    }

    boolean takeChanged() {
        boolean c = changed;
        changed = false;
        return c;
    }

    List<Found> servers() {
        long now = SystemClock.elapsedRealtime();
        List<Found> out = new ArrayList<>();
        synchronized (found) {
            for (Found f : found.values()) if (now - f.seen < TTL_MS) out.add(f);
        }
        Collections.sort(out, (a, b) -> a.name.compareToIgnoreCase(b.name));
        return out;
    }

    private void loop() {
        byte[] buf = new byte[2048];
        try (DatagramSocket s = new DatagramSocket(null)) {
            s.setReuseAddress(true);
            s.setBroadcast(true);
            s.bind(new InetSocketAddress(Protocol.DISCOVERY_PORT));
            s.setSoTimeout(1000);
            int lastLive = 0;
            while (running) {
                try {
                    DatagramPacket p = new DatagramPacket(buf, buf.length);
                    s.receive(p);
                    int m = Protocol.DISCOVERY_MAGIC.length;
                    if (p.getLength() > m && startsWithMagic(buf)) {
                        JSONObject a = new JSONObject(new String(buf, m, p.getLength() - m, StandardCharsets.UTF_8));
                        long id = a.getLong("id");
                        String host = p.getAddress().getHostAddress();
                        String addr = host + ":" + a.optInt("port", Protocol.SERVER_PORT);
                        synchronized (found) {
                            Found f = found.get(id);
                            if (f == null) {
                                f = new Found();
                                f.id = id;
                                found.put(id, f);
                                changed = true;
                            }
                            if (!addr.equals(f.address) || !a.optString("name").equals(f.name)) changed = true;
                            f.name = a.optString("name", host);
                            f.os = a.optString("os");
                            f.address = addr;
                            f.seen = SystemClock.elapsedRealtime();
                        }
                    }
                } catch (SocketTimeoutException ignored) {
                } catch (Exception ignored) {
                }
                int live = servers().size();
                if (live != lastLive) {
                    lastLive = live;
                    changed = true;
                }
            }
        } catch (Exception e) {
            running = false;
        }
    }

    private static boolean startsWithMagic(byte[] b) {
        for (int i = 0; i < Protocol.DISCOVERY_MAGIC.length; i++) if (b[i] != Protocol.DISCOVERY_MAGIC[i]) return false;
        return true;
    }
}

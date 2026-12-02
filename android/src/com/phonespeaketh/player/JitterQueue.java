package com.phonespeaketh.player;

import android.os.SystemClock;

/**
 * Packet-queue (jitter buffer) rules, the same as the desktop player's audio::JitterQueue. Called for each arriving 5 ms packet with the number
 * already queued; says whether to keep it, and pauses output while the queue refills.
 */
final class JitterQueue {
    /** Window after the queue first goes over the maximum. */
    static final long HIGH_WATCH_MS = 1000;

    private enum State { NORMAL, LOW, BUFFERING, HIGH, DROPPING }

    private State state = State.NORMAL;
    private long lowSince;
    private long highSince;
    private boolean wentHighAgain;

    volatile boolean paused;
    volatile long discarded;

    /** Queue limits in packets: min = min ms worth, max = at least one. */
    static int minPackets(int minMs) {
        return minMs * Protocol.SAMPLE_RATE / 1000 / Protocol.PACKET_FRAMES;
    }

    static int maxPackets(int maxMs) {
        return Math.max(1, maxMs * Protocol.SAMPLE_RATE / 1000 / Protocol.PACKET_FRAMES);
    }

    void reset() {
        state = State.NORMAL;
        paused = false;
    }

    /** Returns true to keep the packet. The low-queue grace is the minimum in ms (ZF0 passes Gk.a). */
    boolean admit(int queued, int minMs, int maxMs) {
        int min = minPackets(minMs);
        int max = maxPackets(maxMs);
        long now = SystemClock.elapsedRealtime();
        switch (state) {
            case NORMAL:
                if (queued == 0) {
                    if (min > 0) {
                        state = State.BUFFERING;
                        paused = true;
                    }
                } else if (queued < min) {
                    lowSince = now;
                    state = State.LOW;
                } else if (queued > max) {
                    highSince = now;
                    wentHighAgain = false;
                    state = State.HIGH;
                }
                return true;
            case LOW:
                if (queued < min) {
                    if (now - lowSince >= minMs) {
                        state = State.BUFFERING;
                        paused = true;
                    }
                } else {
                    state = State.NORMAL;
                }
                return true;
            case BUFFERING:
                if (queued >= min) {
                    state = State.NORMAL;
                    paused = false;
                }
                return true;
            case HIGH:
                if (now - highSince < HIGH_WATCH_MS) {
                    if (queued > max) wentHighAgain = true;
                    return true;
                }
                if (wentHighAgain) {
                    state = State.DROPPING;
                    discarded++;
                    return false;
                }
                state = State.NORMAL;
                return true;
            case DROPPING:
            default:
                if (queued > min) {
                    discarded++;
                    return false;
                }
                state = State.NORMAL;
                return true;
        }
    }
}

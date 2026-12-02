package com.phonespeaketh.player;

import android.Manifest;
import android.app.Activity;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.List;

import static com.phonespeaketh.player.Glass.*;

/** The phone player: one scrolling page in the dark glass style, like the desktop Player page. */
public final class MainActivity extends Activity {
    private static final long REFRESH_MS = 500;

    private PlayerEngine engine;
    private Discovery discovery;
    private SharedPreferences prefs;
    private final Handler handler = new Handler(Looper.getMainLooper());

    private LinearLayout connBox, serversBox, bitrateRow;
    private RoundButton power;
    private EditText address, name;
    private Row addressError, compression;
    private PlayerEngine.State lastState = PlayerEngine.State.IDLE;
    private boolean askedNotifications;

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            boolean e = engine.takeChanged();
            if (e) renderConnection();
            if (discovery.takeChanged() || e) renderServers();
            handler.postDelayed(this, REFRESH_MS);
        }
    };

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        prefs = getSharedPreferences("settings", MODE_PRIVATE);
        engine = PlayerService.engine();
        discovery = new Discovery(this);
        engine.name = prefs.getString("name", Build.MODEL);
        engine.minMs = prefs.getInt("min_ms", 0);
        engine.maxMs = prefs.getInt("max_ms", 100);
        engine.gain = gainFor(prefs.getInt("boost_db", 0));
        engine.codec = prefs.getBoolean("compression", true) ? Protocol.OPUS : Protocol.PCM;
        engine.bitrate = prefs.getInt("bitrate", Protocol.DEFAULT_BITRATE);

        getWindow().setStatusBarColor(Color.TRANSPARENT);
        getWindow().setNavigationBarColor(Color.TRANSPARENT);
        FrameLayout root = new FrameLayout(this);
        root.setBackground(new Background());
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setVerticalScrollBarEnabled(false);
        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        scroll.addView(col);
        root.addView(scroll);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            int top, bottom;
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets i = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.ime());
                top = i.top;
                bottom = i.bottom;
            } else {
                top = insets.getSystemWindowInsetTop();
                bottom = insets.getSystemWindowInsetBottom();
            }
            col.setPadding(0, top, 0, bottom + (int) dp(this, 16));
            return insets;
        });
        setContentView(root);

        col.addView(header());
        connBox = vbox();
        col.addView(connBox);

        col.addView(label(this, "Servers"));
        serversBox = vbox();
        col.addView(serversBox);
        col.addView(addressRow());
        addressError = new Row(this, Icon.WARNING, "Address can't be resolved").color(WARN)
                .tip("This address can't be resolved by the system, is it valid?");
        addressError.setVisibility(View.GONE);
        col.addView(addressError);

        col.addView(divider(this));
        col.addView(label(this, "Audio"));
        Slider bmin = new Slider(this, Icon.BUFFER, "Buffer", 0, 300, 5, engine.minMs, "ms");
        bmin.setTooltipText("Minimum audio kept in reserve before playing. 0 = play at once (lowest delay); raise it if the sound cuts out");
        Slider bmax = new Slider(this, Icon.BUFFER, "Max buffer", 5, 1000, 5, engine.maxMs, "ms");
        bmax.setTooltipText("If more audio than this piles up for over a second, the extra is dropped to catch up");
        bmin.listener = v -> {
            engine.minMs = v;
            if (engine.maxMs < v + 5) {
                engine.maxMs = v + 5;
                bmax.set(engine.maxMs);
            }
            save();
        };
        bmax.listener = v -> {
            engine.maxMs = Math.max(v, engine.minMs + 5);
            save();
        };
        col.addView(bmin);
        col.addView(bmax);
        Slider boost = new Slider(this, Icon.BOOST, "Volume boost", 0, 15, 1, prefs.getInt("boost_db", 0), "dB");
        boost.setTooltipText("Increase the volume. Can cause clipping if too high");
        boost.listener = v -> {
            engine.gain = gainFor(v);
            prefs.edit().putInt("boost_db", v).apply();
        };
        col.addView(boost);
        compression = new Row(this, Icon.COMPRESS, "Compression").toggle(Protocol.OPUS.equals(engine.codec))
                .tip("Opus compression: far less Wi-Fi traffic. Off = lossless 16-bit audio (about 1.5 Mbps)");
        compression.onClick(v -> {
            compression.setOn(!compression.isOn());
            engine.codec = compression.isOn() ? Protocol.OPUS : Protocol.PCM;
            bitrateRow.setVisibility(compression.isOn() ? View.VISIBLE : View.GONE);
            engine.applyCodec();
            save();
        });
        col.addView(compression);
        bitrateRow = new LinearLayout(this);
        bitrateRow.setGravity(Gravity.CENTER_VERTICAL);
        bitrateRow.setPadding((int) dp(this, 50), 0, (int) dp(this, 18), 0);
        bitrateRow.setMinimumHeight((int) dp(this, 40));
        renderBitrates();
        bitrateRow.setVisibility(compression.isOn() ? View.VISIBLE : View.GONE);
        col.addView(bitrateRow);

        col.addView(divider(this));
        col.addView(label(this, "Device"));
        col.addView(nameRow());
        col.addView(new Row(this, Icon.INFO, "Version").text(Protocol.VERSION).tip("PhoneSpeaketh — free, no account, no limits"));
        col.addView(new Row(this, Icon.INFINITY, "Devices").text("Unlimited")
                .tip("A computer can stream to as many phones and computers as you like"));

        renderConnection();
        renderServers();
    }

    private static float gainFor(int db) {
        return (float) Math.pow(10, db / 20.0);
    }

    private void save() {
        prefs.edit().putInt("min_ms", engine.minMs).putInt("max_ms", engine.maxMs)
                .putBoolean("compression", Protocol.OPUS.equals(engine.codec)).putInt("bitrate", engine.bitrate).apply();
    }

    private LinearLayout vbox() {
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }

    private View header() {
        LinearLayout h = new LinearLayout(this);
        h.setGravity(Gravity.CENTER_VERTICAL);
        int pad = (int) dp(this, 18);
        h.setPadding(pad, (int) dp(this, 14), (int) dp(this, 12), (int) dp(this, 4));
        View mark = new View(this) {
            final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);

            @Override
            protected void onDraw(Canvas c) {
                float x = 0;
                p.setTypeface(Typeface.create("sans-serif", Typeface.BOLD));
                p.setTextSize(dp(getContext(), 20));
                p.setLetterSpacing(-0.02f);
                p.setColor(TEXT);
                Paint.FontMetrics fm = p.getFontMetrics();
                float y = getHeight() / 2f - (fm.ascent + fm.descent) / 2;
                c.drawText("PhoneSpeaketh", x, y, p);
            }
        };
        h.addView(mark, new LinearLayout.LayoutParams(0, (int) dp(this, 44), 1));
        power = new RoundButton(this, Icon.POWER);
        power.setTooltipText("Disconnect");
        power.setContentDescription("Disconnect");
        power.setOnClickListener(v -> disconnect());
        h.addView(power);
        return h;
    }

    private View addressRow() {
        LinearLayout r = new LinearLayout(this);
        r.setGravity(Gravity.CENTER_VERTICAL);
        int pad = (int) dp(this, 18);
        r.setPadding(pad, 0, pad, 0);
        r.setMinimumHeight((int) dp(this, 48));
        View icon = new View(this) {
            @Override
            protected void onDraw(Canvas c) {
                Glass.icon(c, getContext(), Icon.LINK, getWidth() / 2f, getHeight() / 2f, INACTIVE);
            }
        };
        r.addView(icon, new LinearLayout.LayoutParams((int) dp(this, 18), (int) dp(this, 24)));
        address = field("192.168.x.x");
        address.setText(prefs.getString("address", ""));
        address.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        address.setImeOptions(EditorInfo.IME_ACTION_GO);
        address.setTooltipText("IP address or hostname of the computer");
        address.setOnEditorActionListener((v, a, e) -> {
            connectTyped();
            return true;
        });
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1);
        lp.leftMargin = (int) dp(this, 14);
        lp.rightMargin = (int) dp(this, 12);
        r.addView(address, lp);
        TextView go = chip(this, "Connect", false);
        go.setTooltipText("Connect by address");
        go.setOnClickListener(v -> connectTyped());
        r.addView(go);
        return r;
    }

    private EditText field(String hint) {
        EditText e = new EditText(this);
        e.setSingleLine(true);
        e.setHint(hint);
        e.setHintTextColor(FAINT);
        e.setTextColor(TEXT);
        e.setTextSize(14);
        e.setBackground(new android.graphics.drawable.Drawable() {
            final Paint p = new Paint();

            @Override
            public void draw(Canvas c) {
                p.setColor(e.hasFocus() ? white(0.4f) : white(0.15f));
                android.graphics.Rect b = getBounds();
                c.drawRect(b.left, b.bottom - Math.max(1, dp(MainActivity.this, 1)), b.right, b.bottom, p);
            }

            @Override public void setAlpha(int a) {}
            @Override public void setColorFilter(android.graphics.ColorFilter f) {}
            @Override public int getOpacity() { return android.graphics.PixelFormat.TRANSLUCENT; }
        });
        e.setPadding(0, (int) dp(this, 8), 0, (int) dp(this, 8));
        e.setOnFocusChangeListener((v, f) -> v.getBackground().invalidateSelf());
        return e;
    }

    private View nameRow() {
        LinearLayout r = new LinearLayout(this);
        r.setGravity(Gravity.CENTER_VERTICAL);
        int pad = (int) dp(this, 18);
        r.setPadding(0, 0, pad, 0);
        Row label = new Row(this, Icon.USER, "Name");
        r.addView(label, new LinearLayout.LayoutParams(0, (int) dp(this, 48), 1));
        name = field("");
        name.setText(engine.name);
        name.setGravity(Gravity.END);
        name.setTooltipText("The name displayed to the computer you connect to");
        name.setImeOptions(EditorInfo.IME_ACTION_DONE);
        name.setOnFocusChangeListener((v, f) -> {
            v.getBackground().invalidateSelf();
            if (!f) saveName();
        });
        name.setOnEditorActionListener((v, a, e) -> {
            saveName();
            v.clearFocus();
            return false;
        });
        r.addView(name, new LinearLayout.LayoutParams((int) dp(this, 180), ViewGroup.LayoutParams.WRAP_CONTENT));
        return r;
    }

    private void saveName() {
        String n = name.getText().toString().trim();
        if (n.isEmpty()) n = Build.MODEL;
        name.setText(n);
        engine.name = n;
        prefs.edit().putString("name", n).apply();
    }

    private void renderBitrates() {
        bitrateRow.removeAllViews();
        TextView t = new TextView(this);
        t.setText("Bitrate");
        t.setTextSize(12);
        t.setTextColor(DIM);
        bitrateRow.addView(t, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        for (int b : Protocol.BITRATES) {
            TextView c = chip(this, String.valueOf(b / 1000), engine.bitrate == b);
            c.setTooltipText((b / 1000) + " kbps");
            c.setTextSize(12);
            c.setOnClickListener(v -> {
                engine.bitrate = b;
                engine.applyCodec();
                save();
                renderBitrates();
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                    (int) dp(this, 26));
            lp.leftMargin = (int) dp(this, 5);
            bitrateRow.addView(c, lp);
        }
    }

    // -----------------------------------------------------------------------------------------

    private void connect(String addr) {
        if (Build.VERSION.SDK_INT >= 33 && !askedNotifications
                && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            askedNotifications = true;
            requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, 1);
        }
        engine.connect(addr);
        PlayerService.start(this);
        renderConnection();
    }

    private void disconnect() {
        engine.disconnect();
        PlayerService.stop(this);
        renderConnection();
        renderServers();
    }

    private void connectTyped() {
        String a = address.getText().toString().trim();
        if (a.isEmpty()) {
            addressError.setVisibility(View.VISIBLE);
            return;
        }
        // Resolving can touch the network: check it off the main thread.
        new Thread(() -> {
            boolean ok = PlayerEngine.resolve(a) != null;
            runOnUiThread(() -> {
                addressError.setVisibility(ok ? View.GONE : View.VISIBLE);
                if (ok) {
                    prefs.edit().putString("address", a).apply();
                    address.clearFocus();
                    connect(a);
                }
            });
        }).start();
    }

    private void renderConnection() {
        PlayerEngine.Status s = engine.status();
        connBox.removeAllViews();
        boolean active = engine.active();
        power.active = active;
        power.setVisibility(active ? View.VISIBLE : View.INVISIBLE);
        power.invalidate();
        if (lastState != PlayerEngine.State.IDLE && !active) PlayerService.stop(this);
        lastState = s.state;
        if (!active) return;
        connBox.addView(label(this, "Connection"));
        int color;
        String text;
        switch (s.state) {
            case STREAMING: color = OK; text = "Streaming"; break;
            case RETRYING: color = WARN; text = "Reconnecting…"; break;
            default: color = WARN; text = "Connecting…"; break;
        }
        String who = s.serverName.isEmpty() ? s.address : s.serverName;
        Icon icon = "android".equals(s.serverOs) || "ios".equals(s.serverOs) ? Icon.PHONE : Icon.MONITOR;
        connBox.addView(new Row(this, icon, who).active(true).dot(color, text)
                .tip(s.address + (s.error != null ? "\n" + s.error : "")));
        if (s.state == PlayerEngine.State.STREAMING) {
            connBox.addView(new Row(this, Icon.CLOCK, "Latency")
                    .text(Math.round(s.latencyAvg) + " ms · max " + Math.round(s.latencyMax) + " ms")
                    .tip("Estimated delay from the computer to your ears: network + buffer + phone audio"));
            String buf = Math.round(s.bufferMs) + " ms" + (s.discarded > 0 ? " · " + s.discarded + " dropped" : "");
            connBox.addView(new Row(this, Icon.BUFFER, "Buffer").text(buf)
                    .tip("Audio waiting to be played. Packets are dropped when it stays above the maximum"));
            connBox.addView(new Row(this, Icon.WAVE, "Network")
                    .text(String.format(java.util.Locale.US, "%.1f %% · %d kbps", s.lossPct, Math.round(s.kbps)))
                    .tip("Packet loss and incoming traffic"));
            for (String issue : s.issues) {
                connBox.addView(new Row(this, Icon.WARNING, issue).color(WARN).dot(WARN, null)
                        .tip(issue.startsWith("Missed") ? "The buffer ran empty: raise Buffer below, or move closer to the router"
                                : issue.startsWith("High latency") ? "Lower Buffer below, or move closer to the router"
                                : "Wi-Fi interference or a busy network"));
            }
        } else if (s.error != null) {
            connBox.addView(new Row(this, Icon.WARNING, s.error).color(WARN).tip(s.error));
        }
        connBox.addView(divider(this));
    }

    private void renderServers() {
        serversBox.removeAllViews();
        List<Discovery.Found> list = discovery.servers();
        PlayerEngine.Status s = engine.status();
        if (list.isEmpty()) {
            serversBox.addView(new Row(this, Icon.SERVER, "No server found").color(DIM)
                    .tip("Computers running PhoneSpeaketh on this Wi-Fi appear here. Or type an address below."));
        }
        for (Discovery.Found f : list) {
            String host = f.address.substring(0, f.address.lastIndexOf(':'));
            boolean current = engine.active() && f.address.equals(s.address);
            Icon icon = "android".equals(f.os) || "ios".equals(f.os) ? Icon.PHONE : Icon.MONITOR;
            serversBox.addView(new Row(this, icon, f.name).active(current).text(host)
                    .tip("Connect and play its sound here")
                    .onClick(v -> connect(f.address)));
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        discovery.start();
        handler.post(tick);
    }

    @Override
    protected void onPause() {
        super.onPause();
        // Nothing to draw while hidden: stop refreshing and stop listening for servers.
        handler.removeCallbacks(tick);
        discovery.stop();
    }
}

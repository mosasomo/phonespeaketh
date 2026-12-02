package com.phonespeaketh.player;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;

/**
 * Keeps playing while the screen is off: a foreground service with a notification, a partial
 * wake lock and a low-latency Wi-Fi lock (Wi-Fi power saving adds delay and dropouts).
 */
public final class PlayerService extends Service {
    static final String ACTION_STOP = "com.phonespeaketh.player.STOP";
    private static final String CHANNEL = "playback";
    private static PlayerEngine engine;

    private PowerManager.WakeLock wake;
    private WifiManager.WifiLock wifi;

    static synchronized PlayerEngine engine() {
        if (engine == null) engine = new PlayerEngine();
        return engine;
    }

    static void start(Context c) {
        c.startForegroundService(new Intent(c, PlayerService.class));
    }

    static void stop(Context c) {
        c.stopService(new Intent(c, PlayerService.class));
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            engine().disconnect();
            stopSelf();
            return START_NOT_STICKY;
        }
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW));
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class),
                PendingIntent.FLAG_IMMUTABLE);
        PendingIntent stop = PendingIntent.getService(this, 1,
                new Intent(this, PlayerService.class).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE);
        String who = engine().status().serverName;
        Notification n = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_stat)
                .setContentTitle("PhoneSpeaketh")
                .setContentText(who == null || who.isEmpty() ? "Playing" : "Playing " + who)
                .setContentIntent(open)
                .addAction(new Notification.Action.Builder(null, "Disconnect", stop).build())
                .setOngoing(true)
                .build();
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        } else {
            startForeground(1, n);
        }
        if (wake == null) {
            PowerManager pm = getSystemService(PowerManager.class);
            wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "phonespeaketh:playback");
            wake.acquire();
            WifiManager wm = (WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
            int mode = Build.VERSION.SDK_INT >= 29 ? WifiManager.WIFI_MODE_FULL_LOW_LATENCY
                    : WifiManager.WIFI_MODE_FULL_HIGH_PERF;
            wifi = wm.createWifiLock(mode, "phonespeaketh:playback");
            wifi.acquire();
        }
        return START_NOT_STICKY;
    }

    @Override
    public void onDestroy() {
        if (wake != null && wake.isHeld()) wake.release();
        if (wifi != null && wifi.isHeld()) wifi.release();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}

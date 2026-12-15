package app.hereon.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

/**
 * 背景前景服務：確保手機 App 在休眠或切換畫面時維持 Wi-Fi 低延遲保活、區網探索 Multicast，
 * 並在 Wi-Fi / 行動網路切換時自動喚醒好友重連，避免容易離線或同 Wi-Fi 看不到對方。
 */
class HereonNodeService : Service() {

    companion object {
        const val CHANNEL_ID = "hereon_node_channel"
        const val CHANNEL_ALERTS_ID = "hereon_alerts_channel"
        const val NOTIF_ID = 1001
        const val STATE_STARTING = -1
        const val STATE_FAILED = -2

        @Volatile
        var boundPort: Int = STATE_STARTING
            private set

        /** 若手機網路環境未啟動時可重置狀態供重試。 */
        fun resetFailedState() {
            if (boundPort == STATE_FAILED) {
                boundPort = STATE_STARTING
            }
        }
    }

    private var multicastLock: WifiManager.MulticastLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private var connectivityManager: ConnectivityManager? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private val started = AtomicBoolean(false)
    private val watcherRunning = AtomicBoolean(false)
    private val alertNotifSeq = AtomicInteger(2000)

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
        val initialNotification = buildNotification(getString(R.string.notif_starting))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIF_ID,
                initialNotification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
            )
        } else {
            startForeground(NOTIF_ID, initialNotification)
        }

        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        try {
            multicastLock = wifi?.createMulticastLock("HereonLanDiscovery")?.apply {
                setReferenceCounted(false)
                acquire()
            }
        } catch (_: Throwable) {
            multicastLock = null
        }

        try {
            val lockMode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                WifiManager.WIFI_MODE_FULL_LOW_LATENCY
            } else {
                @Suppress("DEPRECATION")
                WifiManager.WIFI_MODE_FULL_HIGH_PERF
            }
            wifiLock = wifi?.createWifiLock(lockMode, "HereonWifiKeepAlive")?.apply {
                setReferenceCounted(false)
                acquire()
            }
        } catch (_: Throwable) {
            wifiLock = null
        }

        registerNetworkWatcher()
        bootNodeInBackground()
    }

    private fun registerNetworkWatcher() {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        connectivityManager = cm
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                if (boundPort > 0) {
                    Thread({
                        try {
                            HereonNative.notifyNetworkChanged()
                        } catch (_: Throwable) {
                        }
                    }, "hereon-net-reconnect").start()
                }
            }
        }
        networkCallback = cb
        try {
            cm.registerDefaultNetworkCallback(cb)
        } catch (_: Throwable) {
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (boundPort == STATE_FAILED) {
            started.set(false)
            boundPort = STATE_STARTING
            bootNodeInBackground()
        }
        return START_STICKY
    }

    private fun bootNodeInBackground() {
        if (!started.compareAndSet(false, true)) return
        val dataDir = File(filesDir, "hereon_data").apply { mkdirs() }
        Thread({
            val port = try {
                HereonNative.startNode(dataDir.absolutePath, false)
            } catch (_: Throwable) {
                -1
            }
            boundPort = if (port > 0) port else STATE_FAILED

            val manager = getSystemService(NotificationManager::class.java)
            manager?.notify(
                NOTIF_ID,
                buildNotification(
                    if (port > 0) {
                        getString(R.string.notif_connected)
                    } else {
                        getString(R.string.notif_start_failed)
                    }
                )
            )
            if (port > 0) {
                startEventWatcher(port)
            }
        }, "hereon-node-boot").start()
    }

    /** 訂閱本機節點即時事件，當 App 位於背景時發出 Android 原生推播通知。 */
    private fun startEventWatcher(port: Int) {
        if (!watcherRunning.compareAndSet(false, true)) return
        Thread({
            while (watcherRunning.get()) {
                var conn: HttpURLConnection? = null
                try {
                    val url = URL("http://127.0.0.1:$port/api/events")
                    conn = (url.openConnection() as HttpURLConnection).apply {
                        connectTimeout = 5000
                        readTimeout = 0
                        setRequestProperty("Accept", "text/event-stream")
                    }
                    if (conn.responseCode == 200) {
                        BufferedReader(InputStreamReader(conn.inputStream)).use { reader ->
                            while (watcherRunning.get()) {
                                val line = reader.readLine() ?: break
                                if (!line.startsWith("data:")) continue
                                val raw = line.removePrefix("data:").trim()
                                if (raw.isEmpty()) continue
                                val obj = try {
                                    JSONObject(raw)
                                } catch (_: Throwable) {
                                    continue
                                }
                                if (obj.optString("event") == "notification" && !MainActivity.isForeground) {
                                    val title = obj.optString("title").ifBlank { getString(R.string.notif_new_activity_title) }
                                    val body = obj.optString("body")
                                    val route = obj.optString("route").ifBlank { "/" }
                                    postAlertNotification(title, body, route)
                                }
                            }
                        }
                    }
                } catch (_: Throwable) {
                } finally {
                    try {
                        conn?.disconnect()
                    } catch (_: Throwable) {
                    }
                }
                if (watcherRunning.get()) {
                    try {
                        Thread.sleep(3000)
                    } catch (_: InterruptedException) {
                        break
                    }
                }
            }
        }, "hereon-sse-alerts").start()
    }

    private fun postAlertNotification(title: String, body: String, route: String) {
        val manager = getSystemService(NotificationManager::class.java) ?: return
        val id = alertNotifSeq.incrementAndGet()
        val intent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra(MainActivity.EXTRA_ROUTE, route)
        }
        val pi = PendingIntent.getActivity(
            this,
            id,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val notif = NotificationCompat.Builder(this, CHANNEL_ALERTS_ID)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setSmallIcon(R.drawable.ic_notification)
            .setAutoCancel(true)
            .setContentIntent(pi)
            .build()
        try {
            manager.notify(id, notif)
        } catch (_: Throwable) {
        }
    }

    override fun onDestroy() {
        watcherRunning.set(false)
        networkCallback?.let { cb ->
            try {
                connectivityManager?.unregisterNetworkCallback(cb)
            } catch (_: Throwable) {
            }
        }
        networkCallback = null
        try {
            HereonNative.stopNode()
        } catch (_: Throwable) {
        }
        boundPort = STATE_STARTING
        started.set(false)
        try {
            multicastLock?.let {
                if (it.isHeld) it.release()
            }
        } catch (_: Throwable) {
        }
        try {
            wifiLock?.let {
                if (it.isHeld) it.release()
            }
        } catch (_: Throwable) {
        }
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    /** Android 15+ 規範：當 dataSync 前景服務達系統執行時間上限時優雅停止，避免拋出 RemoteServiceException。 */
    override fun onTimeout(startId: Int, fgsType: Int) {
        watcherRunning.set(false)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            stopForeground(STOP_FOREGROUND_REMOVE)
        } else {
            @Suppress("DEPRECATION")
            stopForeground(true)
        }
        stopSelf(startId)
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val manager = getSystemService(NotificationManager::class.java) ?: return
            val keepAlive = NotificationChannel(
                CHANNEL_ID,
                getString(R.string.notif_channel_keepalive),
                NotificationManager.IMPORTANCE_LOW
            )
            val alerts = NotificationChannel(
                CHANNEL_ALERTS_ID,
                getString(R.string.notif_channel_alerts),
                NotificationManager.IMPORTANCE_DEFAULT
            )
            manager.createNotificationChannel(keepAlive)
            manager.createNotificationChannel(alerts)
        }
    }

    private fun buildNotification(text: String): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setContentTitle(getString(R.string.notif_title))
            .setContentText(text)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentIntent(openIntent)
            .setOngoing(true)
            .build()
    }
}

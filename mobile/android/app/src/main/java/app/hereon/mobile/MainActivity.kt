package app.hereon.mobile

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.updatePadding
import org.json.JSONObject
import java.nio.charset.StandardCharsets
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Hereon Android 獨立 App 主畫面：
 * 1. 先呈現暖色原生啟動畫面，同時在背景啟動本機 P2P 節點與 SQLite。
 * 2. 就緒後以 WebView 載入 http://127.0.0.1:<port>/ 並保留系統邊距與軟鍵盤推升。
 * 3. 提供原生分享（HereonAndroid.shareText）與系統存檔對話框（HereonAndroid.saveFileBase64）。
 */
class MainActivity : AppCompatActivity() {

    companion object {
        @Volatile
        var isForeground: Boolean = false
        const val EXTRA_ROUTE = "extra_route"
    }

    private lateinit var rootContainer: FrameLayout
    private lateinit var webView: WebView
    private lateinit var fullscreenContainer: FrameLayout
    private lateinit var splashContainer: LinearLayout
    private lateinit var splashStatus: TextView
    private lateinit var splashSpinner: ProgressBar
    private lateinit var retryButton: Button

    private var customView: View? = null
    private var customViewCallback: WebChromeClient.CustomViewCallback? = null
    private var fileUploadCallback: ValueCallback<Array<Uri>>? = null
    private var pendingWebPermissionRequest: PermissionRequest? = null
    private var pendingSaveBytes: ByteArray? = null

    private val mainHandler = Handler(Looper.getMainLooper())
    private var nodeLoaded = false
    private var loadedPort = -1
    private var pendingRoutePath = "/"

    private val fileChooserLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val uris = extractChosenUris(result.resultCode, result.data)
        fileUploadCallback?.onReceiveValue(uris)
        fileUploadCallback = null
    }

    /** 完整展開 Android 單選與多選 (`clipData`) 的檔案 URI，避免 `parseResult` 漏抓相片或影片。 */
    private fun extractChosenUris(resultCode: Int, data: Intent?): Array<Uri>? {
        if (resultCode != Activity.RESULT_OK || data == null) return null
        val collected = mutableListOf<Uri>()
        val clip = data.clipData
        if (clip != null) {
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i)?.uri?.let { collected.add(it) }
            }
        }
        data.data?.let { single ->
            if (!collected.contains(single)) {
                collected.add(single)
            }
        }
        if (collected.isNotEmpty()) {
            return collected.toTypedArray()
        }
        return WebChromeClient.FileChooserParams.parseResult(resultCode, data)
    }

    private val saveBackupLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/octet-stream")
    ) { uri ->
        val bytes = pendingSaveBytes
        pendingSaveBytes = null
        if (uri == null || bytes == null) return@registerForActivityResult
        try {
            contentResolver.openOutputStream(uri)?.use { out ->
                out.write(bytes)
                out.flush()
            }
            Toast.makeText(this, getString(R.string.backup_saved_success), Toast.LENGTH_SHORT).show()
        } catch (err: Exception) {
            Toast.makeText(
                this,
                getString(R.string.save_failed_fmt, err.localizedMessage ?: getString(R.string.unknown_error)),
                Toast.LENGTH_LONG
            ).show()
        }
    }

    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { _ ->
        pendingWebPermissionRequest?.let { req ->
            val hasCam = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.CAMERA
            ) == PackageManager.PERMISSION_GRANTED
            if (hasCam) {
                req.grant(req.resources)
            } else {
                req.deny()
            }
            pendingWebPermissionRequest = null
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        pendingRoutePath = extractRouteFromIntent(intent)
        // Android 15/16 Edge-to-Edge 下確保暖米色畫面的系統狀態列／導覽列圖示維持深色高對比
        WindowInsetsControllerCompat(window, window.decorView).apply {
            isAppearanceLightStatusBars = true
            isAppearanceLightNavigationBars = true
        }
        buildLayout()
        requestStartupPermissions()
        startNodeService()
        configureWebView()

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (customView != null) {
                    exitFullscreen()
                } else if (webView.canGoBack()) {
                    webView.goBack()
                } else {
                    finish()
                }
            }
        })

        waitForNodeAndLoad()
    }

    override fun onResume() {
        super.onResume()
        isForeground = true
        // 切回前景時立刻通知底層節點重連好友與發送區網探索
        if (nodeLoaded && HereonNodeService.boundPort > 0) {
            Thread {
                try {
                    HereonNative.notifyNetworkChanged()
                } catch (_: Throwable) {
                }
            }.start()
        }
    }

    override fun onPause() {
        isForeground = false
        super.onPause()
    }

    override fun onDestroy() {
        exitFullscreen()
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val route = extractRouteFromIntent(intent)
        if (route != "/") {
            pendingRoutePath = route
            if (nodeLoaded && loadedPort > 0) {
                webView.loadUrl("http://127.0.0.1:$loadedPort$route")
            }
        }
    }

    private fun extractRouteFromIntent(intent: Intent?): String {
        val extra = intent?.getStringExtra(EXTRA_ROUTE)?.trim().orEmpty()
        if (extra.startsWith("/")) {
            return extra
        }
        val uri = intent?.data ?: return "/"
        if (uri.scheme == "https" && uri.host == "jrh2025.github.io" && uri.path?.startsWith("/hereOn/invite.html") == true) {
            val fragmentUri = uri.encodedFragment?.takeIf { it.isNotBlank() }?.let {
                Uri.parse("https://local/?$it")
            }
            val ticket = uri.getQueryParameter("ticket")
                ?: fragmentUri?.getQueryParameter("ticket")
                ?: ""
            val name = uri.getQueryParameter("name")
                ?: fragmentUri?.getQueryParameter("name")
                ?: ""
            return if (ticket.isNotBlank()) {
                "/?add_ticket=${Uri.encode(ticket)}&add_name=${Uri.encode(name)}"
            } else {
                "/?tab=peers"
            }
        }
        if (uri.scheme != "hereon") return "/"
        return when (uri.host) {
            "add" -> {
                val ticket = uri.getQueryParameter("ticket").orEmpty()
                val name = uri.getQueryParameter("name").orEmpty()
                if (ticket.isNotBlank()) {
                    "/?add_ticket=${Uri.encode(ticket)}&add_name=${Uri.encode(name)}"
                } else {
                    "/?tab=peers"
                }
            }
            "open" -> {
                val tab = uri.getQueryParameter("tab").orEmpty().ifBlank { "feed" }
                val peer = uri.getQueryParameter("peer").orEmpty()
                if (peer.isNotBlank()) {
                    "/?tab=${Uri.encode(tab)}&peer=${Uri.encode(peer)}"
                } else {
                    "/?tab=${Uri.encode(tab)}"
                }
            }
            else -> "/"
        }
    }

    private fun buildLayout() {
        val bgColor = Color.parseColor("#FAF8F4")
        val accentColor = Color.parseColor("#D96B27")
        val textColor = Color.parseColor("#1E1C1A")
        val mutedColor = Color.parseColor("#6E655E")

        rootContainer = FrameLayout(this).apply {
            setBackgroundColor(bgColor)
        }

        webView = WebView(this).apply {
            visibility = View.INVISIBLE
            setBackgroundColor(bgColor)
        }
        rootContainer.addView(
            webView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )

        // 全螢幕影片播放專屬容器（位於 WebView 之上、啟動畫面之下）
        fullscreenContainer = FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
            visibility = View.GONE
        }
        rootContainer.addView(
            fullscreenContainer,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )

        // 原生暖色啟動過場畫面（節點未就緒前顯示）
        splashContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(bgColor)
            val padPx = dp(28)
            setPadding(padPx, padPx, padPx, padPx)
        }

        val titleView = TextView(this).apply {
            text = getString(R.string.app_name)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 32f)
            setTypeface(null, Typeface.BOLD)
            setTextColor(accentColor)
            gravity = Gravity.CENTER
        }
        val subtitleView = TextView(this).apply {
            text = getString(R.string.splash_subtitle)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setTextColor(mutedColor)
            gravity = Gravity.CENTER
            setPadding(0, dp(6), 0, dp(24))
        }
        splashSpinner = ProgressBar(this)
        splashStatus = TextView(this).apply {
            text = getString(R.string.splash_opening)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            setTextColor(textColor)
            gravity = Gravity.CENTER
            setPadding(0, dp(16), 0, dp(16))
        }
        retryButton = Button(this).apply {
            text = getString(R.string.splash_reopen)
            visibility = View.GONE
            setOnClickListener {
                HereonNodeService.resetFailedState()
                visibility = View.GONE
                splashSpinner.visibility = View.VISIBLE
                splashStatus.text = getString(R.string.splash_reopening)
                startNodeService()
                waitForNodeAndLoad()
            }
        }

        splashContainer.addView(titleView)
        splashContainer.addView(subtitleView)
        splashContainer.addView(splashSpinner)
        splashContainer.addView(splashStatus)
        splashContainer.addView(retryButton)

        rootContainer.addView(
            splashContainer,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )

        setContentView(rootContainer)

        // 確保內容避開狀態列、手勢導覽列與軟鍵盤（IME）
        ViewCompat.setOnApplyWindowInsetsListener(rootContainer) { view, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime()
            )
            view.updatePadding(
                left = bars.left,
                top = bars.top,
                right = bars.right,
                bottom = bars.bottom
            )
            insets
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun configureWebView() {
        val isDebuggable = (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        WebView.setWebContentsDebuggingEnabled(isDebuggable)

        webView.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = true
            allowContentAccess = true
            mediaPlaybackRequiresUserGesture = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        }

        webView.addJavascriptInterface(AndroidJsBridge(), "HereonAndroid")

        webView.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(
                view: WebView?,
                request: WebResourceRequest?
            ): Boolean {
                val uri = request?.url ?: return false
                // 僅本機節點網址留於 App 內開啟，外部貼文超連結交由系統瀏覽器開啟
                if (uri.host == "127.0.0.1" || uri.host == "localhost") {
                    return false
                }
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, uri))
                } catch (_: ActivityNotFoundException) {
                    Toast.makeText(this@MainActivity, getString(R.string.no_browser_installed), Toast.LENGTH_SHORT).show()
                }
                return true
            }

            override fun onPageFinished(view: WebView?, url: String?) {
                super.onPageFinished(view, url)
                if (nodeLoaded && splashContainer.visibility == View.VISIBLE) {
                    webView.visibility = View.VISIBLE
                    splashContainer.visibility = View.GONE
                }
            }
        }

        webView.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(
                webView: WebView?,
                filePathCallback: ValueCallback<Array<Uri>>?,
                fileChooserParams: FileChooserParams?
            ): Boolean {
                fileUploadCallback?.onReceiveValue(null)
                fileUploadCallback = filePathCallback
                val acceptTypes = fileChooserParams?.acceptTypes
                    ?.map { it.trim() }
                    ?.filter { it.isNotEmpty() }
                    .orEmpty()
                val primaryType = if (acceptTypes.size == 1) acceptTypes.first() else "*/*"
                val intent = Intent(Intent.ACTION_GET_CONTENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = primaryType
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    if (acceptTypes.size > 1) {
                        putExtra(Intent.EXTRA_MIME_TYPES, acceptTypes.toTypedArray())
                    }
                    if (fileChooserParams?.mode == FileChooserParams.MODE_OPEN_MULTIPLE) {
                        putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                    }
                }
                return try {
                    fileChooserLauncher.launch(Intent.createChooser(intent, getString(R.string.choose_media_title)))
                    true
                } catch (_: ActivityNotFoundException) {
                    fileUploadCallback?.onReceiveValue(null)
                    fileUploadCallback = null
                    false
                }
            }

            override fun onShowCustomView(view: View?, callback: CustomViewCallback?) {
                if (view == null) return
                if (customView != null) {
                    callback?.onCustomViewHidden()
                    return
                }
                customView = view
                customViewCallback = callback
                fullscreenContainer.removeAllViews()
                fullscreenContainer.addView(
                    view,
                    FrameLayout.LayoutParams(
                        FrameLayout.LayoutParams.MATCH_PARENT,
                        FrameLayout.LayoutParams.MATCH_PARENT
                    )
                )
                fullscreenContainer.visibility = View.VISIBLE
                webView.visibility = View.GONE
                val controller = WindowInsetsControllerCompat(window, window.decorView)
                controller.systemBarsBehavior =
                    WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                controller.hide(WindowInsetsCompat.Type.systemBars())
                requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_FULL_SENSOR
            }

            override fun onHideCustomView() {
                exitFullscreen()
            }

            override fun onPermissionRequest(request: PermissionRequest?) {
                if (request == null) return
                val needsCam = request.resources.contains(PermissionRequest.RESOURCE_VIDEO_CAPTURE)
                if (!needsCam || ContextCompat.checkSelfPermission(
                        this@MainActivity,
                        Manifest.permission.CAMERA
                    ) == PackageManager.PERMISSION_GRANTED
                ) {
                    request.grant(request.resources)
                } else {
                    pendingWebPermissionRequest?.deny()
                    pendingWebPermissionRequest = request
                    permissionLauncher.launch(arrayOf(Manifest.permission.CAMERA))
                }
            }
        }
    }

    /** 提供前端 PWA 呼叫 Android 原生分享、檔案儲存與 Keystore／生物辨識快速登入之橋接介面。 */
    inner class AndroidJsBridge {
        @JavascriptInterface
        fun isAndroidApp(): Boolean = true

        @JavascriptInterface
        fun getBiometricStatus(): String = getBiometricStatusInternal()

        @JavascriptInterface
        fun isBiometricAvailable(): Boolean = canUseBiometricAuth()

        @JavascriptInterface
        fun hasSavedPassword(): Boolean = !readEncryptedPassword().isNullOrEmpty()

        @JavascriptInterface
        fun isAutoLoginEnabled(): Boolean =
            authPrefs().getBoolean("auto_login", false) && hasSavedPassword()

        @JavascriptInterface
        fun isBiometricLoginEnabled(): Boolean =
            authPrefs().getBoolean("biometric_enabled", false) && hasSavedPassword() && canUseBiometricAuth()

        @JavascriptInterface
        fun saveCredentials(password: String, autoLogin: Boolean, biometricEnabled: Boolean): Boolean {
            if (password.isEmpty()) return false
            val saved = writeEncryptedPassword(password)
            if (!saved) return false
            authPrefs().edit()
                .putBoolean("auto_login", autoLogin)
                .putBoolean("biometric_enabled", biometricEnabled)
                .apply()
            return true
        }

        @JavascriptInterface
        fun setAuthPreferences(autoLogin: Boolean, biometricEnabled: Boolean): Boolean {
            if (!hasSavedPassword()) {
                authPrefs().edit()
                    .putBoolean("auto_login", false)
                    .putBoolean("biometric_enabled", false)
                    .apply()
                return false
            }
            authPrefs().edit()
                .putBoolean("auto_login", autoLogin)
                .putBoolean("biometric_enabled", biometricEnabled)
                .apply()
            return true
        }

        @JavascriptInterface
        fun clearSavedCredentials() {
            authPrefs().edit().clear().apply()
        }

        @JavascriptInterface
        fun getAutoLoginPassword(): String {
            if (!isAutoLoginEnabled()) return ""
            // 若已啟用指紋／人臉辨識，必須先完成生物辨識才可解密取得密碼
            if (isBiometricLoginEnabled()) return ""
            return readEncryptedPassword().orEmpty()
        }

        @JavascriptInterface
        fun authenticateBiometric(requestId: String, title: String, subtitle: String) {
            runOnUiThread {
                val saved = readEncryptedPassword()
                if (saved.isNullOrEmpty()) {
                    dispatchBiometricCallback(requestId, false, "", getString(R.string.biometric_not_configured_remember))
                    return@runOnUiThread
                }
                if (!canUseBiometricAuth()) {
                    dispatchBiometricCallback(requestId, false, "", getString(R.string.biometric_hardware_unavailable))
                    return@runOnUiThread
                }
                val executor = ContextCompat.getMainExecutor(this@MainActivity)
                val prompt = BiometricPrompt(
                    this@MainActivity,
                    executor,
                    object : BiometricPrompt.AuthenticationCallback() {
                        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                            super.onAuthenticationSucceeded(result)
                            val pwd = readEncryptedPassword().orEmpty()
                            if (pwd.isNotEmpty()) {
                                dispatchBiometricCallback(requestId, true, pwd, "")
                            } else {
                                dispatchBiometricCallback(requestId, false, "", getString(R.string.biometric_read_failed_use_password))
                            }
                        }

                        override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                            super.onAuthenticationError(errorCode, errString)
                            dispatchBiometricCallback(requestId, false, "", errString.toString())
                        }

                        override fun onAuthenticationFailed() {
                            super.onAuthenticationFailed()
                            // 單次辨識未通過時由系統提示重試，不立即中止對話框
                        }
                    }
                )
                val promptInfo = BiometricPrompt.PromptInfo.Builder()
                    .setTitle(title.ifBlank { getString(R.string.biometric_prompt_title) })
                    .setSubtitle(subtitle.ifBlank { getString(R.string.biometric_prompt_subtitle) })
                    .setAllowedAuthenticators(
                        BiometricManager.Authenticators.BIOMETRIC_STRONG or
                            BiometricManager.Authenticators.BIOMETRIC_WEAK
                    )
                    .setNegativeButtonText(getString(R.string.biometric_prompt_negative))
                    .build()
                try {
                    prompt.authenticate(promptInfo)
                } catch (err: Exception) {
                    dispatchBiometricCallback(
                        requestId,
                        false,
                        "",
                        getString(R.string.biometric_start_failed_fmt, err.localizedMessage ?: getString(R.string.system_not_supported))
                    )
                }
            }
        }

        @JavascriptInterface
        fun shareText(title: String, text: String) {
            runOnUiThread {
                val sendIntent = Intent(Intent.ACTION_SEND).apply {
                    type = "text/plain"
                    putExtra(Intent.EXTRA_SUBJECT, title)
                    putExtra(Intent.EXTRA_TEXT, text)
                }
                startActivity(Intent.createChooser(sendIntent, title.ifBlank { getString(R.string.share_card_chooser_title) }))
            }
        }

        @JavascriptInterface
        fun saveFileBase64(filename: String, _mimeType: String, base64Data: String) {
            val decoded = try {
                Base64.decode(base64Data, Base64.DEFAULT)
            } catch (_: IllegalArgumentException) {
                runOnUiThread {
                    Toast.makeText(this@MainActivity, getString(R.string.invalid_file_encoding), Toast.LENGTH_SHORT).show()
                }
                return
            }
            runOnUiThread {
                pendingSaveBytes = decoded
                saveBackupLauncher.launch(filename.ifBlank { "hereon-backup.hereon-backup" })
            }
        }

        @JavascriptInterface
        fun isIgnoringBatteryOptimizations(): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return true
            val pm = getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return false
            return pm.isIgnoringBatteryOptimizations(packageName)
        }

        @SuppressLint("BatteryLife")
        @JavascriptInterface
        fun requestIgnoreBatteryOptimization(): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return true
            // Google Play 渠道禁用受限的 ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS，改開系統電池設定清單
            if (!BuildConfig.IS_PLAY_STORE) {
                try {
                    val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                        data = Uri.parse("package:$packageName")
                    }
                    startActivity(intent)
                    return true
                } catch (_: Throwable) {
                }
            }
            return try {
                startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                true
            } catch (_: Throwable) {
                try {
                    val details = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                        data = Uri.parse("package:$packageName")
                    }
                    startActivity(details)
                    true
                } catch (_: Throwable) {
                    false
                }
            }
        }
    }

    private fun authPrefs() =
        getSharedPreferences("hereon_secure_auth", Context.MODE_PRIVATE)

    private fun getBiometricStatusInternal(): String {
        return try {
            when (
                BiometricManager.from(this).canAuthenticate(
                    BiometricManager.Authenticators.BIOMETRIC_STRONG or
                        BiometricManager.Authenticators.BIOMETRIC_WEAK
                )
            ) {
                BiometricManager.BIOMETRIC_SUCCESS -> "available"
                BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED -> "none_enrolled"
                else -> "unavailable"
            }
        } catch (_: Throwable) {
            "unavailable"
        }
    }

    private fun canUseBiometricAuth(): Boolean = getBiometricStatusInternal() == "available"

    private fun getOrCreateKeystoreSecretKey(): SecretKey {
        val alias = "hereon_auth_key_v1"
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val existing = (keyStore.getEntry(alias, null) as? KeyStore.SecretKeyEntry)?.secretKey
        if (existing != null) return existing

        val keyGen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        val spec = KeyGenParameterSpec.Builder(
            alias,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        keyGen.init(spec)
        return keyGen.generateKey()
    }

    private fun getOrCreateFallbackSecretKey(): SecretKey {
        val prefs = authPrefs()
        val existing = prefs.getString("fb_k", null)
        if (!existing.isNullOrEmpty()) {
            val raw = Base64.decode(existing, Base64.NO_WRAP)
            return SecretKeySpec(raw, "AES")
        }
        val keyGen = KeyGenerator.getInstance("AES").apply { init(256) }
        val secret = keyGen.generateKey()
        prefs.edit()
            .putString("fb_k", Base64.encodeToString(secret.encoded, Base64.NO_WRAP))
            .apply()
        return secret
    }

    private fun writeEncryptedPassword(password: String): Boolean {
        val plain = password.toByteArray(StandardCharsets.UTF_8)
        try {
            val key = getOrCreateKeystoreSecretKey()
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key)
            val encrypted = cipher.doFinal(plain)
            authPrefs().edit()
                .putString("enc_mode", "ks")
                .putString("pw_iv", Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                .putString("pw_ct", Base64.encodeToString(encrypted, Base64.NO_WRAP))
                .apply()
            return true
        } catch (_: Throwable) {
            // 部分機型若 Keystore 受限，改以裝置私有儲存區金鑰保護，確保記憶密碼與生物辨識可正常保存
            return try {
                val fbKey = getOrCreateFallbackSecretKey()
                val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                cipher.init(Cipher.ENCRYPT_MODE, fbKey)
                val encrypted = cipher.doFinal(plain)
                authPrefs().edit()
                    .putString("enc_mode", "fb")
                    .putString("pw_iv", Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                    .putString("pw_ct", Base64.encodeToString(encrypted, Base64.NO_WRAP))
                    .apply()
                true
            } catch (_: Throwable) {
                false
            }
        }
    }

    private fun readEncryptedPassword(): String? {
        return try {
            val prefs = authPrefs()
            val ivB64 = prefs.getString("pw_iv", null) ?: return null
            val ctB64 = prefs.getString("pw_ct", null) ?: return null
            val mode = prefs.getString("enc_mode", "ks") ?: "ks"
            val iv = Base64.decode(ivB64, Base64.NO_WRAP)
            val ct = Base64.decode(ctB64, Base64.NO_WRAP)
            val key = if (mode == "fb") getOrCreateFallbackSecretKey() else getOrCreateKeystoreSecretKey()
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, iv))
            String(cipher.doFinal(ct), StandardCharsets.UTF_8)
        } catch (_: Throwable) {
            null
        }
    }

    private fun dispatchBiometricCallback(
        requestId: String,
        success: Boolean,
        password: String,
        errorMessage: String
    ) {
        val js = "window.__hereonBiometricResult && window.__hereonBiometricResult(" +
            "${JSONObject.quote(requestId)}, $success, ${JSONObject.quote(password)}, ${JSONObject.quote(errorMessage)});"
        webView.evaluateJavascript(js, null)
    }

    private fun exitFullscreen() {
        val current = customView ?: return
        fullscreenContainer.removeView(current)
        fullscreenContainer.visibility = View.GONE
        webView.visibility = View.VISIBLE
        customView = null
        val cb = customViewCallback
        customViewCallback = null
        cb?.onCustomViewHidden()
        WindowInsetsControllerCompat(window, window.decorView)
            .show(WindowInsetsCompat.Type.systemBars())
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }

    private fun startNodeService() {
        val intent = Intent(this, HereonNodeService::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(intent)
        } else {
            startService(intent)
        }
    }

    private fun waitForNodeAndLoad() {
        if (nodeLoaded) return
        when (val port = HereonNodeService.boundPort) {
            HereonNodeService.STATE_FAILED -> {
                splashSpinner.visibility = View.GONE
                splashStatus.text = getString(R.string.splash_error_retry)
                retryButton.visibility = View.VISIBLE
            }
            in 1..65535 -> {
                nodeLoaded = true
                loadedPort = port
                webView.loadUrl("http://127.0.0.1:$port$pendingRoutePath")
            }
            else -> {
                mainHandler.postDelayed({ waitForNodeAndLoad() }, 150)
            }
        }
    }

    private fun requestStartupPermissions() {
        val needed = mutableListOf<String>()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            needed.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        if (needed.isNotEmpty()) {
            permissionLauncher.launch(needed.toTypedArray())
        }
    }

    private fun dp(value: Int): Int =
        TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            value.toFloat(),
            resources.displayMetrics
        ).toInt()
}

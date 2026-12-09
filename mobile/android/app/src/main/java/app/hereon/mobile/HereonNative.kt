package app.hereon.mobile

/**
 * Rust 原生核心引擎（libhereon_android.so）JNI 橋接物件。
 * 讓手機完全不依賴電腦，直接在手機內部運行 SQLite、Ed25519 與 iroh P2P 節點。
 */
object HereonNative {
    init {
        System.loadLibrary("hereon_android")
    }

    /** 啟動本機嵌入式節點，回傳綁定之本機連接埠（失敗回傳 -1）。 */
    @JvmStatic
    external fun startNode(dataDir: String, directOnly: Boolean): Int

    /** 優雅關閉本機嵌入式節點與 P2P 連線。 */
    @JvmStatic
    external fun stopNode()

    /** 通知節點手機網路環境改變或回到前景，立即重連離線好友。 */
    @JvmStatic
    external fun notifyNetworkChanged()
}

# 保留 JNI 原生核心與 WebView JavascriptInterface，確保啟用 R8 壓縮混淆時正常運作
-keep class app.hereon.mobile.HereonNative {
    native <methods>;
    *;
}
-keepclassmembers class app.hereon.mobile.MainActivity$AndroidJsBridge {
    @android.webkit.JavascriptInterface <methods>;
}
-keepattributes JavascriptInterface,Signature,InnerClasses,EnclosingMethod

# 保留生物辨識與 JSON 解析相關反射類別
-keep class androidx.biometric.** { *; }
-dontwarn androidx.biometric.**
-keep class org.json.** { *; }

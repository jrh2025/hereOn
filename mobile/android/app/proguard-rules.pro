# 保留 JNI 原生核心與 WebView JavascriptInterface，避免未來啟用 R8 混淆時遭到移除
-keep class app.hereon.mobile.HereonNative {
    native <methods>;
    *;
}
-keepclassmembers class app.hereon.mobile.MainActivity$AndroidJsBridge {
    @android.webkit.JavascriptInterface <methods>;
}
-keepattributes JavascriptInterface

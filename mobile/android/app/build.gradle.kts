import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "app.hereon.mobile"
    compileSdk = 36
    buildToolsVersion = "36.0.0"

    defaultConfig {
        applicationId = "app.hereon.mobile"
        minSdk = 24
        targetSdk = 36
        versionCode = 3
        versionName = "0.3.0"

        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    buildFeatures {
        buildConfig = true
    }

    flavorDimensions += "distribution"
    productFlavors {
        create("play") {
            dimension = "distribution"
            buildConfigField("boolean", "IS_PLAY_STORE", "true")
        }
        create("direct") {
            dimension = "distribution"
            buildConfigField("boolean", "IS_PLAY_STORE", "false")
        }
    }

    // 支援 16 KB 記憶體頁對齊：停用舊版壓縮封裝，讓 .so 以未壓縮並對齊 16 KB 的方式置於 APK/AAB 內
    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }

    // 停用語言拆分以確保 App 內即時四語切換可同時存取全語系資源
    bundle {
        language {
            enableSplit = false
        }
        abi {
            enableSplit = true
        }
        density {
            enableSplit = true
        }
    }

    val keystoreProps = Properties()
    val keystorePropsFile = rootProject.file("keystore.properties")
    if (keystorePropsFile.exists()) {
        keystorePropsFile.inputStream().use { keystoreProps.load(it) }
    }

    val releaseKeystorePath = System.getenv("HEREON_KEYSTORE_PATH")?.trim()
        ?.takeIf { it.isNotEmpty() }
        ?: keystoreProps.getProperty("storeFile").orEmpty().trim()
    val releaseStorePassword = System.getenv("HEREON_KEYSTORE_PASSWORD")
        ?.takeIf { it.isNotEmpty() }
        ?: keystoreProps.getProperty("storePassword").orEmpty()
    val releaseKeyAlias = System.getenv("HEREON_KEY_ALIAS")
        ?.takeIf { it.isNotEmpty() }
        ?: keystoreProps.getProperty("keyAlias").orEmpty()
    val releaseKeyPassword = System.getenv("HEREON_KEY_PASSWORD")
        ?.takeIf { it.isNotEmpty() }
        ?: keystoreProps.getProperty("keyPassword").orEmpty()
    val hasReleaseSigning = releaseKeystorePath.isNotEmpty() &&
        file(releaseKeystorePath).exists() &&
        releaseStorePassword.isNotEmpty() &&
        releaseKeyAlias.isNotEmpty() &&
        releaseKeyPassword.isNotEmpty()

    signingConfigs {
        if (hasReleaseSigning) {
            create("release") {
                storeFile = file(releaseKeystorePath)
                storePassword = releaseStorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }

    buildTypes {
        release {
            if (hasReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            }
            isMinifyEnabled = true
            isShrinkResources = true
            ndk {
                debugSymbolLevel = "SYMBOL_TABLE"
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    sourceSets {
        getByName("main") {
            jniLibs.srcDirs("src/main/jniLibs")
        }
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.activity:activity-ktx:1.9.3")
    implementation("androidx.biometric:biometric:1.1.0")
}

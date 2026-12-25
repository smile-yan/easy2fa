plugins {
    id("com.android.application")
}

android {
    namespace = "com.easy2fa.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.easy2fa.app"
        minSdk = 24
        targetSdk = 35
        versionCode = (System.getenv("EASY2FA_VERSION_CODE") ?: "1").toInt()
        versionName = System.getenv("EASY2FA_VERSION_NAME") ?: "0.1.0"
    }

    signingConfigs {
        create("release") {
            val keystore = System.getenv("ANDROID_KEYSTORE_PATH")
            if (!keystore.isNullOrBlank()) {
                storeFile = file(keystore)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            // Without release-key secrets, sign with the debug key so the APK
            // stays sideloadable on devices (Android rejects unsigned APKs).
            signingConfig = if (!System.getenv("ANDROID_KEYSTORE_PATH").isNullOrBlank()) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
            isMinifyEnabled = false
        }
    }
}

import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The version of every Dropfold app is the one in the workspace's Cargo.toml.
val appVersion = rootDir.resolve("../../Cargo.toml").readLines()
    .first { it.startsWith("version = ") }.substringAfter('"').substringBefore('"')

// 3.1.2 becomes 3010290; its previews (alpha.1, beta.2, rc.3) become 3010211, 3010222, 3010233.
val appVersionCode = run {
    val (major, minor, patch) = appVersion.substringBefore('-').split('.').map(String::toInt)
    val preview = appVersion.substringAfter('-', "")
    val stage = when (preview.substringBefore('.')) {
        "" -> 90
        "alpha" -> 10
        "beta" -> 20
        else -> 30
    }
    major * 1_000_000 + minor * 10_000 + patch * 100 + stage + (preview.substringAfter('.', "0").toIntOrNull() ?: 0)
}

// Kept outside the repository: see docs/RELEASING.md.
val signing = Properties().apply {
    val file = File(System.getenv("DROPFOLD_SIGNING") ?: "${System.getProperty("user.home")}/.dropfold/android-signing.properties")
    if (file.exists()) file.inputStream().use(::load)
}

android {
    namespace = "com.najathi.dropfold"
    compileSdk = 37
    ndkVersion = "28.0.12674087"

    defaultConfig {
        applicationId = "com.najathi.dropfold"
        minSdk = 29
        targetSdk = 37
        versionCode = appVersionCode
        versionName = appVersion
    }
    if (signing.isNotEmpty()) {
        signingConfigs.create("release") {
            storeFile = file(signing.getProperty("storeFile"))
            storePassword = signing.getProperty("storePassword")
            keyAlias = signing.getProperty("keyAlias")
            keyPassword = signing.getProperty("keyPassword")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release")
        }
    }
    // One APK per processor for people who install by hand, and one that suits every phone.
    splits {
        abi {
            isEnable = !gradle.startParameter.taskNames.any { it.contains("bundle", ignoreCase = true) }
            reset()
            include("arm64-v8a", "armeabi-v7a", "x86_64")
            isUniversalApk = true
        }
    }
    packaging { jniLibs.useLegacyPackaging = true }
    buildFeatures { compose = true }
    // The list of libraries is encrypted for Google and useless to anyone else.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.1")
}

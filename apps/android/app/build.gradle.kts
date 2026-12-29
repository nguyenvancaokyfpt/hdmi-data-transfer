plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The release key comes from environment variables (CI). Without them the debug key is used.
val keystore: String? = System.getenv("ANDROID_KEYSTORE")?.takeIf { it.isNotEmpty() }

// The version comes from the root Cargo.toml so both apps always match
val appVersion = Regex("""(?m)^version = "(\d+)\.(\d+)\.(\d+)"""").find(providers.fileContents(layout.projectDirectory.file("../../../Cargo.toml")).asText.get())!!
    .groupValues.drop(1).map(String::toInt)

android {
    namespace = "com.hdmitodata.receiver"
    compileSdk { version = release(37) { minorApiLevel = 1 } }
    ndkVersion = "29.0.14206865"
    defaultConfig {
        applicationId = "com.hdmitodata.receiver"
        minSdk = 29
        targetSdk = 36
        versionCode = appVersion[0] * 10000 + appVersion[1] * 100 + appVersion[2]
        versionName = appVersion.joinToString(".")
        ndk { abiFilters += "arm64-v8a" }
    }
    buildFeatures { compose = true }
    signingConfigs {
        if (keystore != null) create("release") {
            storeFile = file(keystore)
            storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("ANDROID_KEY_ALIAS")
            keyPassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName(if (keystore != null) "release" else "debug")
        }
    }
}

// Build the Rust core (needs cargo-ndk) before packaging
val cargoNdk = tasks.register<Exec>("cargoNdk") {
    workingDir = file("../../..")
    environment("ANDROID_NDK_HOME", androidComponents.sdkComponents.ndkDirectory.get().asFile.path)
    commandLine("cargo", "ndk", "-t", "arm64-v8a", "-P", "29", "-o", file("src/main/jniLibs").path, "build", "--release", "-p", "hdmi-data-receiver")
}
tasks.named("preBuild") { dependsOn(cargoNdk) }

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
}

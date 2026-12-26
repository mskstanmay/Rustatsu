import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

// The version stands in the Cargo.toml of the workspace and nowhere else.
val appVersion = providers.fileContents(rootProject.layout.projectDirectory.file("../../../../Cargo.toml")).asText.get()
    .let { Regex("(?m)^version = \"(\\d+)\\.(\\d+)\\.(\\d+)\"").find(it) ?: error("No version in Cargo.toml") }
    .destructured.toList().map(String::toInt)

// The key is kept outside this public repository. Without it the release build stays unsigned.
val signing = providers.environmentVariable("RUSTATSU_SIGNING").orNull?.let { path ->
    Properties().apply { file(path).inputStream().use { load(it) } }
}

android {
    signing?.let { key ->
        signingConfigs.create("release") {
            storeFile = file(key.getProperty("storeFile"))
            storePassword = key.getProperty("password")
            keyAlias = key.getProperty("keyAlias")
            keyPassword = key.getProperty("password")
        }
    }
    compileSdk = 37
    namespace = "org.rustatsu.app"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        manifestPlaceholders["appName"] = "Rustatsu"
        applicationId = "org.rustatsu.app"
        minSdk = 24
        targetSdk = 37
        // Android only installs an update whose code is not lower. 1.2.3 is 1002003, as Tauri counts.
        versionCode = appVersion[0] * 1_000_000 + appVersion[1] * 1_000 + appVersion[2]
        versionName = appVersion.joinToString(".")
    }
    buildTypes {
        getByName("debug") {
            applicationIdSuffix = ".test"
            // Signed with another key than the published app, so it is installed next to it and has a library of its own.
            // The tauri command writes the id suffix here from tauri.conf.json, and removes it when it is missing there.
            manifestPlaceholders["appName"] = "Rustatsu test"
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = signingConfigs.findByName("release")
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))

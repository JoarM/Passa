// :app — the Passa app for Android (roadmap.md, Milestone 9).
// Build the core first with scripts/build-android.sh.
//
// app.passa.logic is the app logic, the Kotlin counterpart of PassaKit
// (Apple) and Passa.Windows. It doesn't touch Android, so its unit tests run
// on the JVM against the library built for this computer, like :core's.

import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val generated = rootProject.layout.projectDirectory.dir("core/generated")

android {
    namespace = "app.passa"
    compileSdk = 36

    defaultConfig {
        // The app.passa prefix is a placeholder until the project has a
        // domain, like app.passa.mac (roadmap.md, Milestone 12).
        applicationId = "app.passa.android"
        // Android 10, for MediaStore pending entries. Must match :core and
        // MIN_SDK in scripts/build-android.sh.
        minSdk = 29
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.all {
            it.systemProperty("jna.library.path", generated.dir("host").asFile.absolutePath)
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(project(":core"))
    // The bindings' public types use JNA; see :core for the AAR and JAR split.
    implementation("net.java.dev.jna:jna:5.17.0@aar")

    implementation(platform("androidx.compose:compose-bom:2025.08.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended:1.7.8")
    implementation("androidx.compose.ui:ui-tooling-preview")
    debugImplementation("androidx.compose.ui:ui-tooling")
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.2")
    // Whether Passa is on screen, for the multicast lock (AppController).
    implementation("androidx.lifecycle:lifecycle-process:2.9.2")
    implementation("androidx.core:core-ktx:1.16.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")

    // Scanning QR codes without Google Play services: CameraX for the
    // camera, ZXing to read the code. ZXing also draws this device's code.
    implementation("androidx.camera:camera-camera2:1.4.2")
    implementation("androidx.camera:camera-lifecycle:1.4.2")
    implementation("androidx.camera:camera-view:1.4.2")
    implementation("com.google.zxing:core:3.5.3")

    testImplementation("net.java.dev.jna:jna:5.17.0")
    testImplementation("junit:junit:4.13.2")

    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
}

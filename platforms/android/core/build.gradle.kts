// :core — the Kotlin bindings for passa_ffi plus the native libraries.
// Build them first with scripts/build-android.sh.

import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

val generated = layout.projectDirectory.dir("generated")

android {
    // Must match package_name in crates/passa-ffi/uniffi.toml.
    namespace = "app.passa.core"
    compileSdk = 36

    defaultConfig {
        // Android 10, for MediaStore pending entries (roadmap.md, Milestone 9).
        // Must match MIN_SDK in scripts/build-android.sh.
        minSdk = 29
        consumerProguardFiles("consumer-rules.pro")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    sourceSets {
        getByName("main") {
            java.srcDir(generated.dir("kotlin"))
            jniLibs.srcDir(generated.dir("jniLibs"))
        }
        // Helpers for both the JVM tests and the device tests.
        getByName("test").java.srcDir("src/testShared/kotlin")
        getByName("androidTest").java.srcDir("src/testShared/kotlin")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.all {
            // The unit tests run on the JVM and load the library built for
            // this computer, so they need no device or emulator.
            it.systemProperty("jna.library.path", generated.dir("host").asFile.absolutePath)
            it.systemProperty("passa.cliPathFile", generated.file("passa-cli-path.txt").asFile.absolutePath)
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

val checkGeneratedBindings by tasks.registering {
    val bindings = generated.dir("kotlin").asFile
    doLast {
        if (!bindings.exists()) {
            throw GradleException("The Kotlin bindings haven't been generated. Run scripts/build-android.sh first.")
        }
    }
}
tasks.named("preBuild") { dependsOn(checkGeneratedBindings) }

dependencies {
    // UniFFI's Kotlin bindings call the library through JNA. Android needs
    // the AAR (with JNA's own native code for each ABI); JVM unit tests need
    // the plain JAR (with JNA's native code for desktop systems).
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    testImplementation("net.java.dev.jna:jna:5.17.0")
    testImplementation("junit:junit:4.13.2")

    // The binding tests on an emulator or device (src/androidTest).
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
}

// The Android side of Passa. For now it holds only :core, the Kotlin
// bindings for the Rust library; the app module comes in Milestone 9.
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "Passa"
include(":core")

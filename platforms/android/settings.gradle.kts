// The Android side of Passa: :core holds the Kotlin bindings for the Rust
// library, :app is the Passa app (roadmap.md, Milestone 9).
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
include(":core", ":app")

// Sleeve's Android host: the thin shell around the nsh Rust app.
//
// It builds only the Android side: the UI (libnsh.so, built by `nsh` from
// `crates/sleeve-ui`) and the nsh runtime classes it runs on are put in
// `app/src/main/jniLibs` and `app/libs` by `scripts/android-app.sh` before
// Gradle runs, and are not committed.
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

rootProject.name = "sonust-sleeve-android"
include(":app")

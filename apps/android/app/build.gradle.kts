plugins {
    id("com.android.application")
}

// Where `scripts/android-app.sh` puts what nsh built: the app's own libnsh.so
// (the nsh runtime with crates/sleeve-ui) and the nsh Java runtime, whose
// NshView runs a Rust root (`com.longbridge.nsh: nsh-runtime-0.11.1.jar`).
val nshRuntime = file("libs/nsh-runtime-0.11.1.jar")

android {
    namespace = "top.pingfury.sleeve"
    compileSdk = 36

    defaultConfig {
        applicationId = "top.pingfury.sleeve"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildTypes {
        release {
            // The nsh runtime reaches its Java classes and members by name
            // over JNI, so a minified build would have to keep them all; this
            // host ships unminified.
            isMinifyEnabled = false
        }
    }

    packaging {
        jniLibs {
            // libnsh.so is built by nsh (16 KB aligned, stripped by nsh
            // already); Gradle must not run the NDK's strip over it again.
            keepDebugSymbols += "**/libnsh.so"
        }
    }

    lint {
        // A missing translation is not a build failure here.
        abortOnError = false
    }
}

dependencies {
    // The nsh Java runtime: `NshView`, which mounts the Rust root of
    // libnsh.so, and the host channel the app talks to this host over.
    implementation(files(nshRuntime))
    // Media3: the player and the media session service that keeps it going
    // in the background.
    implementation("androidx.media3:media3-exoplayer:1.8.0")
    implementation("androidx.media3:media3-session:1.8.0")
    // The audio kept on the phone: SimpleCache, the data source that reads
    // through it, the prefetcher, and the index that remembers what is where.
    implementation("androidx.media3:media3-datasource:1.8.0")
    implementation("androidx.media3:media3-database:1.8.0")
    // @Nullable on the service's API, as Media3 declares it.
    implementation("androidx.annotation:annotation:1.9.1")
}

// Fail with the command to run rather than a compile error about a missing
// class when the Rust side has not been built yet.
tasks.configureEach {
    if (name.startsWith("preBuild")) {
        doFirst {
            if (!nshRuntime.exists()) {
                throw GradleException(
                    "Missing ${nshRuntime.name}: run scripts/android-app.sh from the repository root " +
                        "(it builds the Rust UI and the nsh runtime beside it).",
                )
            }
            if (!file("src/main/jniLibs/arm64-v8a/libnsh.so").exists()) {
                throw GradleException(
                    "Missing src/main/jniLibs/arm64-v8a/libnsh.so: run scripts/android-app.sh from the " +
                        "repository root — it builds it with nsh.",
                )
            }
        }
    }
}

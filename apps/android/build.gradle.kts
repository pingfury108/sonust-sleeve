// The root build of Sleeve's Android host. Run `scripts/android-app.sh` at the
// repository root, which builds the Rust UI first and puts what Gradle needs
// beside it.
plugins {
    id("com.android.application") version "8.13.2" apply false
}

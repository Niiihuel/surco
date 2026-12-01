// The Rust library is built first by scripts/android.sh (cargo-ndk) into app/src/main/jniLibs.
buildscript {
    repositories {
        google()
        mavenCentral()
    }
    dependencies {
        classpath("com.android.tools.build:gradle:9.1.0")
    }
}

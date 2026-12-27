plugins {
    id("com.android.application")
}

// The checkout of Morphglass, whose view the activity shows.
val morphglass = providers.gradleProperty("morphglass").getOrElse("$rootDir/../../../UIKit-components")

android {
    namespace = "io.github.niiihuel.music"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.niiihuel.music"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    sourceSets {
        named("main") {
            java.srcDir("$morphglass/Platform/Android/java")
        }
    }

    buildTypes {
        release {
            // shortcut: the key of this computer, which any phone installs by hand; a store needs one of its own.
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
}

dependencies {
    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-session:1.11.1")
}

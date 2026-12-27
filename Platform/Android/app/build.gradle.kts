plugins {
    id("com.android.application")
}

// The checkout of Morphglass, whose view the activity shows.
val morphglass = providers.gradleProperty("morphglass").getOrElse("$rootDir/../../../UIKit-components")

android {
    namespace = "io.github.niiihuel.music"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.niiihuel.surco"
        minSdk = 26
        targetSdk = 36
        // It takes the place of Surco 1.2.0, which was 10200.
        versionCode = 10201
        versionName = "0.0.1"
    }

    sourceSets {
        named("main") {
            java.srcDir("$morphglass/Platform/Android/java")
        }
    }

    // Android only updates an app with the key it had: from the environment, or where its owner keeps it.
    // Without it, the key of this computer, which installs only where Surco was not.
    val kept = File(System.getProperty("user.home"), ".local/share/surco-android/surco-release.p12")
    val word = File(kept.parentFile, "password.txt")
    val key = providers.environmentVariable("SURCO_KEYSTORE").orNull ?: kept.path.takeIf { kept.isFile }
    val keyPassword = providers.environmentVariable("SURCO_KEYSTORE_PASSWORD").orNull
        ?: word.takeIf { it.isFile }?.readText()?.trim()
    if (key != null && keyPassword != null) {
        signingConfigs.getByName("debug") {
            storeFile = file(key)
            storeType = "pkcs12"
            storePassword = keyPassword
            keyAlias = "surco"
            this.keyPassword = keyPassword
        }
    }

    buildTypes {
        release {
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
    implementation("androidx.media3:media3-datasource-okhttp:1.11.1")
    testImplementation("junit:junit:4.13.2")
}

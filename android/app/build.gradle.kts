plugins {
    id("com.android.application")
}

// The version is the workspace's, so the phone and the desktop are always the same release.
val surcoVersion = rootProject.layout.projectDirectory.file("../Cargo.toml").asFile.readLines()
    .first { it.startsWith("version = ") }.substringAfter('"').substringBefore('"')
val (versionMajor, versionMinor, versionPatch) = surcoVersion.split('.').map { it.toInt() }

android {
    namespace = "io.github.niiihuel.surco"
    compileSdk = 36

    defaultConfig {
        applicationId = "io.github.niiihuel.surco"
        minSdk = 26 // Vulkan 1.0 is mandatory from API 26
        targetSdk = 34
        versionCode = versionMajor * 10000 + versionMinor * 100 + versionPatch
        versionName = surcoVersion
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
        manifestPlaceholders["nativeLibraryName"] = "surco_mobile"
    }

    // A version takes the place of the one installed only when both carry the same key: the
    // release workflow passes it, and a build without it is left unsigned.
    val keystore = providers.environmentVariable("SURCO_KEYSTORE").orNull
    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storeType = "pkcs12"
                storePassword = providers.environmentVariable("SURCO_KEYSTORE_PASSWORD").get()
                keyAlias = "surco"
                keyPassword = storePassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }

    lint {
        abortOnError = false
        checkReleaseBuilds = false
    }
}

dependencies {
    implementation("androidx.core:core:1.12.0")
    implementation("androidx.core:core-splashscreen:1.0.1")
    implementation("androidx.biometric:biometric:1.1.0")
    // The system's media controls, lock screen and the phones' islands read this session.
    implementation("androidx.media3:media3-session:1.11.1")
    // The QR scanner's Code Scanner UI (SurcoScanner), drawn by Play services.
    implementation("com.google.android.gms:play-services-code-scanner:16.1.0")
    // Unversioned here: the version is the one Cargo.lock pins, see below.
    implementation("org.rustls:rustls-platform-verifier")
}

// From rustls-platform-verifier's README: the Android half must be the version Cargo.lock pins.
abstract class RustlsVersion : ValueSource<String, RustlsVersion.Params> {
    interface Params : ValueSourceParameters {
        val lockFile: RegularFileProperty
    }

    override fun obtain(): String {
        val lines = parameters.lockFile.get().asFile.readLines()
        val name = lines.indexOfFirst { it.trim() == "name = \"rustls-platform-verifier-android\"" }
        return lines.drop(name + 1).first { it.trimStart().startsWith("version = ") }.substringAfter('"').substringBefore('"')
    }
}

val rustlsPlatformVerifierVersion = providers.of(RustlsVersion::class.java) {
    parameters.lockFile.set(rootProject.layout.projectDirectory.file("../crates/mobile/Cargo.lock"))
}

configurations.configureEach {
    resolutionStrategy.eachDependency {
        if (requested.group == "org.rustls" && requested.name == "rustls-platform-verifier") {
            useVersion(rustlsPlatformVerifierVersion.get())
        }
    }
}

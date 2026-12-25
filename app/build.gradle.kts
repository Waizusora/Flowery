import com.waizusora.flowery.build.DownloadInterFont
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val signingStorePath = System.getenv("FLOWERY_KEYSTORE_PATH")
val signingStorePassword = System.getenv("KEYSTORE_PASSWORD")
val signingKeyAlias = System.getenv("KEY_ALIAS")
val signingKeyPassword = System.getenv("KEY_PASSWORD")
val appVersion = System.getenv("APP_VERSION")?.takeIf { it.isNotBlank() } ?: "0.1.0"
val appVersionMatch = Regex(
    """^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-(alpha|beta|rc)\.([1-9]))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"""
).matchEntire(appVersion) ?: error("APP_VERSION must be a valid Flowery SemVer version")
val versionMajor = appVersionMatch.groupValues[1].toLong()
val versionMinor = appVersionMatch.groupValues[2].toLong()
val versionPatch = appVersionMatch.groupValues[3].toLong()
val preReleaseStage = appVersionMatch.groupValues[4]
val preReleaseNumber = appVersionMatch.groupValues[5].toLongOrNull() ?: 0L
require(versionMajor <= 20 && versionMinor <= 999 && versionPatch <= 999) {
    "APP_VERSION exceeds Flowery's supported Android versionCode range"
}
val versionCodeBase = versionMajor * 100_000_000L + versionMinor * 100_000L + versionPatch * 100L
val floweryVersionCode = when (preReleaseStage) {
    "alpha" -> versionCodeBase + preReleaseNumber
    "beta" -> versionCodeBase + 10L + preReleaseNumber
    "rc" -> versionCodeBase + 20L + preReleaseNumber
    else -> versionCodeBase + 99L
}
require(floweryVersionCode in 1..2_100_000_000L) { "APP_VERSION produces an invalid Android versionCode" }

val downloadInter = tasks.register<DownloadInterFont>("downloadInterFont") {
    outputDirectory.set(layout.buildDirectory.dir("generated/inter-res/main"))
}

android {
    namespace = "com.waizusora.flowery"
    compileSdk = 37
    compileSdkMinor = 2
    buildToolsVersion = "36.0.0"
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "com.waizusora.flowery"
        minSdk = 26
        targetSdk = 36
        versionCode = floweryVersionCode.toInt()
        versionName = appVersion
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    signingConfigs {
        create("release") {
            if (!signingStorePath.isNullOrBlank()) {
                storeFile = file(signingStorePath)
                storePassword = signingStorePassword
                keyAlias = signingKeyAlias
                keyPassword = signingKeyPassword
            }
        }
    }

    buildTypes {
        release {
            if (!signingStorePath.isNullOrBlank()) signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = false
        }
    }

    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlin {
        compilerOptions {
            jvmTarget.set(JvmTarget.JVM_17)
        }
    }
    packaging { jniLibs.useLegacyPackaging = false }
}

androidComponents {
    onVariants { variant ->
        variant.sources.res?.addGeneratedSourceDirectory(
            downloadInter,
            DownloadInterFont::getOutputDirectory
        )
    }
}

dependencies {
    // Keep legacy Kotlin stdlib platform artifacts aligned with the Kotlin compiler.
    // Older transitive metadata may request an earlier stdlib version.
    constraints {
        implementation("org.jetbrains.kotlin:kotlin-stdlib-jdk7:2.5.0")
        implementation("org.jetbrains.kotlin:kotlin-stdlib-jdk8:2.5.0")
    }

    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.documentfile:documentfile:1.1.0")
    implementation("androidx.core:core:1.20.0")
    implementation("androidx.core:core-ktx:1.20.0")
    debugImplementation("androidx.compose.ui:ui-tooling")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.mockito:mockito-core:5.14.2")
    testImplementation("org.json:json:20240303")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test:core:1.6.1")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
}

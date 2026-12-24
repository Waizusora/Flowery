import org.gradle.api.DefaultTask
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.TaskAction
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import java.net.URL

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val signingStorePath = System.getenv("FLOWERY_KEYSTORE_PATH")
val signingStorePassword = System.getenv("KEYSTORE_PASSWORD")
val signingKeyAlias = System.getenv("KEY_ALIAS")
val signingKeyPassword = System.getenv("KEY_PASSWORD")

// Pin the upstream font source to an immutable Google Fonts commit.
val interRevision = "dbfdcd6cf817c18d0ea706577a40d9c490f2d821"
abstract class DownloadInterFont : DefaultTask() {
    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty

    @TaskAction
    fun download() {
        val destination = outputDirectory.file("font/inter.ttf").get().asFile
        if (!destination.isFile || destination.length() <= 100_000) {
            destination.parentFile.mkdirs()
            val source = URL("https://raw.githubusercontent.com/google/fonts/$interRevision/ofl/inter/Inter%5Bopsz%2Cwght%5D.ttf")
            val temporary = destination.resolveSibling(destination.name + ".download")
            source.openStream().use { input -> temporary.outputStream().use { output -> input.copyTo(output) } }
            require(temporary.length() > 100_000) { "Downloaded Inter font is unexpectedly small." }
            check(temporary.renameTo(destination)) { "Unable to install the Inter font resource." }
        }
    }
}

val downloadInter = tasks.register<DownloadInterFont>("downloadInterFont") {
    outputDirectory.set(layout.buildDirectory.dir("generated/inter-res/main"))
}

android {
    namespace = "com.waizusora.flowery"
    compileSdk = 35
    buildToolsVersion = "36.0.0"
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "com.waizusora.flowery"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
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
            DownloadInterFont::outputDirectory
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

    implementation(platform("androidx.compose:compose-bom:2025.10.00"))
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.documentfile:documentfile:1.1.0")
    implementation("androidx.core:core-ktx:1.16.0")
    debugImplementation("androidx.compose.ui:ui-tooling")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.mockito:mockito-core:5.14.2")
    testImplementation("org.json:json:20240303")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test:core:1.6.1")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
}

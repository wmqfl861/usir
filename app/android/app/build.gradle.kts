// SPDX-License-Identifier: AGPL-3.0-only

import groovy.json.JsonOutput
import groovy.json.JsonSlurper
import java.util.zip.ZipFile

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

// The measuring app of the testers, which has a name of its own and does not
// take the place of the app on a phone. The flutter tool says what it builds.
val measuring = (findProperty("target") as String?).orEmpty().endsWith("lib/main_measure.dart")

// The values of contracts/constants.yaml, as Dart has them.
val constants = file("../../lib/generated/usir_constants.g.dart").readText()

fun constant(name: String) = Regex(" $name =\\s+'(.+)';").find(constants)!!.groupValues[1]

// No store takes an app that brings its own updates. So the code and the
// permission for that are only in the app from the website. Google's closed
// parts are only in the app of the stores.
val fromWebsite: Boolean by rootProject.extra

/**
 * What Google's closed libraries say of the open source in them, for the page of the app with the
 * licences (lib/platform/notices_of_google.dart). Such a library has all texts in one file, and in
 * another where each begins.
 */
abstract class NoticesOfGoogle : DefaultTask() {
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val libraries: ConfigurableFileCollection

    @get:OutputDirectory
    abstract val assets: DirectoryProperty

    @TaskAction
    fun collect() {
        val names = sortedMapOf<String, MutableSet<String>>()
        val from = libraries.filter { library ->
            ZipFile(library).use { zip ->
                val texts = zip.getEntry("third_party_licenses.txt") ?: return@filter false
                val bytes = zip.getInputStream(texts).readBytes()
                val places = JsonSlurper().parse(zip.getInputStream(zip.getEntry("third_party_licenses.json")))
                for ((name, place) in places as Map<*, *>) {
                    val (start, length) = listOf("start", "length").map { (place as Map<*, *>)[it] as Int }
                    names.getOrPut(String(bytes, start, length).trim()) { sortedSetOf() } += name as String
                }
                true
            }
        }.count()
        check(names.isNotEmpty()) { "no library has notices any more where Google's had them" }
        logger.lifecycle("notices of the open source in $from of Google's libraries: ${names.size}")
        val entries = names.map { (text, of) -> mapOf("names" to of, "text" to text) }
        // Where Flutter looks for the assets of the Dart code.
        val file = assets.file("flutter_assets/notices_of_google.json").get().asFile
        file.parentFile.mkdirs()
        file.writeText(JsonOutput.toJson(entries))
    }
}

android {
    namespace = "org.usir.app"
    compileSdk = flutter.compileSdkVersion
    // The NDK the core pipeline cross-compiles with (docs/adr/0006), not
    // Flutter's default: cargokit compiles the core library with this one.
    ndkVersion = "27.3.13750724"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = constant("appId") + if (measuring) ".measure" else ""
        manifestPlaceholders["label"] = if (measuring) "U社测量" else "U社"
        manifestPlaceholders["website"] = constant("websiteDomain")
        // Both can be on one phone, and Android would ask which of them opens a link.
        manifestPlaceholders["opensLinks"] = !measuring
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = flutter.minSdkVersion
        targetSdk = flutter.targetSdkVersion
        // Uses the version code from pubspec.yaml. When using split APKs, 1000 * ABI_VERSION
        // is added automatically by Flutter. (https://developer.android.com/studio/build/configure-apk-splits#configure-APK-versions)
        // You can force using the value of versionCode by specifying the `-P force-version-code-ignoring-abi=true`
        // flag during build.
        versionCode = flutter.versionCode
        versionName = flutter.versionName

        // Only the processors that this build is for. Flutter lets in the libraries for every one
        // that it knows, so those that other packages bring, or an earlier build has left, would
        // come along, and the app would install on phones where it cannot start. With
        // --split-per-abi each package has its own processor anyway.
        val platforms = (findProperty("target-platform") as String?)?.split(",")
        if (platforms != null && findProperty("split-per-abi") != "true") {
            ndk {
                abiFilters.clear()
                if ("android-arm64" in platforms) abiFilters += "arm64-v8a"
                if ("android-x64" in platforms) abiFilters += "x86_64"
            }
        }
    }

    sourceSets.getByName("main").kotlin.srcDir(if (fromWebsite) "src/website/kotlin" else "src/store/kotlin")

    // Notices are in the language that is set in the app, which the phone need not be set to.
    // Google Play would leave such a language out
    // (https://developer.android.com/guide/app-bundle/configure-base).
    bundle {
        language {
            enableSplit = false
        }
    }

    // The stores compress what they send to a phone. The website sends the package as it is.
    packaging {
        jniLibs {
            useLegacyPackaging = fromWebsite
        }
    }

    // Android's own checker, above all for what the older versions do not have: the emulators see
    // what goes well, and this also what the app does when something goes wrong. All that it finds
    // counts; where it is mistaken the code says why.
    lint {
        warningsAsErrors = true
        textReport = true
        // Newer versions of what the app is built with are looked for every day (docs/building.md),
        // and the app does not have the library with the extension functions.
        disable += setOf("AndroidGradlePluginVersion", "GradleDependency", "NewerVersionAvailable", "UseKtx")
    }

    buildTypes {
        release {
            // Signed with the debug keys until the release signing of WP9:
            // the CI packages are for tests only.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
}

androidComponents {
    onVariants { variant ->
        if (fromWebsite) {
            variant.sources.manifests.addStaticManifestFile("src/website/AndroidManifest.xml")
        } else {
            val notices = tasks.register<NoticesOfGoogle>("${variant.name}NoticesOfGoogle") {
                libraries.from(
                    variant.runtimeConfiguration.incoming.artifactView {
                        attributes.attribute(ArtifactTypeDefinition.ARTIFACT_TYPE_ATTRIBUTE, "aar")
                        componentFilter { it is ModuleComponentIdentifier }
                    }.files,
                )
            }
            variant.sources.assets?.addGeneratedSourceDirectory(notices, NoticesOfGoogle::assets)
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

dependencies {
    // Reads QR codes (camera/QrCodes.kt).
    implementation("com.google.zxing:core:3.5.4")
    // Shows the page where the user logs in to a service (LoginPage.kt).
    implementation("androidx.browser:browser:1.10.0")
    if (!fromWebsite) {
        // Google's own dialog for it (src/store). Parts of it are closed source.
        implementation("androidx.credentials:credentials:1.6.0")
        implementation("androidx.credentials:credentials-play-services-auth:1.6.0")
        implementation("com.google.android.libraries.identity.googleid:googleid:1.2.1")
    }
}

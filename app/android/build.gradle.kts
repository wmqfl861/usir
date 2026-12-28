// SPDX-License-Identifier: AGPL-3.0-only

import com.android.build.api.dsl.ApplicationExtension
import com.android.build.api.variant.LibraryAndroidComponentsExtension
import java.util.Base64

// Whether this is the app that people get from the website, which brings its
// own updates (app/README.md). The flutter tool hands on what it was given
// with --dart-define, so one word decides it for Dart, Kotlin and Rust alike.
extra["fromWebsite"] =
    (findProperty("dart-defines") as String?)
        .orEmpty()
        .split(",")
        .any { String(Base64.getDecoder().decode(it)) == "USIR_WEBSITE=true" }

allprojects {
    repositories {
        google()
        mavenCentral()
    }
}

val newBuildDir: Directory =
    rootProject.layout.buildDirectory
        .dir("../../build")
        .get()
rootProject.layout.buildDirectory.value(newBuildDir)

subprojects {
    val newSubprojectBuildDir: Directory = newBuildDir.dir(project.name)
    project.layout.buildDirectory.value(newSubprojectBuildDir)
}

// The plugins are compiled with the NDK of the app, too. They ask for Flutter's
// default, which is another one and would have to be downloaded besides.
subprojects {
    plugins.withId("com.android.library") {
        extensions.configure<LibraryAndroidComponentsExtension> {
            finalizeDsl { library ->
                library.ndkVersion = project(":app").extensions.getByType<ApplicationExtension>().ndkVersion
            }
        }
    }
}
subprojects {
    project.evaluationDependsOn(":app")
}

tasks.register<Delete>("clean") {
    delete(rootProject.layout.buildDirectory)
}

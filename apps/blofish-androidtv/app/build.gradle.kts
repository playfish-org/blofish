// apps/blofish-androidtv/app/build.gradle.kts
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Build setup for the Android TV app: version, release signing and the update repository.

import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Signing for release builds: keystore.properties beside this project (not in git), else the
// debug key. Keep the keystore safe: updates have to be signed with the same one.
val signing = Properties().apply {
    val f = rootProject.file("keystore.properties")
    if (f.exists()) f.inputStream().use { load(it) }
}

// The app's version: "major.minor.patch", one place. The release's tag is blofish-tv-<version>,
// and the number Android compares (versionCode) follows from it.
val blofishVersion = "0.1.0"
val blofishVersionCode = blofishVersion.split(".").map { it.toInt() }.let { (a, b, c) -> a * 10000 + b * 100 + c }
// The public GitHub repository ("owner/name") whose releases the app updates itself from;
// empty: no updates. Set in gradle.properties (blofishUpdateRepo).
val updateRepo = (findProperty("blofishUpdateRepo") as String?).orEmpty()

android {
    namespace = "org.playfish.blofish.tv"
    compileSdk = 34

    defaultConfig {
        applicationId = "org.playfish.blofish.tv"
        minSdk = 24
        targetSdk = 34
        versionCode = blofishVersionCode
        versionName = blofishVersion
        buildConfigField("String", "UPDATE_REPO", "\"$updateRepo\"")
    }

    signingConfigs {
        if (signing.isNotEmpty()) {
            create("release") {
                storeFile = file(signing.getProperty("storeFile"))
                storePassword = signing.getProperty("storePassword")
                keyAlias = signing.getProperty("keyAlias")
                keyPassword = signing.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = if (signing.isNotEmpty()) signingConfigs.getByName("release") else signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}

dependencies {
    implementation(project(":tvshell"))
}

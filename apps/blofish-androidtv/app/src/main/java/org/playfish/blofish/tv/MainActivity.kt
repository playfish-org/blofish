// apps/blofish-androidtv/app/src/main/java/org/playfish/blofish/tv/MainActivity.kt
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Android TV app: Blofish's web app full screen, driven with the remote (libfish's TV shell).

package org.playfish.blofish.tv

import org.playfish.tvshell.ShellActivity

/**
 * Blofish on Android TV: libfish's TV shell, which shows Blofish's web app full screen in its TV
 * layout, asks for Blofish's address the first time (and from About → "Change Blofish's
 * address…"), hands the remote's Back to the page and updates itself from GitHub's releases.
 */
class MainActivity : ShellActivity() {
    override val app = App(
        name = "Blofish",
        bridge = "BlofishTV",
        prefs = "blofish",
        checkPath = "/api/auth/status",
        checkMarker = "\"setup_required\"",
        example = "http://192.168.1.10:7979",
        versionName = BuildConfig.VERSION_NAME,
        versionCode = BuildConfig.VERSION_CODE,
        updateRepo = BuildConfig.UPDATE_REPO,
        releaseTag = "blofish-tv-",
    )
}

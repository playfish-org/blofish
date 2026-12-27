# Blofish for Android TV / Google TV

Blofish's web app, full screen, in its TV layout, driven with the remote: browse Discover and
request films and series, see what's downloading, look after the libraries, from the sofa. Arrows
move between things, OK picks, Back goes back (and closes the app at Discover).

The first time it opens, it asks for Blofish's address on your network, the one you'd type in a
browser (for example `192.168.1.10:7979`). You can change it later: the menu's ⓘ (About Blofish) →
**Change Blofish's address…**.

The app is libfish's TV shell ([libfish/android/tvshell](../../libfish/android/tvshell)), the same
one Playfish's Android TV app is made from; the remote's navigation is libfish's too
(`libfish/web/lib/remote.ts`), switched on in Blofish's web app when it runs in here.

## Build

Needs JDK 17 and the Android SDK (platform 34, build-tools 34), and the libfish submodule checked
out (`git submodule update --init`).

```sh
cd apps/blofish-androidtv
echo "sdk.dir=/path/to/android/sdk" > local.properties
JAVA_HOME=/path/to/jdk17 ./gradlew assembleRelease
# → app/build/outputs/apk/release/app-release.apk
```

Without a `keystore.properties`, the release APK is signed with the debug key. To sign it with your
own key, make one outside the repo and point `keystore.properties` at it. Keep the same key: Android
only installs an update signed with the same key as the version already installed.

```properties
storeFile=/Users/you/.android/your-release.jks
storePassword=…
keyAlias=…
keyPassword=…
```

## Install on the TV

1. On the TV, turn on developer options: Settings → System → About, then press OK on
   "Android TV OS build" seven times.
2. Settings → System → Developer options: turn on **USB debugging** (on Google TV, also
   **Network debugging** / wireless debugging).
3. From your computer:

   ```sh
   adb connect <tv-address>:<port>
   adb install -r app/build/outputs/apk/release/app-release.apk
   ```

   Accept the "Allow debugging?" prompt on the TV the first time.

The TV has to reach Blofish's port (7979): on a network that keeps TVs apart, allow that.

## Updates

The app updates itself from the releases of its public GitHub repository (`blofishUpdateRepo` in
`gradle.properties`): a release tagged `blofish-tv-<version>` with an `.apk` attached, newer than
itself. Blofish looks when it starts and when it comes back to the front (at most every half hour),
while it loads as usual, and asks: **Update** downloads it and hands it to Android's installer;
**No thanks** isn't asked about that version at start-up again. **About Blofish** shows the
versions and offers an update whenever there is one.

To publish one: raise `blofishVersion` in `app/build.gradle.kts`, commit and push, then

```sh
gh auth login            # once
./release.sh "What's new, shown on the TV"
```

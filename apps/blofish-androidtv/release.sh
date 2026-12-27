#!/bin/bash
# apps/blofish-androidtv/release.sh
# Blofish: https://playfish.org
# Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
#
# Publishes the signed Android TV app as a GitHub release for installed apps to update from.

# ./release.sh ["what's new, shown on the TV"]   (see libfish/android/release-lib.sh)
NAME=Blofish
TAG=blofish-tv-
REPO_PROP=blofishUpdateRepo
VERSION_VAL=blofishVersion
source "$(dirname "$0")/../../libfish/android/release-lib.sh"

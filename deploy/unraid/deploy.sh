#!/bin/bash
# deploy/unraid/deploy.sh
# Blofish: https://playfish.org
# Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
#
# Deploys Blofish to the Unraid server: sends the sources, builds and restarts there.

# deploy/unraid/deploy.sh [--skip-tests] [image ...]   (see libfish/deploy/unraid/README.md)
# The TMDB key built into blofish-server is on the server: $UNRAID_SRC/blofish-server.args.
APP=blofish
IMAGES=(
  "blofish-server|apps/blofish-server/Dockerfile|blofish"
  "blofish-torrent|apps/blofish-torrent/Dockerfile|blofish-torrent"
  "blofish-mount|apps/blofish-mount/Dockerfile|blofish-mount"
)
# The remote's tests first (on the sample data).
before() { npm --prefix web test; }
source "$(dirname "$0")/../../libfish/deploy/unraid/deploy-lib.sh"

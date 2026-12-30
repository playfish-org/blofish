# Blofish

One self-hosted app for your media library, from [playfish.org](https://playfish.org): it finds,
downloads and organises films, series, music and books, in place of Seerr, Prowlarr, Radarr,
Sonarr, Lidarr, Newtarr and qBittorrent. Its companion, [Playfish](https://playfish.org), plays
the library (in the browser, on Android TV and Google TV, and on Apple TV).

It runs as Docker containers (built for Unraid, fine anywhere Docker runs) and is written in
Rust, with a React web app.

![Blofish's Movies library](docs/screenshots/blofish-movies.png)

| Discover | Activity |
|---|---|
| ![Discover: trending films and series to request](docs/screenshots/blofish-discover.png) | ![Activity: searches and downloads in progress](docs/screenshots/blofish-activity.png) |

- **Requests:** people browse what's trending (TMDB, and ListenBrainz for music) and ask for
  titles; an admin approves them, or trusted users' requests go straight through.
- **Indexers:** built-in search for public sites (Prowlarr's site definitions, with FlareSolverr
  for Cloudflare checks), and any Torznab feed.
- **Libraries:** films, series (including anime numbering), music (MusicBrainz) and audiobooks and
  ebooks, as libraries with folders and rules, like Plex.
- **Getting things:** searches, RSS, and a slow "hunter" for what's missing or could be better,
  all judged against quality profiles; its own BitTorrent client with seeding limits.
- **Tidy files:** imports and renames to your naming formats, finds duplicates, scans the
  folders, and tells Plex and Audiobookshelf when something new arrives.
- **Network shares:** mounts NFS and SMB shares itself.
- **On a TV:** an Android TV / Google TV app, driven with the remote, that updates itself
  ([apps/blofish-androidtv](apps/blofish-androidtv/README.md)).

## Run it

```sh
git clone --recursive <this repository>
cd blofish
docker compose up -d --build
```

| Container | Port | Does |
|---|---|---|
| `blofish` | 7979 | Blofish's web app and API |
| `blofish-torrent` | 6881 | The BitTorrent client (its API is only for Blofish) |
| `blofish-mount` | none | Mounts the network shares from Blofish's Settings → Storage |
| `blofish-flaresolverr` | none | Gets past Cloudflare checks for indexers that need it |

**Blofish** at `http://<server>:7979`:

1. Create the admin account.
2. **Settings → General**: paste a TMDB API key (free at themoviedb.org → Settings → API), unless
   one is built in (below).
3. **Settings → Torrent client**: press Test. The address is preset and the key is picked up by
   itself.
4. **Settings → Libraries**: add libraries and their folders, for example `/data/media/movies`.
5. **Indexers → Add indexer**: pick sites from the built-in list, or add a Torznab feed.
6. Optional: **Settings → Media servers** with Plex's address and token, so Plex refreshes after
   each import.

**Playfish** plays the library: in Blofish, make a service key for it under Settings → Users → API keys,
then set Playfish up from its own repository. (A read key works too, but only to play the library: a
service key lets Playfish act for its people in Blofish.)

**Volumes:** Blofish and the torrent client mount the same share at `/data`, so imports can
hardlink (instant, no extra space, and seeding carries on).

**Built-in TMDB key:** the released images have one. Building your own, put
`BLOFISH_TMDB_API_KEY=<your key>` in `.env` before `docker compose up --build` and it's compiled
into Blofish, so nobody has to enter one. A key entered in Settings still wins. Keep `.env` out of
git (it is).

**Released images:** instead of building, use the images from the
[releases](https://github.com/playfish-org/blofish/releases), for x86 and ARM:
`ghcr.io/playfish-org/blofish-server`, `blofish-torrent` and `blofish-mount` (`:latest` or a
version).

## Deploy to Unraid

```sh
echo root@<server> > deploy/unraid/host   # once (git-ignored)
deploy/unraid/deploy.sh
```

It sends this working tree to the server, builds the images there and recreates each container
whose image changed from its Unraid template. The TMDB key built in stays on the server, in
`blofish-server.args`. See [libfish/deploy/unraid](libfish/deploy/unraid/README.md).

## Release

Set the version in `Cargo.toml` (`[workspace.package]`), commit and push, then tag it:

```sh
git tag v1.2.3 && git push origin v1.2.3
```

GitHub Actions (`.github/workflows/release.yml`) builds the three images for x86 and ARM, publishes
them to `ghcr.io/playfish-org/…` as `1.2.3` and `latest`, and makes the release for the tag. The
TMDB key built into `blofish-server` comes from the repository's secret `BLOFISH_TMDB_API_KEY`.
The Android TV app has its own releases (`blofish-tv-…`, see its README).

## Develop

```sh
git submodule update --init        # libfish/, the code shared with Playfish

# The torrent client
BLOFISH_TORRENT_DATA=./data/torrent BLOFISH_TORRENT_DOWNLOAD_DIR=./data/downloads \
  cargo run -p blofish-torrent

# Blofish (http://localhost:7979)
BLOFISH_CONFIG=./data/server BLOFISH_TORRENT_URL=http://localhost:9091 \
  BLOFISH_TORRENT_API_KEY_FILE=./data/torrent/api_key cargo run -p blofish-server

# The web app with hot reload
cd web && npm install
npm run dev            # proxies /api to :7979; npm run dev:mock runs it on sample data

# Tests
cargo test --workspace
```

`npm run build` makes the web app built into the server (`web/dist`).
`cargo fmt --all` formats the Rust code (`rustfmt.toml`).

## Layout

```
apps/blofish-server     Blofish: web app and API (SQLite; migrations in migrations/)
apps/blofish-torrent    the BitTorrent client (librqbit)
apps/blofish-mount      mounts NFS and SMB shares for Blofish
apps/blofish-androidtv  the Android TV and Google TV app
crates/torrent-api      the torrent client's API (types and client)
web/src                 the web app's shell (React + TypeScript): sign-in, menu, About; its pages are in
                        libfish/web/blofish (shared with Playfish). web/mock: sample data for it
deploy/unraid           deploying to an Unraid server
web/tests               browser tests with a TV remote (npm test, on the sample data)
libfish/                submodule: the code shared with Playfish (the library's data model,
                        picture cache, shared web pieces)
docs/                   architecture, the HTTP API, screenshots
```

More in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/API.md](docs/API.md).

## Licence

Copyright (c) 2026 Michael Mattsson. All rights reserved: the source is published to be read,
not reused. See [LICENSE](LICENSE).

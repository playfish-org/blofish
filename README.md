# Blofish

> **Blofish is now part of [Playfish](https://github.com/playfish-org/playfish).** Its code lives on
> there (`crates/blofish-server`, `crates/playfish-torrent`, `apps/playfish-mount`), running inside
> Playfish: one install plays your media and finds and downloads new titles. This repository is
> archived and no longer updated; its images (`ghcr.io/playfish-org/blofish-*`) aren't either. Use
> `ghcr.io/playfish-org/playfish-server` instead.

One self-hosted app that finds, downloads and organises your films, series, music and books, from
[playfish.org](https://playfish.org). It takes the place of Seerr, Prowlarr, Radarr, Sonarr,
Lidarr, Newtarr and qBittorrent, and works behind its companion, [Playfish](https://playfish.org), which
plays the library and shows Blofish's pages: Discover and requests for everyone, and the library,
activity, indexers and settings for admins.

![Blofish's library, managed in Playfish](docs/screenshots/blofish-library.jpg)

| | |
|---|---|
| ![Discover: trending titles to request](docs/screenshots/blofish-discover.jpg) | ![Activity: searches and downloads](docs/screenshots/blofish-activity.jpg) |
| **Discover:** find what's trending and request it | **Activity:** searches, downloads and imports as they happen |
| ![Wanted: what's still missing](docs/screenshots/blofish-wanted.jpg) | ![Indexers](docs/screenshots/blofish-indexers.jpg) |
| **Wanted:** what's missing or could be better; the hunter works through it | **Indexers:** public sites built in, or any Torznab feed |

## What it does

- **Requests.** People browse what's trending (TMDB, and ListenBrainz for music) and ask for
  titles; an admin approves them, or trusted people's requests go straight through.
- **Finds it.** Built-in search of public sites (with FlareSolverr for Cloudflare checks) and any
  Torznab feed; RSS, and a slow "hunter" for what's missing or could be better, all judged against
  quality profiles.
- **Downloads it.** Its own BitTorrent client, with seeding limits.
- **Keeps it tidy.** Films, series (anime numbering too), music, audiobooks and ebooks as libraries
  with folders and rules. Imports and renames to your naming formats, finds duplicates, and tells
  Plex and Audiobookshelf when something new arrives.
- **Network shares.** Mounts NFS and SMB shares itself.

## Install

Blofish runs as a few Docker containers that talk to each other by name:

| Container | Port | Does |
|---|---|---|
| `blofish` | 7979 | Blofish's API, and its page for first setup |
| `blofish-torrent` | 6881 | The BitTorrent client (its API is only for Blofish) |
| `blofish-mount` | none | Optional: mounts network shares |
| `blofish-flaresolverr` | none | Optional: gets past Cloudflare checks for some indexers |

**On Unraid:** install from Apps (Community Applications), or use the templates in
[playfish-org/unraid-templates](https://github.com/playfish-org/unraid-templates), which explain
the one-time `docker network create fish`.

**With Docker Compose:**

```sh
git clone --recursive https://github.com/playfish-org/blofish.git
cd blofish
docker compose up -d --build
```

Released images, for x86 and ARM, are `ghcr.io/playfish-org/blofish-server`, `blofish-torrent`
and `blofish-mount` (`:latest`, or a version from the
[releases](https://github.com/playfish-org/blofish/releases)). Blofish and the torrent client
mount the same media share at `/data`, so imports can hardlink: instant, no extra space, and
seeding carries on.

### Set it up

1. Open `http://<server>:7979` and create the admin account.
2. Make a **service key** under Connecting Playfish, and give Playfish's address.
3. Set up [Playfish](https://github.com/playfish-org/playfish) with Blofish's address and that key.

Then in Playfish, under Admin's **Blofish** heading:

1. **Blofish settings → Libraries:** your libraries and their folders, e.g. `/data/media/movies`.
2. **Blofish settings → Torrent client:** press Test (it's already set up).
3. **Indexers → Add indexer:** sites from the built-in list, or a Torznab feed.
4. Optional: **Blofish settings → Media servers**, so Plex refreshes after each import.

The released images have a TMDB key built in; otherwise add one (free, from themoviedb.org) under
Blofish settings → General.

## For developers

<details>
<summary>Build, run, test, deploy and release</summary>

### Develop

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

**Built-in TMDB key:** building your own, put `BLOFISH_TMDB_API_KEY=<your key>` in `.env` before
`docker compose up --build` and it's compiled into Blofish. A key entered in Settings still wins.
Keep `.env` out of git (it is).

### Deploy to Unraid

```sh
echo root@<server> > deploy/unraid/host   # once (git-ignored)
deploy/unraid/deploy.sh
```

It sends this working tree to the server, builds the images there and recreates each container
whose image changed from its Unraid template. The TMDB key built in stays on the server, in
`blofish-server.args`. See [libfish/deploy/unraid](libfish/deploy/unraid/README.md).

### Release

Set the version in `Cargo.toml` (`[workspace.package]`), commit and push, then tag it:

```sh
git tag v1.2.3 && git push origin v1.2.3
```

GitHub Actions (`.github/workflows/release.yml`) builds the three images for x86 and ARM, publishes
them to `ghcr.io/playfish-org/…` as `1.2.3` and `latest`, and makes the release for the tag. The
TMDB key built into `blofish-server` comes from the repository's secret `BLOFISH_TMDB_API_KEY`.

### Layout

```
apps/blofish-server     Blofish: web app and API (SQLite; migrations in migrations/)
apps/blofish-torrent    the BitTorrent client (librqbit)
apps/blofish-mount      mounts NFS and SMB shares for Blofish
crates/torrent-api      the torrent client's API (types and client)
web/src                 Blofish's own web page (React + TypeScript): first setup, sign-in, Playfish's
                        key and address. Blofish's pages are in libfish/web/blofish, shown by
                        Playfish. web/mock: sample data for them
deploy/unraid           deploying to an Unraid server
web/tests               browser tests of that page (npm test, on the sample data)
libfish/                submodule: the code shared with Playfish (the library's data model,
                        picture cache, shared web pieces)
docs/                   architecture, the HTTP API, screenshots
```

More in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/API.md](docs/API.md).

</details>

## Licence

Copyright (c) 2026 Michael Mattsson. All rights reserved: the source is published to be read,
not reused. See [LICENSE](LICENSE).

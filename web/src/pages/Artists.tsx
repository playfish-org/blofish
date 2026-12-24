import { useMemo, useState } from "react";
import { Link, useNavigate } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api } from "../api/client";
import type { Artist, Library } from "../api/types";
import { Icons } from "../components/icons";
import RenameDialog from "../components/RenameDialog";
import ScanFoldersButton from "../components/ScanFoldersButton";
import { Button, EmptyState, PageHeader, Poster, Progress, QueryView, SearchInput, Segmented, type Tone } from "../components/ui";
import { formatBytes } from "../lib/format";
import { libraryPath } from "../lib/libraries";
import { useViewMode } from "../lib/useViewMode";

type Filter = "all" | "missing" | "complete" | "unmonitored";

export function artistCompletion(a: Artist): { tone: Tone; label: string; frac: number } {
  const frac = a.album_count ? a.album_file_count / a.album_count : 0;
  if (a.album_count === 0) return { tone: "neutral", label: "nothing wanted", frac: 0 };
  if (a.album_file_count >= a.album_count) return { tone: "good", label: "complete", frac: 1 };
  if (!a.monitored) return { tone: "neutral", label: "unmonitored", frac };
  return { tone: a.album_file_count === 0 ? "bad" : "warn", label: "missing", frac };
}

const sortName = (a: Artist) => (a.sort_name || a.name).toLowerCase();

/** One music library's artists. */
export default function Artists({ library }: { library: Library }) {
  const navigate = useNavigate();
  const progress = useQuery({
    queryKey: ["music", "progress"],
    queryFn: api.music.progress,
    refetchInterval: (q) => (q.state.data && (q.state.data.waiting_albums > 0 || q.state.data.matching) ? 10_000 : 60_000),
  });
  const busy = !!progress.data && (progress.data.waiting_albums > 0 || progress.data.artists_to_link > 0 || progress.data.matching);
  // While matching runs, artists appear as they're matched.
  const all = useQuery({ queryKey: ["artists"], queryFn: api.artists.list, refetchInterval: busy ? 15_000 : false });
  const profiles = useQuery({ queryKey: ["profiles"], queryFn: api.profiles.list });
  const inLibrary = (a: Artist) => library.root_folders.some((r) => r.id === a.root_folder_id);
  const artists = { ...all, data: all.data?.filter(inLibrary) } as typeof all;
  const [mode, setMode] = useViewMode("artists");
  const [filter, setFilter] = useState<Filter>("all");
  const [q, setQ] = useState("");
  const [renaming, setRenaming] = useState(false);
  const profileName = useMemo(() => new Map(profiles.data?.map((p) => [p.id, p.name])), [profiles.data]);
  const addPath = `${libraryPath(library)}/add`;

  const apply = (list: Artist[]) => {
    const needle = q.trim().toLowerCase();
    return list
      .filter((a) => {
        const complete = a.album_count > 0 && a.album_file_count >= a.album_count;
        switch (filter) {
          case "missing":
            return a.monitored && !complete && a.album_count > 0;
          case "complete":
            return complete;
          case "unmonitored":
            return !a.monitored;
          default:
            return true;
        }
      })
      .filter((a) => !needle || a.name.toLowerCase().includes(needle))
      .sort((a, b) => sortName(a).localeCompare(sortName(b)));
  };

  return (
    <div className="page">
      <PageHeader
        title={library.name}
        subtitle={
          artists.data &&
          `${artists.data.length} ${artists.data.length === 1 ? "artist" : "artists"} · ${artists.data.reduce((n, a) => n + a.album_file_count, 0)} / ${artists.data.reduce((n, a) => n + a.album_count, 0)} albums · ${formatBytes(artists.data.reduce((n, a) => n + a.size_on_disk, 0))}`
        }
        actions={
          <>
            <ScanFoldersButton />
            <Button icon={Icons.edit} onClick={() => setRenaming(true)} title="Rename folders and files to the naming formats">
              Rename files
            </Button>
            <Link className="btn btn-primary" to={addPath}>
              <span className="btn-icon">{Icons.plus}</span>
              <span>Add artist</span>
            </Link>
          </>
        }
      />
      {progress.data && progress.data.files > 0 && (busy || progress.data.unmatched_albums > 0) && (
        <div className="notice notice-info music-progress">
          {busy && <span className="spinner spinner-sm" />}
          <span>
            {progress.data.matched_albums.toLocaleString()} of {progress.data.albums.toLocaleString()} album folders in the library (
            {progress.data.files.toLocaleString()} files)
            {progress.data.waiting_albums > 0 && <>, {progress.data.waiting_albums.toLocaleString()} being added</>}
            {progress.data.unmatched_albums > 0 && (
              <>
                , <Link to="/settings/media">{progress.data.unmatched_albums.toLocaleString()} couldn't be placed</Link>
              </>
            )}
            .
            {progress.data.artists_to_link > 0 && (
              <> Looking up {progress.data.artists_to_link.toLocaleString()} artists on MusicBrainz for photos, bios and missing albums (about one a minute when it's busy).</>
            )}
            {progress.data.artists_to_link === 0 && progress.data.track_lists_to_fetch > 0 && (
              <> Fetching official track lists for {progress.data.track_lists_to_fetch.toLocaleString()} albums.</>
            )}
          </span>
        </div>
      )}
      <div className="toolbar">
        <SearchInput value={q} onChange={setQ} placeholder="Filter artists…" />
        <Segmented<Filter>
          value={filter}
          onChange={setFilter}
          options={[
            { key: "all", label: "All" },
            { key: "missing", label: "Missing" },
            { key: "complete", label: "Complete" },
            { key: "unmonitored", label: "Unmonitored" },
          ]}
        />
        <Segmented
          value={mode}
          onChange={setMode}
          options={[
            { key: "grid", label: Icons.grid, title: "Grid" },
            { key: "table", label: Icons.list, title: "Table" },
          ]}
        />
      </div>
      <QueryView query={artists}>
        {(list) => {
          if (!list.length)
            return (
              <EmptyState
                icon="🎵"
                title="No artists yet"
                hint="Add an artist and Blofish looks for their albums. Music already in the root folder is added by the next scan."
                action={
                  <Link className="btn btn-primary" to={addPath}>
                    Add artist
                  </Link>
                }
              />
            );
          const shown = apply(list);
          if (!shown.length) return <EmptyState title="Nothing matches" hint="Try another filter." />;
          if (mode === "grid")
            return (
              <div className="poster-grid">
                {shown.map((a) => {
                  const c = artistCompletion(a);
                  return (
                    <Link key={a.id} to={`/music/artist/${a.id}`} className={a.monitored ? "media-card" : "media-card unmonitored"}>
                      <div className="media-card-poster">
                        <Poster url={a.image_url} title={a.name} className="poster-square" />
                      </div>
                      <Progress value={c.frac} tone={c.tone} />
                      <div className="media-card-meta">
                        <div className="media-card-title" title={a.name}>
                          {a.name}
                        </div>
                        <div className="media-card-sub">
                          <span className="muted small">{a.genres[0] ?? a.artist_type ?? "—"}</span>
                          <span className="muted small">
                            {a.album_file_count}/{a.album_count}
                          </span>
                        </div>
                      </div>
                    </Link>
                  );
                })}
              </div>
            );
          return (
            <div className="table-wrap">
              <table className="table hover">
                <thead>
                  <tr>
                    <th>Artist</th>
                    <th>Albums</th>
                    <th className="hide-sm">Tracks</th>
                    <th className="hide-sm">Size</th>
                    <th className="hide-sm">Profile</th>
                  </tr>
                </thead>
                <tbody>
                  {shown.map((a) => {
                    const c = artistCompletion(a);
                    return (
                      <tr key={a.id} onClick={() => navigate(`/music/artist/${a.id}`)} className={a.monitored ? "" : "dim"}>
                        <td>
                          <Link to={`/music/artist/${a.id}`} className="strong-link">
                            {a.name}
                          </Link>{" "}
                          {a.disambiguation && <span className="muted small">{a.disambiguation}</span>}
                        </td>
                        <td className="episodes-cell">
                          <Progress value={c.frac} tone={c.tone} />
                          <span className="small muted nowrap">
                            {a.album_file_count} / {a.album_count}
                          </span>
                        </td>
                        <td className="hide-sm">{a.track_file_count}</td>
                        <td className="hide-sm nowrap">{formatBytes(a.size_on_disk)}</td>
                        <td className="hide-sm">{profileName.get(a.quality_profile_id) ?? "—"}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          );
        }}
      </QueryView>
      {renaming && <RenameDialog mediaType="music" onClose={() => setRenaming(false)} />}
    </div>
  );
}

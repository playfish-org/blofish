import { useMemo, useState } from "react";
import { Link, useNavigate } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api } from "../api/client";
import type { Movie, MovieStatus, Library } from "../api/types";
import DuplicatesDialog, { useDuplicates } from "../components/DuplicatesDialog";
import RenameDialog from "../components/RenameDialog";
import ScanFoldersButton from "../components/ScanFoldersButton";
import { Icons } from "../components/icons";
import { MediaStatusBadge, QualityTag } from "../components/status";
import { Button, EmptyState, PageHeader, Poster, QueryView, SearchInput, Segmented } from "../components/ui";
import { formatBytes } from "../lib/format";
import { libraryPath } from "../lib/libraries";
import { useViewMode } from "../lib/useViewMode";

type Filter = MovieStatus | "all" | "unmonitored";

/** All movies, or one library's when `library` is given. */
export default function Movies({ library }: { library?: Library } = {}) {
  const navigate = useNavigate();
  const moviesAll = useQuery({ queryKey: ["movies"], queryFn: api.movies.list });
  // Only this library's titles: those in its root folders.
  const inLibrary = (x: Movie) => !library || library.root_folders.some((r) => r.id === x.root_folder_id);
  const movies = { ...moviesAll, data: moviesAll.data?.filter(inLibrary) } as typeof moviesAll;
  const profiles = useQuery({ queryKey: ["profiles"], queryFn: api.profiles.list });
  const [mode, setMode] = useViewMode("movies");
  const [filter, setFilter] = useState<Filter>("all");
  const [q, setQ] = useState("");
  const [renaming, setRenaming] = useState(false);
  const [dupOpen, setDupOpen] = useState(false);
  const dups = useDuplicates("movie", library);
  const dupCount = dups.data?.length ?? 0;

  const profileName = useMemo(() => new Map(profiles.data?.map((p) => [p.id, p.name])), [profiles.data]);

  const apply = (list: Movie[]) => {
    const needle = q.trim().toLowerCase();
    return list
      .filter((m) =>
        filter === "all" ? true : filter === "unmonitored" ? !m.monitored : m.status === filter,
      )
      .filter((m) => !needle || m.title.toLowerCase().includes(needle) || String(m.year ?? "").includes(needle))
      .sort((a, b) => a.title.localeCompare(b.title));
  };

  const counts = (list: Movie[]) => ({
    missing: list.filter((m) => m.status === "missing").length,
    downloading: list.filter((m) => m.status === "downloading").length,
    downloaded: list.filter((m) => m.status === "downloaded").length,
  });

  return (
    <div className="page">
      <PageHeader
        title={library?.name ?? "Movies"}
        subtitle={
          movies.data &&
          (() => {
            const c = counts(movies.data);
            return `${movies.data.length} movies · ${c.downloaded} on disk · ${c.downloading} downloading · ${c.missing} missing`;
          })()
        }
        actions={
          <>
            <ScanFoldersButton />
            {dupCount > 0 && (
              <Button icon={Icons.alert} onClick={() => setDupOpen(true)} title="Copies of titles already in the library">
                {dupCount} {dupCount === 1 ? "duplicate" : "duplicates"}
              </Button>
            )}
            <Button icon={Icons.edit} onClick={() => setRenaming(true)} title="Rename folders and files to the naming formats">
              Rename files
            </Button>
            <Link className="btn btn-primary" to={library ? `${libraryPath(library)}/add` : "/movies/add"}>
              <span className="btn-icon">{Icons.plus}</span>
              <span>Add movie</span>
            </Link>
          </>
        }
      />
      <div className="toolbar">
        <SearchInput value={q} onChange={setQ} placeholder="Filter movies…" />
        <Segmented<Filter>
          value={filter}
          onChange={setFilter}
          options={[
            { key: "all", label: "All" },
            { key: "missing", label: "Missing" },
            { key: "downloading", label: "Downloading" },
            { key: "downloaded", label: "Downloaded" },
            { key: "unmonitored", label: "Unmonitored" },
          ]}
        />
        <Segmented
          value={mode}
          onChange={setMode}
          options={[
            { key: "grid", label: Icons.grid, title: "Poster grid" },
            { key: "table", label: Icons.list, title: "Table" },
          ]}
        />
      </div>
      <QueryView query={movies}>
        {(all) => {
          if (!all.length)
            return (
              <EmptyState
                icon="🎬"
                title="No movies yet"
                hint="Add one, or approve a request."
                action={
                  <Link className="btn btn-primary" to={library ? `${libraryPath(library)}/add` : "/movies/add"}>
                    Add movie
                  </Link>
                }
              />
            );
          const list = apply(all);
          if (!list.length) return <EmptyState title="Nothing matches" hint="Try another filter." />;
          if (mode === "grid")
            return (
              <div className="poster-grid">
                {list.map((m) => (
                  <Link key={m.id} to={`/movies/${m.id}`} className={m.monitored ? "media-card" : "media-card unmonitored"}>
                    <div className="media-card-poster">
                      <Poster url={m.poster_url} title={m.title} />
                      <div className={`status-strip status-${m.status}`} />
                    </div>
                    <div className="media-card-meta">
                      <div className="media-card-title" title={m.title}>
                        {m.title}
                      </div>
                      <div className="media-card-sub">
                        <span className="muted small">{m.year ?? "—"}</span>
                        <MediaStatusBadge status={m.status} monitored={m.monitored} />
                      </div>
                    </div>
                  </Link>
                ))}
              </div>
            );
          return (
            <div className="table-wrap">
              <table className="table hover">
                <thead>
                  <tr>
                    <th>Title</th>
                    <th className="num">Year</th>
                    <th>Status</th>
                    <th className="hide-sm">Quality</th>
                    <th className="hide-sm">Profile</th>
                    <th className="num hide-sm">Size</th>
                  </tr>
                </thead>
                <tbody>
                  {list.map((m) => (
                    <tr key={m.id} onClick={() => navigate(`/movies/${m.id}`)} className={m.monitored ? "" : "dim"}>
                      <td>
                        <Link to={`/movies/${m.id}`} className="strong-link">
                          {m.title}
                        </Link>
                        {!m.monitored && <span className="muted small"> · unmonitored</span>}
                      </td>
                      <td className="num">{m.year ?? "—"}</td>
                      <td>
                        <MediaStatusBadge status={m.status} monitored={m.monitored} />
                      </td>
                      <td className="hide-sm">
                        <QualityTag quality={m.file?.quality} />
                      </td>
                      <td className="hide-sm">{profileName.get(m.quality_profile_id) ?? "—"}</td>
                      <td className="num hide-sm">{m.file ? formatBytes(m.file.size) : "—"}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          );
        }}
      </QueryView>
      {dupOpen && <DuplicatesDialog mediaType="movie" library={library} onClose={() => setDupOpen(false)} />}
      {renaming && <RenameDialog mediaType="movie" onClose={() => setRenaming(false)} />}
    </div>
  );
}

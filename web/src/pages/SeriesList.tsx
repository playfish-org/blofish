import { useMemo, useState } from "react";
import { Link, useNavigate } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api } from "../api/client";
import type { Series, Library } from "../api/types";
import DuplicatesDialog, { useDuplicates } from "../components/DuplicatesDialog";
import RenameDialog from "../components/RenameDialog";
import ScanFoldersButton from "../components/ScanFoldersButton";
import { Icons } from "../components/icons";
import { Badge, Button, EmptyState, PageHeader, Poster, Progress, QueryView, SearchInput, Segmented, type Tone } from "../components/ui";
import { libraryPath } from "../lib/libraries";
import { useViewMode } from "../lib/useViewMode";

type Filter = "all" | "missing" | "complete" | "continuing" | "ended" | "unmonitored";

export function seriesCompletion(s: Series): { tone: Tone; label: string; frac: number } {
  const frac = s.episode_count ? s.episode_file_count / s.episode_count : 0;
  // Counts only cover aired episodes, so a series that hasn't started has nothing missing yet.
  if (s.episode_count === 0) return { tone: "neutral", label: "upcoming", frac: 0 };
  if (s.episode_count > 0 && s.episode_file_count >= s.episode_count) return { tone: "good", label: "complete", frac: 1 };
  if (!s.monitored) return { tone: "neutral", label: "unmonitored", frac };
  return { tone: s.episode_file_count === 0 ? "bad" : "warn", label: "missing", frac };
}

/** All series, or one library's when `library` is given. */
export default function SeriesList({ library }: { library?: Library } = {}) {
  const navigate = useNavigate();
  const seriesAll = useQuery({ queryKey: ["series"], queryFn: api.series.list });
  // Only this library's titles: those in its root folders.
  const inLibrary = (x: Series) => !library || library.root_folders.some((r) => r.id === x.root_folder_id);
  const series = { ...seriesAll, data: seriesAll.data?.filter(inLibrary) } as typeof seriesAll;
  const profiles = useQuery({ queryKey: ["profiles"], queryFn: api.profiles.list });
  const [mode, setMode] = useViewMode("series");
  const [filter, setFilter] = useState<Filter>("all");
  const [q, setQ] = useState("");
  const [renaming, setRenaming] = useState(false);
  const [dupOpen, setDupOpen] = useState(false);
  const dups = useDuplicates("tv", library);
  const dupCount = dups.data?.length ?? 0;
  const profileName = useMemo(() => new Map(profiles.data?.map((p) => [p.id, p.name])), [profiles.data]);

  const apply = (list: Series[]) => {
    const needle = q.trim().toLowerCase();
    return list
      .filter((s) => {
        const complete = s.episode_count > 0 && s.episode_file_count >= s.episode_count;
        switch (filter) {
          case "missing":
            return !complete && s.monitored && s.episode_count > 0;
          case "complete":
            return complete;
          case "continuing":
          case "ended":
            return s.status === filter;
          case "unmonitored":
            return !s.monitored;
          default:
            return true;
        }
      })
      .filter((s) => !needle || s.title.toLowerCase().includes(needle))
      .sort((a, b) => a.title.localeCompare(b.title));
  };

  return (
    <div className="page">
      <PageHeader
        title={library?.name ?? "Series"}
        subtitle={
          series.data &&
          `${series.data.length} series · ${series.data.reduce((n, s) => n + s.episode_file_count, 0)} / ${series.data.reduce((n, s) => n + s.episode_count, 0)} episodes on disk`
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
            <Link className="btn btn-primary" to={library ? `${libraryPath(library)}/add` : "/tv/add"}>
              <span className="btn-icon">{Icons.plus}</span>
              <span>Add series</span>
            </Link>
          </>
        }
      />
      <div className="toolbar">
        <SearchInput value={q} onChange={setQ} placeholder="Filter series…" />
        <Segmented<Filter>
          value={filter}
          onChange={setFilter}
          options={[
            { key: "all", label: "All" },
            { key: "missing", label: "Missing" },
            { key: "complete", label: "Complete" },
            { key: "continuing", label: "Continuing" },
            { key: "ended", label: "Ended" },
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
      <QueryView query={series}>
        {(all) => {
          if (!all.length)
            return (
              <EmptyState
                icon="📺"
                title="No series yet"
                hint="Add one, or approve a request."
                action={
                  <Link className="btn btn-primary" to={library ? `${libraryPath(library)}/add` : "/tv/add"}>
                    Add series
                  </Link>
                }
              />
            );
          const list = apply(all);
          if (!list.length) return <EmptyState title="Nothing matches" hint="Try another filter." />;
          if (mode === "grid")
            return (
              <div className="poster-grid">
                {list.map((s) => {
                  const c = seriesCompletion(s);
                  return (
                    <Link key={s.id} to={`/tv/${s.id}`} className={s.monitored ? "media-card" : "media-card unmonitored"}>
                      <div className="media-card-poster">
                        <Poster url={s.poster_url} title={s.title} />
                      </div>
                      <Progress value={c.frac} tone={c.tone} />
                      <div className="media-card-meta">
                        <div className="media-card-title" title={s.title}>
                          {s.title}
                        </div>
                        <div className="media-card-sub">
                          <span className="muted small">{s.year ?? "—"}</span>
                          <span className="muted small">
                            {s.episode_file_count}/{s.episode_count}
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
                    <th>Title</th>
                    <th className="hide-sm">Status</th>
                    <th>Episodes</th>
                    <th className="hide-sm">Profile</th>
                  </tr>
                </thead>
                <tbody>
                  {list.map((s) => {
                    const c = seriesCompletion(s);
                    return (
                      <tr key={s.id} onClick={() => navigate(`/tv/${s.id}`)} className={s.monitored ? "" : "dim"}>
                        <td>
                          <Link to={`/tv/${s.id}`} className="strong-link">
                            {s.title}
                          </Link>{" "}
                          <span className="muted small">{s.year ?? ""}</span>
                        </td>
                        <td className="hide-sm">
                          <Badge tone={s.status === "continuing" ? "info" : "neutral"}>{s.status}</Badge>
                        </td>
                        <td className="episodes-cell">
                          <Progress value={c.frac} tone={c.tone} />
                          <span className="small muted nowrap">
                            {s.episode_file_count} / {s.episode_count}
                          </span>
                        </td>
                        <td className="hide-sm">{profileName.get(s.quality_profile_id) ?? "—"}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          );
        }}
      </QueryView>
      {dupOpen && <DuplicatesDialog mediaType="tv" library={library} onClose={() => setDupOpen(false)} />}
      {renaming && <RenameDialog mediaType="tv" onClose={() => setRenaming(false)} />}
    </div>
  );
}

import { useEffect, useRef } from "react";
import { Link, useSearchParams } from "react-router";
import { useInfiniteQuery } from "@tanstack/react-query";
import { api } from "../api/client";
import type { DiscoverItem, DiscoverPage, DiscoverTrendingType } from "../api/types";
import { CardStatusIcon } from "../components/status";
import { EmptyState, ErrorState, Loading, PageHeader, Poster, SearchInput, Segmented, Spinner, useDebounced } from "../components/ui";

export function DiscoverCard({ item }: { item: DiscoverItem }) {
  return (
    <Link to={`/discover/${item.media_type}/${item.tmdb_id}`} className="media-card">
      <div className="media-card-poster">
        <Poster url={item.poster_url} title={item.title} />
        <div className="media-card-badges">
          <span className={`type-chip type-${item.media_type}`}>{item.media_type === "movie" ? "Movie" : "Series"}</span>
          <CardStatusIcon item={item} />
        </div>
        {item.vote_average !== null && item.vote_average > 0 && (
          <span className="rating-chip" title="TMDB rating">
            ★ {item.vote_average.toFixed(1)}
          </span>
        )}
      </div>
      <div className="media-card-meta">
        <div className="media-card-title" title={item.title}>
          {item.title}
        </div>
        <div className="muted small">{item.year ?? "—"}</div>
      </div>
    </Link>
  );
}

export default function Discover() {
  const [params, setParams] = useSearchParams();
  const q = params.get("q") ?? "";
  const type = (params.get("type") as DiscoverTrendingType | null) ?? "all";
  const debounced = useDebounced(q.trim());

  const update = (patch: Record<string, string>) => {
    const next = new URLSearchParams(params);
    for (const [k, v] of Object.entries(patch)) {
      if (v && !(k === "type" && v === "all")) next.set(k, v);
      else next.delete(k);
    }
    setParams(next, { replace: true });
  };

  // Pages load as the bottom of the grid scrolls into view (TMDB serves 20 per page).
  const results = useInfiniteQuery({
    queryKey: debounced ? ["discover", "search-pages", debounced] : ["discover", "trending-pages", type],
    queryFn: ({ pageParam }): Promise<DiscoverPage> =>
      debounced ? api.discover.search(debounced, pageParam) : api.discover.trending(type, pageParam),
    initialPageParam: 1,
    getNextPageParam: (last) => (last.page < last.total_pages ? last.page + 1 : undefined),
  });
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = results;

  const sentinel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = sentinel.current;
    if (!el || !hasNextPage) return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries[0]?.isIntersecting && !isFetchingNextPage) void fetchNextPage();
      },
      { rootMargin: "600px" },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);

  // Rankings shift between page requests, so the same title can show up twice; keep the first.
  const seen = new Set<string>();
  const list = (results.data?.pages ?? [])
    .flatMap((p) => p.results)
    .filter((i) => type === "all" || i.media_type === type)
    .filter((i) => {
      const k = `${i.media_type}-${i.tmdb_id}`;
      if (seen.has(k)) return false;
      seen.add(k);
      return true;
    });

  return (
    <div className="page">
      <PageHeader title="Discover" subtitle={debounced ? `Results for “${debounced}”` : "What's trending this week"} />
      <div className="toolbar">
        <SearchInput value={q} onChange={(v) => update({ q: v })} placeholder="Search movies and series…" />
        <Segmented
          value={type}
          onChange={(v) => update({ type: v })}
          options={[
            { key: "all", label: "All" },
            { key: "movie", label: "Movies" },
            { key: "tv", label: "Series" },
          ]}
        />
      </div>
      {results.isPending ? (
        <Loading />
      ) : results.isError && !results.data ? (
        <ErrorState error={results.error} retry={() => void results.refetch()} />
      ) : !list.length && !hasNextPage ? (
        <EmptyState
          title={debounced ? "No matches" : "Nothing trending"}
          hint={debounced ? "Try a different title, or check the TMDB key in Settings." : "Is the TMDB API key set in Settings?"}
        />
      ) : (
        <>
          <div className="poster-grid">
            {list.map((i) => (
              <DiscoverCard key={`${i.media_type}-${i.tmdb_id}`} item={i} />
            ))}
          </div>
          <div ref={sentinel} className="load-more">
            {isFetchingNextPage ? (
              <Spinner />
            ) : results.isFetchNextPageError ? (
              <button className="btn" onClick={() => void fetchNextPage()}>
                Couldn't load more. Try again
              </button>
            ) : hasNextPage ? (
              <button className="btn" onClick={() => void fetchNextPage()}>
                Load more
              </button>
            ) : (
              <span className="muted small">That's everything.</span>
            )}
          </div>
        </>
      )}
    </div>
  );
}

import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api } from "../api/client";
import type { DiscoverDetail, MediaType } from "../api/types";
import { Icons } from "../components/icons";
import { DiscoverBadge, RequestStatusBadge } from "../components/status";
import { Badge, Button, Checkbox, EmptyState, Modal, Poster, QueryView } from "../components/ui";
import { useAuth } from "../lib/auth";
import { formatDate } from "../lib/format";
import { useApiMutation } from "../lib/mutation";

function SeasonPicker({ detail, onClose }: { detail: DiscoverDetail; onClose: () => void }) {
  const regular = detail.seasons.filter((s) => s.season > 0);
  const [picked, setPicked] = useState<Set<number>>(() => new Set(regular.map((s) => s.season)));
  const all = detail.seasons.length > 0 && detail.seasons.every((s) => picked.has(s.season));
  const allRegular = regular.every((s) => picked.has(s.season)) && !picked.has(0);
  const request = useRequest(detail, onClose);

  const toggle = (n: number, v: boolean) =>
    setPicked((p) => {
      const next = new Set(p);
      if (v) next.add(n);
      else next.delete(n);
      return next;
    });

  return (
    <Modal
      title={`Request ${detail.title}`}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="primary"
            disabled={picked.size === 0}
            loading={request.isPending}
            onClick={() => request.mutate(allRegular ? undefined : [...picked].sort((a, b) => a - b))}
          >
            Request {picked.size} season{picked.size === 1 ? "" : "s"}
          </Button>
        </>
      }
    >
      <Checkbox
        label={<strong>All seasons</strong>}
        hint="Includes future seasons when every regular season is selected"
        checked={all || allRegular}
        onChange={(v) => setPicked(new Set(v ? regular.map((s) => s.season) : []))}
      />
      <div className="season-pick-list">
        {detail.seasons.map((s) => (
          <Checkbox
            key={s.season}
            checked={picked.has(s.season)}
            onChange={(v) => toggle(s.season, v)}
            label={s.name || (s.season === 0 ? "Specials" : `Season ${s.season}`)}
            hint={`${s.episode_count} episodes${s.air_date ? ` · ${formatDate(s.air_date)}` : ""}`}
          />
        ))}
      </div>
    </Modal>
  );
}

function useRequest(detail: DiscoverDetail, onDone?: () => void) {
  return useApiMutation(
    (seasons: number[] | undefined) =>
      api.requests.create({ media_type: detail.media_type, tmdb_id: detail.tmdb_id, ...(seasons ? { seasons } : {}) }),
    {
      invalidate: [["discover"], ["requests"]],
      success: (r) => (r.status === "pending" ? `Requested ${r.title}. Waiting for approval.` : `Requested ${r.title}`),
      onSuccess: () => onDone?.(),
    },
  );
}

function DetailView({ d }: { d: DiscoverDetail }) {
  const { user, isAdmin } = useAuth();
  const navigate = useNavigate();
  const [picking, setPicking] = useState(false);
  const request = useRequest(d);
  const cancel = useApiMutation((id: number) => api.requests.remove(id), {
    invalidate: [["discover"], ["requests"]],
    success: "Request cancelled",
  });

  const req = d.request;
  // TV in the library can still get more seasons requested; a movie in the library cannot.
  const canRequest = !d.available && (!req || req.status === "declined") && (d.media_type === "tv" || d.library_id === null);
  const ownPending = req && req.status === "pending" && (req.user.id === user.id || isAdmin);
  const libPath = d.library_id !== null ? `/${d.media_type === "movie" ? "movies" : "tv"}/${d.library_id}` : null;

  return (
    <div className="detail">
      <div className="hero" style={d.backdrop_url ? { backgroundImage: `url(${d.backdrop_url})` } : undefined}>
        <div className="hero-shade" />
        <button className="hero-back icon-btn" onClick={() => navigate(-1)} aria-label="Back">
          {Icons.back}
        </button>
      </div>
      <div className="detail-body">
        <Poster url={d.poster_url} title={d.title} className="detail-poster" />
        <div className="detail-main">
          <div className="detail-badges">
            <span className={`type-chip type-${d.media_type}`}>{d.media_type === "movie" ? "Movie" : "TV"}</span>
            <DiscoverBadge item={d} />
          </div>
          <h1 className="detail-title">
            {d.title} {d.year && <span className="muted">({d.year})</span>}
          </h1>
          <div className="detail-facts">
            {d.vote_average !== null && d.vote_average > 0 && <span>★ {d.vote_average.toFixed(1)}</span>}
            {d.runtime && <span>{d.runtime} min</span>}
            {d.media_type === "tv" && d.seasons.length > 0 && (
              <span>
                {d.seasons.filter((s) => s.season > 0).length} season{d.seasons.filter((s) => s.season > 0).length === 1 ? "" : "s"}
              </span>
            )}
          </div>
          {d.genres.length > 0 && (
            <div className="chips">
              {d.genres.map((g) => (
                <span className="chip" key={g}>
                  {g}
                </span>
              ))}
            </div>
          )}
          <div className="detail-actions">
            {canRequest && (
              <Button
                variant="primary"
                icon={Icons.plus}
                loading={request.isPending}
                onClick={() => (d.media_type === "tv" && d.seasons.length > 0 ? setPicking(true) : request.mutate(undefined))}
              >
                Request
              </Button>
            )}
            {req && req.status !== "declined" && (
              <span className="request-note">
                <RequestStatusBadge status={req.status} />
                <span className="muted small">
                  by {req.user.username} · {formatDate(req.created_at)}
                  {req.seasons && ` · seasons ${req.seasons.join(", ")}`}
                </span>
              </span>
            )}
            {ownPending && (
              <Button variant="ghost" loading={cancel.isPending} onClick={() => cancel.mutate(req.id)}>
                Cancel request
              </Button>
            )}
            {isAdmin && libPath && (
              <Link className="btn btn-subtle" to={libPath}>
                Open in library
              </Link>
            )}
          </div>
          <p className="overview">{d.overview || <span className="muted">No overview available.</span>}</p>

          {d.media_type === "tv" && d.seasons.length > 0 && (
            <section className="section">
              <h2>Seasons</h2>
              <div className="season-cards">
                {d.seasons.map((s) => {
                  const requested = req && req.status !== "declined" && (req.seasons === null || req.seasons.includes(s.season));
                  return (
                    <div className="season-card" key={s.season}>
                      <div>
                        <strong>{s.name || `Season ${s.season}`}</strong>
                        <div className="muted small">
                          {s.episode_count} episodes{s.air_date ? ` · ${formatDate(s.air_date)}` : ""}
                        </div>
                      </div>
                      {d.available ? <Badge tone="good">in library</Badge> : requested ? <Badge tone="info">requested</Badge> : null}
                    </div>
                  );
                })}
              </div>
            </section>
          )}
        </div>
      </div>
      {picking && <SeasonPicker detail={d} onClose={() => setPicking(false)} />}
    </div>
  );
}

export default function DiscoverDetailPage() {
  const { mediaType, tmdbId } = useParams();
  const type: MediaType | null = mediaType === "movie" || mediaType === "tv" ? mediaType : null;
  const id = Number(tmdbId);
  const q = useQuery({
    queryKey: ["discover", "detail", type, id],
    queryFn: () => api.discover.detail(type!, id),
    enabled: !!type && Number.isFinite(id),
  });
  if (!type || !Number.isFinite(id)) return <EmptyState title="Unknown title" />;
  return <QueryView query={q}>{(d) => <DetailView d={d} />}</QueryView>;
}

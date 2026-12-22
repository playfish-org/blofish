import { useState } from "react";
import { Link, useSearchParams } from "react-router";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { api } from "../api/client";
import type { HistoryEvent, QueueItem } from "../api/types";
import { Icons } from "../components/icons";
import { DownloadStatusBadge, QualityTag } from "../components/status";
import { Badge, ConfirmDialog, EmptyState, PageHeader, Pagination, Progress, QueryView, Tabs, type Tone } from "../components/ui";
import { formatBytes, formatDateTime, formatEta, formatPercent, formatRelative, formatSpeed } from "../lib/format";
import { useApiMutation } from "../lib/mutation";

type Tab = "queue" | "history" | "blocklist";

function mediaLink(i: { movie_id: number | null; series_id: number | null }): string | null {
  if (i.movie_id !== null) return `/movies/${i.movie_id}`;
  if (i.series_id !== null) return `/tv/${i.series_id}`;
  return null;
}

function QueueTab() {
  const q = useQuery({ queryKey: ["queue"], queryFn: api.queue.list, refetchInterval: 3000 });
  const [removing, setRemoving] = useState<QueueItem | null>(null);
  const remove = useApiMutation(
    (v: { id: number; blocklist: boolean; files: boolean }) => api.queue.remove(v.id, v.blocklist, v.files),
    { invalidate: [["queue"], ["blocklist"]], success: "Removed from queue", onSuccess: () => setRemoving(null) },
  );
  return (
    <QueryView query={q}>
      {(items) =>
        items.length === 0 ? (
          <EmptyState icon="💤" title="Queue is empty" hint="Nothing downloading right now." />
        ) : (
          <>
            <div className="queue-list">
              {items.map((i) => {
                const href = mediaLink(i);
                const tone: Tone = i.status === "failed" ? "bad" : i.status === "importing" ? "accent" : i.progress >= 1 ? "good" : "info";
                return (
                  <div className={`queue-item ${i.status === "failed" ? "failed" : ""}`} key={i.id}>
                    <div className="queue-top">
                      <div className="queue-titles">
                        {href ? (
                          <Link to={href} className="strong-link">
                            {i.media_title}
                          </Link>
                        ) : (
                          <strong>{i.media_title}</strong>
                        )}
                        <div className="muted small release-name" title={i.title}>
                          {i.title}
                        </div>
                      </div>
                      <button className="icon-btn" title="Remove" onClick={() => setRemoving(i)}>
                        {Icons.trash}
                      </button>
                    </div>
                    <Progress value={i.progress} tone={tone} />
                    <div className="queue-meta">
                      <DownloadStatusBadge status={i.status} />
                      <QualityTag quality={i.quality} />
                      <span>{formatPercent(i.progress)}</span>
                      <span>
                        {formatBytes(i.size * i.progress)} / {formatBytes(i.size)}
                      </span>
                      {i.status === "downloading" && (
                        <>
                          <span>↓ {formatSpeed(i.download_rate)}</span>
                          <span>ETA {formatEta(i.eta)}</span>
                        </>
                      )}
                      {i.torrent_state && <span className="muted hide-sm">{i.torrent_state}</span>}
                      {i.indexer && <span className="muted hide-sm">{i.indexer}</span>}
                    </div>
                    {i.error && <div className="queue-error">{i.error}</div>}
                  </div>
                );
              })}
            </div>
            {removing && (
              <ConfirmDialog
                title="Remove from queue?"
                message={
                  <>
                    Remove <strong>{removing.title}</strong> from the torrent client.
                  </>
                }
                confirmLabel="Remove"
                options={[
                  { key: "blocklist", label: "Blocklist this release", hint: "Never grab it again and search for another one", default: removing.status === "failed" },
                  { key: "files", label: "Delete downloaded files" , default: true},
                ]}
                loading={remove.isPending}
                onConfirm={(o) => remove.mutate({ id: removing.id, blocklist: o.blocklist ?? false, files: o.files ?? false })}
                onClose={() => setRemoving(null)}
              />
            )}
          </>
        )
      }
    </QueryView>
  );
}

const eventTone: Record<HistoryEvent, Tone> = {
  grabbed: "info",
  imported: "good",
  download_failed: "bad",
  deleted: "neutral",
  requested: "accent",
  approved: "good",
  declined: "warn",
  found: "accent",
  missing: "bad",
  renamed: "neutral",
  moved: "neutral",
  seeded: "neutral",
};
const EVENTS = Object.keys(eventTone) as HistoryEvent[];

function HistoryTab() {
  const [page, setPage] = useState(1);
  const [event, setEvent] = useState<HistoryEvent | "">("");
  const q = useQuery({
    queryKey: ["history", page, event],
    queryFn: () => api.history(page, 50, event || undefined),
    placeholderData: keepPreviousData,
  });
  return (
    <>
      <div className="toolbar">
        <select
          value={event}
          onChange={(e) => {
            setEvent(e.target.value as HistoryEvent | "");
            setPage(1);
          }}
          aria-label="Event filter"
        >
          <option value="">All events</option>
          {EVENTS.map((e) => (
            <option key={e} value={e}>
              {e.replace("_", " ")}
            </option>
          ))}
        </select>
      </div>
      <QueryView query={q}>
        {(data) =>
          data.items.length === 0 ? (
            <EmptyState icon="📜" title="No history yet" />
          ) : (
            <>
              <div className="table-wrap">
                <table className="table">
                  <thead>
                    <tr>
                      <th>Event</th>
                      <th>Title</th>
                      <th className="hide-sm">Details</th>
                      <th className="num">When</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.items.map((h) => {
                      const href = mediaLink(h);
                      return (
                        <tr key={h.id}>
                          <td>
                            <Badge tone={eventTone[h.event]}>{h.event.replace("_", " ")}</Badge>
                          </td>
                          <td>{href ? <Link to={href} className="strong-link">{h.title}</Link> : h.title}</td>
                          <td className="hide-sm muted small break">{h.message}</td>
                          <td className="num nowrap" title={formatDateTime(h.created_at)}>
                            {formatRelative(h.created_at)}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
              <Pagination page={data.page} pageSize={data.page_size} total={data.total} onChange={setPage} />
            </>
          )
        }
      </QueryView>
    </>
  );
}

function BlocklistTab() {
  const q = useQuery({ queryKey: ["blocklist"], queryFn: api.blocklist.list });
  const remove = useApiMutation((id: number) => api.blocklist.remove(id), { invalidate: [["blocklist"]], success: "Removed from blocklist" });
  return (
    <QueryView query={q}>
      {(items) =>
        items.length === 0 ? (
          <EmptyState icon="🚫" title="Blocklist is empty" hint="Releases you remove with “blocklist” end up here." />
        ) : (
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>Release</th>
                  <th className="hide-sm">Indexer</th>
                  <th className="num">Added</th>
                  <th className="col-actions" aria-label="Actions" />
                </tr>
              </thead>
              <tbody>
                {items.map((b) => (
                  <tr key={b.id}>
                    <td className="break">{b.title}</td>
                    <td className="hide-sm">{b.indexer}</td>
                    <td className="num nowrap">{formatRelative(b.created_at)}</td>
                    <td className="col-actions">
                      <button className="icon-btn" title="Remove from blocklist" onClick={() => remove.mutate(b.id)}>
                        {Icons.trash}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )
      }
    </QueryView>
  );
}

export default function Activity() {
  const [params, setParams] = useSearchParams();
  const tab = (params.get("tab") as Tab | null) ?? "queue";
  return (
    <div className="page">
      <PageHeader title="Activity" />
      <Tabs<Tab>
        tabs={[
          { key: "queue", label: "Queue" },
          { key: "history", label: "History" },
          { key: "blocklist", label: "Blocklist" },
        ]}
        active={tab}
        onChange={(t) => setParams(t === "queue" ? {} : { tab: t }, { replace: true })}
      />
      {tab === "queue" ? <QueueTab /> : tab === "history" ? <HistoryTab /> : <BlocklistTab />}
    </div>
  );
}

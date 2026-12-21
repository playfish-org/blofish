import type { DiscoverItem, DownloadStatus, Episode, MovieStatus, Quality, RequestStatus, TorrentInfo } from "../api/types";
import { Badge, type Tone } from "./ui";

const movieTone: Record<MovieStatus, Tone> = { missing: "bad", downloading: "info", downloaded: "good" };

export function MediaStatusBadge({ status, monitored = true }: { status: MovieStatus | Episode["status"]; monitored?: boolean }) {
  if (status === "unaired") return <Badge tone="neutral">unaired</Badge>;
  const tone = status === "missing" && !monitored ? "neutral" : movieTone[status];
  return <Badge tone={tone}>{status}</Badge>;
}

const reqTone: Record<RequestStatus, Tone> = { pending: "warn", approved: "info", declined: "bad", available: "good" };
export function RequestStatusBadge({ status }: { status: RequestStatus }) {
  return <Badge tone={reqTone[status]}>{status === "approved" ? "requested" : status}</Badge>;
}

/** The Seerr-style state of a title: available / requested / pending / in library. */
export function discoverState(item: DiscoverItem): { label: string; tone: Tone } | null {
  if (item.available) return { label: "Available", tone: "good" };
  if (item.request?.status === "pending") return { label: "Pending", tone: "warn" };
  if (item.request?.status === "approved") return { label: "Requested", tone: "info" };
  if (item.library_id !== null) return { label: "In library", tone: "accent" };
  if (item.request?.status === "declined") return { label: "Declined", tone: "bad" };
  return null;
}

export function DiscoverBadge({ item }: { item: DiscoverItem }) {
  const s = discoverState(item);
  return s ? <Badge tone={s.tone}>{s.label}</Badge> : null;
}

const dlTone: Record<DownloadStatus, Tone> = {
  queued: "neutral",
  downloading: "info",
  importing: "accent",
  imported: "good",
  failed: "bad",
  removed: "neutral",
};
export function DownloadStatusBadge({ status }: { status: DownloadStatus }) {
  return <Badge tone={dlTone[status]}>{status}</Badge>;
}

const tsTone: Record<TorrentInfo["state"], Tone> = {
  metadata: "neutral",
  checking: "warn",
  downloading: "info",
  seeding: "good",
  paused: "neutral",
  completed: "good",
  error: "bad",
};
export function TorrentStateBadge({ state }: { state: TorrentInfo["state"] }) {
  return <Badge tone={tsTone[state]}>{state}</Badge>;
}

export function QualityTag({ quality }: { quality: Quality | null | undefined }) {
  if (!quality) return <span className="muted">—</span>;
  return (
    <span className="quality-tag" title={`${quality.source} · ${quality.resolution || "?"}p`}>
      {quality.name}
    </span>
  );
}

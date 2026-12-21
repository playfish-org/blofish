import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../api/client";
import type { Duplicate, MediaType } from "../api/types";
import { formatBytes } from "../lib/format";
import { useApiMutation } from "../lib/mutation";
import { useToast } from "../lib/toast";
import { Icons } from "./icons";
import { Button, Checkbox, Modal } from "./ui";

/** The duplicate copies of one media type, as the last library scan found them. */
export function useDuplicates(mediaType: MediaType) {
  const q = useQuery({ queryKey: ["library", "duplicates"], queryFn: api.library.duplicates, staleTime: 60_000 });
  return { ...q, data: q.data?.filter((d) => d.media_type === mediaType) };
}

/**
 * Lists folders and files that are another copy of something in the library, next to the copy
 * the library keeps, and deletes the chosen ones from disk. Copies of a better quality than the
 * kept one start unticked.
 */
export default function DuplicatesDialog({ mediaType, onClose }: { mediaType: MediaType; onClose: () => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const dups = useDuplicates(mediaType);
  const list = dups.data ?? [];
  // Ticked by default unless the copy is better than the one kept.
  const [picked, setPicked] = useState<Record<string, boolean>>({});
  const isPicked = (d: Duplicate) => picked[d.path] ?? !d.better;
  const chosen = list.filter(isPicked);
  const bytes = chosen.reduce((n, d) => n + d.size, 0);
  const [confirming, setConfirming] = useState(false);

  const del = useApiMutation(() => api.library.deleteDuplicates(chosen.map((d) => d.path)), {
    onSuccess: (r) => {
      void qc.invalidateQueries({ queryKey: ["library"] });
      void qc.invalidateQueries({ queryKey: ["history"] });
      if (r.deleted) toast.success(`Deleted ${r.deleted} ${r.deleted === 1 ? "copy" : "copies"}, freed ${formatBytes(r.freed)}`);
      for (const f of r.failed) toast.error(`${f.path}: ${f.error}`);
      setConfirming(false);
      if (!r.failed.length) onClose();
    },
  });

  return (
    <Modal
      wide
      title={`Duplicate ${mediaType === "movie" ? "movies" : "series"}`}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={confirming ? () => setConfirming(false) : onClose}>
            {confirming ? "Back" : "Cancel"}
          </Button>
          {confirming ? (
            <Button variant="danger" icon={Icons.trash} loading={del.isPending} onClick={() => del.mutate()}>
              Delete {chosen.length} permanently
            </Button>
          ) : (
            <Button variant="danger" icon={Icons.trash} disabled={!chosen.length} onClick={() => setConfirming(true)}>
              Delete {chosen.length} ({formatBytes(bytes)})
            </Button>
          )}
        </>
      }
    >
      {confirming ? (
        <p>
          {chosen.length} {chosen.length === 1 ? "copy" : "copies"} ({formatBytes(bytes)}) will be deleted from disk. This can't be undone. The
          copies the library uses aren't touched.
        </p>
      ) : (
        <>
          <p className="muted small">
            These folders and files are another copy of something already in the library, so the library scan left them out. Argus keeps one
            copy of each title; the other copies only take up space. Copies of a better quality than the one kept start unticked.
          </p>
          {dups.isLoading && <p className="muted">Loading…</p>}
          {dups.data && !list.length && <p>No duplicates. (The list comes from the last library scan.)</p>}
          {list.length > 1 && (
            <div className="rename-bar">
              <Checkbox
                label={`All ${list.length}`}
                checked={chosen.length === list.length}
                onChange={(v) => setPicked(Object.fromEntries(list.map((d) => [d.path, v])))}
              />
            </div>
          )}
          <ul className="rename-list">
            {list.map((d) => (
              <li key={d.path} className={isPicked(d) ? undefined : "skipped"}>
                <Checkbox
                  label={<strong>{d.kept.title}</strong>}
                  checked={isPicked(d)}
                  onChange={(v) => setPicked((p) => ({ ...p, [d.path]: v }))}
                />
                <div className="rename-changes">
                  <div className="dup-row">
                    <span className="rename-kind">Delete</span>
                    <span className="rename-to">
                      {d.name}
                      {d.is_dir ? "/" : ""}
                    </span>
                    <span className="muted">
                      {[d.quality, formatBytes(d.size), d.is_dir && d.videos !== 1 ? `${d.videos} videos` : null].filter(Boolean).join(" · ")}
                    </span>
                  </div>
                  <div className="dup-row">
                    <span className="rename-kind">Keep</span>
                    <span className="rename-from">{(d.kept.file_path ?? d.kept.path).replace(/^.*\/([^/]+\/[^/]+)$/, "$1")}</span>
                    <span className="muted">{[d.kept.quality, d.kept.size != null ? formatBytes(d.kept.size) : null].filter(Boolean).join(" · ")}</span>
                  </div>
                  {d.better && <div className="rename-problem">This copy is a better quality than the one the library keeps.</div>}
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
    </Modal>
  );
}

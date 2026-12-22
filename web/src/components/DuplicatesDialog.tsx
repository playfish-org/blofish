import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../api/client";
import type { Duplicate, Library, MediaType } from "../api/types";
import { formatBytes } from "../lib/format";
import { useApiMutation } from "../lib/mutation";
import { useToast } from "../lib/toast";
import { Icons } from "./icons";
import { Button, Checkbox, Modal } from "./ui";

/** The duplicate copies of one media type (in one library's root folders, when given), as the
 *  last library scan found them. */
export function useDuplicates(mediaType: MediaType, library?: Library) {
  const q = useQuery({ queryKey: ["library", "duplicates"], queryFn: api.library.duplicates, staleTime: 60_000 });
  const inLibrary = (d: Duplicate) => !library || library.root_folders.some((r) => d.path.startsWith(`${r.path}/`));
  return { ...q, data: q.data?.filter((d) => d.media_type === mediaType && inLibrary(d)) };
}

/**
 * Lists folders and files that are another copy of something in the library, next to the copy
 * the library keeps, and deletes the chosen ones from disk. Copies of a better quality than the
 * kept one start unticked. For a movie, "Keep this copy" swaps: the library takes this copy and
 * the one it had is deleted.
 */
export default function DuplicatesDialog({ mediaType, library, onClose }: { mediaType: MediaType; library?: Library; onClose: () => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const dups = useDuplicates(mediaType, library);
  const list = dups.data ?? [];
  // Ticked by default unless the copy is better than the one kept.
  const [picked, setPicked] = useState<Record<string, boolean>>({});
  const isPicked = (d: Duplicate) => picked[d.path] ?? !d.better;
  const chosen = list.filter(isPicked);
  const bytes = chosen.reduce((n, d) => n + d.size, 0);
  const [confirming, setConfirming] = useState(false);
  // The copy whose "Keep this copy" was pressed, waiting for the second click.
  const [keeping, setKeeping] = useState<string | null>(null);
  const keep = useApiMutation((path: string) => api.library.keepDuplicate(path), {
    success: (r) => `${r.title} now uses the ${r.quality} copy`,
    onSuccess: () => {
      setKeeping(null);
      for (const key of [["library"], ["movies"], ["history"]]) void qc.invalidateQueries({ queryKey: key });
    },
  });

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
                  {d.media_type === "movie" && (
                    <div className="inline-actions">
                      {keeping === d.path ? (
                        <>
                          <span className="small">
                            Move this copy into {d.kept.path.slice(d.kept.path.lastIndexOf("/") + 1)} and delete the one the library has now?
                          </span>
                          <Button variant="danger" loading={keep.isPending} onClick={() => keep.mutate(d.path)}>
                            Keep this copy
                          </Button>
                          <Button variant="ghost" onClick={() => setKeeping(null)}>
                            Cancel
                          </Button>
                        </>
                      ) : (
                        <Button variant={d.better ? "primary" : "subtle"} onClick={() => setKeeping(d.path)}>
                          Keep this copy instead
                        </Button>
                      )}
                    </div>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
    </Modal>
  );
}

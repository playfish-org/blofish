import { useState } from "react";

export type ViewMode = "grid" | "table";

/** Grid/table toggle remembered per page in localStorage (best effort). */
export function useViewMode(key: string, fallback: ViewMode = "grid") {
  const storageKey = `argus.view.${key}`;
  const [mode, setMode] = useState<ViewMode>(() => {
    try {
      const v = localStorage.getItem(storageKey);
      return v === "grid" || v === "table" ? v : fallback;
    } catch {
      return fallback;
    }
  });
  const set = (m: ViewMode) => {
    setMode(m);
    try {
      localStorage.setItem(storageKey, m);
    } catch {
      /* ignore */
    }
  };
  return [mode, set] as const;
}

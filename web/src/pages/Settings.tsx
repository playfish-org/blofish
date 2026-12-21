import { useDeferredValue, useState, type ReactNode } from "react";
import { Navigate, useNavigate, useParams } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../api/client";
import type { ColonReplacement, MediaType, MultiEpisodeStyle, Quality, QualityProfile, Role, Settings, TestResult, TestTarget, User } from "../api/types";
import { Icons } from "../components/icons";
import { Badge, Button, ConfirmDialog, EmptyState, Field, Modal, PageHeader, QueryView, Tabs, Toggle } from "../components/ui";
import { useAuth } from "../lib/auth";
import { errorMessage, formatBytes, formatDate, formatRelative } from "../lib/format";
import { useApiMutation } from "../lib/mutation";
import { useToast } from "../lib/toast";
import { TestResultNote } from "./Indexers";

const TABS = [
  { key: "general", label: "General" },
  { key: "torrent", label: "Torrent client" },
  { key: "plex", label: "Plex" },
  { key: "media", label: "Media management" },
  { key: "profiles", label: "Quality profiles" },
  { key: "hunter", label: "Hunter" },
  { key: "users", label: "Users" },
] as const;
type TabKey = (typeof TABS)[number]["key"];

// ---------- Settings-object tabs (general / torrent / plex / hunter) ----------

type Draft = Partial<Settings>;

function useSettingsForm() {
  const qc = useQueryClient();
  const toast = useToast();
  const q = useQuery({ queryKey: ["settings"], queryFn: api.settings.get });
  const [draft, setDraft] = useState<Draft>({});
  const [testResult, setTestResult] = useState<TestResult | null>(null);
  const [testTarget, setTestTarget] = useState<TestTarget | null>(null);
  const [testing, setTesting] = useState(false);
  const dirty = Object.keys(draft).length > 0;
  const value: Settings | undefined = q.data ? { ...q.data, ...draft } : undefined;

  const save = useApiMutation((s: Settings) => api.settings.save(s), {
    success: "Settings saved",
    onSuccess: (s) => {
      qc.setQueryData(["settings"], s);
      setDraft({});
      void qc.invalidateQueries({ queryKey: ["system"] });
    },
  });

  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setDraft((d) => ({ ...d, [k]: v }));

  // Test endpoints use the *saved* settings, so save pending edits first.
  const test = async (target: TestTarget) => {
    if (!value) return;
    setTesting(true);
    setTestResult(null);
    setTestTarget(target);
    try {
      if (dirty) await save.mutateAsync(value);
      setTestResult(await api.settings.test(target));
    } catch (e) {
      if (!dirty) toast.error(errorMessage(e));
    } finally {
      setTesting(false);
    }
  };

  return { q, value, dirty, set, save, test, testing, testResult, testTarget, reset: () => setDraft({}) };
}

function SettingsShell({
  form,
  children,
}: {
  form: ReturnType<typeof useSettingsForm>;
  children: (s: Settings) => ReactNode;
}) {
  return (
    <QueryView query={form.q}>
      {() => (
        <form
          className="settings-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (form.value) form.save.mutate(form.value);
          }}
        >
          {children(form.value!)}
          <div className="form-actions">
            {form.dirty && (
              <Button variant="ghost" onClick={form.reset}>
                Discard
              </Button>
            )}
            <Button type="submit" variant="primary" disabled={!form.dirty} loading={form.save.isPending}>
              Save
            </Button>
          </div>
        </form>
      )}
    </QueryView>
  );
}

const num = (v: string) => (v === "" ? 0 : Math.max(0, Math.floor(Number(v)) || 0));

function TestButton({ form, target }: { form: ReturnType<typeof useSettingsForm>; target: TestTarget }) {
  return (
    <>
      <Button loading={form.testing} onClick={() => void form.test(target)} title={form.dirty ? "Saves, then tests" : undefined}>
        {form.dirty ? "Save & test" : "Test"}
      </Button>
    </>
  );
}

const REGIONS: [string, string][] = [
  ["AR", "Argentina"], ["AU", "Australia"], ["AT", "Austria"], ["BE", "Belgium"], ["BR", "Brazil"], ["CA", "Canada"],
  ["CL", "Chile"], ["CO", "Colombia"], ["CZ", "Czechia"], ["DK", "Denmark"], ["FI", "Finland"], ["FR", "France"],
  ["DE", "Germany"], ["GR", "Greece"], ["HK", "Hong Kong"], ["HU", "Hungary"], ["IS", "Iceland"], ["IN", "India"],
  ["ID", "Indonesia"], ["IE", "Ireland"], ["IL", "Israel"], ["IT", "Italy"], ["JP", "Japan"], ["MY", "Malaysia"],
  ["MX", "Mexico"], ["NL", "Netherlands"], ["NZ", "New Zealand"], ["NO", "Norway"], ["PH", "Philippines"], ["PL", "Poland"],
  ["PT", "Portugal"], ["RO", "Romania"], ["SG", "Singapore"], ["ZA", "South Africa"], ["KR", "South Korea"], ["ES", "Spain"],
  ["SE", "Sweden"], ["CH", "Switzerland"], ["TW", "Taiwan"], ["TH", "Thailand"], ["TR", "Türkiye"], ["UA", "Ukraine"],
  ["AE", "United Arab Emirates"], ["GB", "United Kingdom"], ["US", "United States"],
];

function GeneralTab() {
  const form = useSettingsForm();
  return (
    <SettingsShell form={form}>
      {(s) => (
        <>
          <section className="panel">
            <h3>Metadata</h3>
            <div className="form-grid">
              <Field
                label="TMDB API key"
                wide
                hint={
                  s.tmdb_built_in_key
                    ? "Optional. Argus has a key built in; enter your own only to use it instead."
                    : "A v3 API key or a v4 read access token from themoviedb.org"
                }
              >
                <div className="input-row">
                  <input value={s.tmdb_api_key} placeholder={s.tmdb_built_in_key ? "Using the built-in key" : undefined} onChange={(e) => form.set("tmdb_api_key", e.target.value)} spellCheck={false} autoComplete="off" />
                  <TestButton form={form} target="tmdb" />
                </div>
              </Field>
              <Field label="Region" hint="Used for age ratings, release dates and where to stream">
                <select value={s.region} onChange={(e) => form.set("region", e.target.value)}>
                  {!REGIONS.some(([code]) => code === s.region) && <option value={s.region}>{s.region || "Not set"}</option>}
                  {REGIONS.map(([code, name]) => (
                    <option key={code} value={code}>
                      {name} ({code})
                    </option>
                  ))}
                </select>
              </Field>
            </div>
            {form.testTarget === "tmdb" && <TestResultNote result={form.testResult} />}
          </section>
          <section className="panel">
            <h3>Cloudflare bot checks</h3>
            <p className="muted small">
              Some sites hide behind Cloudflare's or DDoS-Guard's bot check. Argus can get past it with{" "}
              <a href="https://github.com/FlareSolverr/FlareSolverr" target="_blank" rel="noreferrer noopener">
                FlareSolverr
              </a>
              , a small service that opens the page in a real browser. It is only used when a site asks for the check. The
              docker-compose file runs one at <code>http://flaresolverr:8191</code>.
            </p>
            <div className="form-grid">
              <Field label="FlareSolverr URL" wide hint="Leave empty to turn it off">
                <div className="input-row">
                  <input value={s.flaresolverr_url} onChange={(e) => form.set("flaresolverr_url", e.target.value)} inputMode="url" placeholder="http://flaresolverr:8191" />
                  <TestButton form={form} target="flaresolverr" />
                </div>
              </Field>
            </div>
            {form.testTarget === "flaresolverr" && <TestResultNote result={form.testResult} />}
          </section>
          <section className="panel">
            <h3>Downloads &amp; import</h3>
            <div className="form-grid">
              <Field label="Import mode" hint="Hardlink keeps seeding without using extra space (same filesystem needed)">
                <select value={s.import_mode} onChange={(e) => form.set("import_mode", e.target.value as Settings["import_mode"])}>
                  <option value="hardlink">Hardlink</option>
                  <option value="copy">Copy</option>
                  <option value="move">Move</option>
                </select>
              </Field>
              <Field label="Minimum seeders" hint="Releases with fewer seeders are rejected">
                <input type="number" min={0} value={s.min_seeders} onChange={(e) => form.set("min_seeders", num(e.target.value))} />
              </Field>
              <Field label="RSS sync interval (minutes)" hint="0 disables RSS sync">
                <input type="number" min={0} value={s.rss_interval_minutes} onChange={(e) => form.set("rss_interval_minutes", num(e.target.value))} />
              </Field>
            </div>
          </section>
          <section className="panel">
            <h3>Requests</h3>
            <Toggle
              checked={s.auto_approve_admin_requests}
              onChange={(v) => form.set("auto_approve_admin_requests", v)}
              label="Auto-approve requests made by admins"
            />
          </section>
        </>
      )}
    </SettingsShell>
  );
}

function TorrentTab() {
  const form = useSettingsForm();
  return (
    <SettingsShell form={form}>
      {(s) => (
        <section className="panel">
          <h3>argus-torrent daemon</h3>
          <div className="form-grid">
            <Field label="URL" wide hint="e.g. http://argus-torrent:9091">
              <input value={s.torrent_url} onChange={(e) => form.set("torrent_url", e.target.value)} inputMode="url" />
            </Field>
            <Field label="API key" wide hint="Leave empty: Argus uses the key the torrent client created for itself. Fill in only if you set ARGUS_TORRENT_API_KEY.">
              <input value={s.torrent_api_key} placeholder="Automatic" onChange={(e) => form.set("torrent_api_key", e.target.value)} spellCheck={false} autoComplete="off" />
            </Field>
          </div>
          <div className="inline-actions">
            <TestButton form={form} target="torrent" />
          </div>
          <TestResultNote result={form.testResult} />
        </section>
      )}
    </SettingsShell>
  );
}

function PlexTab() {
  const form = useSettingsForm();
  return (
    <SettingsShell form={form}>
      {(s) => (
        <section className="panel">
          <h3>Plex Media Server</h3>
          <p className="muted small">Argus asks Plex to refresh the matching library section after each import. Leave the URL empty to disable.</p>
          <div className="form-grid">
            <Field label="URL" wide hint="e.g. http://192.168.1.10:32400">
              <input value={s.plex_url} onChange={(e) => form.set("plex_url", e.target.value)} inputMode="url" />
            </Field>
            <Field label="Token" wide hint="Your X-Plex-Token">
              <input value={s.plex_token} onChange={(e) => form.set("plex_token", e.target.value)} spellCheck={false} autoComplete="off" />
            </Field>
          </div>
          <div className="inline-actions">
            <TestButton form={form} target="plex" />
          </div>
          <TestResultNote result={form.testResult} />
        </section>
      )}
    </SettingsShell>
  );
}

function HunterTab() {
  const form = useSettingsForm();
  return (
    <SettingsShell form={form}>
      {(s) => (
        <section className="panel">
          <h3>The hunter</h3>
          <p className="muted small">
            Periodically picks a few missing items and cutoff upgrades and searches for them, rate-limited so the indexers don't get angry.
          </p>
          <Toggle checked={s.hunter_enabled} onChange={(v) => form.set("hunter_enabled", v)} label="Enabled" />
          <div className="form-grid spaced">
            <Field label="Run every (minutes)">
              <input type="number" min={1} value={s.hunter_interval_minutes} disabled={!s.hunter_enabled} onChange={(e) => form.set("hunter_interval_minutes", num(e.target.value))} />
            </Field>
            <Field label="Max searches per hour">
              <input type="number" min={0} value={s.hunter_max_searches_per_hour} disabled={!s.hunter_enabled} onChange={(e) => form.set("hunter_max_searches_per_hour", num(e.target.value))} />
            </Field>
            <Field label="Missing items per run">
              <input type="number" min={0} value={s.hunter_missing_per_run} disabled={!s.hunter_enabled} onChange={(e) => form.set("hunter_missing_per_run", num(e.target.value))} />
            </Field>
            <Field label="Upgrades per run">
              <input type="number" min={0} value={s.hunter_upgrades_per_run} disabled={!s.hunter_enabled} onChange={(e) => form.set("hunter_upgrades_per_run", num(e.target.value))} />
            </Field>
          </div>
        </section>
      )}
    </SettingsShell>
  );
}

// ---------- Media management ----------

function UnmatchedList() {
  const q = useQuery({ queryKey: ["library", "unmatched"], queryFn: api.library.unmatched });
  const [open, setOpen] = useState(false);
  const list = q.data ?? [];
  if (list.length === 0) return null;
  return (
    <details className="unmatched" open={open} onToggle={(e) => setOpen((e.target as HTMLDetailsElement).open)}>
      <summary>
        {list.length} {list.length === 1 ? "item" : "items"} the last scan could not add
      </summary>
      <p className="muted small">
        Rename a folder to “Title (Year)”, or add a TMDB id to it like “Alien (1979) {"{tmdb-348}"}”, and scan again. Names it could not
        match are retried once a day.
      </p>
      <div className="table-wrap">
        <table className="table">
          <thead>
            <tr>
              <th>Name</th>
              <th>Type</th>
              <th>Why</th>
            </tr>
          </thead>
          <tbody>
            {list.map((u) => (
              <tr key={u.path}>
                <td className="unmatched-name" title={u.path}>
                  {u.name}
                </td>
                <td>
                  <span className={`type-chip type-${u.media_type}`}>{u.media_type === "movie" ? "Movie" : "TV"}</span>
                </td>
                <td className="muted small">{u.reason}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
  );
}

function LibraryScanPanel() {
  const form = useSettingsForm();
  const status = useQuery({ queryKey: ["system", "status"], queryFn: api.system.status, refetchInterval: 5000 });
  const task = status.data?.tasks.find((t) => t.name === "library_scan");
  const scan = useApiMutation(() => api.system.runTask("library_scan"), { invalidate: [["system"]], success: "Scan started" });
  const qc = useQueryClient();
  const running = !!task?.running;
  const [wasRunning, setWasRunning] = useState(running);
  if (wasRunning !== running) {
    // Adjust state while rendering (React's pattern for reacting to a prop change).
    setWasRunning(running);
    if (!running) void qc.invalidateQueries({ queryKey: ["library", "unmatched"] });
  }
  return (
    <SettingsShell form={form}>
      {(s) => (
        <section className="panel">
          <h3>Library scan</h3>
          <p className="muted small">
            Argus checks the root folders for files added or deleted outside it, so it knows what you already have and never downloads it
            twice. Network shares don't announce changes, so the scan runs on a timer.
          </p>
          <div className="form-grid">
            <Field label="Scan every (minutes)" hint="0 turns the timed scan off">
              <input type="number" min={0} value={s.library_scan_interval_minutes} onChange={(e) => form.set("library_scan_interval_minutes", num(e.target.value))} />
            </Field>
          </div>
          <Toggle
            checked={s.library_scan_add_new}
            onChange={(v) => form.set("library_scan_add_new", v)}
            label="Add folders Argus doesn't know, matched on TMDB by name, e.g. “Alien (1979)”"
          />
          <p className="muted small">
            Movies found this way are added unmonitored, so Argus doesn't hunt for upgrades. Series found this way get new episodes only.
          </p>
          <UnmatchedList />
          <div className="inline-actions">
            <Button icon={Icons.refresh} loading={scan.isPending || task?.running} onClick={() => scan.mutate()}>
              Scan now
            </Button>
            {task?.last_result && (
              <span className="muted small">
                Last scan{task.last_run ? ` ${formatRelative(task.last_run)}` : ""}: {task.last_result}
              </span>
            )}
          </div>
        </section>
      )}
    </SettingsShell>
  );
}

function MediaTab() {
  return (
    <>
      <RootFoldersPanel />
      <NamingPanel />
      <LibraryScanPanel />
    </>
  );
}

const COLON_OPTIONS: [ColonReplacement, string][] = [
  ["smart", "Smart replace (“Title: Sub” → “Title - Sub”)"],
  ["dash", "Replace with dash"],
  ["space_dash", "Replace with space dash"],
  ["space_dash_space", "Replace with space dash space"],
  ["delete", "Delete"],
];

const MULTI_OPTIONS: [MultiEpisodeStyle, string][] = [
  ["extend", "Extend: S01E01-02-03"],
  ["duplicate", "Duplicate: S01E01.S01E02"],
  ["repeat", "Repeat: S01E01E02E03"],
  ["scene", "Scene: S01E01-E02-E03"],
  ["range", "Range: S01E01-03"],
  ["prefixed_range", "Prefixed range: S01E01-E03"],
];

const MOVIE_TOKENS = ["{Movie Title}", "{Movie CleanTitle}", "{Movie TitleThe}", "{Release Year}", "{Quality Full}", "{ImdbId}", "{TmdbId}"];
const SERIES_TOKENS = ["{Series Title}", "{Series CleanTitle}", "{Series TitleThe}", "{Series Year}", "{ImdbId}", "{TvdbId}", "{TmdbId}"];
const EPISODE_TOKENS = ["{season:00}", "{episode:00}", "{Episode Title}", "{Episode CleanTitle}", "{Air-Date}", "{Quality Full}"];

const NAMING_KEYS = [
  "rename_movies", "rename_episodes", "replace_illegal_characters", "colon_replacement", "movie_folder_format", "movie_file_format",
  "series_folder_format", "season_folder_format", "episode_file_format", "multi_episode_style",
] as const;

/** Radarr/Sonarr-style naming, with each format shown applied to a sample title as you type. */
function NamingPanel() {
  const form = useSettingsForm();
  // Only the naming fields drive the examples, so other edits don't refetch them.
  const naming = form.value ? JSON.stringify(NAMING_KEYS.map((k) => form.value![k])) : "";
  const deferred = useDeferredValue(naming);
  const examples = useQuery({
    queryKey: ["settings", "naming", deferred],
    queryFn: () => api.settings.namingExamples(form.value!),
    enabled: !!form.value,
    placeholderData: (prev) => prev,
  });
  const ex = examples.data;
  const errorFor = (label: string) => ex?.errors.find((e) => e.startsWith(label));
  const example = (label: string, ...lines: (string | undefined)[]) => {
    const err = errorFor(label);
    if (err) return <span className="naming-error">{err}</span>;
    return lines.filter(Boolean).map((l) => (
      <span key={l} className="naming-example">
        {l}
      </span>
    ));
  };
  return (
    <SettingsShell form={form}>
      {(s) => (
        <section className="panel">
          <h3>Naming</h3>
          <p className="muted small">
            How Argus names the folders it creates and the files it imports. Tokens work as in Radarr and Sonarr; brackets left empty by a
            missing value are dropped. Files already in the library keep their names.
          </p>
          <div className="toggle-list">
            <Toggle checked={s.rename_movies} onChange={(v) => form.set("rename_movies", v)} label="Rename movies (off keeps the release's file name)" />
            <Toggle checked={s.rename_episodes} onChange={(v) => form.set("rename_episodes", v)} label="Rename episodes (off keeps the release's file name)" />
            <Toggle
              checked={s.replace_illegal_characters}
              onChange={(v) => form.set("replace_illegal_characters", v)}
              label="Replace illegal characters (/ becomes +, ? becomes !); off removes them"
            />
          </div>
          <div className="form-grid">
            <Field label="Colon replacement">
              <select value={s.colon_replacement} onChange={(e) => form.set("colon_replacement", e.target.value as ColonReplacement)}>
                {COLON_OPTIONS.map(([v, l]) => (
                  <option key={v} value={v}>
                    {l}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="Multi-episode style">
              <select value={s.multi_episode_style} onChange={(e) => form.set("multi_episode_style", e.target.value as MultiEpisodeStyle)}>
                {MULTI_OPTIONS.map(([v, l]) => (
                  <option key={v} value={v}>
                    {l}
                  </option>
                ))}
              </select>
            </Field>
          </div>
          <div className="naming-fields">
            <Field label="Movie folder format" hint={example("Movie folder format", ex?.movie_folder)}>
              <input className="mono" value={s.movie_folder_format} onChange={(e) => form.set("movie_folder_format", e.target.value)} spellCheck={false} />
            </Field>
            <Field label="Movie file format" hint={example("Movie file format", ex?.movie_file)}>
              <input className="mono" value={s.movie_file_format} onChange={(e) => form.set("movie_file_format", e.target.value)} spellCheck={false} />
            </Field>
            <Field label="Series folder format" hint={example("Series folder format", ex?.series_folder)}>
              <input className="mono" value={s.series_folder_format} onChange={(e) => form.set("series_folder_format", e.target.value)} spellCheck={false} />
            </Field>
            <Field label="Season folder format" hint={example("Season folder format", ex?.season_folder)}>
              <input className="mono" value={s.season_folder_format} onChange={(e) => form.set("season_folder_format", e.target.value)} spellCheck={false} />
            </Field>
            <Field
              label="Episode file format"
              hint={example("Episode file format", ex && `Single: ${ex.single_episode}`, ex && `Multi: ${ex.multi_episode}`)}
            >
              <input className="mono" value={s.episode_file_format} onChange={(e) => form.set("episode_file_format", e.target.value)} spellCheck={false} />
            </Field>
          </div>
          <details className="naming-tokens">
            <summary>Tokens</summary>
            <dl>
              <dt>Movies</dt>
              <dd>{MOVIE_TOKENS.map((t) => <code key={t}>{t}</code>)}</dd>
              <dt>Series</dt>
              <dd>{SERIES_TOKENS.map((t) => <code key={t}>{t}</code>)}</dd>
              <dt>Episodes</dt>
              <dd>{EPISODE_TOKENS.map((t) => <code key={t}>{t}</code>)}</dd>
            </dl>
            <p className="muted small">
              Names ignore case. Write <code>{"{Movie.Title}"}</code> or <code>{"{Movie_Title}"}</code> to put dots or underscores between the
              words. Numbers pad with zeros: <code>{"{season:00}"}</code> gives 01. Season 0 always goes in “Specials”.
            </p>
          </details>
        </section>
      )}
    </SettingsShell>
  );
}

function RootFoldersPanel() {
  const q = useQuery({ queryKey: ["rootfolders"], queryFn: api.rootFolders.list });
  const [path, setPath] = useState("");
  const [type, setType] = useState<MediaType>("movie");
  const [removing, setRemoving] = useState<number | null>(null);
  const add = useApiMutation(() => api.rootFolders.create({ path: path.trim(), media_type: type }), {
    invalidate: [["rootfolders"]],
    success: (f) => `Added ${f.path}`,
    onSuccess: () => setPath(""),
  });
  const remove = useApiMutation((id: number) => api.rootFolders.remove(id), {
    invalidate: [["rootfolders"]],
    success: "Root folder removed",
    onSuccess: () => setRemoving(null),
  });
  return (
    <section className="panel">
      <h3>Root folders</h3>
      <p className="muted small">Where imported movies and series live, e.g. /data/media/movies. Keep them on the same filesystem as the download folder so hardlinks work.</p>
      <QueryView query={q}>
        {(list) =>
          list.length === 0 ? (
            <p className="muted">No root folders yet.</p>
          ) : (
            <div className="table-wrap">
              <table className="table">
                <thead>
                  <tr>
                    <th>Path</th>
                    <th>Type</th>
                    <th className="num">Free space</th>
                    <th className="col-actions" aria-label="Actions" />
                  </tr>
                </thead>
                <tbody>
                  {list.map((f) => (
                    <tr key={f.id}>
                      <td>
                        <code>{f.path}</code>
                      </td>
                      <td>
                        <span className={`type-chip type-${f.media_type}`}>{f.media_type === "movie" ? "Movies" : "TV"}</span>
                      </td>
                      <td className="num nowrap">{f.free_space === null ? <span className="text-bad">unavailable</span> : formatBytes(f.free_space)}</td>
                      <td className="col-actions">
                        <button className="icon-btn" title="Remove" onClick={() => setRemoving(f.id)}>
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
      <form
        className="input-row spaced"
        onSubmit={(e) => {
          e.preventDefault();
          if (path.trim()) add.mutate();
        }}
      >
        <input value={path} onChange={(e) => setPath(e.target.value)} placeholder="/data/media/movies" aria-label="Path" />
        <select value={type} onChange={(e) => setType(e.target.value as MediaType)} aria-label="Media type">
          <option value="movie">Movies</option>
          <option value="tv">TV</option>
        </select>
        <Button type="submit" variant="primary" icon={Icons.plus} loading={add.isPending} disabled={!path.trim()}>
          Add
        </Button>
      </form>
      {removing !== null && (
        <ConfirmDialog
          title="Remove root folder?"
          message="Files on disk are not touched."
          confirmLabel="Remove"
          loading={remove.isPending}
          onConfirm={() => remove.mutate(removing)}
          onClose={() => setRemoving(null)}
        />
      )}
    </section>
  );
}

// ---------- Quality profiles ----------

function ProfileDialog({ existing, qualities, onClose }: { existing: QualityProfile | null; qualities: Quality[]; onClose: () => void }) {
  const best = [...qualities].sort((a, b) => b.rank - a.rank);
  const [name, setName] = useState(existing?.name ?? "");
  const [allowed, setAllowed] = useState<Set<string>>(() => new Set(existing?.qualities ?? qualities.filter((q) => q.resolution >= 720).map((q) => q.id)));
  const [cutoff, setCutoff] = useState(existing?.cutoff ?? "");
  const [upgrades, setUpgrades] = useState(existing?.upgrade_allowed ?? true);

  const allowedList = best.filter((q) => allowed.has(q.id));
  const effectiveCutoff = allowed.has(cutoff) ? cutoff : (allowedList[0]?.id ?? "");
  const body = {
    name: name.trim(),
    qualities: [...qualities].sort((a, b) => a.rank - b.rank).filter((q) => allowed.has(q.id)).map((q) => q.id),
    cutoff: effectiveCutoff,
    upgrade_allowed: upgrades,
  };
  const save = useApiMutation(() => (existing ? api.profiles.update({ ...body, id: existing.id }) : api.profiles.create(body)), {
    invalidate: [["profiles"]],
    success: (p) => `Saved ${p.name}`,
    onSuccess: onClose,
  });

  return (
    <Modal
      title={existing ? `Edit ${existing.name}` : "New quality profile"}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" disabled={!body.name || allowed.size === 0} loading={save.isPending} onClick={() => save.mutate()}>
            Save
          </Button>
        </>
      }
    >
      <div className="form-grid">
        <Field label="Name" wide>
          <input value={name} onChange={(e) => setName(e.target.value)} placeholder="HD-1080p" autoFocus />
        </Field>
        <div className="field-wide">
          <span className="field-label">Allowed qualities</span>
          <p className="muted small">Best first. Releases in an unchecked quality are rejected.</p>
          <div className="quality-list">
            {best.map((q) => (
              <label key={q.id} className={allowed.has(q.id) ? "quality-item on" : "quality-item"}>
                <input
                  type="checkbox"
                  checked={allowed.has(q.id)}
                  onChange={(e) =>
                    setAllowed((s) => {
                      const n = new Set(s);
                      if (e.target.checked) n.add(q.id);
                      else n.delete(q.id);
                      return n;
                    })
                  }
                />
                <span className="quality-name">{q.name}</span>
                <span className="muted small">
                  {q.source}
                  {q.resolution ? ` · ${q.resolution}p` : ""}
                </span>
                {q.id === effectiveCutoff && <Badge tone="accent">cutoff</Badge>}
              </label>
            ))}
          </div>
        </div>
        <Field label="Upgrade until (cutoff)" hint="Once a file reaches this quality, upgrades stop">
          <select value={effectiveCutoff} onChange={(e) => setCutoff(e.target.value)} disabled={!allowedList.length}>
            {allowedList.map((q) => (
              <option key={q.id} value={q.id}>
                {q.name}
              </option>
            ))}
          </select>
        </Field>
        <div className="field">
          <span className="field-label">Upgrades</span>
          <Toggle checked={upgrades} onChange={setUpgrades} label="Allow upgrades" />
        </div>
      </div>
    </Modal>
  );
}

function ProfilesTab() {
  const profiles = useQuery({ queryKey: ["profiles"], queryFn: api.profiles.list });
  const qualities = useQuery({ queryKey: ["qualities"], queryFn: api.qualities, staleTime: Infinity });
  const [editing, setEditing] = useState<QualityProfile | "new" | null>(null);
  const [deleting, setDeleting] = useState<QualityProfile | null>(null);
  const remove = useApiMutation((id: number) => api.profiles.remove(id), {
    invalidate: [["profiles"]],
    success: "Profile deleted",
    onSuccess: () => setDeleting(null),
  });
  const qName = (id: string) => qualities.data?.find((q) => q.id === id)?.name ?? id;

  return (
    <section className="panel">
      <div className="panel-head">
        <h3>Quality profiles</h3>
        <Button variant="primary" size="sm" icon={Icons.plus} disabled={!qualities.data} onClick={() => setEditing("new")}>
          New profile
        </Button>
      </div>
      <QueryView query={profiles}>
        {(list) =>
          list.length === 0 ? (
            <EmptyState title="No profiles" hint="Create one before adding movies or series." />
          ) : (
            <div className="card-grid">
              {list.map((p) => (
                <div className="profile-card" key={p.id}>
                  <div className="panel-head">
                    <strong>{p.name}</strong>
                    <div className="row-actions">
                      <button className="icon-btn" title="Edit" onClick={() => setEditing(p)} disabled={!qualities.data}>
                        {Icons.edit}
                      </button>
                      <button className="icon-btn" title="Delete" onClick={() => setDeleting(p)}>
                        {Icons.trash}
                      </button>
                    </div>
                  </div>
                  <div className="chips">
                    {[...p.qualities].reverse().map((id) => (
                      <span key={id} className={id === p.cutoff ? "chip chip-accent" : "chip"}>
                        {qName(id)}
                      </span>
                    ))}
                  </div>
                  <div className="muted small">
                    Cutoff {qName(p.cutoff)} · upgrades {p.upgrade_allowed ? "on" : "off"}
                  </div>
                </div>
              ))}
            </div>
          )
        }
      </QueryView>
      {editing && qualities.data && (
        <ProfileDialog existing={editing === "new" ? null : editing} qualities={qualities.data} onClose={() => setEditing(null)} />
      )}
      {deleting && (
        <ConfirmDialog
          title={`Delete ${deleting.name}?`}
          message="Profiles still used by movies or series can't be deleted."
          loading={remove.isPending}
          onConfirm={() => remove.mutate(deleting.id)}
          onClose={() => setDeleting(null)}
        />
      )}
    </section>
  );
}

// ---------- Users ----------

function UserDialog({ existing, onClose }: { existing: User | null; onClose: () => void }) {
  const [username, setUsername] = useState(existing?.username ?? "");
  const [password, setPassword] = useState("");
  const [role, setRole] = useState<Role>(existing?.role ?? "user");
  const save = useApiMutation(
    () =>
      existing
        ? api.users.update(existing.id, { role, ...(password ? { password } : {}) })
        : api.users.create({ username: username.trim(), password, role }),
    { invalidate: [["users"]], success: (u) => `Saved ${u.username}`, onSuccess: onClose },
  );
  const valid = existing ? true : username.trim() && password.length > 0;
  return (
    <Modal
      title={existing ? `Edit ${existing.username}` : "Add user"}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" disabled={!valid} loading={save.isPending} onClick={() => save.mutate()}>
            Save
          </Button>
        </>
      }
    >
      <div className="form-grid">
        <Field label="Username" wide>
          <input value={username} disabled={!!existing} onChange={(e) => setUsername(e.target.value)} autoComplete="off" autoFocus={!existing} />
        </Field>
        <Field label={existing ? "New password" : "Password"} wide hint={existing ? "Leave empty to keep the current password" : undefined}>
          <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="new-password" />
        </Field>
        <Field label="Role" wide hint="Users can only discover and request; admins can do everything">
          <select value={role} onChange={(e) => setRole(e.target.value as Role)}>
            <option value="user">User</option>
            <option value="admin">Admin</option>
          </select>
        </Field>
      </div>
    </Modal>
  );
}

function UsersTab() {
  const { user: me } = useAuth();
  const q = useQuery({ queryKey: ["users"], queryFn: api.users.list });
  const [editing, setEditing] = useState<User | "new" | null>(null);
  const [deleting, setDeleting] = useState<User | null>(null);
  const remove = useApiMutation((id: number) => api.users.remove(id), {
    invalidate: [["users"]],
    success: "User deleted",
    onSuccess: () => setDeleting(null),
  });
  return (
    <section className="panel">
      <div className="panel-head">
        <h3>Users</h3>
        <Button variant="primary" size="sm" icon={Icons.plus} onClick={() => setEditing("new")}>
          Add user
        </Button>
      </div>
      <QueryView query={q}>
        {(list) => (
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>User</th>
                  <th>Role</th>
                  <th className="hide-sm">Created</th>
                  <th className="col-actions" aria-label="Actions" />
                </tr>
              </thead>
              <tbody>
                {list.map((u) => (
                  <tr key={u.id}>
                    <td>
                      <span className="user-cell">
                        <span className="avatar sm">{u.username.slice(0, 1).toUpperCase()}</span>
                        {u.username}
                        {u.id === me.id && <span className="muted small">(you)</span>}
                      </span>
                    </td>
                    <td>
                      <Badge tone={u.role === "admin" ? "accent" : "neutral"}>{u.role}</Badge>
                    </td>
                    <td className="hide-sm">{formatDate(u.created_at)}</td>
                    <td className="col-actions nowrap">
                      <button className="icon-btn" title="Edit" onClick={() => setEditing(u)}>
                        {Icons.edit}
                      </button>
                      <button className="icon-btn" title={u.id === me.id ? "You can't delete yourself" : "Delete"} disabled={u.id === me.id} onClick={() => setDeleting(u)}>
                        {Icons.trash}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </QueryView>
      {editing && <UserDialog existing={editing === "new" ? null : editing} onClose={() => setEditing(null)} />}
      {deleting && (
        <ConfirmDialog
          title={`Delete ${deleting.username}?`}
          message="Their requests stay in the list."
          loading={remove.isPending}
          onConfirm={() => remove.mutate(deleting.id)}
          onClose={() => setDeleting(null)}
        />
      )}
    </section>
  );
}

export default function SettingsPage() {
  const { tab } = useParams();
  const navigate = useNavigate();
  if (!TABS.some((t) => t.key === tab)) return <Navigate to="/settings/general" replace />;
  const active = tab as TabKey;
  return (
    <div className="page">
      <PageHeader title="Settings" />
      <Tabs<TabKey> tabs={[...TABS]} active={active} onChange={(k) => navigate(`/settings/${k}`)} />
      <div className="settings-body" key={active}>
        {active === "general" && <GeneralTab />}
        {active === "torrent" && <TorrentTab />}
        {active === "plex" && <PlexTab />}
        {active === "media" && <MediaTab />}
        {active === "profiles" && <ProfilesTab />}
        {active === "hunter" && <HunterTab />}
        {active === "users" && <UsersTab />}
      </div>
    </div>
  );
}

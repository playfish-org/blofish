// web/src/App.tsx
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// The Blofish web app's root: routes, login gate and page layout.

import { useEffect, type ReactNode } from "react";
import { Navigate, Route, Routes } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, setUnauthorizedHandler } from "./api/client";
import type { AuthStatus } from "@libfish/web/api/types";
import { AUTH_KEY, AuthProvider, useAuth } from "./lib/auth";
import { useToast } from "./lib/toast";
import { errorMessage } from "@libfish/web/lib/format";
import { ErrorState, Loading } from "@libfish/web/components/ui";
import { setUncachedKinds } from "@libfish/web/lib/images";
import Layout from "./components/Layout";
import AuthPage from "./pages/AuthPage";
import Discover from "./pages/Discover";
import DiscoverDetailPage from "./pages/DiscoverDetail";
import Requests from "./pages/Requests";
import Movies from "./pages/Movies";
import MovieDetail from "./pages/MovieDetail";
import AddMedia from "./pages/AddMedia";
import { LibraryPage } from "./pages/Libraries";
import SeriesList from "./pages/SeriesList";
import SeriesDetailPage from "./pages/SeriesDetail";
import ArtistDetailPage from "./pages/ArtistDetail";
import AlbumDetailPage from "./pages/AlbumDetail";
import DiscoverArtistPage from "./pages/DiscoverMusic";
import AuthorDetailPage from "./pages/AuthorDetail";
import BookDetailPage from "./pages/BookDetail";
import Wanted from "./pages/Wanted";
import Activity from "./pages/Activity";
import Torrents from "./pages/Torrents";
import Indexers from "./pages/Indexers";
import ManualSearch from "./pages/ManualSearch";
import SettingsPage from "./pages/Settings";
import SystemPage from "./pages/System";
import NotFound from "./pages/NotFound";


function AdminOnly({ children }: { children: ReactNode }) {
  const { isAdmin } = useAuth();
  return isAdmin ? <>{children}</> : <Navigate to="/discover" replace />;
}

export default function App() {
  const qc = useQueryClient();
  const toast = useToast();
  const status = useQuery({ queryKey: AUTH_KEY, queryFn: api.auth.status, staleTime: Infinity });

  useEffect(() => {
    setUnauthorizedHandler(() => {
      qc.setQueryData<AuthStatus>(AUTH_KEY, (s) => (s ? { ...s, user: null } : s));
    });
    return () => setUnauthorizedHandler(null);
  }, [qc]);

  if (status.isPending) return <Loading label="Opening a hundred eyes…" />;
  if (status.isError)
    return (
      <div className="auth-shell">
        <ErrorState error={status.error} retry={() => void status.refetch()} />
      </div>
    );

  const { setup_required, user } = status.data;
  // Before any page renders a picture.
  setUncachedKinds(status.data.uncached_image_kinds);
  if (setup_required || !user) return <AuthPage setup={setup_required} plexSignIn={!!status.data.plex_sign_in} />;

  const logout = () => {
    api.auth
      .logout()
      .catch((e: unknown) => toast.error(errorMessage(e)))
      .finally(() => {
        qc.setQueryData<AuthStatus>(AUTH_KEY, { setup_required: false, user: null });
        qc.removeQueries({ predicate: (q) => q.queryKey[0] !== AUTH_KEY[0] });
      });
  };

  const admin = (el: ReactNode) => <AdminOnly>{el}</AdminOnly>;

  return (
    <AuthProvider value={{ user, isAdmin: user.role === "admin", logout }}>
      <Routes>
        <Route element={<Layout />}>
          <Route index element={<Navigate to="/discover" replace />} />
          <Route path="discover" element={<Discover />} />
          <Route path="discover/music/:mbid" element={<DiscoverArtistPage />} />
          <Route path="discover/:mediaType/:tmdbId" element={<DiscoverDetailPage />} />
          <Route path="requests" element={<Requests />} />
          <Route path="movies" element={admin(<Movies />)} />
          <Route path="movies/add" element={admin(<AddMedia kind="movie" />)} />
          <Route path="movies/:id" element={admin(<MovieDetail />)} />
          <Route path="tv" element={admin(<SeriesList />)} />
          <Route path="tv/add" element={admin(<AddMedia kind="tv" />)} />
          <Route path="tv/:id" element={admin(<SeriesDetailPage />)} />
          <Route path="music/artist/:id" element={admin(<ArtistDetailPage />)} />
          <Route path="music/album/:id" element={admin(<AlbumDetailPage />)} />
          <Route path="books/author/:id" element={admin(<AuthorDetailPage />)} />
          <Route path="books/:id" element={admin(<BookDetailPage />)} />
          <Route path="library/:slug" element={admin(<LibraryPage />)} />
          <Route path="library/:slug/add" element={admin(<LibraryPage add />)} />
          <Route path="wanted" element={admin(<Wanted />)} />
          <Route path="activity" element={admin(<Activity />)} />
          <Route path="torrents" element={admin(<Torrents />)} />
          <Route path="indexers" element={admin(<Indexers />)} />
          <Route path="indexers/search" element={admin(<ManualSearch />)} />
          <Route path="settings" element={<Navigate to="/settings/general" replace />} />
          <Route path="settings/:tab" element={admin(<SettingsPage />)} />
          <Route path="system" element={admin(<SystemPage />)} />
          <Route path="*" element={<NotFound />} />
        </Route>
      </Routes>
    </AuthProvider>
  );
}

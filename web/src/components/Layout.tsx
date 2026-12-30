// web/src/components/Layout.tsx
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// The app frame: sidebar navigation, top bar and the page outlet.

import { useState, type ReactNode } from "react";
import { NavLink, Outlet } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api } from "@libfish/web/blofish/api/client";
import { useAuth } from "@libfish/web/blofish/lib/auth";
import { libraryPath, useLibraries, visibleLibraries } from "@libfish/web/blofish/lib/libraries";
import { Icons, BlofishMark } from "@libfish/web/components/icons";
import About, { LaunchUpdate } from "./About";

interface NavItem { to: string; label: string; icon: ReactNode; admin?: boolean; count?: number }

export default function Layout() {
  const { user, isAdmin, logout } = useAuth();
  const [open, setOpen] = useState(false);
  const [about, setAbout] = useState(false);

  const pending = useQuery({
    queryKey: ["requests", "pending"],
    queryFn: () => api.requests.list("pending"),
    enabled: isAdmin,
    refetchInterval: 60_000,
  });
  const queue = useQuery({ queryKey: ["queue"], queryFn: api.queue.list, enabled: isAdmin, refetchInterval: 30_000 });
  const libraries = useLibraries(isAdmin);
  const activeQueue = queue.data?.filter((q) => q.status !== "imported" && q.status !== "removed").length;

  const sections: { title: string; items: NavItem[] }[] = [
    {
      title: "Explore",
      items: [
        { to: "/discover", label: "Discover", icon: Icons.discover },
        { to: "/requests", label: isAdmin ? "Requests" : "My Requests", icon: Icons.requests, count: pending.data?.length },
      ],
    },
    {
      title: "Library",
      items: [
        ...(libraries.data
          ? visibleLibraries(libraries.data).map((l) => ({
              to: libraryPath(l),
              label: l.name,
              icon: (Icons as Record<string, ReactNode>)[l.icon] ?? Icons.movies,
              admin: true,
            }))
          : [
              { to: "/movies", label: "Movies", icon: Icons.movies, admin: true },
              { to: "/tv", label: "Series", icon: Icons.tv, admin: true },
            ]),
        { to: "/wanted", label: "Wanted", icon: Icons.wanted, admin: true },
      ],
    },
    {
      title: "Downloads",
      items: [
        { to: "/activity", label: "Activity", icon: Icons.activity, admin: true, count: activeQueue },
        { to: "/torrents", label: "Torrents", icon: Icons.torrents, admin: true },
        { to: "/indexers", label: "Indexers", icon: Icons.indexers, admin: true },
      ],
    },
    {
      title: "Admin",
      items: [
        { to: "/settings", label: "Settings", icon: Icons.settings, admin: true },
        { to: "/system", label: "System", icon: Icons.system, admin: true },
      ],
    },
  ];

  return (
    <div className={open ? "shell nav-open" : "shell"}>
      <header className="topbar">
        <button className="icon-btn" onClick={() => setOpen((o) => !o)} aria-label="Toggle navigation">
          {Icons.menu}
        </button>
        <NavLink to="/discover" className="brand">
          <BlofishMark size={26} />
          <span className="brand-name">Blofish</span>
        </NavLink>
      </header>
      <div className="scrim" onClick={() => setOpen(false)} />
      <nav
        className="sidebar"
        aria-label="Main"
        onClick={(e) => (e.target as HTMLElement).closest("a") && setOpen(false)}
      >
        <NavLink to="/discover" className="brand sidebar-brand">
          <BlofishMark size={32} />
          <span className="brand-name">Blofish</span>
        </NavLink>
        <div className="nav-sections">
          {sections.map((s) => {
            const items = s.items.filter((i) => !i.admin || isAdmin);
            if (!items.length) return null;
            return (
              <div className="nav-section" key={s.title}>
                <div className="nav-title">{s.title}</div>
                {items.map((i) => (
                  <NavLink key={i.to} to={i.to} className={({ isActive }) => (isActive ? "nav-link active" : "nav-link")}>
                    {i.icon}
                    <span>{i.label}</span>
                    {!!i.count && <span className="nav-count">{i.count}</span>}
                  </NavLink>
                ))}
              </div>
            );
          })}
        </div>
        <div className="sidebar-foot">
          <div className="whoami">
            <span className="avatar">{user.username.slice(0, 1).toUpperCase()}</span>
            <div>
              <div className="whoami-name">{user.username}</div>
              <div className="muted small">{user.role}</div>
            </div>
          </div>
          <button className="icon-btn" onClick={() => setAbout(true)} title="About Blofish" aria-label="About Blofish">
            {Icons.info}
          </button>
          <button className="icon-btn" onClick={logout} title="Sign out" aria-label="Sign out">
            {Icons.logout}
          </button>
        </div>
      </nav>
      <main className="content">
        <Outlet />
      </main>
      {about ? <About onClose={() => setAbout(false)} /> : <LaunchUpdate />}
    </div>
  );
}

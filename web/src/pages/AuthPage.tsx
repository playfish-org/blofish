// web/src/pages/AuthPage.tsx
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// The login and first-run setup page, including Sign in with Plex.

import { useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api } from "@libfish/web/blofish/api/client";
import type { AuthStatus, User } from "@libfish/web/api/types";
import { AUTH_KEY } from "@libfish/web/blofish/lib/auth";
import { BlofishMark } from "@libfish/web/components/icons";
import { Button } from "@libfish/web/components/ui";
import { errorMessage } from "@libfish/web/lib/format";

export default function AuthPage({ setup, plexSignIn }: { setup: boolean; plexSignIn: boolean }) {
  const qc = useQueryClient();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    if (setup && password !== confirm) {
      setError("Passwords don't match");
      return;
    }
    setBusy(true);
    try {
      const user = await (setup ? api.auth.setup : api.auth.login)({ username: username.trim(), password });
      signedIn(user);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const signedIn = (user: User) => qc.setQueryData<AuthStatus>(AUTH_KEY, { setup_required: false, user, plex_sign_in: plexSignIn });

  // Sign in with Plex: Plex's own sign-in page in a popup (opened right away, before any await,
  // so browsers don't block it), while Blofish asks plex.tv every second whether it's done.
  const plex = async () => {
    setError(null);
    const popup = window.open("", "plex-sign-in", "width=600,height=720");
    setBusy(true);
    try {
      const start = await api.auth.plexStart();
      if (popup) popup.location.href = start.auth_url;
      else window.open(start.auth_url, "_blank");
      for (let i = 0; i < 600; i++) {
        await new Promise((r) => setTimeout(r, 1000));
        const closed = !popup || popup.closed;
        const r = await api.auth.plexFinish(start.id);
        if (r.status === "ok") return signedIn(r.user);
        if (closed && popup) return setError("The Plex window was closed before signing in");
      }
      setError("Plex sign-in timed out");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      popup?.close();
      setBusy(false);
    }
  };

  return (
    <div className="auth-shell">
      <form className="auth-card" onSubmit={(e) => void submit(e)}>
        <div className="auth-brand">
          <BlofishMark size={56} />
          <div>
            <div className="brand-name">Blofish</div>
            <div className="muted small">{setup ? "Guarding your media since just now" : "Who goes there?"}</div>
          </div>
        </div>
        <h1>{setup ? "Create the admin account" : "Sign in"}</h1>
        {setup && <p className="muted">This is a fresh install. The first account gets full admin rights.</p>}
        <label className="field">
          <span className="field-label">Username</span>
          <input autoFocus autoComplete="username" value={username} onChange={(e) => setUsername(e.target.value)} required />
        </label>
        <label className="field">
          <span className="field-label">Password</span>
          <input
            type="password"
            autoComplete={setup ? "new-password" : "current-password"}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            required
          />
        </label>
        {setup && (
          <label className="field">
            <span className="field-label">Confirm password</span>
            <input type="password" autoComplete="new-password" value={confirm} onChange={(e) => setConfirm(e.target.value)} required />
          </label>
        )}
        {error && <div className="form-error">{error}</div>}
        <Button type="submit" variant="primary" loading={busy} className="btn-block">
          {setup ? "Create account" : "Sign in"}
        </Button>
        {!setup && plexSignIn && (
          <>
            <div className="auth-or">or</div>
            <Button variant="ghost" className="btn-block btn-plex" loading={busy} onClick={() => void plex()}>
              Sign in with Plex
            </Button>
          </>
        )}
      </form>
    </div>
  );
}

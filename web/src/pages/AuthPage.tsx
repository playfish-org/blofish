import { useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api } from "../api/client";
import type { AuthStatus } from "../api/types";
import { AUTH_KEY } from "../lib/auth";
import { ArgusMark } from "../components/icons";
import { Button } from "../components/ui";
import { errorMessage } from "../lib/format";

export default function AuthPage({ setup }: { setup: boolean }) {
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
      qc.setQueryData<AuthStatus>(AUTH_KEY, { setup_required: false, user });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="auth-shell">
      <form className="auth-card" onSubmit={(e) => void submit(e)}>
        <div className="auth-brand">
          <ArgusMark size={56} />
          <div>
            <div className="brand-name">Argus</div>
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
      </form>
    </div>
  );
}

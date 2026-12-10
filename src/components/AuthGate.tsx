import React, { useState } from 'react';
import type { AuthStatus } from '../engine/types';
import { BRAND_METADATA } from '../engine/brandInfo';
import { Lock, ShieldCheck } from 'lucide-react';

interface AuthGateProps {
  status: AuthStatus;
  onClaim: (email: string, password: string) => Promise<void>;
  onLogin: (password: string) => Promise<void>;
}

export function AuthGate({ status, onClaim, onLogin }: AuthGateProps) {
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');

  const isFirstRun = !status.initialized && status.mode === 'unclaimed_first_run';

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    if (isFirstRun) {
      if (!email.trim() || !email.includes('@')) {
        setError('Enter a valid operator email address.');
        return;
      }
      if (password.length < 8) {
        setError('Password must be at least 8 characters.');
        return;
      }
      if (password !== confirmPassword) {
        setError('Passwords do not match.');
        return;
      }
    } else if (!password) {
      setError('Enter your workspace password or configured passcode.');
      return;
    }

    setSubmitting(true);
    try {
      if (isFirstRun) {
        await onClaim(email.trim(), password);
      } else {
        await onLogin(password);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Authentication failed.');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="min-h-screen bg-slate-50 dark:bg-[#0B0F17] text-slate-900 dark:text-slate-100 flex items-center justify-center p-6">
      <div className="w-full max-w-md bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-8 space-y-6">
        <div className="flex items-center gap-3">
          <svg
            viewBox="0 0 64 64"
            className="w-9 h-9 shrink-0"
            fill="none"
            aria-hidden="true"
          >
            <rect width="64" height="64" rx="14" fill="#0F172A" />
            <path
              d="M16 18L30.5 47H33.5L48 18"
              stroke="#E2E8F0"
              strokeWidth="4.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <path
              d="M25 18L32 32.5L39 18"
              stroke="#3B82F6"
              strokeWidth="4.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <circle cx="32" cy="48" r="3.5" fill="#16A34A" />
          </svg>
          <div>
            <h1 className="text-lg font-bold tracking-tight text-slate-900 dark:text-slate-50">
              {BRAND_METADATA.name}
            </h1>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              {BRAND_METADATA.tagline}
            </p>
          </div>
        </div>

        <div className="border-t border-slate-100 dark:border-slate-800 pt-5 space-y-1.5">
          <div className="flex items-center gap-2 text-sm font-semibold text-slate-900 dark:text-slate-100">
            {isFirstRun ? (
              <ShieldCheck className="w-4 h-4 text-blue-700 dark:text-blue-400" aria-hidden="true" />
            ) : (
              <Lock className="w-4 h-4 text-blue-700 dark:text-blue-400" aria-hidden="true" />
            )}
            <span>{isFirstRun ? 'Initialize Workspace Administrator' : 'Sign In to Verprax'}</span>
          </div>
          <p className="text-xs text-slate-600 dark:text-slate-400 leading-relaxed">
            {isFirstRun
              ? 'First-run setup: claim this SQLite-backed Verprax workspace with an administrator credential. No sample data is pre-loaded.'
              : status.mode === 'env_passcode'
                ? 'Workspace is secured via server environment passcode.'
                : `Authenticate as ${status.adminEmail ?? 'workspace administrator'} to access projects, telemetry, and MCP controls.`}
          </p>
        </div>

        <form onSubmit={handleSubmit} className="space-y-4">
          {isFirstRun && (
            <div>
              <label
                htmlFor="auth-email"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Administrator Email
              </label>
              <input
                id="auth-email"
                type="email"
                autoComplete="email"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                placeholder="ops@company.com"
                className="w-full px-3 py-2 text-sm rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
            </div>
          )}

          <div>
            <label
              htmlFor="auth-password"
              className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
            >
              {isFirstRun ? 'Create Password (min 8 chars)' : 'Workspace Password / Passcode'}
            </label>
            <input
              id="auth-password"
              type="password"
              autoComplete={isFirstRun ? 'new-password' : 'current-password'}
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              className="w-full px-3 py-2 text-sm rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
            />
          </div>

          {isFirstRun && (
            <div>
              <label
                htmlFor="auth-confirm"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Confirm Password
              </label>
              <input
                id="auth-confirm"
                type="password"
                autoComplete="new-password"
                value={confirmPassword}
                onChange={(e) => setConfirmPassword(e.target.value)}
                className="w-full px-3 py-2 text-sm rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
            </div>
          )}

          {error && (
            <p className="text-xs text-red-600 dark:text-red-400" role="alert">
              {error}
            </p>
          )}

          <button
            type="submit"
            disabled={submitting}
            className="w-full py-2.5 px-4 text-sm font-medium rounded-lg bg-blue-700 hover:bg-blue-800 disabled:opacity-60 text-white transition-colors"
          >
            {submitting
              ? 'Verifying...'
              : isFirstRun
                ? 'Initialize Workspace & Sign In'
                : 'Sign In'}
          </button>
        </form>

        <div className="border-t border-slate-100 dark:border-slate-800 pt-4 text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
          Session tokens are held in memory only and validated on every API, OTLP, and MCP call. Scoped <code className="font-mono">vpx_</code> API tokens can be issued after sign-in.
        </div>
      </div>
    </div>
  );
}

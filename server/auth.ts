import crypto from 'node:crypto';
import type { NextFunction, Request, Response } from 'express';
import type { VerpraxDatabase } from './db';

const SESSION_SECRET =
  process.env.VERPRAX_SESSION_SECRET || crypto.randomBytes(32).toString('hex');
const SESSION_TTL_MS = 12 * 60 * 60 * 1000;

export interface AuthenticatedPrincipal {
  kind: 'session' | 'api_token';
  actor: string;
  projectScope: string | null;
  scopes: string[];
}

export interface AuthedRequest extends Request {
  principal?: AuthenticatedPrincipal;
}

export function hashPassword(password: string): string {
  const salt = crypto.randomBytes(16).toString('hex');
  const derived = crypto.scryptSync(password, salt, 64).toString('hex');
  return `${salt}:${derived}`;
}

export function verifyPassword(password: string, storedHash: string): boolean {
  const [salt, keyHex] = storedHash.split(':');
  if (!salt || !keyHex) return false;
  const derived = crypto.scryptSync(password, salt, 64);
  const storedBuf = Buffer.from(keyHex, 'hex');
  if (derived.length !== storedBuf.length) return false;
  return crypto.timingSafeEqual(derived, storedBuf);
}

export function hashApiToken(rawToken: string): string {
  return crypto.createHash('sha256').update(rawToken).digest('hex');
}

export function generateApiToken(): { rawToken: string; prefix: string; tokenHash: string } {
  const rawToken = `vpx_${crypto.randomBytes(24).toString('base64url')}`;
  return {
    rawToken,
    prefix: rawToken.slice(0, 12),
    tokenHash: hashApiToken(rawToken),
  };
}

export function issueSessionToken(actor: string): string {
  const payload = JSON.stringify({
    actor,
    exp: Date.now() + SESSION_TTL_MS,
    nonce: crypto.randomBytes(8).toString('hex'),
  });
  const encoded = Buffer.from(payload, 'utf8').toString('base64url');
  const sig = crypto.createHmac('sha256', SESSION_SECRET).update(encoded).digest('base64url');
  return `${encoded}.${sig}`;
}

export function verifySessionToken(token: string): { actor: string } | null {
  const parts = token.split('.');
  if (parts.length !== 2) return null;
  const [encoded, sig] = parts;
  const expectedSig = crypto
    .createHmac('sha256', SESSION_SECRET)
    .update(encoded)
    .digest('base64url');

  const sigBuf = Buffer.from(sig);
  const expBuf = Buffer.from(expectedSig);
  if (sigBuf.length !== expBuf.length || !crypto.timingSafeEqual(sigBuf, expBuf)) {
    return null;
  }

  try {
    const parsed = JSON.parse(Buffer.from(encoded, 'base64url').toString('utf8')) as {
      actor: string;
      exp: number;
    };
    if (typeof parsed.exp !== 'number' || parsed.exp < Date.now()) {
      return null;
    }
    return { actor: parsed.actor };
  } catch {
    return null;
  }
}

export function isEnvPasscodeConfigured(): boolean {
  return Boolean(process.env.VERPRAX_ADMIN_PASSCODE?.trim());
}

export function verifyAdminCredential(db: VerpraxDatabase, password: string): { ok: boolean; actor: string } {
  const envPasscode = process.env.VERPRAX_ADMIN_PASSCODE?.trim();
  if (envPasscode) {
    const a = Buffer.from(password);
    const b = Buffer.from(envPasscode);
    const ok = a.length === b.length && crypto.timingSafeEqual(a, b);
    return { ok, actor: 'env-admin' };
  }
  const claimed = db.getAdminAuth();
  if (!claimed) return { ok: false, actor: '' };
  return {
    ok: verifyPassword(password, claimed.password_hash),
    actor: claimed.admin_email,
  };
}

export function createAuthMiddleware(db: VerpraxDatabase) {
  return (req: AuthedRequest, res: Response, next: NextFunction): void => {
    const header = req.headers.authorization;
    if (!header || !header.startsWith('Bearer ')) {
      res.setHeader('WWW-Authenticate', 'Bearer realm="Verprax MCP"');
      res.status(401).json({ error: 'unauthorized', message: 'Bearer session token or API token required.' });
      return;
    }

    const raw = header.slice('Bearer '.length).trim();
    if (!raw) {
      res.setHeader('WWW-Authenticate', 'Bearer realm="Verprax MCP"');
      res.status(401).json({ error: 'unauthorized', message: 'Empty Bearer token.' });
      return;
    }

    if (raw.startsWith('vpx_')) {
      const tokenRecord = db.verifyApiTokenHash(hashApiToken(raw));
      if (!tokenRecord) {
        res.setHeader('WWW-Authenticate', 'Bearer realm="Verprax MCP", error="invalid_token"');
        res.status(401).json({ error: 'invalid_token', message: 'API token is invalid or revoked.' });
        return;
      }
      req.principal = {
        kind: 'api_token',
        actor: `token:${tokenRecord.name}`,
        projectScope: tokenRecord.projectId,
        scopes: tokenRecord.scopes,
      };
      next();
      return;
    }

    const session = verifySessionToken(raw);
    if (!session) {
      res.setHeader('WWW-Authenticate', 'Bearer realm="Verprax MCP", error="invalid_token"');
      res.status(401).json({ error: 'session_expired', message: 'Session token is invalid or expired.' });
      return;
    }

    req.principal = {
      kind: 'session',
      actor: session.actor,
      projectScope: null,
      scopes: ['admin', 'read', 'write', 'execute', 'mcp'],
    };
    next();
  };
}

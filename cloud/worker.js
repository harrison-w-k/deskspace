// DeskSpace's account server: Google sign-in, saved settings, and what the phone sends.
// Secrets (set in the Cloudflare dashboard): GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET, ALLOWED_EMAILS (comma separated).

const MAX_SETTINGS = 200_000;
const SESSION_SECONDS = 180 * 86400;

const now = () => Math.floor(Date.now() / 1000);
const hex = bytes => [...new Uint8Array(bytes)].map(b => b.toString(16).padStart(2, '0')).join('');
const random = () => hex(crypto.getRandomValues(new Uint8Array(24)));
export const sha256 = async text => hex(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)));

const text = (body, status = 200) => new Response(body, { status, headers: { 'content-type': 'text/plain; charset=utf-8' } });
const json = (body, status = 200) => Response.json(body, { status, headers: { 'cache-control': 'no-store' } });
const escape = s => s.replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const page = (title, body) => new Response(
  `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>DeskSpace</title>
<style>body{font:17px/1.5 system-ui;max-width:28em;margin:3em auto;padding:0 1em;color-scheme:light dark}code{display:block;padding:.8em;border:1px solid #8888;border-radius:8px;word-break:break-all;user-select:all}</style>
<h1>${title}</h1>${body}`,
  { headers: { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store', 'referrer-policy': 'no-referrer', 'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'" } });

async function put(db, id, data, seconds) {
  await db.prepare('DELETE FROM pending WHERE expires < ?').bind(now()).run();
  await db.prepare('INSERT INTO pending (id, data, expires) VALUES (?, ?, ?)').bind(id, JSON.stringify(data), now() + seconds).run();
}

/** Reads and forgets: a state or a code works once. */
async function take(db, id) {
  const row = await db.prepare('DELETE FROM pending WHERE id = ? AND expires >= ? RETURNING data').bind(id, now()).first();
  return row && JSON.parse(row.data);
}

async function begin(env, url, data) {
  if (!env.GOOGLE_CLIENT_ID || !env.GOOGLE_CLIENT_SECRET || !env.ALLOWED_EMAILS) return text('Sign-in is not set up yet.', 503);
  const state = random();
  await put(env.DB, `state:${state}`, data, 600);
  const to = new URL('https://accounts.google.com/o/oauth2/v2/auth');
  to.search = new URLSearchParams({
    client_id: env.GOOGLE_CLIENT_ID, redirect_uri: `${url.origin}/callback`, response_type: 'code',
    scope: 'openid email', state, prompt: 'select_account',
  });
  // The cookie ties the answer to the browser that asked.
  return new Response(null, { status: 302, headers: { location: to.href, 'set-cookie': `s=${state}; Max-Age=600; Path=/callback; HttpOnly; Secure; SameSite=Lax` } });
}

async function callback(env, url, request) {
  const state = url.searchParams.get('state');
  const cookie = /(?:^|;\s*)s=([0-9a-f]+)/.exec(request.headers.get('cookie') ?? '')?.[1];
  const asked = state && state === cookie && await take(env.DB, `state:${state}`);
  const code = url.searchParams.get('code');
  if (!asked || !code) return text('That sign-in ran out. Start it again.', 400);
  const answer = await fetch('https://oauth2.googleapis.com/token', {
    method: 'POST',
    body: new URLSearchParams({ code, client_id: env.GOOGLE_CLIENT_ID, client_secret: env.GOOGLE_CLIENT_SECRET, redirect_uri: `${url.origin}/callback`, grant_type: 'authorization_code' }),
  });
  if (!answer.ok) return text('Google did not accept the sign-in.', 502);
  // Straight from Google over TLS, so its signature needs no checking; who it is for does.
  const { id_token } = await answer.json();
  const who = JSON.parse(atob(id_token.split('.')[1].replace(/-/g, '+').replace(/_/g, '/')));
  const allowed = env.ALLOWED_EMAILS.toLowerCase().split(',').map(s => s.trim());
  if (who.aud !== env.GOOGLE_CLIENT_ID || !['https://accounts.google.com', 'accounts.google.com'].includes(who.iss) || who.exp < now()) return text('Bad sign-in.', 400);
  if (who.email_verified !== true || !allowed.includes(who.email.toLowerCase())) return text('This Google account may not use this DeskSpace.', 403);

  await env.DB.prepare('INSERT INTO users (sub, email, phone_key) VALUES (?, ?, ?) ON CONFLICT (sub) DO UPDATE SET email = excluded.email')
    .bind(who.sub, who.email, random()).run();

  if (asked.kind === 'pc') {
    const once = random();
    await put(env.DB, `code:${once}`, { sub: who.sub, challenge: asked.challenge }, 120);
    // Only ever to this computer, so a link someone else made can't collect the sign-in.
    return Response.redirect(`http://127.0.0.1:${asked.port}/?code=${once}&state=${asked.state}`, 302);
  }
  const user = await env.DB.prepare('SELECT phone_key FROM users WHERE sub = ?').bind(who.sub).first();
  return page('Phone signed in', `<p>Use this as the address in your Shortcuts. Keep it to yourself.</p><code>${escape(`${url.origin}/p/${user.phone_key}`)}</code>
<p>Battery: the address, then <b>/</b> and the Battery Level variable.</p><p>Health: the address, then <b>/health?sleep=…&amp;steps=…&amp;rest=…&amp;hrv=…</b></p>`);
}

/** The same paths as the PC's own listener: /<key>/85 and /<key>/health?sleep=7.5&steps=8000 */
export function reading(rest, query) {
  if (rest === 'health') {
    const health = {};
    const limits = { sleep: 24, steps: 200000, rest: 250, hrv: 500 };
    for (const [name, most] of Object.entries(limits)) {
      const n = Number.parseFloat((query.get(name) ?? '').replace(/,(?=\d{3})/g, ''));
      if (n >= 0 && n <= most) health[name] = name === 'sleep' ? n : Math.round(n);
    }
    return Object.keys(health).length ? ['health', health] : null;
  }
  const level = Number.parseInt(rest, 10);
  return level >= 0 && level <= 100 ? ['battery', { level }] : null;
}

async function fromPhone(env, url) {
  const [, , key, rest] = url.pathname.split('/');
  const got = key && rest && reading(decodeURIComponent(rest), url.searchParams);
  if (!got) {
    // Opened by hand: say so if the address is right.
    const known = key && await env.DB.prepare('SELECT 1 FROM users WHERE phone_key = ?').bind(key).first();
    return known ? text('DeskSpace is listening. Copy this address into your Shortcut and fill in the numbers.') : text('Not found', 404);
  }
  const [column, value] = got; // one of two fixed names, so safe in the statement
  const done = await env.DB.prepare(`UPDATE users SET ${column} = ? WHERE phone_key = ?`).bind(JSON.stringify({ ...value, at: now() }), key).run();
  return done.meta.changes ? text('DeskSpace got it') : text('Not found', 404);
}

async function signedIn(env, request, url) {
  const token = /^Bearer ([0-9a-f]+)$/.exec(request.headers.get('authorization') ?? '')?.[1];
  const hash = token && await sha256(token);
  const user = hash && await env.DB.prepare('SELECT u.* FROM sessions s JOIN users u ON u.sub = s.sub WHERE s.hash = ? AND s.created > ?')
    .bind(hash, now() - SESSION_SECONDS).first();
  if (!user) return text('Sign in again', 401);
  const route = `${request.method} ${url.pathname}`;
  if (route === 'GET /me') return json({ email: user.email, phone: `${url.origin}/p/${user.phone_key}` });
  if (route === 'GET /inbox') return json({ battery: JSON.parse(user.battery ?? 'null'), health: JSON.parse(user.health ?? 'null') });
  if (route === 'GET /settings') return user.settings ? new Response(user.settings, { headers: { 'content-type': 'application/json', 'cache-control': 'no-store' } }) : text('Nothing saved yet', 404);
  if (route === 'PUT /settings') {
    const body = await request.text();
    if (body.length > MAX_SETTINGS) return text('Too big', 413);
    try { JSON.parse(body); } catch { return text('Not settings', 400); }
    await env.DB.prepare('UPDATE users SET settings = ? WHERE sub = ?').bind(body, user.sub).run();
    return text('Saved');
  }
  if (route === 'POST /signout') {
    await env.DB.prepare('DELETE FROM sessions WHERE hash = ?').bind(hash).run();
    return text('Signed out');
  }
  return text('Not found', 404);
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const route = `${request.method} ${url.pathname}`;
    if (route === 'GET /login') {
      const { port, state, challenge } = Object.fromEntries(url.searchParams);
      if (!/^\d{4,5}$/.test(port) || +port > 65535 || !/^[0-9a-f]{16,64}$/.test(state) || !/^[0-9a-f]{64}$/.test(challenge)) return text('Bad request', 400);
      return begin(env, url, { kind: 'pc', port: +port, state, challenge });
    }
    if (route === 'GET /phone') return begin(env, url, { kind: 'phone' });
    if (route === 'GET /callback') return callback(env, url, request);
    if (route === 'POST /token') {
      const { code, verifier } = await request.json().catch(() => ({}));
      const made = typeof code === 'string' && typeof verifier === 'string' && await take(env.DB, `code:${code}`);
      if (!made || made.challenge !== await sha256(verifier)) return text('Bad sign-in', 400);
      const token = random();
      await env.DB.prepare('INSERT INTO sessions (hash, sub, created) VALUES (?, ?, ?)').bind(await sha256(token), made.sub, now()).run();
      return json({ token });
    }
    if (url.pathname.startsWith('/p/')) return fromPhone(env, url);
    return signedIn(env, request, url);
  },
};

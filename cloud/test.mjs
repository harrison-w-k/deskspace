// node cloud/test.mjs : the whole sign-in, with Google faked and SQLite standing in for D1.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import worker, { sha256 } from './worker.js';

const sql = new DatabaseSync(':memory:');
sql.exec(readFileSync(new URL('./schema.sql', import.meta.url), 'utf8'));
const DB = { prepare: q => ({ bind: (...a) => ({
  first: async () => sql.prepare(q).get(...a) ?? null,
  run: async () => ({ meta: { changes: Number(sql.prepare(q).run(...a).changes) } }),
}) }) };
const env = { DB, GOOGLE_CLIENT_ID: 'id', GOOGLE_CLIENT_SECRET: 's', ALLOWED_EMAILS: 'me@example.com' };
const at = (path, init) => worker.fetch(new Request(`https://d.example${path}`, init), env);

let email = 'me@example.com';
globalThis.fetch = async () => Response.json({ id_token: `x.${Buffer.from(JSON.stringify({ aud: 'id', iss: 'accounts.google.com', exp: 9e9, sub: email, email, email_verified: true })).toString('base64url')}.y` });

async function google(path) {
  const start = await at(path);
  const state = new URL(start.headers.get('location')).searchParams.get('state');
  return at(`/callback?code=g&state=${state}`, { headers: { cookie: `s=${state}` } });
}

const verifier = 'v'.repeat(48);
const login = `/login?port=5000&state=${'a'.repeat(32)}&challenge=${await sha256(verifier)}`;
const back = new URL((await google(login)).headers.get('location'));
assert.equal(back.host, '127.0.0.1:5000');
const code = back.searchParams.get('code');
const trade = v => at('/token', { method: 'POST', body: JSON.stringify({ code, verifier: v }) });
const { token } = await (await trade(verifier)).json();
assert.equal((await trade(verifier)).status, 400, 'a code works once');

const auth = { authorization: `Bearer ${token}` };
assert.equal((await at('/settings', { headers: auth })).status, 404);
assert.equal((await at('/settings', { method: 'PUT', headers: auth, body: '{"fps":30}' })).status, 200);
assert.deepEqual(await (await at('/settings', { headers: auth })).json(), { fps: 30 });
assert.equal((await at('/settings', { headers: { authorization: 'Bearer 00' } })).status, 401);

const { phone } = await (await at('/me', { headers: auth })).json();
const key = new URL(phone).pathname;
assert.equal((await at(`${key}/85%25`)).status, 200);
assert.equal((await at(`${key}/health?sleep=7.5&steps=8,123&rest=999`)).status, 200);
assert.equal((await at('/p/wrong/85')).status, 404);
assert.equal((await at(`${key}/health?sleep=&steps=`)).status, 200);
const inbox = await (await at('/inbox', { headers: auth })).json();
assert.equal(inbox.battery.level, 85);
assert.deepEqual([inbox.health.sleep, inbox.health.steps, inbox.health.rest], [7.5, 8123, undefined]);

assert.equal((await at('/signout', { method: 'POST', headers: auth })).status, 200);
assert.equal((await at('/me', { headers: auth })).status, 401);

email = 'stranger@example.com';
assert.equal((await google('/phone')).status, 403);
assert.equal((await at('/callback?code=g&state=abc')).status, 400, 'no cookie, no sign-in');
console.log('cloud: ok');

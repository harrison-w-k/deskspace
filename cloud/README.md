# DeskSpace account server

A Cloudflare Worker with a D1 database: Google sign-in, saved settings, and the phone's battery and health numbers.

Check: `node cloud/test.mjs`. Put it online: `cd cloud && npx wrangler deploy`.

Once, to turn sign-in on:

1. In [Google Cloud Console](https://console.cloud.google.com/apis/credentials) set up the consent screen (External,
   add yourself as a test user), then create an **OAuth client ID** of type **Web application** with the redirect URI
   `https://deskspace.example.workers.dev/callback`.
2. In the Cloudflare dashboard, Workers, `deskspace`, Settings, Variables and Secrets, add three **secrets**:
   `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` and `ALLOWED_EMAILS` (who may sign in, comma separated).

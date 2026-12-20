# Bug report relay

A small Cloudflare Worker between the app's "Report a bug" form and a Discord webhook. The app only
knows the relay's address, which is fine to be public. Only the Worker knows the webhook.

It accepts `POST /report` with `{ area, description, contact, version, system }`, builds the Discord
message itself, and limits each sender to about 3 reports a minute (20 for everyone together, per
Cloudflare location). It stores nothing; the sender's IP is only used for that limit.

## Setting it up

You need a free Cloudflare account and Node.js. In this folder:

1. `npx wrangler login` opens the browser to sign in.
2. `npx wrangler deploy` uploads the relay and prints its address
   (`https://nk-bug-relay.<your-subdomain>.workers.dev`). The first time, it asks you to choose the
   subdomain. It becomes public, so don't use your own name or email in it.
3. `npx wrangler secret put DISCORD_WEBHOOK` asks for the webhook address. Paste it there and
   nowhere else.
4. Put the relay's address plus `/report` in `RELAY_URL` in
   `Desktop/crates/nk-core/src/api/bug_report.rs`.

To change the webhook later, run step 3 again. The apps don't need an update.

## Testing

`npm test` (no packages to install, and nothing is sent to Discord).

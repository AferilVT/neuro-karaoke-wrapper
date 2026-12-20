import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import worker from "../src/index.js";

const WEBHOOK = "https://discord.test/api/webhooks/1/secret";
const realFetch = globalThis.fetch;
const realError = console.error;
let posted, logged, discord;

beforeEach(() => {
	posted = [];
	logged = [];
	discord = () => new Response(null, { status: 204 });
	globalThis.fetch = async (url, init) => {
		posted.push({ url, body: JSON.parse(init.body) });
		return discord();
	};
	console.error = (...a) => logged.push(a.join(" "));
});
afterEach(() => {
	globalThis.fetch = realFetch;
	console.error = realError;
});

const limiter = (max) => {
	const seen = new Map();
	return {
		limit: async ({ key }) => {
			seen.set(key, (seen.get(key) ?? 0) + 1);
			return { success: seen.get(key) <= max };
		},
	};
};
const env = (over = {}) => ({ DISCORD_WEBHOOK: WEBHOOK, PER_SENDER: limiter(3), EVERYONE: limiter(20), ...over });
const good = { area: "Radio", description: "It stops\nafter a song", contact: "", version: "1.2.3", system: "TestOS" };
const post = (body, { ip = "192.0.2.1", type = "application/json", path = "/report" } = {}) =>
	new Request(`https://relay.test${path}`, {
		method: "POST",
		headers: { "Content-Type": type, "CF-Connecting-IP": ip },
		body: typeof body === "string" ? body : JSON.stringify(body),
	});

test("a report reaches Discord without pinging anyone", async () => {
	const res = await worker.fetch(post({ ...good, description: "@everyone hi" }), env());
	assert.equal(res.status, 204);
	assert.equal(posted[0].url, WEBHOOK);
	assert.deepEqual(posted[0].body.allowed_mentions, { parse: [] });
	const [embed] = posted[0].body.embeds;
	assert.equal(embed.description, "@everyone hi");
	assert.deepEqual(embed.fields.map((f) => f.name), ["Where", "Version", "System"]);
});

test("a given Discord name is passed on", async () => {
	await worker.fetch(post({ ...good, contact: " someone " }), env());
	assert.equal(posted[0].body.embeds[0].fields[3].value, "someone");
});

test("callers can't add anything of their own to the message", async () => {
	const extra = { ...good, username: "Admin", content: "spam", embeds: [{ title: "x" }], allowed_mentions: { parse: ["everyone"] } };
	await worker.fetch(post(extra), env());
	assert.equal(posted[0].body.content, undefined);
	assert.equal(posted[0].body.username, "Neuro Karaoke bug reports");
	assert.deepEqual(posted[0].body.allowed_mentions, { parse: [] });
	assert.equal(posted[0].body.embeds.length, 1);
});

test("long text is cut by characters, never through an emoji", async () => {
	await worker.fetch(post({ ...good, description: "😀".repeat(2500) }), env());
	assert.equal(posted[0].body.embeds[0].description, "😀".repeat(2000));
});

test("anything that isn't a report is refused and not posted", async () => {
	const e = env({ PER_SENDER: limiter(100) });
	for (const bad of ["", "{", "null", "[]", '"x"', { ...good, description: "  " }, { ...good, version: 5 }, { description: "x" }]) {
		assert.equal((await worker.fetch(post(bad), e)).status, 400, JSON.stringify(bad));
	}
	assert.equal((await worker.fetch(post("x".repeat(17000)), e)).status, 413);
	assert.equal((await worker.fetch(post(good, { type: "text/plain" }), e)).status, 415);
	assert.equal((await worker.fetch(post(good, { path: "/" }), e)).status, 404);
	assert.equal((await worker.fetch(new Request("https://relay.test/report"), e)).status, 405);
	assert.equal(posted.length, 0);
});

test("one sender is limited without blocking others", async () => {
	const e = env();
	const from = async (ip) => (await worker.fetch(post(good, { ip }), e)).status;
	assert.deepEqual([await from("192.0.2.1"), await from("192.0.2.1"), await from("192.0.2.1")], [204, 204, 204]);
	assert.equal(await from("192.0.2.1"), 429);
	assert.equal(await from("192.0.2.2"), 204);
});

test("many senders together are limited too", async () => {
	const e = env({ EVERYONE: limiter(2) });
	const codes = [];
	for (const n of [1, 2, 3]) codes.push((await worker.fetch(post(good, { ip: `192.0.2.${n}` }), e)).status);
	assert.deepEqual(codes, [204, 204, 429]);
	assert.equal(posted.length, 2);
});

test("failures never give away the webhook", async () => {
	const failures = [
		[() => new Response(`Unknown webhook ${WEBHOOK}`, { status: 404 }), 502],
		[() => new Response("slow down", { status: 429 }), 429],
		[() => { throw new Error(`connect ${WEBHOOK}`); }, 502],
	];
	for (const [answer, status] of failures) {
		discord = answer;
		const res = await worker.fetch(post(good), env());
		assert.equal(res.status, status);
		assert.doesNotMatch(await res.text(), /discord|secret/i);
	}
	assert.ok(logged.length > 0);
	assert.doesNotMatch(logged.join("\n"), /secret/);
});

test("without the secret it says reports are off", async () => {
	assert.equal((await worker.fetch(post(good), env({ DISCORD_WEBHOOK: undefined }))).status, 503);
	assert.equal(posted.length, 0);
});

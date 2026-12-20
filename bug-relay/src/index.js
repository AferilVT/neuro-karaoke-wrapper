// Takes bug reports from the Neuro Karaoke apps and posts them to a Discord webhook. The webhook
// is a Worker secret (DISCORD_WEBHOOK), so it is in neither the apps nor this repository.
//
// Anyone can call this address, so it only ever builds its own fixed message out of plain text:
// callers can't choose the message's look, sender name, links to ping people, or anything else.

const MAX_BODY = 16 * 1024;
const LIMITS = { area: 40, description: 2000, contact: 64, version: 20, system: 200 };
const REQUIRED = ["area", "description", "version", "system"];

const reply = (status, text) => new Response(text, { status, headers: { "Cache-Control": "no-store" } });

export default {
	async fetch(request, env) {
		if (new URL(request.url).pathname !== "/report") return reply(404, "Not found");
		if (request.method !== "POST") return reply(405, "Use POST");
		// Also stops other websites from sending reports through a visitor's browser: asking for
		// JSON makes the browser check with us first, and we never allow it.
		const type = (request.headers.get("Content-Type") ?? "").split(";")[0].trim().toLowerCase();
		if (type !== "application/json") return reply(415, "Send JSON");
		if (!env.DISCORD_WEBHOOK) {
			console.error("The DISCORD_WEBHOOK secret is not set");
			return reply(503, "Reports are off right now");
		}

		const sender = request.headers.get("CF-Connecting-IP") ?? "unknown";
		if (!(await env.PER_SENDER.limit({ key: sender })).success) return reply(429, "Too many reports");

		const body = await readLimited(request);
		if (body === null) return reply(413, "Too large");
		const report = parse(body);
		if (!report) return reply(400, "Not a valid report");

		// Counted last, so junk can't use up everyone's share.
		if (!(await env.EVERYONE.limit({ key: "all" })).success) return reply(429, "Too many reports");

		let sent;
		try {
			sent = await fetch(env.DISCORD_WEBHOOK, {
				method: "POST",
				headers: { "Content-Type": "application/json" },
				body: JSON.stringify(message(report)),
			});
		} catch {
			// The error itself could name the webhook, so it is neither logged nor returned.
			console.error("Discord could not be reached");
			return reply(502, "Couldn't deliver the report");
		}
		if (sent.ok) return new Response(null, { status: 204 });
		console.error(`Discord answered ${sent.status}`);
		return sent.status === 429 ? reply(429, "Too many reports") : reply(502, "Couldn't deliver the report");
	},
};

/** The body as text, or null once it passes MAX_BODY (without reading the rest). */
async function readLimited(request) {
	if (!request.body) return "";
	const reader = request.body.getReader();
	const decoder = new TextDecoder();
	let size = 0;
	let text = "";
	for (;;) {
		const { done, value } = await reader.read();
		if (done) return text + decoder.decode();
		size += value.byteLength;
		if (size > MAX_BODY) {
			await reader.cancel();
			return null;
		}
		text += decoder.decode(value, { stream: true });
	}
}

/** The report with every field trimmed and cut to its limit, or null if it isn't one. */
function parse(body) {
	let raw;
	try {
		raw = JSON.parse(body);
	} catch {
		return null;
	}
	if (raw === null || typeof raw !== "object") return null;
	const report = {};
	for (const [field, max] of Object.entries(LIMITS)) {
		const value = raw[field] ?? "";
		if (typeof value !== "string") return null;
		// By character, so an emoji is never cut in half.
		report[field] = [...value.trim()].slice(0, max).join("");
	}
	return REQUIRED.every((field) => report[field]) ? report : null;
}

function message(r) {
	const field = (name, value) => ({ name, value, inline: true });
	const fields = [field("Where", r.area), field("Version", r.version), field("System", r.system)];
	if (r.contact) fields.push(field("Discord name", r.contact));
	return {
		username: "Neuro Karaoke bug reports",
		// Nothing a user types may ping anyone.
		allowed_mentions: { parse: [] },
		embeds: [{ title: "Bug report (desktop app)", description: r.description, color: 0x00d4ff, fields }],
	};
}

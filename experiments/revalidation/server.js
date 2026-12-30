// Bun inside compose dev. Only publish 127.0.0.1:30003; no control routes on Foundry.
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
const upstreamMap = "http://host.docker.internal:30001/maps/server-test.png";
const upstreamHost = { Host: "localhost:30001" };
const original = await fetch(upstreamMap, { headers: upstreamHost });
const a = Buffer.from(await original.arrayBuffer());
if (
	original.status !== 200 ||
	a.length !== 7181 ||
	new Bun.CryptoHasher("sha256").update(a).digest("hex") !==
		"0be39df4e3baa0ca31f5fb383ec5b0346e45e14f97f140eb04f175097ab4a251"
)
	throw Error("Unexpected P0.3.4 map");
const b = Buffer.from(
	"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
	"base64"
);
const root = new URL("../modules/flc-sw-poc/", import.meta.url);
let mode = "origin";
let wire = [];
const modes = [
	"origin",
	"a",
	"b",
	"date",
	"date-b",
	"none",
	"vary",
	"private",
	"no-store",
	"304-private",
	"401",
	"403",
	"404",
	"410",
	"503",
	"down",
	"parallel"
];
const base = "http://localhost:30003";
async function image(req, res) {
	const etag = req.headers["if-none-match"];
	const date = req.headers["if-modified-since"];
	const record = {
		validator: etag ?? date ?? null,
		method: etag ? "INM" : date ? "IMS" : null,
		policy: req.headers["cache-control"] ?? null
	};
	wire.push(record);
	if (mode === "down") {
		Object.assign(record, { status: null, bytes: 0 });
		req.socket.destroy();
		return;
	}
	let body,
		status,
		headers = {};
	if (mode === "origin") {
		const conditions = { ...upstreamHost };
		if (etag) conditions["if-none-match"] = etag;
		if (date) conditions["if-modified-since"] = date;
		for (const k of ["cache-control", "pragma"]) {
			if (req.headers[k]) conditions[k] = req.headers[k];
		}
		const upstream = await fetch(upstreamMap, { headers: conditions });
		status = upstream.status;
		for (const k of [
			"etag",
			"last-modified",
			"cache-control",
			"vary",
			"content-type",
			"content-length"
		]) {
			if (upstream.headers.has(k)) headers[k] = upstream.headers.get(k);
		}
		body = Buffer.from(await upstream.arrayBuffer());
	} else if (/^\d+$/.test(mode)) {
		status = Number(mode);
		headers["cache-control"] = "no-store";
		body = Buffer.from("test " + mode);
	} else {
		if (mode === "parallel") await Bun.sleep(100);
		const versionB =
			["b", "date-b", "parallel"].includes(mode) ||
			(mode === "vary" && req.headers.accept === "image/png");
		const tag = versionB ? '"public-b"' : original.headers.get("etag");
		const modified = versionB
			? "Tue, 29 Dec 2026 10:00:00 GMT"
			: original.headers.get("last-modified");
		const hasTag = !["date", "date-b", "none"].includes(mode);
		status =
			(hasTag && etag === tag) || (!etag && mode !== "none" && date === modified) ? 304 : 200;
		headers["cache-control"] = status === 304 ? "no-cache, must-revalidate" : "no-cache";
		if (["private", "no-store", "304-private"].includes(mode)) {
			headers["cache-control"] = mode === "no-store" ? "no-store" : "private";
			if (mode !== "304-private") status = 200;
		}
		if (hasTag) headers.etag = tag;
		if (mode !== "none") headers["last-modified"] = modified;
		if (mode === "vary") headers.vary = "Accept";
		body = status === 304 ? Buffer.alloc(0) : versionB ? b : a;
		if (status === 200)
			Object.assign(headers, { "content-type": "image/png", "content-length": body.length });
	}
	res.once("finish", () => Object.assign(record, { status, bytes: body.length }));
	res.writeHead(status, headers);
	res.end(body);
}
const scripts = ["sw.js", "revalidate.js", "p04.js"];
createServer(async (req, res) => {
	try {
		const url = new URL(req.url, base);
		if (req.headers.host !== new URL(base).host) {
			res.writeHead(403).end();
			return;
		}
		if (url.pathname === "/maps/server-test.png") {
			await image(req, res);
			return;
		}
		if (url.pathname === "/game") {
			res.setHeader("content-type", "text/html");
			res.end(
				'<!doctype html><title>P0.4 test</title><script type="module" src="/matrix.js"></script>'
			);
			return;
		}
		const script = scripts.find((s) => url.pathname === "/modules/flc-sw-poc/" + s);
		if (script || url.pathname === "/matrix.js") {
			res.setHeader("content-type", "text/javascript");
			if (script === "sw.js") res.setHeader("Service-Worker-Allowed", "/game");
			res.end(
				await readFile(script ? new URL(script, root) : new URL("./matrix.js", import.meta.url))
			);
			return;
		}
		if (
			req.method === "POST" &&
			req.headers.origin === base &&
			url.pathname === "/mode" &&
			modes.includes(url.searchParams.get("set"))
		) {
			mode = url.searchParams.get("set");
			wire = [];
			res.end();
		} else if (url.pathname === "/wire") {
			res.setHeader("cache-control", "no-store");
			res.end(JSON.stringify(wire));
		} else if (req.method === "POST" && req.headers.origin === base && url.pathname === "/result") {
			let result = "";
			for await (const chunk of req) {
				result += chunk;
				if (result.length > 32768) throw Error("Report size");
			}
			console.log(JSON.stringify(JSON.parse(result)));
			res.end();
		} else res.writeHead(404).end();
	} catch {
		if (!res.headersSent) res.writeHead(500);
		res.end();
	}
}).listen(30003, "0.0.0.0", () => console.log("P0.4 ready"));

// Classic worker imported only by sw.js?p04. Both loopback origins are isolated labs.
(() => {
	const { origin } = self.location;
	if (
		!["http://localhost:30001", "http://localhost:30003"].includes(origin) ||
		self.registration.scope !== origin + "/game"
	)
		return;
	const map = origin + "/maps/server-test.png";
	const cacheName = "flc-revalidation-p04-v1";
	const digestHeader = "x-flc-p04-sha256";
	const limit = 64 * 1024; // Only the small public fixture is enrolled.
	const history = [];
	const pending = new Map();
	let queue = Promise.resolve();

	function exclusive(task) {
		const next = queue.then(task);
		queue = next.catch(() => {});
		return next;
	}

	function condition(headers) {
		const tag = headers.get("etag");
		if (tag !== null) return /^(?:W\/)?"[\x21\x23-\x7e]*"$/.test(tag) && ["If-None-Match", tag];
		const date = headers.get("last-modified");
		// Date-only validation is explicitly qualified only for the controlled date fixture.
		if (
			origin === "http://localhost:30003" &&
			date &&
			Number.isFinite(Date.parse(date)) &&
			new Date(date).toUTCString() === date
		)
			return ["If-Modified-Since", date];
	}

	function permitted(h) {
		return (
			h.get("content-type") === "image/png" &&
			!h.has("vary") &&
			!h.has("content-encoding") &&
			!h.has("content-range") &&
			!/(?:^|,)\s*(?:private|no-store)\s*(?:=|,|$)/i.test(h.get("cache-control") || "") &&
			Number(h.get("content-length")) > 0 &&
			Number(h.get("content-length")) <= limit
		);
	}

	async function inspect(response) {
		if (!response || response.status !== 200 || !permitted(response.headers) || !response.body)
			return;
		const size = Number(response.headers.get("content-length"));
		const bytes = new Uint8Array(size);
		const reader = response.body.getReader();
		let offset = 0;
		for (;;) {
			const { done, value } = await reader.read();
			if (done) break;
			if (value.length > size - offset) {
				void reader.cancel().catch(() => {});
				return;
			}
			bytes.set(value, offset);
			offset += value.length;
		}
		if (offset !== size || ![137, 80, 78, 71, 13, 10, 26, 10].every((v, i) => bytes[i] === v))
			return;
		const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
		const sha = Array.from(hash, (b) => b.toString(16).padStart(2, "0")).join("");
		return { bytes, sha };
	}

	async function save(cache, headers, body) {
		const stored = new Headers(headers);
		stored.set(digestHeader, body.sha);
		await cache.put(map, new Response(body.bytes, { headers: stored }));
	}

	async function seed() {
		const response = await fetch(map, {
			credentials: "omit",
			cache: "no-store",
			redirect: "error"
		});
		if (response.url !== map || response.type !== "basic" || !condition(response.headers)) {
			throw new Error("Unqualified server response");
		}
		const body = await inspect(response);
		if (!body) throw new Error("Unexpected public PNG");
		await save(await caches.open(cacheName), response.headers, body);
		return body.sha;
	}

	// An unqualified network reply belongs to the original anonymous reader only.
	function singleReader(response, request) {
		let available = request.credentials === "omit";
		return () => {
			if (!available) return;
			available = false;
			return response;
		};
	}

	async function resolve(request, row) {
		const cache = await caches.open(cacheName);
		const saved = await cache.match(map);
		const body = await inspect(saved);
		const validator = saved && condition(saved.headers);
		row.local = body?.sha ?? null;
		if (!body || body.sha !== saved.headers.get(digestHeader) || !validator) {
			if (saved) await cache.delete(map);
			return;
		}
		row.validator = validator;
		const headers = new Headers(request.headers);
		headers.set(...validator);
		// Foundry on this Caddy route returns a full 200 for request Cache-Control: no-cache.
		// Supply an explicit revalidation directive before Fetch applies its no-store defaults.
		if (!headers.has("cache-control")) headers.set("cache-control", "max-age=0");
		// Bypass the browser HTTP cache for the actual conditional GET.
		const response = await fetch(request, {
			headers,
			mode: "same-origin",
			credentials: "omit",
			cache: "no-store",
			redirect: "error",
			signal: AbortSignal.timeout(10000)
		});
		row.status = response.status;
		if (response.status === 304) {
			const merged = new Headers(saved.headers);
			merged.delete(digestHeader);
			for (const [k, v] of response.headers) {
				if (k !== "content-length" && k !== digestHeader) merged.set(k, v);
			}
			const tag = response.headers.get("etag");
			const date = response.headers.get("last-modified");
			const compatible =
				validator[0] === "If-None-Match"
					? !tag || tag === validator[1]
					: !tag && (!date || date === validator[1]);
			if (
				!compatible ||
				!permitted(merged) ||
				Number(merged.get("content-length")) !== body.bytes.length
			) {
				await cache.delete(map);
				return;
			}
			await save(cache, merged, body);
			row.source = "cache";
			return () => new Response(body.bytes, { headers: merged });
		}
		if (response.status === 200) {
			if (response.type === "basic" && response.url === map && condition(response.headers)) {
				const updated = await inspect(response.clone());
				if (updated) {
					await save(cache, response.headers, updated);
					row.source = "network-update";
					return () => response.clone();
				}
			}
			await cache.delete(map);
			if (request.credentials === "omit") row.source = "network";
			return singleReader(response, request);
		}
		if ([401, 403, 404, 410].includes(response.status)) await cache.delete(map);
		if (request.credentials === "omit") row.source = "network-error";
		return singleReader(response, request);
	}

	function measured(request) {
		const row = { started: new Date().toISOString(), source: "network-fallback" };
		const start = performance.now();
		return resolve(request, row).finally(() => {
			row.ms = Math.round((performance.now() - start) * 10) / 10;
			history.push(row);
			if (history.length > 32) history.shift();
		});
	}

	self.addEventListener("message", (event) => {
		if (event.origin !== origin || event.source?.url.split(/[?#]/)[0] !== origin + "/game") return;
		const port = event.ports[0];
		if (!port) return;
		if (event.data === "p04:history") port.postMessage(history);
		if (event.data === "p04:seed")
			event.waitUntil(
				exclusive(seed).then(
					(sha) => port.postMessage({ sha }),
					() => port.postMessage({ error: "Seed failed" })
				)
			);
	});

	self.addEventListener("fetch", (event) => {
		const r = event.request;
		if (
			r.url !== map ||
			r.method !== "GET" ||
			!["cors", "same-origin"].includes(r.mode) ||
			!["", "image"].includes(r.destination) ||
			r.integrity ||
			[...r.headers.keys()].some((k) =>
				/^(range$|if-|authorization$|proxy-authorization$)/i.test(k)
			) ||
			/\bno-store\b/i.test(r.headers.get("cache-control") || "")
		)
			return;
		// Coalesce only identical requests; serialize other representations through publication.
		const key = JSON.stringify([
			r.mode,
			r.credentials,
			r.destination,
			r.referrer,
			r.referrerPolicy,
			r.cache,
			r.redirect,
			[...r.headers]
		]);
		if (!pending.has(key)) {
			if (pending.size >= 8) return;
			const task = exclusive(() => measured(r));
			pending.set(key, task);
			const clear = () => pending.delete(key);
			task.then(clear, clear);
		}
		event.respondWith(
			pending.get(key).then(
				(deliver) => deliver?.() || fetch(r, { cache: "no-store" }),
				() => fetch(r, { cache: "no-store" })
			)
		);
	});
})();

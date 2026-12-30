import { register, command, map, cacheName, state, sha256 } from "/modules/flc-sw-poc/p04.js";
const A = "0be39df4e3baa0ca31f5fb383ec5b0346e45e14f97f140eb04f175097ab4a251";
const B = "431ced6916a2a21a156e38701afe55bbd7f88969fbbfc56d7fe099d47f265460";
const send = (result) => fetch("/result", { method: "POST", body: JSON.stringify(result) });
async function mode(value) {
	if (!(await fetch("/mode?set=" + value, { method: "POST" })).ok) throw Error("Mode");
}
async function seed(value) {
	await mode(value);
	await command("seed");
}
async function run(id, value, statuses, digest, stored, expectedSource, opts = {}) {
	const before = await state();
	await mode(value);
	const started = performance.now();
	const results = await Promise.all(
		Array.from({ length: opts.count || 1 }, async () => {
			let r;
			try {
				r = await fetch(map, { credentials: "omit", headers: opts.headers });
			} catch {
				return { status: null, sha: null };
			}
			const bytes = await r.arrayBuffer();
			let dimensions = null;
			if (r.ok) {
				const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
				dimensions = [bitmap.width, bitmap.height];
				bitmap.close();
			}
			return { status: r.status, sha: await sha256(bytes), dimensions };
		})
	);
	const ms = Math.round((performance.now() - started) * 10) / 10;
	const wire = await (await fetch("/wire")).json();
	const after = await state();
	const last = (await command("history")).at(-1);
	const statusList = wire.map((w) => w.status);
	const ok =
		(value === "down"
			? wire.length > 0 && wire.every((w) => w.status === null)
			: JSON.stringify(statusList) === JSON.stringify(statuses)) &&
		wire.every(
			(w) =>
				w.bytes ===
				(w.status === 304 || w.status == null
					? 0
					: [401, 403, 404, 410, 503].includes(w.status)
						? 8
						: w.status === 200 && (digest === B || (opts.count && stored === B))
							? 68
							: 7181)
		) &&
		results.every((r) => r.sha === digest || (digest === "error" && r.status === Number(value))) &&
		(after?.sha ?? null) === stored &&
		(!after || after.sha === after.expected) &&
		last.source === expectedSource &&
		(!opts.method || wire[0]?.method === opts.method) &&
		(!opts.policy || after?.policy === opts.policy) &&
		(!opts.dim || results.every((r) => JSON.stringify(r.dimensions) === JSON.stringify(opts.dim)));
	await send({
		id,
		ok,
		wire,
		before: before?.sha ?? null,
		results,
		source: last.source,
		ms,
		workerMs: last.ms,
		after
	});
	if (!ok) throw Error("Failed " + id);
}
async function matrix() {
	if (!navigator.serviceWorker.controller) {
		await register();
		await navigator.serviceWorker.ready;
		location.reload();
		return;
	}
	if (new URL(location.href).searchParams.has("restart")) {
		await run("10-profile-reopen", "b", [304], B, B, "cache", { method: "INM" });
		await send({ complete: "reopen" });
		return;
	}
	await seed("origin");
	await run("1", "origin", [304], A, A, "cache", { method: "INM", dim: [379, 263] });
	await run("2", "b", [200], B, B, "network-update", { method: "INM", dim: [1, 1] });
	await run("3", "b", [304], B, B, "cache", { method: "INM", policy: "no-cache, must-revalidate" });
	const cache = await caches.open(cacheName);
	await cache.delete(map);
	await run("4", "origin", [200], A, null, "network-fallback");
	await seed("date");
	await run("5", "date", [304], A, A, "cache", { method: "IMS" });
	await run("5-changed", "date-b", [200], B, B, "network-update", { method: "IMS" });
	await run("6", "none", [200], A, null, "network");
	const unvalidated = await fetch(map, { credentials: "omit", cache: "no-store" });
	const headers = new Headers(unvalidated.headers);
	headers.set("x-flc-p04-sha256", A);
	await cache.put(map, new Response(await unvalidated.arrayBuffer(), { headers }));
	await run("6-local", "none", [200], A, null, "network-fallback");
	for (const code of ["401", "403", "404", "410", "503"]) {
		await seed("a");
		await run(
			code === "503" ? "8-503" : "7-" + code,
			code,
			[Number(code)],
			"error",
			code === "503" ? A : null,
			"network-error",
			{ method: "INM" }
		);
	}
	await run("8-down", "down", [], null, A, "network-fallback");
	const original = await cache.match(map);
	const bytes = new Uint8Array(await original.arrayBuffer());
	bytes[bytes.length - 1] ^= 1;
	await cache.put(map, new Response(bytes, { headers: original.headers }));
	await run("9", "a", [200], A, null, "network-fallback");
	await seed("a");
	await run("11-conditional", "vary", [304, 200], A, null, "network-fallback");
	await run("11-other", "vary", [200], B, null, "network-fallback", {
		headers: { Accept: "image/png" }
	});
	for (const policy of ["private", "no-store", "304-private"]) {
		await seed("a");
		const from304 = policy === "304-private";
		await run(
			policy,
			policy,
			from304 ? [304, 200] : [200],
			A,
			null,
			from304 ? "network-fallback" : "network"
		);
	}
	await seed("a");
	await run("12", "parallel", [200], B, B, "network-update", { method: "INM", count: 6 });
	await send({ complete: "matrix" });
}
matrix().catch((e) => send({ error: e.message }));

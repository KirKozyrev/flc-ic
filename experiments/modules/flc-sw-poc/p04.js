// Manual helpers for the isolated game document. No hooks or automatic registration.
export const map = location.origin + "/maps/server-test.png";
export const cacheName = "flc-revalidation-p04-v1";
const script = location.origin + "/modules/flc-sw-poc/sw.js";

function game() {
	if (
		!isSecureContext ||
		window !== window.top ||
		location.pathname !== "/game" ||
		!["http://localhost:30001", "http://localhost:30003"].includes(location.origin)
	) {
		throw new Error("Open the isolated game document");
	}
}

export async function register() {
	game();
	const scope = location.origin + "/game";
	for (const r of await navigator.serviceWorker.getRegistrations()) {
		if (!scope.startsWith(r.scope) && !r.scope.startsWith(scope)) continue;
		if (
			r.scope !== scope ||
			[r.active, r.waiting, r.installing]
				.filter(Boolean)
				.some((w) => ![script, script + "?p04"].includes(w.scriptURL))
		)
			throw new Error("Scope conflict");
	}
	const r = await navigator.serviceWorker.register(script + "?p04", {
		scope,
		updateViaCache: "none"
	});
	return { scope: r.scope, waiting: r.waiting?.state, installing: r.installing?.state };
}

export async function command(name) {
	game();
	const worker = navigator.serviceWorker.controller;
	if (worker?.scriptURL !== script + "?p04") throw new Error("Reopen the game after activation");
	const { port1, port2 } = new MessageChannel();
	return new Promise((resolve, reject) => {
		const timer = setTimeout(() => {
			port1.close();
			reject(new Error("Worker timeout"));
		}, 15000);
		port1.onmessage = ({ data }) => {
			clearTimeout(timer);
			port1.close();
			if (data?.error) reject(new Error(data.error));
			else resolve(data);
		};
		worker.postMessage("p04:" + name, [port2]);
	});
}

export async function sha256(bytes) {
	const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
	return Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("");
}

export async function state() {
	game();
	const entry = await (await caches.open(cacheName)).match(map);
	if (!entry) return null;
	return {
		sha: await sha256(await entry.arrayBuffer()),
		expected: entry.headers.get("x-flc-p04-sha256"),
		etag: entry.headers.get("etag"),
		modified: entry.headers.get("last-modified"),
		policy: entry.headers.get("cache-control"),
		vary: entry.headers.get("vary")
	};
}

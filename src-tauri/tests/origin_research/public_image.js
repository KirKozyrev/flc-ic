// Only the embedded public fixture is exercised. Run once for each transport.
const imageURL = "__BASE__/public.png";
const secondOrigin = "__FOREIGN__";
async function observe(mode, credentials) {
	const row = {};
	try {
		const response = await fetch(imageURL, { mode, credentials, cache: "no-store" });
		row.status = response.status;
		row.type = response.type;
		const blob = await response.blob();
		row.bytes = blob.size;
		const digest = await crypto.subtle.digest("SHA-256", await blob.arrayBuffer());
		row.hash = Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
		const bitmap = await createImageBitmap(blob);
		row.width = bitmap.width;
		const ctx = new OffscreenCanvas(32, 32).getContext("2d");
		ctx.drawImage(bitmap, 0, 0);
		row.pixelBytes = ctx.getImageData(0, 0, 32, 32).data.length;
		bitmap.close();
	} catch (error) {
		row.error = error.name;
	}
	return row;
}
function ask(target) {
	const ch = new MessageChannel();
	return new Promise((resolve) => {
		ch.port1.onmessage = (e) => {
			ch.port1.close();
			resolve(e.data);
		};
		target.postMessage("read", [ch.port2]);
	});
}
async function dedicated(blob) {
	const url = blob
		? URL.createObjectURL(
				new Blob(
					[
						"const imageURL=" +
							JSON.stringify(imageURL) +
							";" +
							observe.toString() +
							";onmessage=e=>observe('cors','omit').then(r=>e.ports[0].postMessage(r))"
					],
					{ type: "text/javascript" }
				)
			)
		: "/public_image.js";
	const w = new Worker(url);
	try {
		return await ask(w);
	} finally {
		w.terminate();
		if (blob) URL.revokeObjectURL(url);
	}
}
function frame(origin, sandbox, childWorker) {
	return new Promise((resolve) => {
		const f = document.createElement("iframe");
		if (sandbox) f.sandbox = "allow-scripts";
		const receive = (e) => {
			if (e.source !== f.contentWindow) return;
			window.removeEventListener("message", receive);
			f.remove();
			resolve(e.data);
		};
		window.addEventListener("message", receive);
		f.src = origin + "/public-page?" + (childWorker ? "worker" : "frame");
		document.body.append(f);
	});
}
async function run() {
	const results = [];
	async function record(name, promise) {
		const row = await promise;
		const checks = {
			status: row.status === 200,
			type:
				row.type === (["foreign", "sandbox", "foreignworker"].includes(name) ? "cors" : "basic"),
			bytes: row.bytes === 1200,
			hash: row.hash === "d1084691a78c86769eec196bd4e945cfdf32c7fd6e2d2ad6fd39523666394eab",
			bitmap: row.width === 32,
			canvas: row.pixelBytes === 4096
		};
		await fetch(
			"/measurement?" +
				new URLSearchParams({
					name,
					...row,
					...Object.fromEntries(Object.entries(checks).map(([k, v]) => ["ok_" + k, v]))
				})
		);
		results.push(Object.values(checks).every(Boolean));
	}
	await record("document", observe("same-origin", "include"));
	await record("sameframe", frame(location.origin, false, false));
	await record("foreign", frame(secondOrigin, false, false));
	await record("sandbox", frame(secondOrigin, true, false));
	await record("foreignworker", frame(secondOrigin, false, true));
	await record("file", dedicated(false));
	await record("blob", dedicated(true));
	const shared = new SharedWorker("/public_image.js");
	await record("shared", ask(shared.port));
	shared.port.close();
	const registration = await navigator.serviceWorker.register("/public_image.js");
	await record("service", ask((await navigator.serviceWorker.ready).active));
	await registration.unregister();
	const img = new Image();
	img.src = imageURL;
	await img.decode();
	const ctx = document.createElement("canvas").getContext("2d");
	ctx.drawImage(img, 0, 0);
	results.push(img.naturalWidth === 32 && ctx.getImageData(0, 0, 32, 32).data.length === 4096);
	await fetch(results.every(Boolean) ? "/done" : "/failed");
}
if (typeof document === "undefined") {
	const reply = (e) => observe("cors", "omit").then((r) => e.ports[0].postMessage(r));
	if ("onconnect" in self)
		onconnect = (e) => {
			e.ports[0].onmessage = reply;
		};
	else
		onmessage = (e) => {
			const job = reply(e);
			if (e.waitUntil) e.waitUntil(job);
		};
} else if (parent !== window) {
	(location.search === "?worker" ? dedicated(true) : observe("cors", "same-origin")).then((r) =>
		parent.postMessage(r, "*")
	);
} else run().catch(() => fetch("/failed"));

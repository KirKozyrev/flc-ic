// The native transport runs the first-party document, image and Blob worker only.
const base = "__BASE__",
	asset = base + "/maps/server-test.png";
const hash = "0be39df4e3baa0ca31f5fb383ec5b0346e45e14f97f140eb04f175097ab4a251";
async function read(url, mode) {
	const r = {};
	try {
		const response = await fetch(url, { mode, cache: "no-store" });
		r.status = response.status;
		r.type = response.type;
		const blob = await response.blob();
		r.size = blob.size;
		if (response.type === "opaque") return r;
		r.hash = Array.from(
			new Uint8Array(await crypto.subtle.digest("SHA-256", await blob.arrayBuffer())),
			(b) => b.toString(16).padStart(2, "0")
		).join("");
		const bmp = await createImageBitmap(blob);
		r.width = bmp.width;
		r.height = bmp.height;
		const ctx = new OffscreenCanvas(1, 1).getContext("2d");
		ctx.drawImage(bmp, 0, 0);
		r.pixel = ctx.getImageData(0, 0, 1, 1).data.length;
		bmp.close();
	} catch (e) {
		r.error = e.name;
	}
	return r;
}
async function workerRead(mode) {
	const src = URL.createObjectURL(
		new Blob([read.toString(), ";onmessage=async e=>postMessage(await read(...e.data))"], {
			type: "text/javascript"
		})
	);
	const w = new Worker(src);
	try {
		return await new Promise((ok, fail) => {
			w.onmessage = (e) => ok(e.data);
			w.onerror = fail;
			w.postMessage([asset, mode]);
		});
	} finally {
		w.terminate();
		URL.revokeObjectURL(src);
	}
}
async function imageRead() {
	const r = {};
	try {
		const img = new Image();
		img.src = asset;
		await img.decode();
		r.width = img.naturalWidth;
		r.height = img.naturalHeight;
		const ctx = document.createElement("canvas").getContext("2d");
		ctx.drawImage(img, 0, 0);
		r.pixel = ctx.getImageData(0, 0, 1, 1).data.length;
	} catch (e) {
		r.error = e.name;
	}
	return r;
}
async function group(worker) {
	const rows = {};
	for (const mode of ["cors", "no-cors"])
		rows[mode] = await (worker ? workerRead(mode) : read(asset, mode));
	if (!worker) rows.image = await imageRead();
	return rows;
}
function networkFrame(name) {
	return new Promise((ok) => {
		const f = document.createElement("iframe");
		if (name === "sandbox") f.sandbox = "allow-scripts";
		const receive = (e) => {
			if (e.source !== f.contentWindow) return;
			window.removeEventListener("message", receive);
			f.remove();
			ok(e.data);
		};
		window.addEventListener("message", receive);
		f.src = base.replace("127.0.0.1", "localhost") + "/foundry-page?" + name;
		document.body.append(f);
	});
}
async function run() {
	if (parent !== window) {
		parent.postMessage(await group(location.search === "?worker"), "*");
		return;
	}
	let passed = true;
	async function record(name, rows, foreign) {
		for (const [mode, row] of Object.entries(rows)) {
			let ok;
			if (mode === "image")
				ok =
					row.width === 379 &&
					row.height === 263 &&
					(foreign ? row.error === "SecurityError" : row.pixel === 4);
			else if (foreign)
				ok =
					mode === "cors"
						? row.error === "TypeError" && row.type === undefined
						: row.type === "opaque" && row.status === 0 && row.size === 0;
			else
				ok =
					row.status === 200 &&
					row.type === "basic" &&
					row.size === 7181 &&
					row.hash === hash &&
					row.width === 379 &&
					row.height === 263 &&
					row.pixel === 4;
			await fetch(
				"/measurement?" + new URLSearchParams({ name, mode: mode.replace("-", ""), ...row, ok })
			);
			passed = passed && ok;
		}
	}
	await record("document", await group(false), false);
	await record("blob", await group(true), false);
	if (__NETWORK__)
		for (const name of ["foreign", "sandbox", "worker"])
			await record(name, await networkFrame(name), true);
	await fetch(passed ? "/done" : "/failed");
}
run().catch(() => fetch("/failed"));

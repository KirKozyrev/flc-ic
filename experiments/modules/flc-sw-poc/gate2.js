// Manually imported by the tester in the controlled game document.
const url = "http://localhost:30001/maps/server-test.png";
const cacheName = "flc-sw-poc-v1";
const expectedHash = "0be39df4e3baa0ca31f5fb383ec5b0346e45e14f97f140eb04f175097ab4a251";

async function decode(url) {
  const response = await fetch(url, {cache: "no-store", credentials: "omit"});
  if (!response.ok || response.url !== url) throw new Error("Unexpected map response");
  const image = await createImageBitmap(await response.blob());
  const result = {url: response.url, width: image.width, height: image.height};
  image.close();
  return result;
}

export async function decodeInWorker() {
  const code = `onmessage = async ({data}) => {
    try { postMessage(await (${decode.toString()})(data)); }
    catch (error) { postMessage({error: error.message}); }
  }`;
  const workerURL = URL.createObjectURL(new Blob([code], {type: "text/javascript"}));
  let worker, timer;
  try {
    worker = new Worker(workerURL);
    return await new Promise((resolve, reject) => {
      timer = setTimeout(() => reject(new Error("Worker timeout")), 15000);
      worker.onmessage = ({data}) => data.error ? reject(new Error(data.error)) : resolve(data);
      worker.onerror = event => reject(new Error(event.message));
      worker.postMessage(url);
    });
  } finally {
    clearTimeout(timer);
    worker?.terminate();
    URL.revokeObjectURL(workerURL);
  }
}

export async function prepare() {
  if (location.href.split(/[?#]/)[0] !== "http://localhost:30001/game" ||
      navigator.serviceWorker.controller?.scriptURL !== location.origin + "/modules/flc-sw-poc/sw.js") {
    throw new Error("Open the controlled game document");
  }
  const reg = await navigator.serviceWorker.getRegistration(location.href);
  if (!reg || reg.installing || reg.waiting || reg.active !== navigator.serviceWorker.controller) {
    throw new Error("Close all game windows on port 30001, then reopen the test world");
  }
  const startedUTC = new Date().toISOString();
  const cache = await caches.open(cacheName);
  await cache.delete(url);
  const fallback = await decode(url);
  const original = await fetch(url, {cache: "no-store", credentials: "omit", redirect: "error"});
  if (original.url !== url || original.status !== 200 || original.type !== "basic" ||
      original.headers.get("Content-Type") !== "image/png" ||
      original.headers.get("Content-Length") !== "7181") throw new Error("Unexpected PNG metadata");
  const hash = await crypto.subtle.digest("SHA-256", await original.clone().arrayBuffer());
  if (Array.from(new Uint8Array(hash), byte => byte.toString(16).padStart(2, "0")).join("") !== expectedHash) {
    throw new Error("Unexpected public PNG digest");
  }
  await cache.put(url, original);
  const documentDecode = await decode(url);
  const workerDecode = await decodeInWorker();
  for (const result of [fallback, documentDecode, workerDecode]) {
    if (result.width !== 379 || result.height !== 263) throw new Error("Unexpected decoded size");
  }
  return {startedUTC, finishedUTC: new Date().toISOString(), fallback, documentDecode, workerDecode};
}

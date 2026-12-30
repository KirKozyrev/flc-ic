// One public fixture, with metadata captured from its GET response on this test server.
export function choose() {
  const origin = "http://localhost:30001";
  if (location.origin !== origin || location.pathname !== "/game" ||
      navigator.serviceWorker.controller?.scriptURL !== origin + "/modules/flc-sw-poc/sw.js") {
    throw new Error("Откройте игровую страницу на порту 30001");
  }
  const url = origin + "/maps/server-test.png";
  const input = document.createElement("input");
  input.type = "file";
  input.accept = "image/png";
  input.style.cssText = "position:fixed;top:10px;left:10px;z-index:2147483647;background:white;color:black";
  input.oncancel = () => input.remove();
  input.onchange = async () => {
    const file = input.files[0];
    input.remove();
    try {
      if (file?.size !== 7181) throw new Error("Ожидался файл размером 7 181 Б");
      const startedUTC = new Date().toISOString();
      const digest = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
      const hash = Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("");
      if (hash !== "0be39df4e3baa0ca31f5fb383ec5b0346e45e14f97f140eb04f175097ab4a251") {
        throw new Error("SHA-256 не совпадает с публичным оригиналом");
      }
      const cache = await caches.open("flc-sw-poc-v1");
      await cache.put(url, new Response(file, {headers: {
        "Content-Type": "image/png",
        "Content-Length": "7181",
        "Cache-Control": "no-cache",
        "ETag": 'W/"1c0d-1a2bbf9401d"',
        "Last-Modified": "Mon, 28 Dec 2026 09:26:43 GMT"
      }}));
      const response = await fetch(url, {cache: "no-store", credentials: "omit"});
      const image = await createImageBitmap(await response.blob());
      console.log("Gate 3", {startedUTC, finishedUTC: new Date().toISOString(), url: response.url,
        status: response.status, width: image.width, height: image.height, hash});
      image.close();
    } catch (error) {
      console.error("Gate 3", error.message);
    }
  };
  document.body.append(input);
}

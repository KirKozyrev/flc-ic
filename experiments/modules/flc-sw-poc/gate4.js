// Standalone Cache Storage measurement. The synthetic keys are never fetched.
const sizes = [20, 100, 256, 500];
const mib = 1024 ** 2;
const name = "flc-sw-poc-large-v1";
const key = size => location.origin + "/flc-sw-poc-storage/" + size + ".bin";

async function measure(operation) {
  const startedUTC = new Date().toISOString();
  const start = performance.now();
  let last = start, maxGap = 0;
  const tick = () => {
    const now = performance.now();
    maxGap = Math.max(maxGap, now - last);
    last = now;
  };
  const timer = setInterval(tick, 16);
  try {
    const bytes = await operation();
    tick();
    return {startedUTC, finishedUTC: new Date().toISOString(), bytes,
      ms: Math.round(last - start), maxTimerGapMs: Math.round(maxGap)};
  } finally { clearInterval(timer); }
}

async function read(cache, size) {
  const entry = await cache.match(key(size));
  if (!entry) throw new Error("Запись отсутствует: " + size);
  const reader = entry.body.getReader();
  let bytes = 0;
  while (true) {
    const {value, done} = await reader.read();
    if (done) break;
    bytes += value.byteLength;
  }
  if (bytes !== size * mib) throw new Error("Не совпал размер: " + size);
  return bytes;
}

function checkOrigin() {
  if (location.origin !== "http://localhost:30001" || location.pathname !== "/game")
    throw new Error("Откройте игровую страницу на порту 30001");
}

export async function verifyRestart() {
  checkOrigin();
  if (!await caches.has(name)) throw new Error("Кеш отсутствует");
  const cache = await caches.open(name);
  const results = [];
  for (const size of sizes) results.push({size, read: await measure(() => read(cache, size))});
  console.log("Gate 4 restart", JSON.stringify(results));
}

export function choose() {
  checkOrigin();
  const picker = document.createElement("input");
  picker.type = "file";
  picker.multiple = true;
  picker.style.cssText = "position:fixed;top:10px;left:10px;z-index:2147483647;background:white;color:black";
  picker.oncancel = () => picker.remove();
  picker.onchange = async () => {
    const files = Array.from(picker.files).sort((a,b) => a.size - b.size);
    picker.remove();
    try {
      if (files.length !== sizes.length || files.some((f,i) =>
        f.size !== sizes[i]*mib || f.name !== sizes[i]+".bin")) throw new Error("Выберите четыре тестовых файла");
      if (await caches.has(name)) throw new Error("Тестовый кеш уже существует. Проверьте прежний результат.");
      const cache = await caches.open(name);
      for (const file of files) {
        const size = file.size / mib;
        const before = await navigator.storage.estimate();
        const write = await measure(async () => {
          await cache.put(key(size), new Response(file.stream()));
          return file.size;
        });
        const result = await measure(() => read(cache, size));
        const after = await navigator.storage.estimate();
        console.log("Gate 4", JSON.stringify({size, write, read:result,
          originUsageDelta: after.usage - before.usage,
          cacheStorageEstimate: after.usageDetails?.caches ?? null}));
      }
    } catch (error) { console.error("Gate 4", error.message); }
  };
  document.body.append(picker);
}

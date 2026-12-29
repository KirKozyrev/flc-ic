function readCounts(controller) {
  return new Promise((resolve, reject) => {
    const channel = new MessageChannel();
    const timer = setTimeout(() => {
      channel.port1.close();
      reject(new Error("Активный SW не ответил на диагностический запрос"));
    }, 5000);
    channel.port1.onmessage = ({data}) => {
      clearTimeout(timer);
      channel.port1.close();
      resolve(data);
    };
    controller.postMessage("flc-gate2-counts", [channel.port2]);
  });
}

export async function run(context = "document") {
  const controller = navigator.serviceWorker.controller;
  if (location.origin !== "http://localhost:30001" || location.pathname !== "/game" ||
      controller?.scriptURL !== location.origin + "/modules/flc-sw-poc/sw.js") {
    throw new Error("Откройте консоль игрового окна на localhost:30001/game");
  }
  const before = await readCounts(controller);
  const workerTest = context === "worker" ? await import("./gate2.js?worker-probe=1") : null;
  const startedUTC = new Date().toISOString();
  let result;
  if (workerTest) {
    result = await workerTest.decodeInWorker();
  } else {
    const response = await fetch("/maps/server-test.png", {cache: "no-store", credentials: "omit"});
    result = {status: response.status, bytes: (await response.arrayBuffer()).byteLength};
  }
  const finishedUTC = new Date().toISOString();
  const after = await readCounts(controller);
  const delta = Object.fromEntries(Object.keys(before).map(key => [key, after[key] - before[key]]));
  return {startedUTC, finishedUTC, context, ...result, delta};
}

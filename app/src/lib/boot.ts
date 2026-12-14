import { source, type Source } from "./ipc";
import { store } from "./store.svelte";
import { ui } from "./ui.svelte";

/** Wires the data source into the store: live metrics, service state, system info, 1 h history. */
export function boot(src: Source = source()) {
  let historyLoaded = false;
  src.onService((s) => {
    store.service = s;
    if (!s.up) ui.canWrite = false; // re-queried when the service comes back
    if (s.up) src.getSystemInfo().then((i) => (store.system = i)).catch(() => {});
  });
  let lastAt = 0;
  let askingInfo = false;
  src.onMetrics((m) => {
    // Hidden windows get no live metrics: the first message after a gap fetches what was missed.
    const gapSince = historyLoaded && Date.now() - lastAt > 2500 ? store.now : null;
    lastAt = Date.now();
    store.ingest(m);
    if (!m.info && store.info.size === 0 && !askingInfo) {
      // This window opened after the one message that carried the metric list.
      askingInfo = true;
      src.getInfo().then((list) => {
        if (store.info.size === 0) store.info = new Map(list.map((i) => [i.id, i]));
        if (store.info.size > 0) src.getHistory([...store.info.keys()], store.now - 3600).then((h) => store.loadHistory(h)).catch(() => {});
      }).catch(() => {}).finally(() => (askingInfo = false));
    }
    if (gapSince !== null) src.getHistory([...store.info.keys()], gapSince).then((h) => store.loadHistory(h)).catch(() => {});
    if (!store.service.up) store.service = { up: true };
    if (!historyLoaded) {
      historyLoaded = true;
      src.getHistory([...store.info.keys()], m.t - 3600).then((h) => store.loadHistory(h)).catch(() => {});
      if (!store.system) src.getSystemInfo().then((i) => (store.system = i)).catch(() => {});
    }
  });
  return src;
}

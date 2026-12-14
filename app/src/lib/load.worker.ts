// Busy work for Identify sensors: "cpu" spins, "mem" copies large buffers.
self.onmessage = (e: MessageEvent<"cpu" | "mem">) => {
  if (e.data === "cpu") {
    let x = 0;
    for (;;) x = (x * 1103515245 + 12345) | 0;
  }
  const a = new Uint8Array(64 << 20), b = new Uint8Array(64 << 20);
  for (;;) { b.set(a); a.set(b); }
};

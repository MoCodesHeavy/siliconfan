/** Fixed-size time series: oldest points drop off when full. */
export class Ring {
  readonly t: Float64Array;
  readonly v: Float64Array;
  private start = 0;
  length = 0;
  constructor(readonly capacity: number) {
    this.t = new Float64Array(capacity);
    this.v = new Float64Array(capacity);
  }
  push(t: number, v: number) {
    const i = (this.start + this.length) % this.capacity;
    this.t[i] = t;
    this.v[i] = v;
    if (this.length < this.capacity) this.length++;
    else this.start = (this.start + 1) % this.capacity;
  }
  last(): [number, number] | undefined {
    if (!this.length) return undefined;
    const i = (this.start + this.length - 1) % this.capacity;
    return [this.t[i], this.v[i]];
  }
  /** Value at exactly time `t` (newest-first search; hover is usually recent). */
  at(t: number): number | undefined {
    for (let k = this.length - 1; k >= 0; k--) {
      const i = (this.start + k) % this.capacity;
      if (this.t[i] === t) return this.v[i];
      if (this.t[i] < t) return undefined;
    }
    return undefined;
  }
  /** Points with t >= since, oldest first. */
  since(since: number): { t: number[]; v: number[] } {
    const t: number[] = [], v: number[] = [];
    for (let k = 0; k < this.length; k++) {
      const i = (this.start + k) % this.capacity;
      if (this.t[i] >= since) { t.push(this.t[i]); v.push(this.v[i]); }
    }
    return { t, v };
  }
}

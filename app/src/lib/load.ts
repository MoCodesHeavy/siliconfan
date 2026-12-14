// Load generators for Identify sensors. Each returns a stop function.
const worker = (kind: "cpu" | "mem") => {
  const w = new Worker(new URL("./load.worker.ts", import.meta.url), { type: "module" });
  w.postMessage(kind);
  return w;
};

export function startCpu(): () => void {
  const ws = Array.from({ length: navigator.hardwareConcurrency || 8 }, () => worker("cpu"));
  return () => ws.forEach((w) => w.terminate());
}

export function startMem(): () => void {
  const ws = [worker("mem"), worker("mem")];
  return () => ws.forEach((w) => w.terminate());
}

/** A heavy fragment shader redrawn every frame on a 1024×1024 WebGL2 canvas. */
export function startGpu(canvas: HTMLCanvasElement): () => void {
  canvas.width = canvas.height = 1024;
  const gl = canvas.getContext("webgl2");
  if (!gl) return () => {};
  const sh = (type: number, src: string) => { const s = gl.createShader(type)!; gl.shaderSource(s, src); gl.compileShader(s); return s; };
  const prog = gl.createProgram()!;
  gl.attachShader(prog, sh(gl.VERTEX_SHADER, "#version 300 es\nin vec2 p;void main(){gl_Position=vec4(p,0,1);}"));
  gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, `#version 300 es
precision highp float;uniform float t;out vec4 o;
void main(){vec2 u=gl_FragCoord.xy/1024.;float a=0.;for(int i=0;i<400;i++){a+=sin(u.x*float(i)+t)*cos(u.y*float(i)-t);}o=vec4(fract(a),0,0,1);}`));
  gl.linkProgram(prog);
  gl.useProgram(prog);
  const buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const loc = gl.getAttribLocation(prog, "p");
  gl.enableVertexAttribArray(loc);
  gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
  const tl = gl.getUniformLocation(prog, "t");
  let run = true, frame = 0;
  const draw = () => {
    if (!run) return;
    gl.uniform1f(tl, frame++ / 60);
    for (let k = 0; k < 4; k++) gl.drawArrays(gl.TRIANGLES, 0, 3);
    requestAnimationFrame(draw);
  };
  requestAnimationFrame(draw);
  return () => { run = false; gl.getExtension("WEBGL_lose_context")?.loseContext(); };
}

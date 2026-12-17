"use client";

import { useEffect, useRef, type ReactNode } from "react";
import { FRAGMENT, VERTEX } from "./shader";

// Uniform values from the AYwpE hero in nudge-logo.pen. Lengths are CSS pixels.
const LOOK = {
  ground: "#090909",
  ink: "#ffffff",
  accent: "#3560dd",
  inkAlpha: 0.3,
  accentAmount: 0.035,
  speed: 0.03,
  scale: 2.4,
  cell: 12,
  mouseRadius: 220,
} as const;

// How far the glyph-free ellipse reaches past the copy's box, per axis.
const CALM_REACH = [1.4, 1.5] as const;

type Pointer = { x: number; y: number; inside: boolean };

/**
 * The top of the page, nav and hero, drawn over the animated ASCII field.
 * The element marked data-calm keeps the glyphs clear behind it.
 */
export function AsciiMasthead({ children }: { children: ReactNode }) {
  const root = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const el = root.current;
    const cv = canvas.current;
    if (!el || !cv) return;
    const field = createField(cv);
    if (!field) return; // No WebGL: the plain ground shows.

    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const calmEl = el.querySelector<HTMLElement>("[data-calm]");
    const target: Pointer = { x: 0, y: 0, inside: false };
    const eased = { x: 0, y: 0, strength: 0 };
    let dpr = 1;
    let calm = { cx: 0, cy: 0, w: 1, h: 1 };

    const measure = () => {
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      const box = el.getBoundingClientRect();
      cv.width = Math.round(box.width * dpr);
      cv.height = Math.round(box.height * dpr);
      const c = calmEl?.getBoundingClientRect();
      calm = c
        ? { cx: c.left - box.left + c.width / 2, cy: c.top - box.top + c.height / 2, w: c.width / 2, h: c.height / 2 }
        : { cx: box.width / 2, cy: 0, w: 1, h: 1 };
      if (still) draw(40);
    };

    const draw = (time: number) => {
      const h = cv.height / dpr;
      field.draw({
        time,
        resolution: [cv.width, cv.height],
        cell: LOOK.cell * dpr,
        mouseRadius: LOOK.mouseRadius * dpr,
        mouse: [eased.x * dpr, (h - eased.y) * dpr],
        mouseStrength: eased.strength,
        calmCenter: [calm.cx * dpr, (h - calm.cy) * dpr],
        calmSize: [calm.w * CALM_REACH[0] * dpr, calm.h * CALM_REACH[1] * dpr],
      });
      cv.dataset.ready = "";
    };

    const resize = new ResizeObserver(measure);
    resize.observe(el);
    if (calmEl) resize.observe(calmEl);
    measure();
    if (still) return () => { resize.disconnect(); field.dispose(); };

    const onMove = (e: PointerEvent) => {
      const box = el.getBoundingClientRect();
      target.x = e.clientX - box.left;
      target.y = e.clientY - box.top;
      // Jump on entry so the field doesn't sweep in from the last exit point.
      if (!target.inside) { eased.x = target.x; eased.y = target.y; }
      target.inside = true;
    };
    const onLeave = () => { target.inside = false; };
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerleave", onLeave);

    let frame = 0;
    let last = performance.now();
    const start = last;
    const tick = (now: number) => {
      const dt = Math.min((now - last) / 1000, 0.1);
      last = now;
      const follow = 1 - Math.exp(-dt * 8);
      eased.x += (target.x - eased.x) * follow;
      eased.y += (target.y - eased.y) * follow;
      eased.strength += ((target.inside ? 1 : 0) - eased.strength) * (1 - Math.exp(-dt * 3));
      draw((now - start) / 1000);
      frame = requestAnimationFrame(tick);
    };

    // Only animate while the masthead is on screen.
    const seen = new IntersectionObserver(([entry]) => {
      cancelAnimationFrame(frame);
      if (entry.isIntersecting) { last = performance.now(); frame = requestAnimationFrame(tick); }
    });
    seen.observe(el);

    return () => {
      cancelAnimationFrame(frame);
      seen.disconnect();
      resize.disconnect();
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerleave", onLeave);
      field.dispose();
    };
  }, []);

  return (
    <div ref={root} className="masthead">
      <canvas ref={canvas} className="masthead-field" aria-hidden />
      {children}
    </div>
  );
}

type Vec2 = readonly [number, number];
type Frame = {
  time: number;
  resolution: Vec2;
  cell: number;
  mouseRadius: number;
  mouse: Vec2;
  mouseStrength: number;
  calmCenter: Vec2;
  calmSize: Vec2;
};

function createField(cv: HTMLCanvasElement) {
  const gl = cv.getContext("webgl", { antialias: false, alpha: false });
  if (!gl) return null;
  const program = link(gl);
  if (!program) return null;

  const quad = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, quad);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const pos = gl.getAttribLocation(program, "a_pos");
  gl.enableVertexAttribArray(pos);
  gl.vertexAttribPointer(pos, 2, gl.FLOAT, false, 0, 0);
  gl.useProgram(program);

  const at = (name: string) => gl.getUniformLocation(program, `u_${name}`);
  gl.uniform3fv(at("ground"), rgb(LOOK.ground));
  gl.uniform3fv(at("ink"), rgb(LOOK.ink));
  gl.uniform3fv(at("accent"), rgb(LOOK.accent));
  gl.uniform1f(at("inkAlpha"), LOOK.inkAlpha);
  gl.uniform1f(at("accentAmount"), LOOK.accentAmount);
  gl.uniform1f(at("speed"), LOOK.speed);
  gl.uniform1f(at("scale"), LOOK.scale);

  const u = {
    time: at("time"), resolution: at("resolution"), cell: at("cell"), mouseRadius: at("mouseRadius"),
    mouse: at("mouse"), mouseStrength: at("mouseStrength"), calmCenter: at("calmCenter"), calmSize: at("calmSize"),
  };

  return {
    draw(f: Frame) {
      gl.viewport(0, 0, cv.width, cv.height);
      gl.uniform1f(u.time, f.time);
      gl.uniform2fv(u.resolution, f.resolution);
      gl.uniform1f(u.cell, f.cell);
      gl.uniform1f(u.mouseRadius, f.mouseRadius);
      gl.uniform2fv(u.mouse, f.mouse);
      gl.uniform1f(u.mouseStrength, f.mouseStrength);
      gl.uniform2fv(u.calmCenter, f.calmCenter);
      gl.uniform2fv(u.calmSize, f.calmSize);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    dispose() {
      gl.deleteBuffer(quad);
      gl.deleteProgram(program);
    },
  };
}

function link(gl: WebGLRenderingContext) {
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      console.error(gl.getShaderInfoLog(shader));
      return null;
    }
    gl.attachShader(program, shader);
    gl.deleteShader(shader);
  }
  gl.linkProgram(program);
  return gl.getProgramParameter(program, gl.LINK_STATUS) ? program : null;
}

function rgb(hex: string): [number, number, number] {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}

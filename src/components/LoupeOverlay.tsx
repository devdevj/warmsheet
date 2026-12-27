import React, { useCallback, useEffect, useRef, useState } from "react";
import { toAssetUrl } from "../api";
import { FORMAT_META, type FilmFormat, type FrameItem } from "../types";

export type LoupeMagnification = 2 | 4 | 6 | 8;

export interface LoupeCursorState {
  clientX: number;
  clientY: number;
  inStage: boolean;
  hoveredFrameId: string | null;
}

interface LoupeOverlayProps {
  active: boolean;
  magnification: LoupeMagnification;
  optical: boolean;
  format: FilmFormat;
  cols: number;
  frames: FrameItem[];
  hoveredFrameId: string | null;
  cursorRef: React.MutableRefObject<LoupeCursorState>;
  layoutKey?: string;
}

const LOUPE_DIAMETER = 240;
const LOUPE_RADIUS = LOUPE_DIAMETER / 2;
const LRU_MAX = 24;
const MAX_SHADER_FRAMES = 4;
const MAX_DECODE_DIM = 2048;
const MAX_UPLOAD_QUEUE_BACKPRESSURE = 4;

const VERT_SRC_GL2 = `#version 300 es
in vec2 a_pos;
out vec2 v_uv;
void main() {
  v_uv = a_pos * 0.5 + 0.5;
  gl_Position = vec4(a_pos, 0.0, 1.0);
}`;

const FRAG_SRC_GL2 = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 fragColor;

uniform vec2 u_cursor;
uniform float u_lensScreenRadius;
uniform float u_opticalStrength;
uniform int u_count;

uniform vec4 u_rect0;
uniform vec4 u_rect1;
uniform vec4 u_rect2;
uniform vec4 u_rect3;

uniform vec4 u_uvRect0;
uniform vec4 u_uvRect1;
uniform vec4 u_uvRect2;
uniform vec4 u_uvRect3;

uniform sampler2D u_tex0;
uniform sampler2D u_tex1;
uniform sampler2D u_tex2;
uniform sampler2D u_tex3;

const vec3 FILM_BASE = vec3(0.067, 0.067, 0.078);

vec3 sampleScene(vec2 screenPos) {
  if (u_count > 0) {
    if (
      screenPos.x >= u_rect0.x &&
      screenPos.x <= u_rect0.x + u_rect0.z &&
      screenPos.y >= u_rect0.y &&
      screenPos.y <= u_rect0.y + u_rect0.w
    ) {
      vec2 rel = (screenPos - u_rect0.xy) / u_rect0.zw;
      vec2 texUV = u_uvRect0.xy + rel * u_uvRect0.zw;
      return texture(u_tex0, texUV).rgb;
    }
  }
  if (u_count > 1) {
    if (
      screenPos.x >= u_rect1.x &&
      screenPos.x <= u_rect1.x + u_rect1.z &&
      screenPos.y >= u_rect1.y &&
      screenPos.y <= u_rect1.y + u_rect1.w
    ) {
      vec2 rel = (screenPos - u_rect1.xy) / u_rect1.zw;
      vec2 texUV = u_uvRect1.xy + rel * u_uvRect1.zw;
      return texture(u_tex1, texUV).rgb;
    }
  }
  if (u_count > 2) {
    if (
      screenPos.x >= u_rect2.x &&
      screenPos.x <= u_rect2.x + u_rect2.z &&
      screenPos.y >= u_rect2.y &&
      screenPos.y <= u_rect2.y + u_rect2.w
    ) {
      vec2 rel = (screenPos - u_rect2.xy) / u_rect2.zw;
      vec2 texUV = u_uvRect2.xy + rel * u_uvRect2.zw;
      return texture(u_tex2, texUV).rgb;
    }
  }
  if (u_count > 3) {
    if (
      screenPos.x >= u_rect3.x &&
      screenPos.x <= u_rect3.x + u_rect3.z &&
      screenPos.y >= u_rect3.y &&
      screenPos.y <= u_rect3.y + u_rect3.w
    ) {
      vec2 rel = (screenPos - u_rect3.xy) / u_rect3.zw;
      vec2 texUV = u_uvRect3.xy + rel * u_uvRect3.zw;
      return texture(u_tex3, texUV).rgb;
    }
  }
  return FILM_BASE;
}

void main() {
  vec2 p = v_uv * 2.0 - 1.0;
  float r = length(p);
  if (r > 1.0) {
    discard;
  }

  // Central r < 0.58 stays completely sharp (zero distortion & zero chromatic aberration)
  float edgeT = smoothstep(0.58, 1.0, r);
  float barrel = 1.0 + 0.14 * edgeT * edgeT * u_opticalStrength;
  vec2 warpedP = p * barrel;

  // Lateral R/G/B chromatic aberration toward the glass rim
  float ca = 0.018 * edgeT * edgeT * u_opticalStrength;
  vec2 warpedR = warpedP * (1.0 + ca);
  vec2 warpedG = warpedP;
  vec2 warpedB = warpedP * (1.0 - ca);

  // Map WebGL lens space (+X right, +Y up) -> DOM viewport pixels (+X right, +Y down)
  vec2 screenG = vec2(
    u_cursor.x + warpedG.x * u_lensScreenRadius,
    u_cursor.y - warpedG.y * u_lensScreenRadius
  );

  vec3 col;
  if (ca < 0.00001) {
    col = sampleScene(screenG);
  } else {
    vec2 screenR = vec2(
      u_cursor.x + warpedR.x * u_lensScreenRadius,
      u_cursor.y - warpedR.y * u_lensScreenRadius
    );
    vec2 screenB = vec2(
      u_cursor.x + warpedB.x * u_lensScreenRadius,
      u_cursor.y - warpedB.y * u_lensScreenRadius
    );
    col.r = sampleScene(screenR).r;
    col.g = sampleScene(screenG).g;
    col.b = sampleScene(screenB).b;
  }

  // Subtle optical glass peripheral vignette
  float vig = 1.0 - 0.18 * smoothstep(0.62, 1.0, r) * u_opticalStrength;
  col *= vig;

  // Thin upper-left curved glass specular highlight arc (p.x < 0, p.y > 0 is upper-left)
  vec2 dir = r > 0.001 ? p / r : vec2(0.0);
  float arcAlign = smoothstep(0.45, 0.96, dot(dir, normalize(vec2(-0.48, 0.88))));
  float arcBand = smoothstep(0.76, 0.86, r) * (1.0 - smoothstep(0.89, 0.96, r));
  float spec = arcAlign * arcBand * 0.14 * mix(0.25, 1.0, u_opticalStrength);
  col += vec3(spec);

  float alpha = smoothstep(1.0, 0.985, r);
  fragColor = vec4(col, alpha);
}`;

const VERT_SRC_GL1 = `
attribute vec2 a_pos;
varying vec2 v_uv;
void main() {
  v_uv = a_pos * 0.5 + 0.5;
  gl_Position = vec4(a_pos, 0.0, 1.0);
}`;

const FRAG_SRC_GL1 = `
precision highp float;
varying vec2 v_uv;

uniform vec2 u_cursor;
uniform float u_lensScreenRadius;
uniform float u_opticalStrength;
uniform int u_count;

uniform vec4 u_rect0;
uniform vec4 u_rect1;
uniform vec4 u_rect2;
uniform vec4 u_rect3;

uniform vec4 u_uvRect0;
uniform vec4 u_uvRect1;
uniform vec4 u_uvRect2;
uniform vec4 u_uvRect3;

uniform sampler2D u_tex0;
uniform sampler2D u_tex1;
uniform sampler2D u_tex2;
uniform sampler2D u_tex3;

const vec3 FILM_BASE = vec3(0.067, 0.067, 0.078);

vec3 sampleScene(vec2 screenPos) {
  if (u_count > 0) {
    if (
      screenPos.x >= u_rect0.x &&
      screenPos.x <= u_rect0.x + u_rect0.z &&
      screenPos.y >= u_rect0.y &&
      screenPos.y <= u_rect0.y + u_rect0.w
    ) {
      vec2 rel = (screenPos - u_rect0.xy) / u_rect0.zw;
      vec2 texUV = u_uvRect0.xy + rel * u_uvRect0.zw;
      return texture2D(u_tex0, texUV).rgb;
    }
  }
  if (u_count > 1) {
    if (
      screenPos.x >= u_rect1.x &&
      screenPos.x <= u_rect1.x + u_rect1.z &&
      screenPos.y >= u_rect1.y &&
      screenPos.y <= u_rect1.y + u_rect1.w
    ) {
      vec2 rel = (screenPos - u_rect1.xy) / u_rect1.zw;
      vec2 texUV = u_uvRect1.xy + rel * u_uvRect1.zw;
      return texture2D(u_tex1, texUV).rgb;
    }
  }
  if (u_count > 2) {
    if (
      screenPos.x >= u_rect2.x &&
      screenPos.x <= u_rect2.x + u_rect2.z &&
      screenPos.y >= u_rect2.y &&
      screenPos.y <= u_rect2.y + u_rect2.w
    ) {
      vec2 rel = (screenPos - u_rect2.xy) / u_rect2.zw;
      vec2 texUV = u_uvRect2.xy + rel * u_uvRect2.zw;
      return texture2D(u_tex2, texUV).rgb;
    }
  }
  if (u_count > 3) {
    if (
      screenPos.x >= u_rect3.x &&
      screenPos.x <= u_rect3.x + u_rect3.z &&
      screenPos.y >= u_rect3.y &&
      screenPos.y <= u_rect3.y + u_rect3.w
    ) {
      vec2 rel = (screenPos - u_rect3.xy) / u_rect3.zw;
      vec2 texUV = u_uvRect3.xy + rel * u_uvRect3.zw;
      return texture2D(u_tex3, texUV).rgb;
    }
  }
  return FILM_BASE;
}

void main() {
  vec2 p = v_uv * 2.0 - 1.0;
  float r = length(p);
  if (r > 1.0) {
    discard;
  }

  float edgeT = smoothstep(0.58, 1.0, r);
  float barrel = 1.0 + 0.14 * edgeT * edgeT * u_opticalStrength;
  vec2 warpedP = p * barrel;

  float ca = 0.018 * edgeT * edgeT * u_opticalStrength;
  vec2 warpedR = warpedP * (1.0 + ca);
  vec2 warpedG = warpedP;
  vec2 warpedB = warpedP * (1.0 - ca);

  vec2 screenG = vec2(
    u_cursor.x + warpedG.x * u_lensScreenRadius,
    u_cursor.y - warpedG.y * u_lensScreenRadius
  );

  vec3 col;
  if (ca < 0.00001) {
    col = sampleScene(screenG);
  } else {
    vec2 screenR = vec2(
      u_cursor.x + warpedR.x * u_lensScreenRadius,
      u_cursor.y - warpedR.y * u_lensScreenRadius
    );
    vec2 screenB = vec2(
      u_cursor.x + warpedB.x * u_lensScreenRadius,
      u_cursor.y - warpedB.y * u_lensScreenRadius
    );
    col.r = sampleScene(screenR).r;
    col.g = sampleScene(screenG).g;
    col.b = sampleScene(screenB).b;
  }

  float vig = 1.0 - 0.18 * smoothstep(0.62, 1.0, r) * u_opticalStrength;
  col *= vig;

  vec2 dir = r > 0.001 ? p / r : vec2(0.0);
  float arcAlign = smoothstep(0.45, 0.96, dot(dir, normalize(vec2(-0.48, 0.88))));
  float arcBand = smoothstep(0.76, 0.86, r) * (1.0 - smoothstep(0.89, 0.96, r));
  float spec = arcAlign * arcBand * 0.14 * mix(0.25, 1.0, u_opticalStrength);
  col += vec3(spec);

  float alpha = smoothstep(1.0, 0.985, r);
  gl_FragColor = vec4(col, alpha);
}`;

type TextureTier = "preview" | "full";

interface CachedTexture {
  tex: WebGLTexture;
  width: number;
  height: number;
  tier: TextureTier;
  sourceKey: string;
  lastUsed: number;
}

interface CachedGateRect {
  frameId: string;
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

interface PendingUpload {
  frameId: string;
  sourceKey: string;
  tier: TextureTier;
  bitmap: ImageBitmap;
  width: number;
  height: number;
}

interface PreloadTask {
  frameId: string;
  sourceKey: string;
  tier: TextureTier;
  priority: number;
}

interface RenderStateKey {
  clientX: number;
  clientY: number;
  inStage: boolean;
  magnification: LoupeMagnification;
  optical: boolean;
  textureVersion: number;
  rectVersion: number;
}

interface FrameLookupEntry {
  frame: FrameItem;
  arrIdx: number;
}

function getOpticalStrength(magnification: LoupeMagnification, optical: boolean): number {
  if (!optical) return 0.0;
  switch (magnification) {
    case 2:
      return 1.0;
    case 4:
      return 0.55;
    case 6:
      return 0.22;
    case 8:
      return 0.04;
  }
}

function computeFrameUvRect(
  frame: FrameItem,
  texWidth: number,
  texHeight: number,
  gateAspect: number,
): [number, number, number, number] {
  const srcAspect =
    texWidth > 0 && texHeight > 0
      ? texWidth / texHeight
      : frame.width > 0 && frame.height > 0
        ? frame.width / frame.height
        : gateAspect;

  const coverRatioX = Math.max(1.0, srcAspect / gateAspect);
  const coverRatioY = Math.max(1.0, gateAspect / srcAspect);
  const cropZoom = Math.min(2.0, Math.max(1.0, frame.crop.zoom));

  const visW = 1.0 / (coverRatioX * cropZoom);
  const visH = 1.0 / (coverRatioY * cropZoom);
  const maxPanU = (1.0 - visW) * 0.5;
  const maxPanV = (1.0 - visH) * 0.5;
  const normDx = Math.max(-0.5, Math.min(0.5, frame.crop.dx)) * 2.0;
  const normDy = Math.max(-0.5, Math.min(0.5, frame.crop.dy)) * 2.0;

  const u0 = (1.0 - normDx) * maxPanU;
  const v0 = (1.0 - normDy) * maxPanV;
  return [u0, v0, visW, visH];
}

function compileShader(
  gl: WebGLRenderingContext | WebGL2RenderingContext,
  type: number,
  source: string,
): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    console.warn("[WarmSheet Loupe] Shader compile error:", gl.getShaderInfoLog(shader));
    gl.deleteShader(shader);
    return null;
  }
  return shader;
}

function createProgram(
  gl: WebGLRenderingContext | WebGL2RenderingContext,
  vertSrc: string,
  fragSrc: string,
): WebGLProgram | null {
  const vs = compileShader(gl, gl.VERTEX_SHADER, vertSrc);
  if (!vs) return null;
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, fragSrc);
  if (!fs) {
    gl.deleteShader(vs);
    return null;
  }
  const prog = gl.createProgram();
  if (!prog) {
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return null;
  }
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    console.warn("[WarmSheet Loupe] Program link error:", gl.getProgramInfoLog(prog));
    gl.deleteProgram(prog);
    return null;
  }
  return prog;
}

async function clampBitmap(bitmap: ImageBitmap, maxDim: number): Promise<ImageBitmap> {
  if (bitmap.width <= maxDim && bitmap.height <= maxDim) {
    return bitmap;
  }
  const scale = Math.min(maxDim / bitmap.width, maxDim / bitmap.height);
  const resizeWidth = Math.max(1, Math.floor(bitmap.width * scale));
  const resizeHeight = Math.max(1, Math.floor(bitmap.height * scale));

  try {
    const resized = await createImageBitmap(bitmap, {
      resizeWidth,
      resizeHeight,
      resizeQuality: "high",
    });
    if (resized.width <= maxDim && resized.height <= maxDim) {
      bitmap.close();
      return resized;
    }
    resized.close();
  } catch {
    // Fall through to canvas-based downscale
  }

  try {
    if (typeof OffscreenCanvas !== "undefined") {
      const oc = new OffscreenCanvas(resizeWidth, resizeHeight);
      const ctx = oc.getContext("2d");
      if (ctx) {
        ctx.imageSmoothingEnabled = true;
        ctx.imageSmoothingQuality = "high";
        ctx.drawImage(bitmap, 0, 0, resizeWidth, resizeHeight);
        const resized = await createImageBitmap(oc);
        bitmap.close();
        return resized;
      }
    }
  } catch {
    // Fall through to HTMLCanvasElement downscale
  }

  try {
    const canvas = document.createElement("canvas");
    canvas.width = resizeWidth;
    canvas.height = resizeHeight;
    const ctx = canvas.getContext("2d");
    if (ctx) {
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(bitmap, 0, 0, resizeWidth, resizeHeight);
      const resized = await createImageBitmap(canvas);
      bitmap.close();
      return resized;
    }
  } catch {
    // Keep original bitmap if all downscale paths fail
  }

  return bitmap;
}

async function loadBitmapFromCandidates(
  urls: string[],
  maxDim: number,
  signal?: AbortSignal,
): Promise<{
  bitmap: ImageBitmap;
  url: string;
} | null> {
  for (const url of urls) {
    if (signal?.aborted) return null;
    try {
      const resp = await fetch(url, signal ? { signal } : undefined);
      if (!resp.ok) continue;
      const blob = await resp.blob();
      if (signal?.aborted) return null;
      const rawBitmap = await createImageBitmap(blob);
      if (signal?.aborted) {
        rawBitmap.close();
        return null;
      }
      const bitmap = await clampBitmap(rawBitmap, maxDim);
      if (signal?.aborted) {
        bitmap.close();
        return null;
      }
      return { bitmap, url };
    } catch {
      if (signal?.aborted) return null;
      // Fallback to next candidate (e.g., if 16-bit TIFF isn't browser-decodable)
    }
  }
  return null;
}

function frameSourceKey(frame: FrameItem): string {
  return `${frame.cached_source_path ?? ""}|${frame.source_abs_path ?? ""}|${frame.cached_preview_path ?? ""}`;
}

function previewUrlsForFrame(frame: FrameItem): string[] {
  const url = toAssetUrl(frame.cached_preview_path);
  return url ? [url] : [];
}

function fullUrlsForFrame(frame: FrameItem): string[] {
  const previewUrl = toAssetUrl(frame.cached_preview_path);
  const candidates = [toAssetUrl(frame.cached_source_path), toAssetUrl(frame.source_abs_path)];
  const urls: string[] = [];
  for (const u of candidates) {
    if (u && u !== previewUrl && !urls.includes(u)) {
      urls.push(u);
    }
  }
  return urls;
}

function taskKeyFor(frameId: string, tier: TextureTier, sourceKey: string): string {
  return `${frameId}::${tier}::${sourceKey}`;
}

export const LoupeOverlay: React.FC<LoupeOverlayProps> = ({
  active,
  magnification,
  optical,
  format,
  cols,
  frames,
  hoveredFrameId,
  cursorRef,
  layoutKey,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const fallbackRef = useRef<HTMLDivElement | null>(null);
  const [webglReady, setWebglReady] = useState(true);

  const glStateRef = useRef<{
    gl: WebGLRenderingContext | WebGL2RenderingContext;
    program: WebGLProgram;
    buffer: WebGLBuffer | null;
    dummyTexture: WebGLTexture | null;
    maxTexSize: number;
    uCursor: WebGLUniformLocation | null;
    uLensScreenRadius: WebGLUniformLocation | null;
    uOpticalStrength: WebGLUniformLocation | null;
    uCount: WebGLUniformLocation | null;
    uRects: (WebGLUniformLocation | null)[];
    uUvRects: (WebGLUniformLocation | null)[];
    uTexs: (WebGLUniformLocation | null)[];
    cache: Map<string, CachedTexture>;
    lruClock: number;
    inflight: Set<string>;
    failedKeys: Set<string>;
  } | null>(null);

  // Cached DOM gate rects & version counter (rebuilt only on layout/scroll/resize/frames changes)
  const gateRectsRef = useRef<CachedGateRect[]>([]);
  const rectVersionRef = useRef(0);
  const resizeObserverRef = useRef<ResizeObserver | null>(null);
  const observedPlateRef = useRef<HTMLElement | null>(null);

  // Frame-budgeted GPU upload queue & sequential background preload queue
  const uploadQueueRef = useRef<PendingUpload[]>([]);
  const preloadQueueRef = useRef<PreloadTask[]>([]);
  const preloadBusyRef = useRef(false);
  const textureVersionRef = useRef(0);
  const sessionIdRef = useRef(0);
  const abortControllerRef = useRef<AbortController | null>(null);

  // Idle render skipping state
  const lastRenderKeyRef = useRef<RenderStateKey | null>(null);

  const framesListRef = useRef<FrameItem[]>(frames);
  const framesMapRef = useRef<Map<string, FrameLookupEntry>>(new Map());
  useEffect(() => {
    framesListRef.current = frames;
    const map = new Map<string, FrameLookupEntry>();
    for (let i = 0; i < frames.length; i++) {
      map.set(frames[i].id, { frame: frames[i], arrIdx: i });
    }
    framesMapRef.current = map;

    const st = glStateRef.current;
    if (st) {
      let deletedAny = false;
      for (const [fid, entry] of st.cache.entries()) {
        if (!map.has(fid)) {
          st.gl.deleteTexture(entry.tex);
          st.cache.delete(fid);
          deletedAny = true;
        }
      }
      if (deletedAny) {
        textureVersionRef.current += 1;
      }
    }

    const pq = preloadQueueRef.current;
    for (let i = pq.length - 1; i >= 0; i--) {
      if (!map.has(pq[i].frameId)) {
        pq.splice(i, 1);
      }
    }

    const uq = uploadQueueRef.current;
    for (let i = uq.length - 1; i >= 0; i--) {
      if (!map.has(uq[i].frameId)) {
        uq[i].bitmap.close();
        uq.splice(i, 1);
      }
    }
  }, [frames]);

  const propsRef = useRef({
    magnification,
    optical,
    cols: Math.max(1, cols),
    gateAspect: FORMAT_META[format].aspect,
  });
  propsRef.current = {
    magnification,
    optical,
    cols: Math.max(1, cols),
    gateAspect: FORMAT_META[format].aspect,
  };

  // Reset idle render key whenever webglReady toggles (e.g. CSS fallback mounts)
  useEffect(() => {
    lastRenderKeyRef.current = null;
  }, [webglReady]);

  const rebuildGateRects = useCallback(() => {
    const gateNodes = document.querySelectorAll<HTMLElement>(".frame-gate[data-frame-id]");
    const next: CachedGateRect[] = [];
    for (let i = 0; i < gateNodes.length; i++) {
      const el = gateNodes[i];
      const frameId = el.dataset.frameId;
      if (!frameId) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      next.push({
        frameId,
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
        width: rect.width,
        height: rect.height,
      });
    }
    gateRectsRef.current = next;
    rectVersionRef.current += 1;
  }, []);

  // Attach scroll, window resize, and ResizeObserver listeners when loupe is active
  useEffect(() => {
    if (!active) {
      gateRectsRef.current = [];
      lastRenderKeyRef.current = null;
      return;
    }

    rebuildGateRects();
    const initRaf = window.requestAnimationFrame(rebuildGateRects);

    const stageEl = document.querySelector<HTMLElement>(".lightbox-stage");
    const plateEl = document.querySelector<HTMLElement>(".sheet-plate");

    const onScrollOrResize = () => {
      rebuildGateRects();
    };

    stageEl?.addEventListener("scroll", onScrollOrResize, { passive: true });
    window.addEventListener("resize", onScrollOrResize, { passive: true });

    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      ro = new ResizeObserver(() => {
        rebuildGateRects();
      });
      if (plateEl) {
        ro.observe(plateEl);
        observedPlateRef.current = plateEl;
      }
      if (stageEl) {
        ro.observe(stageEl);
      }
      resizeObserverRef.current = ro;
    }

    return () => {
      window.cancelAnimationFrame(initRaf);
      stageEl?.removeEventListener("scroll", onScrollOrResize);
      window.removeEventListener("resize", onScrollOrResize);
      ro?.disconnect();
      resizeObserverRef.current = null;
      observedPlateRef.current = null;
    };
  }, [active, rebuildGateRects]);

  // Rebuild cached gate rects after render whenever frames, cols, format, or layoutKey change
  useEffect(() => {
    if (!active) return;
    const raf = window.requestAnimationFrame(() => {
      const plateEl = document.querySelector<HTMLElement>(".sheet-plate");
      if (plateEl && resizeObserverRef.current && plateEl !== observedPlateRef.current) {
        if (observedPlateRef.current) {
          resizeObserverRef.current.unobserve(observedPlateRef.current);
        }
        resizeObserverRef.current.observe(plateEl);
        observedPlateRef.current = plateEl;
      }
      rebuildGateRects();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [active, frames, cols, format, layoutKey, rebuildGateRects]);

  // Initialize WebGL2 (falling back to WebGL1, or CSS fallback if both fail)
  useEffect(() => {
    if (!active) return;
    const canvas = canvasRef.current;
    if (!canvas) return;

    abortControllerRef.current?.abort();
    const sessionAbort = new AbortController();
    abortControllerRef.current = sessionAbort;

    sessionIdRef.current += 1;
    lastRenderKeyRef.current = null;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(LOUPE_DIAMETER * dpr);
    canvas.height = Math.round(LOUPE_DIAMETER * dpr);

    let gl: WebGLRenderingContext | WebGL2RenderingContext | null = canvas.getContext("webgl2", {
      alpha: true,
      antialias: true,
      premultipliedAlpha: false,
    });
    let isGl2 = Boolean(gl);
    if (!gl) {
      gl = canvas.getContext("webgl", {
        alpha: true,
        antialias: true,
        premultipliedAlpha: false,
      });
      isGl2 = false;
    }

    if (!gl) {
      sessionAbort.abort();
      if (abortControllerRef.current === sessionAbort) {
        abortControllerRef.current = null;
      }
      setWebglReady(false);
      return;
    }

    const program = createProgram(
      gl,
      isGl2 ? VERT_SRC_GL2 : VERT_SRC_GL1,
      isGl2 ? FRAG_SRC_GL2 : FRAG_SRC_GL1,
    );
    if (!program) {
      sessionAbort.abort();
      if (abortControllerRef.current === sessionAbort) {
        abortControllerRef.current = null;
      }
      setWebglReady(false);
      return;
    }

    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(
      gl.ARRAY_BUFFER,
      new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]),
      gl.STATIC_DRAW,
    );
    const aPos = gl.getAttribLocation(program, "a_pos");
    gl.enableVertexAttribArray(aPos);
    gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, 0, 0);

    // 1x1 dark film base dummy texture so unused sampler units 0..3 stay validly bound
    const dummyTexture = gl.createTexture();
    if (dummyTexture) {
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, dummyTexture);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
      gl.texImage2D(
        gl.TEXTURE_2D,
        0,
        gl.RGBA,
        1,
        1,
        0,
        gl.RGBA,
        gl.UNSIGNED_BYTE,
        new Uint8Array([17, 17, 20, 255]),
      );
    }

    gl.useProgram(program);
    gl.viewport(0, 0, canvas.width, canvas.height);

    const uRects = [0, 1, 2, 3].map((i) => gl.getUniformLocation(program, `u_rect${i}`));
    const uUvRects = [0, 1, 2, 3].map((i) => gl.getUniformLocation(program, `u_uvRect${i}`));
    const uTexs = [0, 1, 2, 3].map((i) => gl.getUniformLocation(program, `u_tex${i}`));
    for (let i = 0; i < MAX_SHADER_FRAMES; i++) {
      gl.uniform1i(uTexs[i], i);
    }

    const maxTexSize = Number(gl.getParameter(gl.MAX_TEXTURE_SIZE)) || 4096;

    glStateRef.current = {
      gl,
      program,
      buffer: buf,
      dummyTexture,
      maxTexSize,
      uCursor: gl.getUniformLocation(program, "u_cursor"),
      uLensScreenRadius: gl.getUniformLocation(program, "u_lensScreenRadius"),
      uOpticalStrength: gl.getUniformLocation(program, "u_opticalStrength"),
      uCount: gl.getUniformLocation(program, "u_count"),
      uRects,
      uUvRects,
      uTexs,
      cache: new Map<string, CachedTexture>(),
      lruClock: 0,
      inflight: new Set<string>(),
      failedKeys: new Set<string>(),
    };
    setWebglReady(true);

    return () => {
      sessionIdRef.current += 1;
      sessionAbort.abort();
      if (abortControllerRef.current === sessionAbort) {
        abortControllerRef.current = null;
      }

      // Close all queued ImageBitmaps to prevent memory leaks
      for (const item of uploadQueueRef.current) {
        item.bitmap.close();
      }
      uploadQueueRef.current = [];
      preloadQueueRef.current = [];
      preloadBusyRef.current = false;
      lastRenderKeyRef.current = null;

      const st = glStateRef.current;
      if (st) {
        for (const entry of st.cache.values()) {
          st.gl.deleteTexture(entry.tex);
        }
        st.cache.clear();
        st.inflight.clear();
        st.failedKeys.clear();
        if (st.dummyTexture) st.gl.deleteTexture(st.dummyTexture);
        if (st.buffer) st.gl.deleteBuffer(st.buffer);
        st.gl.deleteProgram(st.program);
        glStateRef.current = null;
      }
    };
  }, [active]);

  // 60fps requestAnimationFrame loop driving position, progressive texture loading, budgeted uploads & multi-frame WebGL lens render
  useEffect(() => {
    if (!active) return;
    let rafId = 0;

    const isQueuedForUpload = (frameId: string, tier: TextureTier, sourceKey: string): boolean => {
      const q = uploadQueueRef.current;
      for (let i = 0; i < q.length; i++) {
        if (q[i].frameId === frameId && q[i].tier === tier && q[i].sourceKey === sourceKey) {
          return true;
        }
      }
      return false;
    };

    const enqueueUpload = (item: PendingUpload) => {
      const cur = glStateRef.current;
      if (!cur) {
        item.bitmap.close();
        return;
      }

      const cached = cur.cache.get(item.frameId);
      if (cached && cached.sourceKey === item.sourceKey && cached.tier === "full" && item.tier === "preview") {
        // Already have full-res texture for this sourceKey; discard stale preview
        item.bitmap.close();
        return;
      }

      const q = uploadQueueRef.current;
      // If a full-res upload for the same frameId+sourceKey is already queued, drop incoming preview
      if (item.tier === "preview") {
        for (let i = 0; i < q.length; i++) {
          if (q[i].frameId === item.frameId && q[i].sourceKey === item.sourceKey && q[i].tier === "full") {
            item.bitmap.close();
            return;
          }
        }
      }

      // Deduplicate by frameId + tier; if full arrives, also supersede any queued preview for same frameId
      for (let i = q.length - 1; i >= 0; i--) {
        const existing = q[i];
        if (existing.frameId === item.frameId) {
          if (
            existing.tier === item.tier ||
            (item.tier === "full" && existing.tier === "preview" && existing.sourceKey === item.sourceKey)
          ) {
            existing.bitmap.close();
            q.splice(i, 1);
          }
        }
      }

      q.push(item);
    };

    const removePreloadTask = (frameId: string, tier: TextureTier) => {
      const pq = preloadQueueRef.current;
      for (let i = pq.length - 1; i >= 0; i--) {
        if (pq[i].frameId === frameId && pq[i].tier === tier) {
          pq.splice(i, 1);
        }
      }
    };

    const enqueuePreloadTask = (
      frameId: string,
      sourceKey: string,
      tier: TextureTier,
      priority: number,
    ) => {
      const cur = glStateRef.current;
      if (!cur) return;

      const tKey = taskKeyFor(frameId, tier, sourceKey);
      if (cur.inflight.has(tKey) || cur.failedKeys.has(tKey)) return;
      if (isQueuedForUpload(frameId, tier, sourceKey)) return;

      const cached = cur.cache.get(frameId);
      if (cached && cached.sourceKey === sourceKey) {
        if (cached.tier === "full") return;
        if (cached.tier === "preview" && tier === "preview") return;
      }

      const pq = preloadQueueRef.current;
      for (let i = 0; i < pq.length; i++) {
        if (pq[i].frameId === frameId && pq[i].tier === tier) {
          pq[i].sourceKey = sourceKey;
          if (priority > pq[i].priority) {
            pq[i].priority = priority;
          }
          return;
        }
      }
      pq.push({ frameId, sourceKey, tier, priority });
    };

    const startDecodeForTask = (
      frame: FrameItem,
      sourceKey: string,
      tier: TextureTier,
      isPreloadWorker: boolean,
    ) => {
      const cur = glStateRef.current;
      if (!cur) {
        if (isPreloadWorker) preloadBusyRef.current = false;
        return;
      }

      const tKey = taskKeyFor(frame.id, tier, sourceKey);
      const urls = tier === "preview" ? previewUrlsForFrame(frame) : fullUrlsForFrame(frame);
      if (urls.length === 0) {
        if (isPreloadWorker) {
          preloadBusyRef.current = false;
          pumpPreloadQueue();
        }
        return;
      }

      const decodeMaxDim = Math.min(cur.maxTexSize, MAX_DECODE_DIM);
      const sessionId = sessionIdRef.current;
      const signal = abortControllerRef.current?.signal;
      cur.inflight.add(tKey);

      void loadBitmapFromCandidates(urls, decodeMaxDim, signal).then((loaded) => {
        if (signal?.aborted || sessionId !== sessionIdRef.current) {
          loaded?.bitmap.close();
          return;
        }
        const st = glStateRef.current;
        if (!st) {
          loaded?.bitmap.close();
          if (isPreloadWorker) preloadBusyRef.current = false;
          return;
        }
        st.inflight.delete(tKey);

        const currentLookup = framesMapRef.current.get(frame.id);
        if (!currentLookup || frameSourceKey(currentLookup.frame) !== sourceKey) {
          loaded?.bitmap.close();
          if (isPreloadWorker) {
            preloadBusyRef.current = false;
            pumpPreloadQueue();
          }
          return;
        }

        if (loaded) {
          enqueueUpload({
            frameId: frame.id,
            sourceKey,
            tier,
            bitmap: loaded.bitmap,
            width: loaded.bitmap.width,
            height: loaded.bitmap.height,
          });
        } else {
          st.failedKeys.add(tKey);
          // If Stage 1 preview failed, fall back to Stage 2 full-res even if cursor is stationary
          if (tier === "preview" && fullUrlsForFrame(frame).length > 0) {
            if (!isPreloadWorker) {
              const fullKey = taskKeyFor(frame.id, "full", sourceKey);
              if (
                !st.inflight.has(fullKey) &&
                !st.failedKeys.has(fullKey) &&
                !isQueuedForUpload(frame.id, "full", sourceKey)
              ) {
                removePreloadTask(frame.id, "full");
                startDecodeForTask(frame, sourceKey, "full", false);
              }
            } else {
              enqueuePreloadTask(frame.id, sourceKey, "full", 1);
            }
          }
        }

        if (isPreloadWorker) {
          preloadBusyRef.current = false;
          pumpPreloadQueue();
        }
      });
    };

    const pumpPreloadQueue = () => {
      if (preloadBusyRef.current) return;
      const cur = glStateRef.current;
      if (!cur) return;
      if (uploadQueueRef.current.length >= MAX_UPLOAD_QUEUE_BACKPRESSURE) return;

      const pq = preloadQueueRef.current;
      while (pq.length > 0) {
        // Pick highest-priority task (FIFO tie-break)
        let bestIdx = 0;
        for (let i = 1; i < pq.length; i++) {
          if (pq[i].priority > pq[bestIdx].priority) {
            bestIdx = i;
          }
        }
        const [task] = pq.splice(bestIdx, 1);

        const lookup = framesMapRef.current.get(task.frameId);
        if (!lookup) continue;
        const frame = lookup.frame;
        const currentSrcKey = frameSourceKey(frame);
        if (currentSrcKey !== task.sourceKey) continue;

        const cached = cur.cache.get(frame.id);
        if (cached && cached.sourceKey === currentSrcKey) {
          if (cached.tier === "full") continue;
          if (cached.tier === "preview" && task.tier === "preview") continue;
        }

        const tKey = taskKeyFor(frame.id, task.tier, currentSrcKey);
        if (cur.inflight.has(tKey) || cur.failedKeys.has(tKey)) continue;
        if (isQueuedForUpload(frame.id, task.tier, currentSrcKey)) continue;

        const urls = task.tier === "preview" ? previewUrlsForFrame(frame) : fullUrlsForFrame(frame);
        if (urls.length === 0) continue;

        preloadBusyRef.current = true;
        startDecodeForTask(frame, currentSrcKey, task.tier, true);
        return;
      }
    };

    // Visible lens frame: jump ahead for instant preview (or full if no preview), enqueue high-priority full upgrade once preview exists
    const ensureVisibleTexture = (frame: FrameItem): CachedTexture | null => {
      const st = glStateRef.current;
      if (!st) return null;

      const srcKey = frameSourceKey(frame);
      const existing = st.cache.get(frame.id);
      const validExisting = existing && existing.sourceKey === srcKey ? existing : null;

      if (validExisting) {
        validExisting.lastUsed = ++st.lruClock;
        if (validExisting.tier === "full") {
          return validExisting;
        }
        // Preview is ready and rendering; queue Stage 2 background full-res upgrade with high priority
        const fullUrls = fullUrlsForFrame(frame);
        if (fullUrls.length > 0) {
          enqueuePreloadTask(frame.id, srcKey, "full", 3);
        }
        return validExisting;
      }

      // Not cached yet for current sourceKey: prioritize Stage 1 lightweight preview immediately
      const previewUrls = previewUrlsForFrame(frame);
      const previewKey = taskKeyFor(frame.id, "preview", srcKey);
      if (previewUrls.length > 0 && !st.failedKeys.has(previewKey)) {
        if (!st.inflight.has(previewKey) && !isQueuedForUpload(frame.id, "preview", srcKey)) {
          removePreloadTask(frame.id, "preview");
          startDecodeForTask(frame, srcKey, "preview", false);
        }
        return existing ?? null;
      }

      // No preview available (or preview failed): jump ahead directly to Stage 2 full-res
      const fullUrls = fullUrlsForFrame(frame);
      const fullKey = taskKeyFor(frame.id, "full", srcKey);
      if (fullUrls.length > 0 && !st.failedKeys.has(fullKey)) {
        if (!st.inflight.has(fullKey) && !isQueuedForUpload(frame.id, "full", srcKey)) {
          removePreloadTask(frame.id, "full");
          startDecodeForTask(frame, srcKey, "full", false);
        }
      }
      return existing ?? null;
    };

    // Adjacent frame: push onto deduplicated sequential preload queue (never fires 4 concurrent fetches)
    const scheduleAdjacentPreload = (frame: FrameItem) => {
      const st = glStateRef.current;
      if (!st) return;

      const srcKey = frameSourceKey(frame);
      const existing = st.cache.get(frame.id);
      if (existing && existing.sourceKey === srcKey) {
        if (existing.tier === "full") return;
        // Preview already cached -> queue background Stage 2 full upgrade
        if (fullUrlsForFrame(frame).length > 0) {
          enqueuePreloadTask(frame.id, srcKey, "full", 1);
        }
        return;
      }

      // Not cached -> queue Stage 1 preview first (or Stage 2 full if no preview exists)
      const previewUrls = previewUrlsForFrame(frame);
      const previewKey = taskKeyFor(frame.id, "preview", srcKey);
      if (previewUrls.length > 0 && !st.failedKeys.has(previewKey)) {
        enqueuePreloadTask(frame.id, srcKey, "preview", 2);
        return;
      }
      if (fullUrlsForFrame(frame).length > 0) {
        enqueuePreloadTask(frame.id, srcKey, "full", 1);
      }
    };

    // Drain at most 1 decoded ImageBitmap per RAF frame to keep frame times flat
    const drainOneUpload = () => {
      const cur = glStateRef.current;
      const q = uploadQueueRef.current;
      if (!cur || q.length === 0) return;

      // Prioritize "preview" items over "full" items
      let pickIdx = 0;
      for (let i = 0; i < q.length; i++) {
        if (q[i].tier === "preview") {
          pickIdx = i;
          break;
        }
      }
      const [item] = q.splice(pickIdx, 1);

      const currentLookup = framesMapRef.current.get(item.frameId);
      if (!currentLookup || frameSourceKey(currentLookup.frame) !== item.sourceKey) {
        item.bitmap.close();
        pumpPreloadQueue();
        return;
      }

      const prev = cur.cache.get(item.frameId);
      if (prev && prev.sourceKey === item.sourceKey && prev.tier === "full" && item.tier === "preview") {
        item.bitmap.close();
        pumpPreloadQueue();
        return;
      }

      const { gl } = cur;
      const tex = gl.createTexture();
      if (!tex) {
        item.bitmap.close();
        pumpPreloadQueue();
        return;
      }

      // Fixed UNPACK_FLIP_Y_WEBGL = 0 for identical ImageBitmap upload across WKWebView & WebView2
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, item.bitmap);
      item.bitmap.close();

      if (prev) {
        gl.deleteTexture(prev.tex);
        cur.cache.delete(item.frameId);
      }

      // LRU eviction when exceeding LRU_MAX (24) textures
      while (cur.cache.size >= LRU_MAX) {
        let oldestKey: string | undefined;
        let oldestUsed = Infinity;
        for (const [k, v] of cur.cache.entries()) {
          if (v.lastUsed < oldestUsed) {
            oldestUsed = v.lastUsed;
            oldestKey = k;
          }
        }
        if (oldestKey === undefined) break;
        const old = cur.cache.get(oldestKey);
        if (old) gl.deleteTexture(old.tex);
        cur.cache.delete(oldestKey);
      }

      cur.cache.set(item.frameId, {
        tex,
        width: item.width,
        height: item.height,
        tier: item.tier,
        sourceKey: item.sourceKey,
        lastUsed: ++cur.lruClock,
      });

      textureVersionRef.current += 1;
      pumpPreloadQueue();
    };

    const tick = () => {
      // Budget at most 1 gl.texImage2D upload per animation frame
      drainOneUpload();

      const container = containerRef.current;
      const cursor = cursorRef.current;
      const { magnification: mag, optical: opt, cols: gridCols, gateAspect } = propsRef.current;
      const texVer = textureVersionRef.current;
      const rectVer = rectVersionRef.current;

      if (!container || !cursor || !cursor.inStage) {
        if (container) {
          const prevKey = lastRenderKeyRef.current;
          if (!prevKey || prevKey.inStage) {
            container.style.opacity = "0";
            lastRenderKeyRef.current = {
              clientX: cursor?.clientX ?? 0,
              clientY: cursor?.clientY ?? 0,
              inStage: false,
              magnification: mag,
              optical: opt,
              textureVersion: texVer,
              rectVersion: rectVer,
            };
          }
        }
        rafId = window.requestAnimationFrame(tick);
        return;
      }

      // Idle render skipping: if cursor, lens config, textures, and layout rects are unchanged, skip draw & DOM updates
      const prevKey = lastRenderKeyRef.current;
      if (
        prevKey &&
        prevKey.inStage &&
        prevKey.clientX === cursor.clientX &&
        prevKey.clientY === cursor.clientY &&
        prevKey.magnification === mag &&
        prevKey.optical === opt &&
        prevKey.textureVersion === texVer &&
        prevKey.rectVersion === rectVer
      ) {
        rafId = window.requestAnimationFrame(tick);
        return;
      }

      // Position floating loupe centered on cursor, clamped gently within viewport
      const left = Math.max(
        10,
        Math.min(window.innerWidth - LOUPE_DIAMETER - 10, cursor.clientX - LOUPE_RADIUS),
      );
      const top = Math.max(
        52,
        Math.min(window.innerHeight - LOUPE_DIAMETER - 30, cursor.clientY - LOUPE_RADIUS),
      );
      container.style.transform = `translate3d(${left.toFixed(1)}px, ${top.toFixed(1)}px, 0)`;
      container.style.opacity = "1";

      const lensScreenRadius = LOUPE_RADIUS / mag;
      const padRadius = lensScreenRadius * 1.25;
      const boxMinX = cursor.clientX - padRadius;
      const boxMaxX = cursor.clientX + padRadius;
      const boxMinY = cursor.clientY - padRadius;
      const boxMaxY = cursor.clientY + padRadius;

      // Read strictly from cached gate rects (ZERO DOM queries / getBoundingClientRect per frame)
      const cachedRects = gateRectsRef.current;
      const intersecting: Array<{
        frame: FrameItem;
        arrIdx: number;
        rect: CachedGateRect;
        distSq: number;
      }> = [];
      let nearestEntry: { frame: FrameItem; arrIdx: number; distSq: number } | null = null;

      for (let i = 0; i < cachedRects.length; i++) {
        const rect = cachedRects[i];
        const lookup = framesMapRef.current.get(rect.frameId);
        if (!lookup) continue;

        const dx =
          cursor.clientX < rect.left
            ? rect.left - cursor.clientX
            : cursor.clientX > rect.right
              ? cursor.clientX - rect.right
              : 0;
        const dy =
          cursor.clientY < rect.top
            ? rect.top - cursor.clientY
            : cursor.clientY > rect.bottom
              ? cursor.clientY - rect.bottom
              : 0;
        const distSq = dx * dx + dy * dy;

        if (!nearestEntry || distSq < nearestEntry.distSq) {
          nearestEntry = { frame: lookup.frame, arrIdx: lookup.arrIdx, distSq };
        }

        if (
          rect.right >= boxMinX &&
          rect.left <= boxMaxX &&
          rect.bottom >= boxMinY &&
          rect.top <= boxMaxY
        ) {
          intersecting.push({ frame: lookup.frame, arrIdx: lookup.arrIdx, rect, distSq });
        }
      }

      if (intersecting.length > 1) {
        intersecting.sort((a, b) => a.distSq - b.distSq);
      }

      let didRender = false;
      const st = glStateRef.current;
      if (st) {
        // Queue adjacent frames (index ± 1, index ± cols) onto sequential preload queue
        const hoveredLookup = cursor.hoveredFrameId
          ? framesMapRef.current.get(cursor.hoveredFrameId)
          : undefined;
        const primaryIdx =
          hoveredLookup?.arrIdx ??
          (intersecting.length > 0 ? intersecting[0].arrIdx : nearestEntry?.arrIdx ?? -1);

        if (primaryIdx >= 0) {
          const list = framesListRef.current;
          const neighborIndices = [
            primaryIdx - 1,
            primaryIdx + 1,
            primaryIdx - gridCols,
            primaryIdx + gridCols,
          ];
          for (const nIdx of neighborIndices) {
            if (nIdx >= 0 && nIdx < list.length) {
              scheduleAdjacentPreload(list[nIdx]);
            }
          }
        }

        // Gather up to 4 ready intersecting frames while immediately prioritizing visible lens frames
        const activeSlots: Array<{
          tex: CachedTexture;
          rect: CachedGateRect;
          uvRect: [number, number, number, number];
        }> = [];
        for (let i = 0; i < intersecting.length; i++) {
          const hit = intersecting[i];
          const texEntry = ensureVisibleTexture(hit.frame);
          if (texEntry && activeSlots.length < MAX_SHADER_FRAMES) {
            activeSlots.push({
              tex: texEntry,
              rect: hit.rect,
              uvRect: computeFrameUvRect(hit.frame, texEntry.width, texEntry.height, gateAspect),
            });
          }
        }

        // Kick sequential preload worker (no-op if already busy or queue empty)
        pumpPreloadQueue();

        const { gl } = st;
        gl.clearColor(0.067, 0.067, 0.078, 0.0);
        gl.clear(gl.COLOR_BUFFER_BIT);

        gl.useProgram(st.program);
        gl.uniform2f(st.uCursor, cursor.clientX, cursor.clientY);
        gl.uniform1f(st.uLensScreenRadius, lensScreenRadius);
        gl.uniform1f(st.uOpticalStrength, getOpticalStrength(mag, opt));
        gl.uniform1i(st.uCount, activeSlots.length);

        for (let i = 0; i < MAX_SHADER_FRAMES; i++) {
          gl.activeTexture(gl.TEXTURE0 + i);
          if (i < activeSlots.length) {
            const slot = activeSlots[i];
            gl.bindTexture(gl.TEXTURE_2D, slot.tex.tex);
            gl.uniform4f(
              st.uRects[i],
              slot.rect.left,
              slot.rect.top,
              slot.rect.width,
              slot.rect.height,
            );
            gl.uniform4f(
              st.uUvRects[i],
              slot.uvRect[0],
              slot.uvRect[1],
              slot.uvRect[2],
              slot.uvRect[3],
            );
          } else {
            gl.bindTexture(gl.TEXTURE_2D, st.dummyTexture);
            gl.uniform4f(st.uRects[i], 0, 0, 0, 0);
            gl.uniform4f(st.uUvRects[i], 0, 0, 1, 1);
          }
        }

        gl.drawArrays(gl.TRIANGLES, 0, 6);
        didRender = true;
      } else if (fallbackRef.current) {
        // Simple CSS fallback when WebGL is unavailable
        const primaryHit = intersecting.length > 0 ? intersecting[0] : null;
        const fallbackEl = fallbackRef.current;
        if (primaryHit) {
          const url = toAssetUrl(
            primaryHit.frame.cached_preview_path ??
              primaryHit.frame.cached_source_path ??
              primaryHit.frame.source_abs_path,
          );
          if (url) {
            const relX = (cursor.clientX - primaryHit.rect.left) / Math.max(1, primaryHit.rect.width);
            const relY = (cursor.clientY - primaryHit.rect.top) / Math.max(1, primaryHit.rect.height);
            fallbackEl.style.backgroundImage = `url(${url})`;
            fallbackEl.style.backgroundSize = `${Math.round(primaryHit.rect.width * mag)}px ${Math.round(primaryHit.rect.height * mag)}px`;
            fallbackEl.style.backgroundPosition = `${Math.round(LOUPE_RADIUS - relX * primaryHit.rect.width * mag)}px ${Math.round(LOUPE_RADIUS - relY * primaryHit.rect.height * mag)}px`;
          } else {
            fallbackEl.style.backgroundImage = "none";
          }
        } else {
          fallbackEl.style.backgroundImage = "none";
          fallbackEl.style.backgroundColor = "#111114";
        }
        didRender = true;
      }

      if (didRender) {
        lastRenderKeyRef.current = {
          clientX: cursor.clientX,
          clientY: cursor.clientY,
          inStage: true,
          magnification: mag,
          optical: opt,
          textureVersion: texVer,
          rectVersion: rectVer,
        };
      }

      rafId = window.requestAnimationFrame(tick);
    };

    rafId = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(rafId);
  }, [active, cursorRef]);

  if (!active) return null;

  const hoveredFrame = hoveredFrameId
    ? frames.find((f) => f.id === hoveredFrameId) ?? null
    : null;

  return (
    <div ref={containerRef} className="loupe-floating-root" aria-hidden="true">
      <div className="loupe-bezel-ring">
        {webglReady ? (
          <canvas ref={canvasRef} className="loupe-webgl-canvas" />
        ) : (
          <div ref={fallbackRef} className="loupe-css-fallback" />
        )}

        {/* Fine center hair-cross reticle for focus inspection */}
        <div className="loupe-reticle-h" />
        <div className="loupe-reticle-v" />
      </div>

      {/* Bottom dark anodized mini-badge: Magnification · OPT/FLAT · Frame # */}
      <div className="loupe-status-badge">
        <span className="loupe-badge-mag">{magnification}×</span>
        <span className="loupe-badge-sep">·</span>
        <span className={optical ? "loupe-badge-opt" : "loupe-badge-flat"}>
          {optical ? "OPT" : "FLAT"}
        </span>
        {hoveredFrame && (
          <>
            <span className="loupe-badge-sep">·</span>
            <span>#{hoveredFrame.frame_number.padStart(2, "0")}</span>
          </>
        )}
      </div>
    </div>
  );
};

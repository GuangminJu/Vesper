const FIELD_WIDTH = 112;
const FIELD_HEIGHT = 80;
const FRAME_INTERVAL = 1000 / 30;
const PIXEL_BUDGET = 1_350_000;
const CHARACTERS = "0123456789ABCDEFabcdefhkmnpqrsuvxyz{}[]<>:+-=/?_";

function surface(width, height) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return canvas.getContext("2d");
}

function drawGlyphs(context, width, height, scale) {
  context.setTransform(scale, 0, 0, scale, 0, 0);
  context.font = '600 9px "Cascadia Mono", Consolas, monospace';
  context.textBaseline = "top";
  context.fillStyle = "#fff";
  const advance = Math.max(1, context.measureText("0").width);
  const columns = Math.ceil(width / advance) + 2;

  for (let row = 0; row * 12 < height; row++) {
    let seed = Math.imul(row + 1, 0x9e3779b9);
    const next = () => {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
      return seed / 4294967296;
    };
    const offset = next() * advance;
    for (let column = 0; column < columns; column += 18) {
      let text = "";
      for (let i = 0; i < 18; i++) {
        const glyph = next();
        text += glyph < .11 ? " " : CHARACTERS[Math.floor(glyph * CHARACTERS.length)];
      }
      context.globalAlpha = .44 + next() * .56;
      context.fillText(text, column * advance - offset, row * 12 + 2);
    }
  }
}

function paintFields(glyphs, glow, time, dark, rose, reading) {
  for (let x = 0; x < FIELD_WIDTH; x++) {
    const u = x / (FIELD_WIDTH - 1);
    const edge = Math.abs(u * 2 - 1);
    const crest = .82 + .063 * Math.sin(u * 8.4 - time * .72) + .027 * Math.sin(u * 19.3 + time * .46);
    const wake = .97 + .052 * Math.cos(u * 11.7 + time * .59);
    const hue = .5 + .5 * Math.sin(u * 9.1 - time * .61);
    const current = .38 + .62 * Math.sin(u * 8.5 - time * .44 + .7) ** 2;
    const readFactor = reading ? .34 + edge * edge * .42 : 1;

    for (let y = 0; y < FIELD_HEIGHT; y++) {
      const v = y / (FIELD_HEIGHT - 1);
      const offset = (y * FIELD_WIDTH + x) * 4;
      const ripple = .5 + .5 * Math.sin(u * 10.1 + v * 17.4 - time * .95 + 1.6 * Math.sin(u * 7 - v * 5 + time * .37));
      const reflection = .5 + .5 * Math.cos(v * 15.7 - u * 8.2 + time * .61);
      const tint = ripple * reflection;
      const edgeFade = Math.min(1, v * 16);
      const halo = Math.exp(-(((v - crest) * 9) ** 2));
      const ridge = Math.exp(-(((v - crest) * 28) ** 2));
      const second = Math.exp(-(((v - wake) * 16) ** 2));

      glyphs[offset] = dark ? 139 + tint * 44 : 74 - tint * 21;
      glyphs[offset + 1] = dark ? 158 + tint * 50 : 96 + tint * 43;
      glyphs[offset + 2] = dark ? 194 + tint * 54 : 139 + tint * 47;
      glyphs[offset + 3] = edgeFade * readFactor * (dark ? 1 : .68) *
        (11 + 44 * tint + 16 * v + 25 * halo * current);

      glow[offset] = rose ? 115 + 48 * hue : 44 + 15 * hue;
      glow[offset + 1] = rose ? 61 + 69 * hue : 85 + 118 * hue;
      glow[offset + 2] = rose ? 228 + 20 * hue : 238 + 17 * hue;
      glow[offset + 3] = (dark ? 1 : .64) * (reading ? .48 + edge * .20 : 1) *
        ((halo * 57 + ridge * 54) * current + second * (28 + 25 * hue) + 13 * v ** 5);
    }
  }
}

export function mountChatBackdrop(canvas) {
  const stage = canvas.parentElement;
  const app = stage.closest(".app");
  const root = document.documentElement;
  const context = canvas.getContext("2d");
  const mask = surface(1, 1);
  const light = surface(FIELD_WIDTH, FIELD_HEIGHT);
  const glow = surface(FIELD_WIDTH, FIELD_HEIGHT);
  if (!context || !mask || !light || !glow) return;

  const glyphField = light.createImageData(FIELD_WIDTH, FIELD_HEIGHT);
  const glowField = glow.createImageData(FIELD_WIDTH, FIELD_HEIGHT);
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const forced = matchMedia("(forced-colors: active)");
  let frame, lastFrame = 0, nextPaint = 0, phase = 1.1;
  let dark = false, rose = false, reading = false;

  function fit() {
    const width = stage.clientWidth;
    const height = stage.clientHeight;
    if (!width || !height) return false;
    const scale = Math.min(devicePixelRatio || 1, 1.4, Math.sqrt(PIXEL_BUDGET / (width * height)));
    const pixelsWide = Math.max(1, Math.floor(width * scale));
    const pixelsHigh = Math.max(1, Math.floor(height * scale));
    if (mask.canvas.width !== pixelsWide || mask.canvas.height !== pixelsHigh) {
      canvas.width = mask.canvas.width = pixelsWide;
      canvas.height = mask.canvas.height = pixelsHigh;
      drawGlyphs(mask, width, height, scale);
    }
    return true;
  }

  function draw() {
    paintFields(glyphField.data, glowField.data, phase, dark, rose, reading);
    light.putImageData(glyphField, 0, 0);
    glow.putImageData(glowField, 0, 0);
    context.globalCompositeOperation = "copy";
    context.drawImage(light.canvas, 0, 0, canvas.width, canvas.height);
    context.globalCompositeOperation = "destination-in";
    context.drawImage(mask.canvas, 0, 0);
    context.globalCompositeOperation = "destination-over";
    context.drawImage(glow.canvas, 0, 0, canvas.width, canvas.height);
  }

  function step(now) {
    phase += Math.min(now - lastFrame, 100) / 1000;
    lastFrame = now;
    if (now >= nextPaint) {
      draw();
      nextPaint = now + FRAME_INTERVAL - (now - nextPaint) % FRAME_INTERVAL;
    }
    frame = requestAnimationFrame(step);
  }

  function sync() {
    const enabled = stage.dataset.conversationMode === "chat" &&
      !stage.classList.contains("canvas-mode") && root.dataset.ambient !== "off" && !forced.matches;
    stage.toggleAttribute("data-chat-backdrop", enabled);
    cancelAnimationFrame(frame);
    if (!enabled || stage.hidden || document.hidden || app?.inert || !fit()) return;

    dark = root.dataset.theme === "dark";
    rose = root.dataset.ambient === "rose";
    reading = stage.hasAttribute("data-chat-thread");
    draw();
    if (!reduced.matches && root.dataset.motion !== "off") {
      lastFrame = performance.now();
      nextPaint = lastFrame + FRAME_INTERVAL;
      frame = requestAnimationFrame(step);
    }
  }

  const observer = new MutationObserver(sync);
  observer.observe(stage, { attributes: true, attributeFilter: ["class", "hidden", "data-conversation-mode", "data-chat-thread"] });
  observer.observe(root, { attributes: true, attributeFilter: ["data-theme", "data-ambient", "data-motion"] });
  if (app) observer.observe(app, { attributes: true, attributeFilter: ["inert"] });
  new ResizeObserver(sync).observe(stage);
  document.addEventListener("visibilitychange", sync);
  window.addEventListener("resize", sync);
  reduced.addEventListener("change", sync);
  forced.addEventListener("change", sync);
  sync();
}

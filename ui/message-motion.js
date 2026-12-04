const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
const typography = ["fontFamily", "fontSize", "fontWeight", "fontStyle", "fontStretch", "letterSpacing",
  "lineHeight", "tabSize", "textAlign", "direction", "wordSpacing"];
const maxFlyingGlyphs = 96;

const motionEnabled = () => !reduced.matches && document.documentElement.dataset.motion !== "off";

function glyphRange(node, offset, length) {
  const range = document.createRange();
  range.setStart(node, offset);
  range.setEnd(node, offset + length);
  return range;
}

export function captureDraft(prompt, text) {
  if (!motionEnabled()) return null;
  const bounds = prompt.getBoundingClientRect();
  if (!bounds.width || !bounds.height) return null;
  const computed = getComputedStyle(prompt);
  const mirror = document.createElement("div");
  mirror.className = "draft-mirror";
  for (const property of [...typography, "paddingTop", "paddingRight", "paddingBottom", "paddingLeft",
    "whiteSpace", "overflowWrap", "wordBreak"]) {
    mirror.style[property] = computed[property];
  }
  Object.assign(mirror.style, { left: bounds.left + "px", top: bounds.top + "px",
    width: prompt.clientWidth + "px", height: prompt.clientHeight + "px" });
  const content = document.createTextNode(prompt.value);
  mirror.append(content);
  document.body.append(mirror);
  mirror.scrollTop = prompt.scrollTop;
  mirror.scrollLeft = prompt.scrollLeft;
  const start = prompt.value.indexOf(text);
  const glyphs = [];
  for (const { segment, index } of segmenter.segment(text)) {
    if (!segment.trim()) continue;
    const rect = glyphRange(content, start + index, segment.length).getBoundingClientRect();
    if (rect.top >= bounds.bottom || glyphs.length === maxFlyingGlyphs) break;
    if (rect.bottom > bounds.top && rect.right > bounds.left && rect.left < bounds.right) {
      glyphs.push({ segment, index, rect });
    }
  }
  const fontSize = parseFloat(computed.fontSize);
  mirror.remove();
  return { glyphs, fontSize };
}

export function flyDraft(origin, bubble, viewport) {
  if (!motionEnabled() || !origin?.glyphs.length || !bubble?.firstChild) return null;
  const layer = document.createElement("div");
  layer.className = "draft-flight";
  layer.setAttribute("aria-hidden", "true");
  const computed = getComputedStyle(bubble);
  const visible = viewport.getBoundingClientRect();
  const animations = [];
  for (const { segment, index, rect } of origin.glyphs) {
    const range = glyphRange(bubble.firstChild, index, segment.length);
    const target = range.getBoundingClientRect();
    if (!target.width || target.bottom < visible.top || target.top > visible.bottom) continue;
    const glyph = document.createElement("span");
    glyph.textContent = segment;
    for (const property of typography) glyph.style[property] = computed[property];
    const height = parseFloat(computed.lineHeight);
    glyph.style.color = computed.color;
    glyph.style.left = target.left + "px";
    glyph.style.top = (target.top + (target.height - height) / 2) + "px";
    const dx = rect.left - target.left;
    const dy = rect.top + rect.height / 2 - target.top - target.height / 2;
    const scale = origin.fontSize / parseFloat(computed.fontSize);
    const count = animations.length;
    const bend = (count % 5 - 2) * 7 + Math.min(45, Math.abs(dy) * .15);
    const twist = (count % 2 ? -1 : 1) * (12 + count % 5 * 3);
    const frame = (x, y, turn, width, height, blur, offset) => ({
      offset,
      transform: "translate(" + x + "px," + y + "px) rotate(" + turn + "deg) skewX(" + turn / 2 +
        "deg) scale(" + width + "," + height + ")",
      filter: "blur(" + blur + "px)",
    });
    const frames = [
      frame(dx, dy, 0, scale, scale, 0, 0),
      frame(dx * .82 + bend * .72, dy * .82, twist * .5, .83, 1.12, 1.4, .25),
      frame(dx * .32 + bend, dy * .38, twist, .70, 1.33, 2.5, .55),
      frame(dx * .075 - bend * .2, dy * .10, -twist * .25, 1.04, .94, .55, .83),
      frame(0, 0, 0, 1, 1, 0, 1),
    ];
    layer.append(glyph);
    animations.push({ glyph, range, frames, delay: count * Math.min(22, 340 / origin.glyphs.length) });
  }
  if (!animations.length) return null;
  document.body.append(layer);
  const highlight = CSS.highlights && new Highlight(...animations.map(item => item.range));
  if (highlight) CSS.highlights.set("draft-landing", highlight);
  else bubble.classList.add("flight-landing");
  const flights = animations.map(({ glyph, frames, delay }) => glyph.animate(frames, {
    duration: 430, delay, easing: "cubic-bezier(.32,.06,.20,1)", fill: "both",
  }));
  const stop = () => {
    layer.remove();
    if (highlight && CSS.highlights.get("draft-landing") === highlight) CSS.highlights.delete("draft-landing");
    bubble.classList.remove("flight-landing");
    for (const flight of flights) flight.cancel();
    viewport.removeEventListener("scroll", scrolled);
    window.removeEventListener("resize", stop);
    reduced.removeEventListener("change", stop);
  };
  const top = viewport.scrollTop;
  const scrolled = () => { if (Math.abs(viewport.scrollTop - top) > 2) stop(); };
  viewport.addEventListener("scroll", scrolled, { passive: true });
  window.addEventListener("resize", stop);
  reduced.addEventListener("change", stop);
  void Promise.allSettled(flights.map(flight => flight.finished)).then(stop);
  return stop;
}

// Each symbol uses the same stroke and rounded caps, independent of the system font.
const symbolPaths = [
  "M17 5H7l6 7-6 7h10", "M5 6h14l-7 13Z",
  "M12 12C9 7 6 7 4 9s-1 6 2 7c3 1 5-2 6-4s4-6 7-4c3 2 2 7-1 8s-5-2-6-4",
  "M8 5c2 0 3 2 4 4l5 10M7 19l5-10",
  "M16 5c-3-2-4 1-4 4l-1 6c0 3-1 6-4 4", "M3 13c3-4 6-4 9-1s6 3 9-1",
];
const ns = "http://www.w3.org/2000/svg";
const streamTailSize = 4;
const maxActiveStreamSlots = 12;

function revealLetter(text, sequence, position, onSettled) {
  const slot = document.createElement("span");
  slot.className = "stream-slot";
  const letter = document.createElement("span");
  letter.className = "stream-letter";
  letter.textContent = text;
  const symbol = document.createElementNS(ns, "svg");
  symbol.classList.add("stream-symbol");
  symbol.setAttribute("viewBox", "0 0 24 24");
  symbol.setAttribute("aria-hidden", "true");
  const stroke = document.createElementNS(ns, "path");
  const first = (sequence * 3 + text.codePointAt(0)) % symbolPaths.length;
  stroke.setAttribute("d", symbolPaths[first]);
  symbol.append(stroke);
  slot.append(letter, symbol);
  const twoFrames = sequence % 2 === 0;
  const stagger = position * 12;
  const ease = "cubic-bezier(.17,.8,.32,1)";
  let resolve;
  const finished = new Promise(done => { resolve = done; });
  let settled = false;
  let swapTimer, revealTimer, settleTimer;
  const settle = () => {
    if (settled) return;
    settled = true;
    clearTimeout(swapTimer);
    clearTimeout(revealTimer);
    clearTimeout(settleTimer);
    for (const animation of slot.getAnimations()) animation.cancel();
    onSettled(slot, letter.textContent);
    resolve();
  };
  const easeGlyph = (blur, transform, duration) => slot.animate([
    { filter: "blur(" + blur + "px)", transform },
    { filter: "blur(0px)", transform: "scale(1) skewX(0deg)" },
  ], { duration, easing: ease });
  easeGlyph(.8, "scale(.82) skewX(-12deg)", 75);
  if (twoFrames) swapTimer = setTimeout(() => {
    if (!motionEnabled()) return;
    stroke.setAttribute("d", symbolPaths[(first + 1 + sequence % (symbolPaths.length - 1)) % symbolPaths.length]);
    easeGlyph(1.25, "scale(1.13) skewX(9deg)", 62);
  }, 95 + stagger);
  revealTimer = setTimeout(() => {
    symbol.remove();
    letter.classList.remove("stream-letter");
    if (!motionEnabled()) { settle(); return; }
    easeGlyph(1.4, "scale(.92) skewX(5deg)", 100);
    settleTimer = setTimeout(settle, 105);
  }, (twoFrames ? 190 : 128) + stagger);
  return { slot, settle, finished };
}

export function createStreamText() {
  const node = document.createElement("div");
  node.className = "stream-text";
  const active = new Map();
  let sequence = 0;
  let sealed = false;
  let settling;

  function appendStable(text, next = null) {
    const previous = next ? next.previousSibling : node.lastChild;
    if (!text) return;
    if (previous instanceof Text && previous.length + text.length <= 4096) previous.appendData(text);
    else node.insertBefore(document.createTextNode(text), next);
  }

  function settleSlot(slot, text) {
    appendStable(text, slot);
    slot.remove();
    active.delete(slot);
  }

  const stream = {
    node,
    get sealed() { return sealed; },
    append(text) {
      if (sealed || !text) return;
      if (!motionEnabled()) {
        for (const glyph of active.values()) glyph.settle();
        appendStable(text);
        return;
      }
      // A streamed frame may begin with a combining mark or the rest of an emoji.
      const last = node.lastChild;
      const previous = last instanceof Text ? last : last?.firstChild?.firstChild;
      if (previous instanceof Text && previous.length) {
        const lastGlyph = segmenter.segment(previous.data).containing(previous.length - 1).segment;
        const joined = segmenter.segment(lastGlyph + text).containing(0).segment;
        const continuation = joined.length - lastGlyph.length;
        if (continuation > 0) {
          previous.appendData(text.slice(0, continuation));
          text = text.slice(continuation);
        }
      }
      const segments = segmenter.segment(text);
      const glyphs = [];
      let end = text.trimEnd().length;
      while (end > 0 && glyphs.length < streamTailSize) {
        const glyph = segments.containing(end - 1);
        glyphs.unshift(glyph);
        end = text.slice(0, glyph.index).trimEnd().length;
      }
      let offset = 0;
      for (const [position, { index, segment }] of glyphs.entries()) {
        if (active.size >= maxActiveStreamSlots) active.values().next().value.settle();
        appendStable(text.slice(offset, index));
        const glyph = revealLetter(segment, sequence++, position, settleSlot);
        active.set(glyph.slot, glyph);
        node.append(glyph.slot);
        offset = index + segment.length;
      }
      appendStable(text.slice(offset));
    },
    finish(text) {
      if (settling) return settling;
      const visibleText = node.textContent;
      if (text.startsWith(visibleText)) stream.append(text.slice(visibleText.length));
      sealed = true;
      settling = Promise.all([...active.values()].map(glyph => glyph.finished));
      return settling;
    },
  };
  return stream;
}

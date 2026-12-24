// Draws one diagram in the page, and says what it holds. Called by
// `DiagramRenderer`; the page allows no script of its own, nor any request.
const { source, paper, ink, fontSize } = args;

const channels = (color) => {
  const parts = (color.match(/[\d.]+/g) ?? []).map(Number);
  return { rgb: parts.slice(0, 3), alpha: parts.length > 3 ? parts[3] : 1 };
};
const luminance = (rgb) => {
  const [r, g, b] = rgb.map((c) => (c / 255 <= 0.04045 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a, b) => {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
};
const hex = (color) => [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16));
const mix = (part) => "#" + hex(paper).map((c, i) => Math.round(c + (hex(ink)[i] - c) * part).toString(16).padStart(2, "0")).join("");

const isDark = luminance(hex(paper)) < luminance(hex(ink));
const [soft, medium] = [mix(0.12), mix(0.22)];
const hues = isDark
  ? ["#1f4e79", "#7a4a12", "#1d5c3a", "#6b2f5f", "#5c5a12", "#73302b", "#1f5a60", "#4a3f86"]
  : ["#bcd9f5", "#fbd7a6", "#bfe5cb", "#efc4e4", "#f0eaa0", "#f6c3bd", "#b9e3e6", "#d3ccf5"];
const scale = {};
for (let i = 0; i < 12; i++) {
  const hue = hues[i % hues.length];
  Object.assign(scale, { [`cScale${i}`]: hue, [`cScaleLabel${i}`]: ink, [`cScalePeer${i}`]: ink, [`pie${i + 1}`]: hue, [`git${i % 8}`]: hue, [`gitBranchLabel${i % 8}`]: ink, [`fillType${i % 8}`]: hue });
}

const font = "-apple-system, sans-serif";
mermaid.initialize({
  startOnLoad: false, securityLevel: "strict", suppressErrorRendering: true, theme: "base", fontFamily: font, fontSize,
  themeVariables: {
    darkMode: isDark, background: paper, fontFamily: font, fontSize: `${fontSize}px`,
    primaryColor: soft, primaryTextColor: ink, primaryBorderColor: ink, secondaryColor: medium, tertiaryColor: mix(0.06),
    secondaryTextColor: ink, tertiaryTextColor: ink, secondaryBorderColor: ink, tertiaryBorderColor: ink,
    lineColor: ink, textColor: ink, mainBkg: soft, nodeBorder: ink, clusterBkg: mix(0.06), clusterBorder: ink, titleColor: ink, edgeLabelBackground: paper,
    noteBkgColor: medium, noteTextColor: ink, noteBorderColor: ink, actorBkg: soft, actorBorder: ink, actorTextColor: ink, actorLineColor: ink,
    signalColor: ink, signalTextColor: ink, labelBoxBkgColor: soft, labelBoxBorderColor: ink, labelTextColor: ink, loopTextColor: ink, activationBkgColor: medium, activationBorderColor: ink,
    pieStrokeColor: paper, pieOuterStrokeColor: ink, pieTitleTextColor: ink, pieSectionTextColor: ink, pieLegendTextColor: ink, pieOpacity: "1",
    taskBkgColor: hues[0], taskTextColor: ink, taskTextOutsideColor: ink, taskTextLightColor: ink, taskTextDarkColor: ink, taskBorderColor: ink,
    activeTaskBkgColor: hues[1], activeTaskBorderColor: ink, doneTaskBkgColor: medium, doneTaskBorderColor: ink, critBkgColor: hues[5], critBorderColor: ink,
    gridColor: mix(0.5), todayLineColor: isDark ? "#ff8a80" : "#b3261e", sectionBkgColor: mix(0.06), altSectionBkgColor: paper, sectionBkgColor2: mix(0.1),
    commitLabelColor: ink, commitLabelBackground: paper, tagLabelColor: ink, tagLabelBackground: soft, tagLabelBorder: ink,
    relationColor: ink, relationLabelColor: ink, relationLabelBackground: paper, classText: ink, labelColor: ink, attributeBackgroundColorOdd: paper, attributeBackgroundColorEven: soft,
    errorBkgColor: hues[5], errorTextColor: ink, strokeWidth: 2, commitLabelFontSize: `${fontSize - 2}px`, tagLabelFontSize: `${fontSize - 2}px`,
    xyChart: { plotColorPalette: [hues[0], isDark ? "#ffb74d" : "#9c4a00", ...hues.slice(2)].join(",") }, ...scale,
  },
  themeCSS: ".flowchart-link, .relation, .transition, .messageLine0, .messageLine1, .relationshipLine { stroke-width: 2px !important }",
  flowchart: { useMaxWidth: false }, sequence: { useMaxWidth: false }, gantt: { useMaxWidth: false, useWidth: 900, fontSize: fontSize - 2, sectionFontSize: fontSize - 2, barHeight: fontSize * 1.8, barGap: 6, topPadding: fontSize * 3.5, leftPadding: 130 }, journey: { useMaxWidth: false },
  class: { useMaxWidth: false }, state: { useMaxWidth: false }, er: { useMaxWidth: false }, pie: { useMaxWidth: false }, gitGraph: { useMaxWidth: false },
  mindmap: { useMaxWidth: false }, timeline: { useMaxWidth: false }, quadrantChart: { useMaxWidth: false }, xyChart: { useMaxWidth: false },
  requirement: { useMaxWidth: false }, c4: { useMaxWidth: false }, sankey: { useMaxWidth: false }, block: { useMaxWidth: false },
});

document.body.style.background = paper;
document.body.style.color = ink;
let drawn;
// The same source gives the same picture: commits without a name are named at random.
const { random } = Math;
let seed = 1;
Math.random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
try {
  drawn = await mermaid.render("drawing", source);
} catch (error) {
  document.querySelectorAll("#ddrawing, #drawing").forEach((left) => left.remove());
  return { error: String(error?.message ?? error) };
} finally {
  Math.random = random;
}
const stage = document.getElementById("stage");
stage.innerHTML = drawn.svg;
const svg = stage.querySelector("svg");
const box = svg.viewBox.baseVal;
const width = Math.ceil(box?.width || svg.getBoundingClientRect().width);
const height = Math.ceil(box?.height || svg.getBoundingClientRect().height);
svg.removeAttribute("style");
svg.setAttribute("width", width);
svg.setAttribute("height", height);

// Colours written in the diagram were chosen for a light page: a text that
// does not stand out from what is painted under it turns black or white.
const shapes = [...svg.querySelectorAll("rect, circle, ellipse, polygon, path")].filter((shape) => {
  const style = getComputedStyle(shape);
  return style.fill.startsWith("rgb") && channels(style.fill).alpha > 0.5 && Number(style.fillOpacity) * Number(style.opacity) > 0.5 && !shape.closest("defs, marker");
});
const under = (text, x, y) => {
  for (let i = shapes.length - 1; i >= 0; i--) {
    const shape = shapes[i];
    if (!(shape.compareDocumentPosition(text) & Node.DOCUMENT_POSITION_FOLLOWING)) continue;
    const matrix = shape.getScreenCTM();
    if (matrix && shape.isPointInFill(new DOMPoint(x, y).matrixTransform(matrix.inverse()))) return channels(getComputedStyle(shape).fill).rgb;
  }
  return hex(paper);
};
const texts = [...svg.querySelectorAll("text, foreignObject span, foreignObject p, foreignObject div")]
  .filter((text) => text.tagName === "text" ? text.textContent.trim() : [...text.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && node.data.trim()));
for (const text of texts) {
  const frame = text.getBoundingClientRect();
  const isSvg = text.tagName === "text";
  const ground = under(text, frame.x + frame.width / 2, frame.y + frame.height / 2);
  for (const part of isSvg ? [text, ...text.querySelectorAll("tspan")] : [text]) {
    const color = getComputedStyle(part)[isSvg ? "fill" : "color"];
    if (color.startsWith("rgb") && contrast(channels(color).rgb, ground) >= 4.5) continue;
    const readable = contrast([0, 0, 0], ground) > contrast([255, 255, 255], ground) ? "#000000" : "#ffffff";
    part.style.setProperty(isSvg ? "fill" : "color", readable, "important");
  }
}
// Read aloud in the order the eye meets them, line by line.
const place = new Map(texts.map((text) => [text, text.getBoundingClientRect()]));
texts.sort((a, b) => {
  const [p, q] = [place.get(a), place.get(b)];
  return Math.abs(p.y - q.y) > Math.min(p.height, q.height) / 2 ? p.y - q.y : p.x - q.x;
});
const words = [...new Set(texts.map((text) => text.textContent.trim().replace(/\s+/g, " ")))];
const title = svg.querySelector(":scope > title")?.textContent?.trim() ?? "";
return { width, height, words, title };

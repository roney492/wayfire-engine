// Writes car.sculta: an original compact off-road car in the engine's own axes and sizes.
// `node gen.mjs` writes it. car.glb beside it is that script evaluated by Sculta (a separate
// program under the GPL, none of which is here) and exported as glTF; the engine reads the glb.
// Here everything is in engine coordinates (+X left, +Y up, +Z forward, ground at 0);
// Sculta is Z-up, so a point (x, y, z) is written as (x, -z, y).
import { writeFileSync } from "node:fs";

const out = ["# Original compact off-road car. Written by gen.mjs: edit that and run it again."];
const n = (v) => +v.toFixed(4);
const pt = ([x, y, z]) => `(${n(x)},${n(-z)},${n(y)})`;
const lerp = (a, b, t) => a + (b - a) * t;
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const PI = Math.PI;

// ---------------------------------------------------------------- materials (display sRGB)
const MAT = {
  paint: "color=(0.437,0.485,0.333), metallic=0.25, roughness=0.32",
  trim: "color=(0.115,0.118,0.125), metallic=0.0, roughness=0.75",
  black: "color=(0.055,0.058,0.065), metallic=0.1, roughness=0.18",
  rubber: "color=(0.085,0.085,0.085), metallic=0.0, roughness=0.92",
  alloy: "color=(0.70,0.71,0.73), metallic=0.85, roughness=0.3",
  steel: "color=(0.34,0.35,0.37), metallic=0.7, roughness=0.45",
  chrome: "color=(0.84,0.86,0.89), metallic=0.95, roughness=0.14",
  glass: "color=(0.30,0.42,0.50), alpha=0.32, metallic=0.0, roughness=0.04",
  lens: "color=(0.92,0.94,0.97), metallic=0.3, roughness=0.06",
  red: "color=(0.66,0.035,0.025), metallic=0.1, roughness=0.12",
  amber: "color=(0.95,0.52,0.05), metallic=0.1, roughness=0.15",
  lamp_head: "color=(0.93,0.95,0.98), metallic=0.3, roughness=0.06",
  lamp_tail: "color=(0.66,0.035,0.025), metallic=0.1, roughness=0.12",
  lamp_reverse: "color=(0.90,0.92,0.95), metallic=0.3, roughness=0.06",
  seat: "color=(0.36,0.25,0.17), metallic=0.0, roughness=0.85",
  cabin: "color=(0.17,0.165,0.16), metallic=0.0, roughness=0.9",
};

// ---------------------------------------------------------------- parts and groups
const PIVOT = {
  body: [0, 0, 0],
  door_fl: [0.9, 0, 0.8], door_fr: [-0.9, 0, 0.8], door_rl: [0.9, 0, -0.3], door_rr: [-0.9, 0, -0.3],
  boot: [-0.755, 0, -2.1],
  wheel_fl: [0.86, 0.42, 1.35], wheel_fr: [-0.86, 0.42, 1.35], wheel_rl: [0.86, 0.42, -1.35], wheel_rr: [-0.86, 0.42, -1.35],
  helm: [0.42, 1.28, 0.45],
};
const made = new Set();
let count = 0;
function part(group, mat, expr) {
  const pivot = made.has(group) ? "" : `, pivot=${pt(PIVOT[group])}`;
  made.add(group);
  out.push(`${group}_${mat}_${++count} = ${expr} | mat("${mat}", ${MAT[mat]}) | group("${group}"${pivot})`);
}

// One mesh of faces; `t` thickens an open surface into a watertight shell.
function faces(group, mat, points, list, t) {
  part(group, mat, `facets([${points.map(pt).join(",")}], [${list.map((f) => `(${f.join(",")})`).join(",")}]${t ? `, t=${t}` : ""})`);
}

// A grid surface at(i, j); wound so that its normal is d/di x d/dj, or the reverse with `flip`.
function sheet(group, mat, ni, nj, at, t = 0.024, flip = false) {
  const points = [], list = [];
  for (let j = 0; j <= nj; j++) for (let i = 0; i <= ni; i++) points.push(at(i, j));
  for (let j = 0; j < nj; j++) for (let i = 0; i < ni; i++) {
    const a = j * (ni + 1) + i, f = [a, a + 1, a + ni + 2, a + ni + 1];
    list.push(flip ? f.reverse() : f);
  }
  faces(group, mat, points, list, t);
}

// A grid surface made solid by a second copy moved straight by `back`, so it can never fold through itself.
// `at` is wound as in sheet(); `flip` must turn its normal away from `back`.
function slab(group, mat, ni, nj, at, back, flip = false) {
  const points = [], list = [];
  for (let j = 0; j <= nj; j++) for (let i = 0; i <= ni; i++) points.push(at(i, j));
  const N = points.length;
  points.push(...points.map((p) => p.map((v, k) => v + back[k])));
  const id = (i, j) => j * (ni + 1) + i;
  for (let j = 0; j < nj; j++) for (let i = 0; i < ni; i++) {
    let f = [id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)];
    if (flip) f = f.reverse();
    list.push(f, f.map((v) => v + N).reverse());
  }
  // the rim, walked in the outer face's own direction
  let rim = [];
  for (let i = 0; i < ni; i++) rim.push([id(i, 0), id(i + 1, 0)]);
  for (let j = 0; j < nj; j++) rim.push([id(ni, j), id(ni, j + 1)]);
  for (let i = ni; i > 0; i--) rim.push([id(i, nj), id(i - 1, nj)]);
  for (let j = nj; j > 0; j--) rim.push([id(0, j), id(0, j - 1)]);
  if (flip) rim = rim.map(([a, b]) => [b, a]);
  for (const [a, b] of rim) list.push([b, a, a + N, b + N]);
  faces(group, mat, points, list);
}

// Loop in a plane: a rectangle of half sizes a, b with corners rounded by r.
function rounded(a, b, r, k = 3) {
  const loop = [];
  for (const [sx, sy, from] of [[1, 1, 0], [-1, 1, 1], [-1, -1, 2], [1, -1, 3]])
    for (let i = 0; i <= k; i++) {
      const t = (from + i / k) * (PI / 2);
      loop.push([sx * (a - r) + r * Math.cos(t), sy * (b - r) + r * Math.sin(t)]);
    }
  return loop;
}

// A rounded solid along one engine axis. stations: [[position, halfA, halfB, offA, offB]].
// axis z: A = x, B = y.  axis y: A = x, B = z.  axis x: A = z, B = y.
function loft(group, mat, axis, [ca, cb], stations, r = 0.02, k = 3, then = "") {
  const profiles = stations.map(([at, a, b, oa = 0, ob = 0]) => {
    const loop = rounded(a, b, Math.min(r, a * 0.98, b * 0.98), k).map(([u, v]) => {
      const A = ca + oa + u, B = cb + ob + v;
      return axis === "z" ? [A, B] : [axis === "y" ? A : -A, axis === "y" ? -B : B];
    });
    return `(${n(at)}, [${loop.map(([u, v]) => `(${n(u)},${n(v)})`).join(",")}])`;
  });
  const turn = axis === "z" ? " | rot(90,0,0)" : axis === "x" ? " | rot(90,0,90)" : "";
  part(group, mat, `loft([${profiles.join(",")}])${turn}${then}`);
}

// Rounded box with its edges chamfered top and bottom, by centre and half sizes.
function pad(group, mat, [x, y, z], [hx, hy, hz], r = 0.03, then = "") {
  const c = Math.min(r * 0.6, hy * 0.6, hx * 0.6, hz * 0.6);
  loft(group, mat, "y", [x, z], [[y - hy, hx - c, hz - c], [y - hy + c, hx, hz], [y + hy - c, hx, hz], [y + hy, hx - c, hz - c]], r, 2, then);
}

// A plain box, as a tiny mesh of twelve triangles.
function box(group, mat, [x, y, z], [a, b, c]) {
  const p = [];
  for (const k of [-1, 1]) for (const j of [-1, 1]) for (const i of [-1, 1]) p.push([x + i * a, y + j * b, z + k * c]);
  faces(group, mat, p, [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]]);
}

const tube = (group, mat, points, r) => part(group, mat, `tube([${points.map(pt).join(",")}], r=${r})`);

// ---------------------------------------------------------------- the shape
const interp = (table) => (v) => {
  if (v <= table[0][0]) return table[0][1];
  for (let i = 1; i < table.length; i++)
    if (v <= table[i][0]) return lerp(table[i - 1][1], table[i][1], (v - table[i - 1][0]) / (table[i][0] - table[i - 1][0]));
  return table.at(-1)[1];
};
// half width of the body by height: tucked in at the sill, a shoulder, a crease, then tumblehome
const half = interp([[0.5, 0.852], [0.58, 0.884], [0.72, 0.903], [0.92, 0.91], [1.05, 0.906], [1.1, 0.884], [1.18, 0.884], [1.25, 0.872], [1.86, 0.805]]);
// the corners come in toward the nose and the tail
const inset = (z) => (z > 1.72 ? 0.12 * ((z - 1.72) / 0.38) ** 2.4 : z < -1.9 ? 0.06 * ((-1.9 - z) / 0.2) ** 2 : 0);
const side = (s, y, z, off = 0) => [s * (half(y) - inset(z) + off), y, z];
const hood = (z) => 1.235 - (z - 0.86) * 0.07 - (z > 1.8 ? 0.055 * ((z - 1.8) / 0.3) ** 2 : 0);
const belt = (z) => (z > 0.86 ? hood(z) : 1.25);
// squared-off wheel arches
const ARCH = 0.53, SQ = 2.8;
const arch = (z) => {
  const d = Math.abs(Math.abs(z) - 1.35);
  return d < ARCH ? 0.42 + ARCH * (1 - (d / ARCH) ** SQ) ** (1 / SQ) : 0;
};

function stops(front, back, step = 0.1) {
  const zs = [front, back];
  const k = Math.ceil((front - back) / step);
  for (let i = 1; i < k; i++) zs.push(lerp(front, back, i / k));
  for (const c of [1.35, -1.35]) for (const d of [0, 0.14, 0.27, 0.37, 0.45, 0.5, ARCH]) for (const s of [1, -1]) zs.push(c + s * d);
  return zs.filter((z) => z <= front && z >= back).sort((a, b) => b - a)
    .filter((z, i, all) => i === 0 || z === back || (all[i - 1] - z > 0.018 && z - back > 0.018));
}

// The painted side from z = front to back, lower edge following the arch.
function flank(group, s, front, back, floor = 0.56) {
  const zs = stops(front, back);
  const rows = (z) => {
    const low = Math.max(floor, arch(z)), top = belt(z), c = Math.min(1.055, top - 0.075);
    return [0, 0.08, 0.22, 0.5, 0.8].map((f) => lerp(low, c - 0.016, f)).concat([c - 0.016, c, c + 0.045, c + 0.057, top - 0.014, top]);
  };
  slab(group, "paint", zs.length - 1, 10, (i, j) => side(s, rows(zs[i])[j], zs[i]), [-s * 0.024, 0, 0], s < 0);
}

// ---------------------------------------------------------------- painted shell
for (const s of [1, -1]) {
  flank("body", s, 2.1, 0.806, 0.6);
  flank("body", s, -1.206, -2.1, 0.6);
}

// bonnet, the rounded nose edge and the face, one surface
const nose = [
  // z, y, crown, forward bulge
  [0.87, hood(0.87), 1, 0], [1.1, hood(1.1), 1, 0], [1.45, hood(1.45), 1, 0], [1.8, hood(1.8), 1, 0.2],
  [1.98, hood(1.98), 0.9, 0.6], [2.06, hood(2.06) - 0.008, 0.75, 0.8], [2.095, hood(2.1) - 0.01, 0.6, 0.95],
  [2.112, 1.06, 0.3, 1], [2.115, 0.9, 0, 1], [2.11, 0.76, 0, 1], [2.09, 0.68, 0, 1],
];
const across = [-1, -0.95, -0.84, -0.66, -0.55, -0.48, -0.42, -0.21, 0, 0.21, 0.42, 0.48, 0.55, 0.66, 0.84, 0.95, 1];
const ridge = (u) => interp([[0.42, 0.024], [0.55, 0]])(Math.abs(u));
sheet("body", "paint", across.length - 1, nose.length - 1, (i, j) => {
  const u = across[i], [z, y, c, f] = nose[j];
  const w = half(Math.min(y, hood(z))) - inset(Math.min(z, 2.1)) - 0.002;
  return [u * w, y + c * (0.028 * (1 - u * u) + ridge(u)), z + 0.01 * f * (1 - u * u)];
}, 0.022, true);

// roof with rounded edges, dipping to the windscreen and over the tail
const roofArc = [[-0.806, 1.852], [-0.796, 1.915], [-0.766, 1.958], [-0.7, 1.984], [-0.52, 2.0], [-0.27, 2.012], [0, 2.016],
  [0.27, 2.012], [0.52, 2.0], [0.7, 1.984], [0.766, 1.958], [0.796, 1.915], [0.806, 1.852]];
const roofRows = [[0.632, -0.062, 1], [0.59, -0.018, 0.9], [0.48, 0, 0.5], [0.1, 0.004, 0], [-0.6, 0.006, 0], [-1.3, 0.004, 0], [-1.9, 0, 0], [-2.05, -0.008, 0], [-2.12, -0.045, 0]];
sheet("body", "paint", roofArc.length - 1, roofRows.length - 1, (i, j) => {
  const [x, y] = roofArc[i], [z, dy, f] = roofRows[j];
  return [x * (1 - inset(z) / 1.1), y + (Math.abs(x) > 0.8 ? 0 : dy), z + 0.035 * f * (1 - (x / 0.81) ** 2)];
}, 0.024);

// windscreen, its pillars, the cowl and the wipers
const screenZ = interp([[1.25, 0.868], [1.93, 0.628]]);
const screenAt = (u, y, w) => [u * w, y, screenZ(y) + 0.035 * (1 - u * u)];
const screenU = [-1, -0.75, -0.4, 0, 0.4, 0.75, 1];
const screenY = [1.262, 1.48, 1.7, 1.925];
sheet("body", "glass", 6, 3, (i, j) => screenAt(screenU[i], screenY[j], half(screenY[j]) - 0.06), 0.008);
for (const s of [1, -1]) {
  sheet("body", "paint", 1, 3, (i, j) => {
    const y = [1.225, 1.45, 1.7, 1.93][j];
    return i === (s > 0 ? 0 : 1) ? [s * (half(y) - 0.068), y, screenZ(y) + 0.008] : [s * (half(y) - 0.002), y, screenZ(y) - 0.035];
  }, 0.03);
  tube("body", "black", [[s * 0.62, 1.29, 0.9], [s * 0.3, 1.33, 0.9], [s * 0.02, 1.36, 0.886]], 0.009);
  // the black surround of the glass
  tube("body", "black", [1.262, 1.5, 1.72, 1.915].map((y) => [s * (half(y) - 0.062), y, screenZ(y) + 0.018]), 0.011);
}
sheet("body", "trim", 6, 2, (i, j) => {
  const u = screenU[i], [z, y] = [[0.945, 1.238], [0.9, 1.268], [0.855, 1.262]][j];
  return [u * (0.86 - j * 0.004), y + 0.022 * (1 - u * u), z + 0.035 * (1 - u * u)];
}, 0.018, true);

// ---------------------------------------------------------------- greenhouse sides
const glassSide = (group, mat, s, loop, off, t = 0.02) => {
  const points = loop.map(([z, y]) => side(s, y, z, off));
  const order = loop.map((_, i) => i);
  faces(group, mat, points, [s > 0 ? order : order.reverse()], t);
};
// a band between two loops of the same length on the greenhouse side
function frame(group, mat, s, outer, inner, off = 0, t = 0.022) {
  const k = outer.length;
  const points = outer.concat(inner).map(([z, y]) => side(s, y, z, off));
  const list = outer.map((_, i) => {
    const j = (i + 1) % k, f = [i, j, j + k, i + k];
    return s > 0 ? f : f.reverse();
  });
  faces(group, mat, points, list, t);
}
// loop from four corners (front-bottom, front-top, back-top, back-bottom), each cut off a little
function window4(corners, cut = 0.05) {
  const loop = [];
  for (let i = 0; i < 4; i++) {
    const p = corners[i];
    for (const q of [corners[(i + 3) % 4], corners[(i + 1) % 4]]) {
      const d = Math.hypot(q[0] - p[0], q[1] - p[1]);
      loop.push([lerp(p[0], q[0], cut / d), lerp(p[1], q[1], cut / d)]);
    }
  }
  return loop;
}

for (const s of [1, -1]) {
  // the quarter window behind the rear door
  const outer = window4([[-1.212, 1.245], [-1.212, 1.862], [-2.1, 1.862], [-2.1, 1.245]], 0.012);
  const hole = window4([[-1.3, 1.32], [-1.3, 1.8], [-1.95, 1.8], [-1.99, 1.32]], 0.09);
  const pane = window4([[-1.325, 1.345], [-1.325, 1.775], [-1.928, 1.775], [-1.962, 1.345]], 0.085);
  frame("body", "paint", s, outer, hole);
  frame("body", "black", s, hole, pane, 0.004);
  glassSide("body", "glass", s, pane, -0.004, 0.008);
  box("body", "black", [s * 0.806, 1.858, -0.68], [0.012, 0.008, 1.22]);
}

// ---------------------------------------------------------------- doors
const DOORS = [
  ["door_fl", 1, 0.794, -0.294], ["door_fr", -1, 0.794, -0.294],
  ["door_rl", 1, -0.306, -1.196], ["door_rr", -1, -0.306, -1.196],
];
for (const [name, s, front, back] of DOORS) {
  const first = front > 0;
  flank(name, s, front, back);
  const outer = first
    ? window4([[0.797, 1.248], [0.575, 1.846], [back, 1.846], [back, 1.248]], 0.05)
    : window4([[front, 1.248], [front, 1.846], [back, 1.846], [back, 1.248]], 0.04);
  const inner = first
    ? window4([[0.715, 1.29], [0.535, 1.795], [back + 0.055, 1.795], [back + 0.055, 1.29]], 0.075)
    : window4([[front - 0.055, 1.29], [front - 0.055, 1.795], [back + 0.07, 1.795], [back + 0.07, 1.29]], 0.075);
  frame(name, "black", s, outer, inner);
  glassSide(name, "glass", s, inner, -0.006, 0.008);
  // cladding, a chrome line under the glass, a handle and the card inside
  const low = first ? back + 0.01 : -0.82;
  box(name, "trim", [s * 0.91, 0.625, (front - 0.01 + low) / 2], [0.014, 0.06, (front - 0.01 - low) / 2]);
  box(name, "chrome", [s * 0.876, 1.253, (front - 0.05 + back) / 2], [0.01, 0.009, (front - 0.05 - back) / 2 - 0.01]);
  const hz = back + 0.17;
  pad(name, "black", [s * 0.897, 1.115, hz], [0.012, 0.042, 0.105], 0.03);
  pad(name, "chrome", [s * 0.918, 1.118, hz], [0.012, 0.018, 0.078], 0.012);
  const zs = [front - 0.04, (front + back) / 2, back + 0.04];
  const cardLow = (z) => Math.max(0.62, arch(z) + 0.03);
  sheet(name, "cabin", 2, 2, (i, j) => [s * 0.855, [cardLow(zs[i]), 1.02, 1.24][j], zs[i]], 0.02, s < 0);
  box(name, "trim", [s * 0.83, 0.98, (front + back) / 2 - (first ? 0 : -0.02)], [0.02, 0.025, (front - back) * 0.24]);
  if (first) {
    // mirror on its stalk
    loft(name, "trim", "x", [0.74, 1.3], [[0.86, 0.035, 0.022], [1.0, 0.025, 0.018]].map((v) => [...v]).sort((a, b) => a[0] - b[0]).map(([x, a, b]) => [s * x, a, b]).sort((a, b) => a[0] - b[0]), 0.012, 2);
    loft(name, "paint", "z", [s * 1.035, 1.385], [[0.695, 0.055, 0.078], [0.735, 0.082, 0.108], [0.8, 0.076, 0.098], [0.838, 0.036, 0.052]], 0.04, 3);
    pad(name, "chrome", [s * 1.035, 1.385, 0.692], [0.062, 0.088, 0.006], 0.006);
    box(name, "amber", [s * 1.108, 1.39, 0.77], [0.012, 0.012, 0.042]);
  }
}

for (const s of [1, -1]) for (const z of [0.8, -0.3, -1.2]) {
  const low = Math.max(0.6, arch(z) + 0.03);
  box("body", "trim", [s * 0.822, (low + 1.245) / 2, z], [0.014, (1.245 - low) / 2, 0.035]);
}

for (const s of [1, -1]) for (const z of [-0.3, -1.205]) {
  sheet("body", "black", 1, 2, (i, j) => {
    const y = [1.235, 1.55, 1.86][j];
    return [s * (half(y) - 0.04), y, z + (i ? -0.045 : 0.045)];
  }, 0.012, s < 0);
}

// ---------------------------------------------------------------- the tail
for (const s of [1, -1]) {
  const ys = [0.66, 0.9, 1.06, 1.1, 1.25, 1.55, 1.862];
  sheet("body", "paint", 1, ys.length - 1, (i, j) => {
    const y = ys[j], edge = half(y) - inset(-2.1);
    return [s * (i === (s > 0 ? 1 : 0) ? edge : 0.742), y, -2.1];
  }, 0.026, true);
  // tail lamps, upright, with a clear strip for reversing
  loft("body", "black", "z", [s * 0.797, 1.08], [[-2.142, 0.05, 0.17], [-2.13, 0.062, 0.185], [-2.1, 0.062, 0.185]], 0.045);
  loft("body", "lamp_tail", "z", [s * 0.797, 1.12], [[-2.172, 0.026, 0.09], [-2.158, 0.043, 0.108], [-2.138, 0.043, 0.108]], 0.035);
  loft("body", "lamp_reverse", "z", [s * 0.797, 0.955], [[-2.165, 0.028, 0.022], [-2.138, 0.04, 0.032]], 0.015, 2);
}
sheet("body", "paint", 4, 1, (i, j) => [lerp(0.75, -0.75, i / 4), [1.852, 1.945][j], [-2.1, -2.115][j]], 0.026);
box("body", "lamp_tail", [0, 1.975, -2.128], [0.13, 0.012, 0.01]);

// the door at the back: panel, window, handle and the spare wheel
{
  const xs = [0.736, 0.66, 0.3, -0.3, -0.66, -0.736];
  const bow = (x, y) => -2.104 - 0.022 * (1 - (x / 0.74) ** 2);
  const ys = [0.665, 0.76, 1.0, 1.19, 1.27];
  sheet("boot", "paint", xs.length - 1, ys.length - 1, (i, j) => [xs[i], ys[j], bow(xs[i])], 0.026, false);
  const ring = (mat, outer, inner, z, t) => {
    const k = outer.length;
    const points = outer.concat(inner).map(([x, y]) => [x, y, bow(x) - z]);
    faces("boot", mat, points, outer.map((_, i) => [i, (i + 1) % k, ((i + 1) % k) + k, i + k]), t);
  };
  // loops run +x bottom, up, over to -x: seen from behind the winding faces back
  const loop = (a, lo, hi, cut) => window4([[a, lo], [a, hi], [-a, hi], [-a, lo]], cut);
  const o = loop(0.736, 1.27, 1.848, 0.012), h = loop(0.67, 1.34, 1.8, 0.09), p = loop(0.645, 1.365, 1.775, 0.085);
  ring("paint", o, h, 0, 0.026);
  ring("black", h, p, 0.004, 0.024);
  faces("boot", "glass", p.map(([x, y]) => [x, y, bow(x) + 0.004]), [p.map((_, i) => i)], 0.008);
  pad("boot", "black", [0.56, 1.17, -2.13], [0.085, 0.028, 0.018], 0.015);
  pad("boot", "chrome", [0.56, 1.175, -2.15], [0.065, 0.012, 0.01], 0.008);
  tube("boot", "black", [[0.34, 1.37, -2.14], [0.08, 1.45, -2.145], [-0.1, 1.5, -2.145]], 0.009);
}

// ---------------------------------------------------------------- the face
{
  const z = 2.14;
  // one black mask carries the lamps and three blades
  loft("body", "black", "z", [0, 0.95], [[z - 0.045, 0.8, 0.13], [z + 0.008, 0.8, 0.13], [z + 0.022, 0.778, 0.11]], 0.07, 4);
  for (const [y, w] of [[0.895, 0.44], [0.95, 0.47], [1.005, 0.44]])
    loft("body", "alloy", "z", [0, y], [[z + 0.018, w, 0.015], [z + 0.042, w - 0.012, 0.008]], 0.008, 1);
  for (const s of [1, -1]) {
    loft("body", "chrome", "z", [s * 0.648, 0.955], [[z + 0.016, 0.13, 0.092], [z + 0.042, 0.118, 0.08]], 0.055, 4);
    loft("body", "lamp_head", "z", [s * 0.66, 0.96], [[z + 0.036, 0.082, 0.062], [z + 0.052, 0.07, 0.05], [z + 0.058, 0.045, 0.032]], 0.038, 3);
    box("body", "amber", [s * 0.541, 0.955, z + 0.045], [0.008, 0.05, 0.006]);
    box("body", "trim", [s * 0.3, 0.765, z - 0.005], [0.17, 0.018, 0.012]);
    box("body", "lens", [s * 0.66, 1.055, z + 0.026], [0.09, 0.006, 0.006]);
  }
}

// ---------------------------------------------------------------- bumpers, cladding, arches
for (const [z, dir] of [[2.085, 1], [-2.09, -1]]) {
  const back = z - dir * 0.09;
  loft("body", "trim", "y", [0, back], [
    [0.5, 0.88, 0.08, 0, 0], [0.545, 0.95, 0.14, 0, dir * 0.022], [0.68, 0.96, 0.15, 0, dir * 0.018], [0.725, 0.915, 0.11, 0, 0]], 0.13, 5);
  pad("body", "steel", [0, 0.52, z + dir * 0.055], [0.4, 0.035, 0.055], 0.04, "");
  for (const s of [1, -1]) {
    if (dir > 0) {
      loft("body", "black", "z", [s * 0.68, 0.625], [[2.225, 0.11, 0.055], [2.262, 0.1, 0.046]], 0.03);
      loft("body", "lens", "z", [s * 0.68, 0.625], [[2.256, 0.06, 0.026], [2.272, 0.048, 0.018]], 0.018, 2);
      part("body", "red", `torus(0.04, 0.013, segs=10, rings=6) | rot(0,90,0) | move(${pt([s * 0.34, 0.56, 2.238]).slice(1, -1)})`);
    } else box("body", "red", [s * 0.7, 0.63, -2.252], [0.11, 0.022, 0.008]);
  }
  box("body", "black", [0, 0.64, z + dir * 0.163], [0.26, 0.05, 0.01]);
}
box("body", "lens", [0, 0.64, -2.262], [0.15, 0.036, 0.006]);

for (const s of [1, -1]) {
  box("body", "trim", [s * 0.874, 0.522, 0], [0.028, 0.045, 0.83]);
  for (const hub of [1.35, -1.35]) {
    // flares: one cross-section carried round the arch
    const section = [[-0.012, 0.87], [-0.012, 0.99], [0.02, 1.012], [0.07, 1.0], [0.092, 0.96], [0.098, 0.87]];
    const angles = [6, 11, 18, 27, 36, 48, 62, 78, 90, 102, 118, 132, 144, 153, 162, 169, 174];
    const at = (deg, [dr, x]) => {
      const c = Math.cos((deg * PI) / 180), d = Math.sin((deg * PI) / 180);
      const sq = (v) => Math.sign(v) * Math.abs(v) ** (2 / SQ);
      return [s * x, 0.42 + (ARCH + dr) * sq(d), hub + (ARCH + dr) * sq(c)];
    };
    const k = section.length, points = [], list = [];
    for (const a of angles) for (const p of section) points.push(at(a, p));
    for (let j = 0; j + 1 < angles.length; j++) for (let i = 0; i < k; i++) {
      const a = j * k + i, b = j * k + ((i + 1) % k);
      list.push(s > 0 ? [a, a + k, b + k, b] : [a, b, b + k, a + k]);
    }
    const first = section.map((_, i) => i), last = first.map((i) => i + (angles.length - 1) * k);
    list.push(s > 0 ? first : [...first].reverse(), s > 0 ? [...last].reverse() : last);
    faces("body", "trim", points, list);
    // the dark of the wheel well
    const well = [0, 25, 50, 75, 105, 130, 155, 180];
    sheet("body", "trim", well.length - 1, 1, (i, j) => at(well[i], [-0.005, [0.55, 0.875][j]]), 0.012, s < 0);
    box("body", "trim", [s * 0.545, 0.72, hub], [0.008, 0.22, 0.5]);
  }
  // the step under the doors
  tube("body", "steel", [[s * 0.9, 0.5, 0.77], [s * 0.995, 0.455, 0.66], [s * 0.995, 0.455, -0.66], [s * 0.9, 0.5, -0.77]], 0.034);
  box("body", "black", [s * 0.995, 0.49, 0], [0.04, 0.008, 0.6]);
  // fuel flap on the left only, and a side marker
  if (s > 0) pad("body", "black", [0.909, 1.0, -1.82], [0.008, 0.075, 0.085], 0.04);
  box("body", "amber", [s * 0.9, 0.995, 1.99], [0.022, 0.015, 0.045]);

  // roof rails and their feet
  tube("body", "black", [[s * 0.68, 1.99, 0.42], [s * 0.69, 2.085, 0.26], [s * 0.69, 2.092, -1.72], [s * 0.68, 1.99, -1.9]], 0.024);
  box("body", "black", [s * 0.69, 2.04, -0.73], [0.022, 0.05, 0.05]);
}
for (const z of [0.05, -0.72, -1.5]) pad("body", "trim", [0, 2.098, z], [0.7, 0.012, 0.045], 0.012);
tube("body", "black", [[-0.55, 1.99, -1.75], [-0.56, 2.22, -1.82]], 0.007);

// ---------------------------------------------------------------- underneath and inside
box("body", "trim", [0, 0.53, 0], [0.86, 0.03, 0.82]);
box("body", "trim", [0, 0.53, 1.35], [0.54, 0.03, 0.55]);
box("body", "trim", [0, 0.53, -1.4], [0.54, 0.03, 0.72]);
for (const z of [1.35, -1.35]) tube("body", "steel", [[-0.72, 0.42, z], [0.72, 0.42, z]], 0.05);
tube("body", "steel", [[0.3, 0.47, -1.6], [0.45, 0.47, -2.0], [0.48, 0.47, -2.3]], 0.04);
box("body", "cabin", [0, 0.575, -0.62], [0.85, 0.012, 1.45]);
box("body", "cabin", [0, 0.9, 0.87], [0.86, 0.33, 0.015]);
box("body", "cabin", [0, 0.92, -1.92], [0.53, 0.015, 0.17]);
// dashboard, binnacle and screen
loft("body", "trim", "x", [0.72, 1.12], [[-0.85, 0.11, 0.075], [-0.8, 0.135, 0.11], [0.8, 0.135, 0.11], [0.85, 0.11, 0.075]], 0.06, 3);
pad("body", "black", [0.42, 1.235, 0.66], [0.16, 0.035, 0.07], 0.035);
pad("body", "black", [0, 1.27, 0.64], [0.14, 0.085, 0.016], 0.016);
pad("body", "chrome", [0, 1.14, 0.578], [0.3, 0.012, 0.006], 0.006);
pad("body", "trim", [0, 0.82, 0.2], [0.1, 0.11, 0.42], 0.05);
tube("body", "black", [[0, 0.93, 0.28], [0, 1.08, 0.24]], 0.018);
pad("body", "black", [0, 1.1, 0.237], [0.035, 0.03, 0.035], 0.025);
tube("body", "black", [[0.42, 1.1, 0.68], [0.42, 1.25, 0.47]], 0.03);

// seats: two in front, a bench behind, all with headrests
function back(x, z, hx) {
  const tilt = (y) => z - (y - 0.86) * 0.16;
  loft("body", "seat", "y", [x, 0], [
    [0.84, hx - 0.03, 0.05, 0, tilt(0.84)], [0.9, hx, 0.07, 0, tilt(0.9)], [1.3, hx - 0.01, 0.065, 0, tilt(1.3)], [1.44, hx - 0.07, 0.035, 0, tilt(1.44)]], 0.06, 3);
}
function rest(x, z) {
  box("body", "steel", [x, 1.45, z + 0.005], [0.05, 0.05, 0.008]);
  pad("body", "seat", [x, 1.55, z], [0.11, 0.075, 0.045], 0.05);
}
for (const x of [0.42, -0.42]) {
  pad("body", "seat", [x, 0.79, -0.12], [0.24, 0.07, 0.24], 0.07);
  box("body", "trim", [x, 0.65, -0.14], [0.18, 0.07, 0.17]);
  back(x, -0.37, 0.235);
  rest(x, -0.47);
  for (const s of [1, -1]) pad("body", "seat", [x + s * 0.215, 0.87, -0.13], [0.04, 0.045, 0.2], 0.035);
}
pad("body", "seat", [0, 0.79, -0.93], [0.535, 0.075, 0.2], 0.07);
box("body", "trim", [0, 0.65, -0.93], [0.52, 0.07, 0.15]);
for (const x of [0.34, -0.34]) {
  back(x * 0.8, -1.17, 0.262);
  rest(x * 0.9, -1.27);
}

// ---------------------------------------------------------------- the steering wheel, upright
{
  const [x, y, z] = PIVOT.helm;
  const at = pt([x, y, z]).slice(1, -1);
  part("helm", "black", `torus(0.19, 0.022, segs=28, rings=8) | rot(90,0,0) | move(${at})`);
  pad("helm", "trim", [x, y, z], [0.055, 0.045, 0.02], 0.025);
  box("helm", "trim", [x, y + 0.005, z], [0.175, 0.016, 0.01]);
  box("helm", "trim", [x, y - 0.1, z], [0.016, 0.085, 0.01]);
}

// ---------------------------------------------------------------- wheels
// radial r at turn a, `u` along the axle, outward positive; `n` maps to engine x (side) or -z (spare)
function wheel(group, centre, axle, R, W, spare = false) {
  const at = (r, a, u) => {
    const c = r * Math.cos(a), d = r * Math.sin(a);
    return axle === "x+" ? [centre[0] + u, centre[1] + d, centre[2] + c]
      : axle === "x-" ? [centre[0] - u, centre[1] + d, centre[2] - c]
      : [centre[0] - c, centre[1] + d, centre[2] - u];
  };
  const turned = (mat, profile, segs, closed = true) => {
    // `profile` is a loop of [r, u]; swept round the axle it is a watertight ring
    const k = profile.length, points = [], list = [];
    for (let s = 0; s < segs; s++) for (const [r, u] of profile) points.push(at(r, (s / segs) * 2 * PI, u));
    for (let s = 0; s < segs; s++) for (let i = 0; i < k; i++) {
      const a = s * k + i, b = s * k + ((i + 1) % k), c = ((s + 1) % segs) * k + ((i + 1) % k), d = ((s + 1) % segs) * k + i;
      list.push([a, d, c, b]);
    }
    faces(group, mat, points, list);
  };
  const h = W, q = R / 0.42;
  // tyre carcass with a rounded shoulder
  turned("rubber", [[0.272 * q, -h + 0.028], [0.3 * q, -h + 0.005], [0.355 * q, -h], [0.392 * q, -h + 0.018], [0.403 * q, -h + 0.05],
    [0.403 * q, h - 0.05], [0.392 * q, h - 0.018], [0.355 * q, h], [0.3 * q, h - 0.005], [0.272 * q, h - 0.028]], 44);
  // tread blocks, all one mesh: centre chevrons and two rows of shoulder lugs
  {
    const points = [], list = [];
    const block = (ring) => {
      const k = points.length;
      points.push(...ring);
      for (const f of [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]]) list.push(f.map((i) => k + i));
    };
    const blocks = spare ? 20 : 26, step = (2 * PI) / blocks;
    for (let i = 0; i < blocks; i++) {
      const a = i * step, l = step * 0.62;
      for (const [u0, u1, s0, s1] of [[-0.45 * h, -0.004, 0.3, 0], [0.004, 0.45 * h, 0, 0.3]]) {
        const b0 = a + s0 * step, b1 = a + s1 * step;
        block([at(0.398 * q, b0, u0), at(0.398 * q, b1, u1), at(0.398 * q, b1 + l, u1), at(0.398 * q, b0 + l, u0),
          at(R, b0 + 0.01, u0 + 0.004), at(R, b1 + 0.01, u1 - 0.004), at(R, b1 + l - 0.01, u1 - 0.004), at(R, b0 + l - 0.01, u0 + 0.004)]);
      }
      for (const s of [1, -1]) {
        const b = a + step * 0.5, m = step * 0.6;
        const ring = [at(0.39 * q, b, s * (h - 0.44 * h)), at(0.37 * q, b, s * (h - 0.006)), at(0.37 * q, b + m, s * (h - 0.006)), at(0.39 * q, b + m, s * (h - 0.44 * h)),
          at(R - 0.001, b, s * (h - 0.43 * h)), at(0.395 * q, b, s * (h + 0.008)), at(0.395 * q, b + m, s * (h + 0.008)), at(R - 0.001, b + m, s * (h - 0.43 * h))];
        block(s > 0 ? ring : [ring[3], ring[2], ring[1], ring[0], ring[7], ring[6], ring[5], ring[4]]);
      }
    }
    faces(group, "rubber", points, list);
  }
  // rim: lip and barrel
  turned("alloy", [[0.285 * q, h - 0.04], [0.285 * q, h - 0.006], [0.262 * q, h + 0.002], [0.245 * q, h - 0.02], [0.24 * q, -h + 0.04], [0.272 * q, -h + 0.035]], 40);
  // behind the spokes: a disc and a caliper
  turned("steel", [[0.06 * q, h - 0.1], [0.2 * q, h - 0.1], [0.2 * q, h - 0.082], [0.06 * q, h - 0.082]], 20);
  if (!spare) faces(group, "red", [0.16, 0.228].flatMap((r) => [-0.5, 0, 0.5].flatMap((a) => [at(r, PI + a, h - 0.078), at(r, PI + a, h - 0.052)])),
    [[0, 2, 3, 1], [2, 4, 5, 3], [6, 7, 9, 8], [8, 9, 11, 10], [0, 6, 8, 2], [2, 8, 10, 4], [1, 3, 9, 7], [3, 5, 11, 9], [0, 1, 7, 6], [4, 10, 11, 5]]);
  // six forked spokes, dished toward the hub
  const spokes = [];
  const faceList = [];
  const prism = (ring) => {
    const k = spokes.length;
    spokes.push(...ring);
    for (const f of [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]]) faceList.push(f.map((i) => k + i));
  };
  for (let i = 0; i < 6; i++) {
    const a = (i / 6) * 2 * PI + PI / 2;
    for (const s of [1, -1]) {
      const r0 = 0.07 * q, r1 = 0.256 * q;
      const ring = [[r0, a + s * 0.05, h - 0.055], [r1, a + s * 0.09, h - 0.022], [r1, a + s * 0.2, h - 0.022], [r0, a + s * 0.42, h - 0.055]];
      const solid = [...ring.map(([r, t, u]) => at(r, t, u - 0.028)), ...ring.map(([r, t, u]) => at(r, t, u))];
      prism(s > 0 ? solid : [3, 2, 1, 0, 7, 6, 5, 4].map((j) => solid[j]));
    }
  }
  faces(group, "alloy", spokes, faceList);
  turned("alloy", [[0.018, h - 0.075], [0.095 * q, h - 0.07], [0.09 * q, h - 0.035], [0.05 * q, h - 0.022], [0.018, h - 0.02]], 18);
  turned("black", [[0.004, h - 0.026], [0.042 * q, h - 0.022], [0.03 * q, h - 0.006], [0.004, h - 0.004]], 12);
  for (let i = 0; i < 6; i++) {
    const a = (i / 6) * 2 * PI + PI / 2 + PI / 6, [x, y, z] = at(0.068 * q, a, h - 0.03);
    box(group, "chrome", [x, y, z], axle === "z" ? [0.012, 0.012, 0.014] : [0.014, 0.012, 0.012]);
  }
}
wheel("wheel_fl", PIVOT.wheel_fl, "x+", 0.42, 0.15);
wheel("wheel_fr", PIVOT.wheel_fr, "x-", 0.42, 0.15);
wheel("wheel_rl", PIVOT.wheel_rl, "x+", 0.42, 0.15);
wheel("wheel_rr", PIVOT.wheel_rr, "x-", 0.42, 0.15);
wheel("boot", [-0.08, 1.0, -2.27], "z", 0.37, 0.11, true);

writeFileSync(new URL("car.sculta", import.meta.url), out.join("\n") + "\n");
console.log("car.sculta:", out.length - 1, "parts,", out.join("\n").length, "bytes");

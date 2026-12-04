// A compact illustrated atlas. Coordinates follow the outdoor tile maps in world.rs.
(function (root, factory) {
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  root.FazendinhaMapArt = api;
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  const WIDTH = 528;
  const HEIGHT = 204;
  const SCALE = 4;
  const REGIONS = {
    farm: { x: 8, y: 36, w: 44, h: 32 },
    town: { x: 192, y: 36, w: 48, h: 34 },
    mountain: { x: 392, y: 40, w: 32, h: 26 },
  };
  const interiors = {
    2: ["farm", 8, 6], 7: ["farm", 30, 5], 8: ["farm", 36, 5],
    3: ["town", 10, 8], 4: ["town", 10, 25],
    5: ["town", 31, 8], 6: ["town", 30, 25],
    9: ["mountain", 28.5, 12.5],
  };

  function locate(state) {
    const index = Number(state.mapIdx);
    const fixed = interiors[index];
    const regionName = fixed?.[0] || ({ 0: "farm", 1: "town", 10: "mountain" })[index] || "farm";
    const region = REGIONS[regionName];
    const tx = fixed ? fixed[1] : Number(state.px) / 16;
    const ty = fixed ? fixed[2] : Number(state.py) / 16;
    const x = region.x + Math.max(0, Math.min(region.w - 1, Number.isFinite(tx) ? tx : 0)) * SCALE + SCALE / 2;
    const y = region.y + Math.max(0, Math.min(region.h - 1, Number.isFinite(ty) ? ty : 0)) * SCALE + SCALE / 2;
    return { x, y, region: regionName, indoors: !!fixed };
  }

  function draw(canvas, houseStyle = 0) {
    const c = canvas.getContext("2d");
    c.imageSmoothingEnabled = false;
    const r = (x, y, w, h, color) => { c.fillStyle = color; c.fillRect(x, y, w, h); };
    const tile = (area, x, y, color) => r(area.x + x * SCALE, area.y + y * SCALE, SCALE, SCALE, color);
    const hash = (x, y, seed) => ((x * 37 + y * 71 + seed * 53) ^ (x * y * 11)) >>> 0;
    const grass = (area, seed, colors) => {
      for (let y = 0; y < area.h; y++) for (let x = 0; x < area.w; x++) {
        const h = hash(x, y, seed);
        tile(area, x, y, colors[h % colors.length]);
        if (h % 9 === 0) r(area.x + x * SCALE + 1, area.y + y * SCALE + 1, 1, 1, "#c3d582");
      }
    };
    const tree = (area, x, y, pine = false) => {
      const px = area.x + x * SCALE, py = area.y + y * SCALE;
      r(px + 3, py + 5, 2, 5, "#5e4a32");
      r(px + 1, py + (pine ? 1 : 2), 6, 6, pine ? "#305b50" : "#3e7652");
      r(px + 2, py, 4, 4, pine ? "#52856c" : "#69a66a");
      r(px + 3, py + 1, 1, 2, "#a8c987");
    };
    const flowers = (area, points) => points.forEach(([x, y], i) => {
      const px = area.x + x * SCALE + 1, py = area.y + y * SCALE + 1;
      r(px, py, 2, 2, i % 2 ? "#ffe6a0" : "#e895a1");
      r(px + 1, py + 1, 1, 1, "#fff5d2");
    });
    const house = (area, x, y, w, h, roof) => {
      const px = area.x + x * SCALE, py = area.y + y * SCALE;
      r(px + 1, py + 4, w * SCALE - 2, h * SCALE - 4, "#f1dcae");
      r(px, py + 2, w * SCALE, 5, "#5d3d36");
      r(px + 1, py, w * SCALE - 2, 5, roof);
      r(px + Math.floor(w * SCALE / 2) - 2, py + h * SCALE - 5, 4, 5, "#825c41");
      r(px + 3, py + 8, 3, 3, "#85b6bd");
      r(px + w * SCALE - 6, py + 8, 3, 3, "#85b6bd");
    };
    const label = (text, x, width) => {
      r(x, 9, width, 16, "#4d3a30");
      r(x + 1, 10, width - 2, 14, "#f2dcae");
      c.fillStyle = "#4b3a2d";
      c.font = "bold 8px monospace";
      c.textAlign = "center";
      c.fillText(text, x + width / 2, 20);
    };

    r(0, 0, WIDTH, HEIGHT, "#654934");
    r(3, 3, WIDTH - 6, HEIGHT - 6, "#e8d4a9");
    r(5, 5, WIDTH - 10, HEIGHT - 10, "#d7c194");
    for (let i = 0; i < 55; i++) {
      const x = 8 + (i * 97) % (WIDTH - 16), y = 27 + (i * 53) % (HEIGHT - 36);
      r(x, y, 1, 1, "#c3ac7b");
    }

    const farm = REGIONS.farm, town = REGIONS.town, mountain = REGIONS.mountain;
    grass(farm, 1, ["#7da95f", "#85af65", "#78a458", "#8db668"]);
    grass(town, 4, ["#8fb56c", "#84aa62", "#94b971", "#80a65f"]);
    grass(mountain, 8, ["#799a68", "#6f9562", "#83a472", "#789d69"]);

    // Farm: the long east road, farmhouse, pasture, crop field and fishing pond.
    for (let x = 8; x < 44; x++) for (let y = 15; y <= 16; y++) tile(farm, x, y, hash(x, y, 2) % 3 ? "#c59c67" : "#b88d59");
    for (let y = 7; y <= 16; y++) for (let x = 8; x <= 9; x++) tile(farm, x, y, "#c49a65");
    for (let y = 23; y <= 27; y++) for (let x = 4; x <= 9; x++) tile(farm, x, y, hash(x, y, 5) % 3 ? "#4e9bb0" : "#75b6c4");
    for (let y = 19; y <= 28; y++) for (let x = 13; x <= 24; x++) if ((x + y) % 3 !== 0) tile(farm, x, y, (x + y) % 2 ? "#896944" : "#a58152");
    for (let x = 26; x <= 40; x++) { tile(farm, x, 3, "#bd9464"); if (x < 27 || x > 29) tile(farm, x, 13, "#bd9464"); }
    for (let y = 3; y <= 13; y++) { tile(farm, 26, y, "#bd9464"); tile(farm, 40, y, "#bd9464"); }
    house(farm, 5, 3, 6, 4, ["#b65f4d", "#4d789f", "#b66483"][houseStyle] || "#b65f4d");
    house(farm, 27, 2, 6, 4, "#9b604d");
    house(farm, 34, 2, 5, 4, "#b87750");
    r(farm.x + 15 * SCALE, farm.y + 6 * SCALE, 4, 6, "#79adbc");
    for (const [x, y] of [[1, 1], [8, 1], [18, 5], [22, 7], [4, 19], [16, 25], [1, 24], [39, 22], [1, 12]]) tree(farm, x, y);
    flowers(farm, [[13, 8], [20, 11], [24, 23], [37, 19], [5, 20], [33, 9]]);

    // Village: four shops around the rose square, fountain, river and bridge.
    for (let x = 0; x < 48; x++) for (let y = 14; y <= 17; y++) tile(town, x, y, "#c5b39a");
    for (let x = 16; x <= 32; x++) for (let y = 11; y <= 21; y++) tile(town, x, y, (x + y) % 4 ? "#d5c6ad" : "#b9a891");
    for (let y = 9; y <= 26; y++) for (let x of [9, 10, 11, 29, 30, 31]) tile(town, x, y, "#c9b8a0");
    for (let y = 1; y < 33; y++) for (let x = 39; x <= 41; x++) tile(town, x, y, y >= 14 && y <= 17 ? "#a76d48" : (x + y) % 2 ? "#4b98ac" : "#70b5c2");
    house(town, 7, 4, 7, 5, "#b7794e");
    house(town, 7, 21, 7, 5, "#a85d48");
    house(town, 28, 4, 7, 5, "#667a8e");
    house(town, 27, 21, 8, 5, "#a96a54");
    r(town.x + 24 * SCALE, town.y + 16 * SCALE, 8, 8, "#598ea3");
    r(town.x + 24 * SCALE + 2, town.y + 16 * SCALE - 3, 4, 5, "#b9d7d5");
    for (const [x, y] of [[2, 3], [4, 10], [18, 4], [24, 5], [4, 24], [19, 25], [35, 10], [44, 8], [44, 23]]) tree(town, x, y);
    flowers(town, [[17, 11], [30, 11], [17, 21], [30, 21], [43, 11], [45, 20], [20, 9], [24, 24]]);

    // Mountain: the winding trail, spring, pines, rock face and cave mouth.
    for (let y = 6; y <= 20; y++) for (let x = 27; x < 32; x++) tile(mountain, x, y, hash(x, y, 3) % 3 ? "#8b8676" : "#aaa08a");
    for (let x = 0; x <= 11; x++) for (let y = 14; y <= 16; y++) tile(mountain, x, y, "#bea072");
    for (let x = 10; x <= 21; x++) for (let y = 12; y <= 15; y++) tile(mountain, x, y, "#bea072");
    for (let x = 20; x <= 27; x++) for (let y = 11; y <= 13; y++) tile(mountain, x, y, "#bea072");
    for (let y = 18; y <= 21; y++) for (let x = 2; x <= 5; x++) tile(mountain, x, y, "#65acb9");
    for (let y = 11; y <= 14; y++) for (let x = 28; x <= 30; x++) tile(mountain, x, y, "#5c5c5a");
    r(mountain.x + 28 * SCALE, mountain.y + 12 * SCALE, 10, 8, "#2d3036");
    r(mountain.x + 29 * SCALE, mountain.y + 13 * SCALE, 3, 4, "#151f29");
    for (const [x, y] of [[3, 5], [6, 7], [9, 5], [14, 6], [18, 8], [22, 5], [4, 19], [8, 21], [13, 20], [18, 22], [22, 18], [24, 21]]) tree(mountain, x, y, true);
    flowers(mountain, [[5, 12], [7, 11], [15, 17], [20, 17]]);

    r(184, 97, 8, 12, "#be9a6c");
    r(384, 97, 8, 12, "#be9a6c");
    for (const area of [farm, town, mountain]) {
      c.strokeStyle = "#6d5b43";
      c.lineWidth = 1;
      c.strokeRect(area.x - .5, area.y - .5, area.w * SCALE + 1, area.h * SCALE + 1);
    }
    label("FAZENDA VALE VERDE", 17, 158);
    label("VILA MINERAL", 228, 120);
    label("MONTANHA DA MINA", 397, 120);
    c.fillStyle = "#5c4a35";
    c.font = "bold 7px monospace";
    c.textAlign = "center";
    c.fillText("LAGO  •  PASTO  •  PLANTAÇÕES", 96, 188);
    c.fillText("LOJAS  •  PRAÇA  •  PONTE", 288, 188);
    c.fillText("TRILHA  •  CAVERNA", 456, 188);
  }

  function drawPlayer(canvas) {
    const c = canvas.getContext("2d");
    c.imageSmoothingEnabled = false;
    c.clearRect(0, 0, 12, 16);
    const r = (x, y, w, h, color) => { c.fillStyle = color; c.fillRect(x, y, w, h); };
    r(2, 1, 8, 2, "#70422b"); r(1, 3, 10, 2, "#c58a4e");
    r(3, 5, 6, 4, "#f1c79c"); r(4, 6, 1, 1, "#3a2c2e"); r(7, 6, 1, 1, "#3a2c2e");
    r(2, 9, 8, 4, "#4c7f9a"); r(1, 10, 1, 3, "#f1c79c"); r(10, 10, 1, 3, "#f1c79c");
    r(3, 13, 2, 3, "#604734"); r(7, 13, 2, 3, "#604734");
  }

  return { WIDTH, HEIGHT, REGIONS, locate, draw, drawPlayer };
});

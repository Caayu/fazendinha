import assert from "node:assert/strict";
import atlas from "../web/map-art.js";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
game.init_game();
const ptr = game.build_ui_json();
const state = JSON.parse(new TextDecoder().decode(new Uint8Array(game.memory.buffer, ptr, game.ui_json_len())));
assert.ok(Number.isFinite(state.px) && Number.isFinite(state.py), "o jogo deve enviar a posição do personagem");
assert.equal(atlas.locate(state).region, "farm");

for (const [mapIdx, region, tx, ty] of [
  [0, "farm", 8, 6], [1, "town", 24, 16], [10, "mountain", 20, 12],
  [2, "farm", 8, 6], [7, "farm", 30, 5], [8, "farm", 36, 5],
  [3, "town", 10, 8], [4, "town", 10, 25], [5, "town", 31, 8], [6, "town", 30, 25],
  [9, "mountain", 28.5, 12.5],
]) {
  const spot = atlas.locate({ mapIdx, px: tx * 16, py: ty * 16 });
  const area = atlas.REGIONS[region];
  assert.equal(spot.region, region);
  assert.equal(spot.x, area.x + tx * 4 + 2);
  assert.equal(spot.y, area.y + ty * 4 + 2);
  assert.ok(spot.x > 0 && spot.x < atlas.WIDTH && spot.y > 0 && spot.y < atlas.HEIGHT);
}

const left = atlas.locate({ mapIdx: 0, px: 4 * 16, py: 16 * 16 });
const right = atlas.locate({ mapIdx: 0, px: 40 * 16, py: 16 * 16 });
assert.ok(right.x > left.x, "marcador deve acompanhar o movimento no mapa");
console.log("Mapa ilustrado: posição real, interiores e entrada da mina OK");

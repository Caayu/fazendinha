import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
const decoder = new TextDecoder();
const encoder = new TextEncoder();

function ui() {
  const ptr = game.build_ui_json();
  return JSON.parse(decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.ui_json_len())));
}

function save() {
  const ptr = game.export_save();
  return decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.export_save_len()));
}

function load(text) {
  const bytes = encoder.encode(text);
  const ptr = game.alloc_import_buf(bytes.length);
  new Uint8Array(game.memory.buffer, ptr, bytes.length).set(bytes);
  assert.equal(game.import_save_buf(bytes.length), 1);
}

game.init_game();
let state = ui();
assert.equal(state.inv[7].id, 8, "a vara deve estar no slot 8");
game.swap_slots(7, 12);
state = ui();
assert.equal(state.inv[7].id, 0);
assert.equal(state.inv[12].id, 8);
game.swap_slots(12, 7);
game.select_slot(7);
const startingEnergy = ui().energy;
game.press_action();
assert.equal(game.fishing_mode(), 0, "não deve pescar longe da água");
assert.equal(ui().energy, startingEnergy);

// Put the player on the south bank of the farm pond (water starts at y=23).
const lines = save().split("\n");
const header = lines[0].split("|");
header[14] = String(8 * 16 + 8) + String(22 * 16 + 8).padStart(4, "0");
lines[0] = header.join("|");
load(lines.join("\n"));
game.select_slot(7);
const energyBefore = ui().energy;
game.press_action();
assert.equal(game.fishing_mode(), 1, "a vara deve arremessar no lago");
assert.equal(ui().energy, energyBefore - 4);

for (let i = 0; i < 60 && game.fishing_mode() === 1; i++) game.tick_game(0.05);
assert.equal(game.fishing_mode(), 2, "o peixe deve morder a isca");
game.press_action();
assert.equal(game.fishing_mode(), 3, "a fisgada deve iniciar o minijogo");

const firstBar = game.fishing_bar_pos();
game.set_reel_hold(1);
for (let i = 0; i < 10; i++) game.tick_game(0.05);
assert.ok(game.fishing_bar_pos() > firstBar, "segurar deve levantar a barra");

for (let i = 0; i < 1600 && game.fishing_mode() === 3; i++) {
  const center = game.fishing_bar_pos() + game.fishing_bar_size() / 2;
  game.set_reel_hold(game.fishing_fish_pos() > center ? 1 : 0);
  game.tick_game(0.05);
}
assert.equal(game.fishing_mode(), 0, "o minijogo deve terminar");
state = ui();
assert.equal(state.fishCaught.reduce((a, b) => a + b, 0), 1, "captura deve entrar no diário");
assert.ok(state.skills[1].xp > 0, "pescar deve conceder XP de pesca");
assert.ok(state.inv.some((slot) => slot.id >= 90 && slot.id <= 97 && slot.count > 0), "peixe deve entrar na mochila");
const caught = state.fishCaught;
load(save());
assert.deepEqual(ui().fishCaught, caught, "o diário de pesca deve persistir no save");

function placePlayer(map, x, y) {
  game.init_game();
  const lines = save().split("\n");
  const header = lines[0].split("|");
  header[13] = String(map);
  header[14] = String(x * 10000 + y);
  lines[0] = header.join("|");
  load(lines.join("\n"));
}

function playerX() {
  return Math.floor(Number(save().split("\n")[0].split("|")[14]) / 10000);
}

function playerY() {
  return Number(save().split("\n")[0].split("|")[14]) % 10000;
}

// Imported saves place the first cow at (29 tiles, 8.5 tiles), plus sprite center.
placePlayer(0, 450, 144);
game.set_input(8);
for (let i = 0; i < 10; i++) game.tick_game(0.05);
game.set_input(0);
assert.ok(playerX() <= 459, "o jogador não deve atravessar a vaca");

placePlayer(0, 458, 130);
game.set_input(10); // down + right: approach the cow diagonally
game.tick_game(0.05);
game.set_input(0);
assert.ok(playerX() > 458, "o jogador deve alcançar a borda da vaca");
assert.equal(playerY(), 130, "o jogador não deve atravessar o canto da vaca");

placePlayer(1, 324, 259);
game.set_input(8);
for (let i = 0; i < 10; i++) game.tick_game(0.05);
game.set_input(0);
assert.ok(playerX() <= 333, "o jogador não deve atravessar a moradora");
console.log("Smoke WASM: pesca, inventário e colisões com animais e moradores OK");

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const W = 36, H = 26;

function ui() {
  const ptr = game.build_ui_json();
  return JSON.parse(decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.ui_json_len())));
}
function save() {
  const ptr = game.export_save();
  return decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.export_save_len()));
}
function load(text) {
  const data = encoder.encode(text);
  const ptr = game.alloc_import_buf(data.length);
  new Uint8Array(game.memory.buffer, ptr, data.length).set(data);
  assert.equal(game.import_save_buf(data.length), 1);
}
function mineTiles() {
  const line = save().split("\n").find((part) => part.startsWith("MINE|"));
  const raw = line.split("|")[6];
  return Array.from({ length: W * H }, (_, i) => Number.parseInt(raw.slice(i * 3, i * 3 + 2), 16));
}
function setFloor(floor, x = 3, y = 4) {
  game.init_game();
  const lines = save().split("\n");
  const header = lines[0].split("|");
  header[13] = "9";
  header[14] = String((x * 16 + 8) * 10000 + (y * 16 + 8));
  lines[0] = header.join("|");
  const index = lines.findIndex((line) => line.startsWith("MINE|"));
  lines[index] = `MINE|${floor}|${floor}|0|12345|0|`;
  load(lines.join("\n"));
}
function canWalk(tile) { return ![42, 43, 44, 45, 46, 49].includes(tile); }
function reachable(tiles, start, target) {
  const queue = [start], seen = new Set(queue);
  for (let i = 0; i < queue.length; i++) {
    if (queue[i] === target) return true;
    const at = queue[i];
    for (const next of [at - W, at + W, at - 1, at + 1]) {
      if (next < 0 || next >= tiles.length || seen.has(next) || !canWalk(tiles[next])) continue;
      seen.add(next); queue.push(next);
    }
  }
  return false;
}

game.init_game();
const original = save();
let lines = original.split("\n");
let header = lines[0].split("|");
header[13] = "1";
header[14] = String((41 * 16 + 8) * 10000 + (16 * 16 + 8));
lines[0] = header.join("|");
load(lines.join("\n"));
assert.equal(game.mine_travel(1), 0, "o elevador exige chegar à montanha");
game.set_input(8);
for (let i = 0; i < 30 && ui().mapIdx !== 10; i++) game.tick_game(0.05);
game.set_input(0);
assert.equal(ui().mapIdx, 10, "a estrada leste da Vila deve levar à montanha");
const mountainSave = save();
game.init_game();
load(mountainSave);
assert.equal(ui().mapIdx, 10, "um save na montanha deve restaurar o terceiro mapa");
function playerPosition() {
  const packed = Number(save().split("\n")[0].split("|")[14]);
  return [Math.floor(packed / 10000), packed % 10000];
}
game.set_input(8);
for (let i = 0; i < 90 && playerPosition()[0] < 20 * 16 + 8; i++) game.tick_game(0.05);
game.set_input(0);
assert.ok(playerPosition()[0] >= 20 * 16 + 8, "a trilha da montanha deve seguir para leste");
game.set_input(1);
for (let i = 0; i < 25 && playerPosition()[1] > 12 * 16 + 8; i++) game.tick_game(0.05);
game.set_input(0);
assert.ok(playerPosition()[1] <= 12 * 16 + 8, "a trilha deve subir até a caverna");
game.set_input(8);
for (let i = 0; i < 50 && ui().mapIdx !== 9; i++) game.tick_game(0.05);
game.set_input(0);
assert.equal(ui().mapIdx, 9, "caminhar pela abertura da caverna deve levar à mina");
assert.equal(ui().mineFloor, 1);

for (let floor = 1; floor <= 100; floor++) {
  setFloor(floor);
  const tiles = mineTiles();
  assert.equal(tiles.length, W * H);
  assert.equal(tiles[3 * W + 3], 47, `elevador ausente no andar ${floor}`);
  if (floor < 100) assert.equal(tiles[22 * W + 32], 50, `escada selada ausente no andar ${floor}`);
  assert.ok(reachable(tiles, 4 * W + 3, 22 * W + 32), `caminho para a escada bloqueado no andar ${floor}`);
  if (floor % 10 === 0) assert.equal(tiles[13 * W + 18], 49, `baú ausente no andar ${floor}`);
}

setFloor(1);
let tiles = mineTiles();
const rock = tiles.findIndex((tile, i) => tile === 43 && i >= 7 * W && canWalk(tiles[i - W]));
assert.ok(rock > 0, "deve existir uma rocha acessível");
const rx = rock % W, ry = Math.floor(rock / W);
let current = save().split("\n");
header = current[0].split("|");
header[14] = String((rx * 16 + 8) * 10000 + ((ry - 1) * 16 + 8));
current[0] = header.join("|");
load(current.join("\n"));
game.select_slot(3);
game.set_input(2);
game.tick_game(0.01);
game.set_input(0);
const beforeEnergy = ui().energy;
game.press_action();
assert.equal(mineTiles()[rock], 41, "picareta deve quebrar rocha comum");
assert.ok(ui().skills[3].xp > 0, "minerar deve dar XP");
assert.equal(ui().energy, beforeEnergy - 2);
const mined = save();
game.init_game();
load(mined);
assert.equal(mineTiles()[rock], 41, "rocha quebrada deve permanecer no save");

setFloor(1);
game.select_slot(3);
let broken = 0;
for (let i = 0; i < W * H && broken < 7; i++) {
  tiles = mineTiles();
  if (tiles[i] !== 43 || i < W || !canWalk(tiles[i - W])) continue;
  const x = i % W, y = Math.floor(i / W);
  const lines = save().split("\n");
  const head = lines[0].split("|");
  head[14] = String((x * 16 + 8) * 10000 + ((y - 1) * 16 + 8));
  lines[0] = head.join("|");
  load(lines.join("\n"));
  game.set_input(2);
  game.tick_game(0.01);
  game.set_input(0);
  game.press_action();
  broken++;
}
assert.equal(broken, 7, "deve haver rochas suficientes para revelar a escada");
assert.equal(mineTiles()[22 * W + 32], 48, "a escada deve abrir após sete rochas");
const stairSave = save().split("\n");
header = stairSave[0].split("|");
header[14] = String((32 * 16 + 8) * 10000 + (22 * 16 + 8));
stairSave[0] = header.join("|");
load(stairSave.join("\n"));
game.set_input(2);
game.tick_game(0.01);
game.set_input(0);
assert.equal(ui().mineFloor, 2, "pisar na escada deve descer ao próximo andar");

const skillLines = save().split("\n");
skillLines[skillLines.findIndex((line) => line.startsWith("SKILLS|"))] = "SKILLS|0|0|0|2|0|150";
load(skillLines.join("\n"));
assert.equal(game.unlock_skill(8), 1);
assert.equal(game.unlock_skill(9), 1);
assert.equal(ui().mineNeeded, 4, "Eco da Montanha deve reduzir a meta de rochas");

setFloor(10, 18, 14);
const beforeGold = ui().gold;
game.set_input(1);
game.tick_game(0.01);
game.set_input(0);
game.press_interact();
assert.equal(mineTiles()[13 * W + 18], 41, "baú de marco deve abrir");
assert.ok(ui().gold > beforeGold);
assert.ok(ui().inv.some((slot) => slot.id === 114));
const chestSave = save();
game.init_game();
load(chestSave);
assert.equal(mineTiles()[13 * W + 18], 41, "baú aberto deve persistir");

assert.equal(game.mine_travel(15), 0, "elevador não pode saltar para andar não descoberto");
assert.equal(game.mine_travel(10), 1, "andar descoberto deve estar no elevador");
assert.equal(game.mine_travel(0), 1, "elevador deve sair da mina");
assert.equal(ui().mapIdx, 10);

console.log("Mina WASM: vila, montanha, caverna, 100 andares, mineração, baús, elevador e save OK");

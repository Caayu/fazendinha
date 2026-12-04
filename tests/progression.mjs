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
  const data = encoder.encode(text);
  const ptr = game.alloc_import_buf(data.length);
  new Uint8Array(game.memory.buffer, ptr, data.length).set(data);
  assert.equal(game.import_save_buf(data.length), 1);
}

game.init_game();
assert.deepEqual(ui().skills.map((skill) => skill.level), [1, 1, 1, 1]);
assert.equal(game.unlock_skill(0), 0, "não permite gastar ponto sem XP");

const original = save();
const lines = original.trimEnd().split("\n");
const skillLine = lines.findIndex((line) => line.startsWith("SKILLS|"));
lines[skillLine] = "SKILLS|150|0|0|2|0";
const invLine = lines.findIndex((line) => line.startsWith("INV|"));
const inv = lines[invLine].split("|");
const empty = [];
for (let i = 1; i < inv.length; i++) if (inv[i].startsWith("0,")) empty.push(i);
assert.ok(empty.length >= 2);
inv[empty[0]] = "61,8";
inv[empty[1]] = "62,3";
lines[invLine] = inv.join("|");
load(lines.join("\n") + "\n");

assert.equal(ui().skills[0].level, 3);
assert.equal(game.unlock_skill(1), 0, "irrigação exige espantalho");
assert.equal(game.unlock_skill(0), 1);
assert.equal(game.unlock_skill(0), 0, "não gasta ponto duas vezes");
assert.equal(game.unlock_skill(1), 1);
assert.equal(ui().skillPoints, 0);
assert.equal(game.craft_item(1), 1);
assert.ok(ui().inv.some((slot) => slot.id === 111));
assert.equal(game.craft_item(1), 0, "materiais consumidos após fabricar");

const progressed = save();
game.init_game();
load(progressed);
assert.equal(ui().skills[0].xp, 150);
assert.equal(ui().skillNodes[1].unlocked, true);
assert.ok(ui().inv.some((slot) => slot.id === 111));

const withStructure = progressed.replace(/^STRUCTS.*$/m, "STRUCTS|10,10,1");
load(withStructure);
assert.match(save(), /^STRUCTS\|10,10,1$/m, "irrigador instalado deve persistir no save");

game.init_game();
load(original.split("\n").filter((line) => !line.startsWith("SKILLS|") && !line.startsWith("STRUCTS|")).join("\n"));
assert.equal(ui().skills[0].xp, 0, "save antigo deve carregar com progressão inicial");
assert.equal(ui().skills[3].xp, 0, "save antigo deve iniciar Mineração no nível 1");
assert.match(save(), /^STRUCTS$/m, "save antigo não deve manter irrigador do carregamento anterior");
console.log("Progressão WASM: XP, requisitos, criação e save antigo/novo OK");

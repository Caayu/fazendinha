import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
const decoder = new TextDecoder();
const encoder = new TextEncoder();
const ui = () => {
  const ptr = game.build_ui_json();
  return JSON.parse(decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.ui_json_len())));
};
const save = () => {
  const ptr = game.export_save();
  return decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.export_save_len()));
};
const load = (text) => {
  const value = encoder.encode(text);
  const ptr = game.alloc_import_buf(value.length);
  new Uint8Array(game.memory.buffer, ptr, value.length).set(value);
  assert.equal(game.import_save_buf(value.length), 1);
};

game.init_game();
assert.equal(game.buy_decoration(120), 1);
assert.equal(ui().inv.find((slot) => slot.id === 120)?.count, 5);
assert.equal(game.upgrade_house(), 1);
assert.equal(game.set_house_style(1), 1);
assert.equal(ui().houseLevel, 1);
assert.equal(ui().houseStyle, 1);
const base = save();
const decorated = base.replace(/^HOUSE\|.*$/m, "HOUSE|2|1")
  .replace(/^DECOR.*$/m, "DECOR|0,12,8,0|2,6,8,3");
game.init_game();
load(decorated);
assert.equal(ui().houseLevel, 2);
assert.equal(ui().houseStyle, 1);
assert.match(save(), /^DECOR\|0,12,8,0\|2,6,8,3$/m, "decorações devem persistir no save");

const oldSave = base.split("\n").filter((line) => !line.startsWith("HOUSE|") && !line.startsWith("DECOR")).join("\n");
game.init_game();
load(oldSave);
assert.equal(ui().houseLevel, 0, "save antigo deve abrir com casa original");
assert.equal(ui().houseStyle, 0);
assert.match(save(), /^DECOR$/m);
console.log("Decoração: compras, reforma, persistência e save antigo OK");

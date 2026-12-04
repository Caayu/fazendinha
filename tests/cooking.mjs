import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
const encoder = new TextEncoder();
const decoder = new TextDecoder();

const ui = () => {
  const ptr = game.build_ui_json();
  return JSON.parse(decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.ui_json_len())));
};
const save = () => {
  const ptr = game.export_save();
  return decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.export_save_len()));
};
const load = (text) => {
  const data = encoder.encode(text);
  const ptr = game.alloc_import_buf(data.length);
  new Uint8Array(game.memory.buffer, ptr, data.length).set(data);
  assert.equal(game.import_save_buf(data.length), 1);
};

game.init_game();
assert.equal(ui().cookingRecipes.length, 6);
assert.equal(ui().cookingRecipes.filter((r) => r.learned).length, 0);
assert.equal(game.cook_recipe(0), 0, "receita desconhecida não pode ser preparada");
const original = save();

const withKitchen = original.split("\n").map((line) => {
  if (line.startsWith("FAZ1|")) {
    const fields = line.split("|");
    fields[13] = "2";
    return fields.join("|");
  }
  if (line.startsWith("COOK|")) return "COOK|1|0|0";
  if (line.startsWith("INV|")) {
    const slots = line.split("|");
    slots[slots.length - 2] = "50,2";
    slots[slots.length - 1] = "52,1";
    return slots.join("|");
  }
  return line;
}).join("\n");
game.init_game();
load(withKitchen);
assert.equal(ui().cookingRecipes[0].learned, true);
assert.equal(game.cook_recipe(0), 1);
let state = ui();
assert.equal(state.cookingRecipes[0].ingredients[0].have, 0);
assert.equal(state.cookingRecipes[0].ingredients[1].have, 0);
assert.equal(state.skills[2].xp, 20);
const dishSlot = state.inv.findIndex((slot) => slot.id === 71);
assert.ok(dishSlot >= 0, "o prato preparado deve ir para a mochila");
game.select_slot(dishSlot);
game.press_action();
state = ui();
assert.equal(state.buffKind, 1, "comer o omelete ativa Vigor");
assert.equal(state.buffMinutes, 180);
assert.match(save(), /^COOK\|1\|1\|180$/m);

const cookedSave = save();
game.init_game();
load(cookedSave);
assert.equal(ui().buffKind, 1, "bônus persiste ao recarregar");
assert.equal(ui().recipeUnlocks, 1, "receitas aprendidas persistem");

const byStove = cookedSave.split("\n").map((line) => {
  if (!line.startsWith("FAZ1|")) return line;
  const fields = line.split("|");
  fields[14] = String((12 * 16 + 8) * 10000 + (3 * 16 + 8));
  return fields.join("|");
}).join("\n");
game.init_game();
load(byStove);
game.press_interact();
assert.equal(ui().kitchenOpen, true, "o fogão da casa deve abrir o caderno");
game.close_modals();
assert.equal(ui().kitchenOpen, false);

const oldSave = original.split("\n").filter((line) => !line.startsWith("COOK|")).join("\n");
game.init_game();
load(oldSave.replace(/^DECOR.*$/m, "DECOR|2,12,4,3"));
assert.equal(ui().recipeUnlocks, 0, "save antigo inicia com caderno vazio");
assert.equal(ui().buffKind, 0);
assert.match(save(), /^DECOR\|2,(?!12,4,3)\d+,\d+,3$/m, "decoração antiga sob o fogão deve ser realocada");
console.log("Cozinha: receitas, ingredientes, XP, bônus e save antigo OK");

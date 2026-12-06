// Teste de ponta a ponta da culinária, rodando o `web/fazendinha.wasm` real no Node (sem
// navegador): livro de receitas, preparo no fogão, consumo de ingredientes, XP de Culinária,
// bônus de comida, persistência da linha `COOK` do save e saves anteriores à cozinha.
// Rode com `npm test` (todos os testes) ou `node tests/cooking.mjs`, depois de `npm run build`.
//
// O WASM não exporta funções para teleportar o jogador ou dar itens, então os cenários são
// montados editando o texto do save: exporta → altera linhas → importa.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
const encoder = new TextEncoder();
const decoder = new TextDecoder();

// Ponte JS↔WASM, a mesma de `web/app.js`: o Rust devolve um ponteiro para bytes UTF-8 na
// memória linear e outra exportação dá o tamanho. `ui()` lê o JSON de estado da interface,
// `save()` lê o texto do save e `load()` faz o caminho inverso (buffer alocado pelo Rust, cópia
// dos bytes e `import_save_buf`, que deve devolver 1 = aceito).
const ui = () => {
  const ptr = game.build_ui_json();
  return JSON.parse(decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.ui_json_len())));
};
// Texto do save atual (`export_save`).
const save = () => {
  const ptr = game.export_save();
  return decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.export_save_len()));
};
// Importa `text` como save e exige que o jogo o aceite.
const load = (text) => {
  const data = encoder.encode(text);
  const ptr = game.alloc_import_buf(data.length);
  new Uint8Array(game.memory.buffer, ptr, data.length).set(data);
  assert.equal(game.import_save_buf(data.length), 1);
};

// Jogo novo: 6 receitas no livro, nenhuma aprendida; cozinhar uma desconhecida falha.
game.init_game();
assert.equal(ui().cookingRecipes.length, 6);
assert.equal(ui().cookingRecipes.filter((r) => r.learned).length, 0);
assert.equal(game.cook_recipe(0), 0, "receita desconhecida não pode ser preparada");
// Save do jogo novo, base dos cenários abaixo.
const original = save();

// Cenário "na cozinha": jogador dentro da casa da fazenda (campo 13 da linha `FAZ1` = mapa 2;
// `cook_recipe` só funciona lá), receita 0 (omelete) aprendida (`COOK|receitas|bônus|minutos`
// com o bit 0 ligado) e os ingredientes dela nos dois últimos espaços da mochila: 2 ovos
// (item 50) e 1 leite (item 52).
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
// Cozinhar consome os ingredientes, dá 20 XP de Culinária (`skills[2]`) e põe o omelete
// (item 71) na mochila.
assert.equal(game.cook_recipe(0), 1);
let state = ui();
assert.equal(state.cookingRecipes[0].ingredients[0].have, 0);
assert.equal(state.cookingRecipes[0].ingredients[1].have, 0);
assert.equal(state.skills[2].xp, 20);
const dishSlot = state.inv.findIndex((slot) => slot.id === 71);
assert.ok(dishSlot >= 0, "o prato preparado deve ir para a mochila");
// Comer o prato (selecionar e usar) ativa o bônus Vigor (`buffKind` 1) por 180 minutos de
// jogo, gravado no save como `COOK|1|1|180`.
game.select_slot(dishSlot);
game.press_action();
state = ui();
assert.equal(state.buffKind, 1, "comer o omelete ativa Vigor");
assert.equal(state.buffMinutes, 180);
assert.match(save(), /^COOK\|1\|1\|180$/m);

// Bônus e receitas aprendidas sobrevivem a salvar e recarregar.
const cookedSave = save();
game.init_game();
load(cookedSave);
assert.equal(ui().buffKind, 1, "bônus persiste ao recarregar");
assert.equal(ui().recipeUnlocks, 1, "receitas aprendidas persistem");

// Fogão: jogador no centro do tile (12, 3) da casa (posição em pixels da simulação, compactada
// como x·10000 + y), logo acima do fogão, que ocupa os tiles (12, 4) e (13, 4). Interagir abre
// o livro de receitas (`kitchenOpen`) e `close_modals` o fecha.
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

// Save de antes da cozinha: sem linha `COOK` e com uma decoração (tipo 3) no tile (12, 4) da
// casa, onde hoje fica o fogão. Deve abrir com o caderno vazio e sem bônus, e a decoração deve
// ser realocada para outro tile (o import procura o primeiro assoalho livre).
// Como em `progression.mjs`: um save antigo de verdade não tem o último campo do cabeçalho (o
// número de linhas, da correção do AUD-01), que recusaria a linha a menos como arquivo cortado.
const oldLines = original.split("\n").filter((line) => !line.startsWith("COOK|"));
oldLines[0] = oldLines[0].split("|").slice(0, 15).join("|");
const oldSave = oldLines.join("\n");
game.init_game();
load(oldSave.replace(/^DECOR.*$/m, "DECOR|2,12,4,3"));
assert.equal(ui().recipeUnlocks, 0, "save antigo inicia com caderno vazio");
assert.equal(ui().buffKind, 0);
assert.match(save(), /^DECOR\|2,(?!12,4,3)\d+,\d+,3$/m, "decoração antiga sob o fogão deve ser realocada");
console.log("Cozinha: receitas, ingredientes, XP, bônus e save antigo OK");

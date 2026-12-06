// Teste de ponta a ponta do Ateliê de Decoração e da reforma da casa, rodando o
// `web/fazendinha.wasm` real no Node: compra de decoração, nível e estilo da casa, persistência
// das linhas `HOUSE` e `DECOR` do save e carregamento de um save antigo sem elas.
// Rode com `npm test` ou `node tests/decor.mjs`, depois de `npm run build`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
const decoder = new TextDecoder();
const encoder = new TextEncoder();
// Ponte JS↔WASM (como em `web/app.js`): `ui()` lê o JSON de estado, `save()` o texto do save e
// `load()` importa um save, exigindo 1 (aceito).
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
  const value = encoder.encode(text);
  const ptr = game.alloc_import_buf(value.length);
  new Uint8Array(game.memory.buffer, ptr, value.length).set(value);
  assert.equal(game.import_save_buf(value.length), 1);
};

// Jogo novo: comprar o caminho de pedra (item 120) entrega 5 peças; a reforma leva a casa ao
// nível 1 e o estilo 1 pode ser escolhido.
game.init_game();
assert.equal(game.buy_decoration(120), 1);
assert.equal(ui().inv.find((slot) => slot.id === 120)?.count, 5);
assert.equal(game.upgrade_house(), 1);
assert.equal(game.set_house_style(1), 1);
assert.equal(ui().houseLevel, 1);
assert.equal(ui().houseStyle, 1);
// Save editado: casa nível 2 e estilo 1 (`HOUSE|nível|estilo`) e duas decorações
// (`DECOR|mapa,x,y,tipo|...`): caminho (tipo 0) no tile (12, 8) da fazenda e tipo 3 no tile
// (6, 8) da casa. Depois de importar, o save exportado deve trazê-las iguais.
const base = save();
const decorated = base.replace(/^HOUSE\|.*$/m, "HOUSE|2|1")
  .replace(/^DECOR.*$/m, "DECOR|0,12,8,0|2,6,8,3");
game.init_game();
load(decorated);
assert.equal(ui().houseLevel, 2);
assert.equal(ui().houseStyle, 1);
assert.match(save(), /^DECOR\|0,12,8,0\|2,6,8,3$/m, "decorações devem persistir no save");

// Save antigo, sem `HOUSE` nem `DECOR`: casa original (nível 0, estilo 0) e linha `DECOR` vazia.
// Um save antigo de verdade também não tem o último campo do cabeçalho (o número de linhas, da
// correção do AUD-01); sem tirá-lo, as linhas que faltam fariam o leitor recusar o texto como
// arquivo cortado (`SaveError::Truncated`).
const oldLines = base.split("\n").filter((line) => !line.startsWith("HOUSE|") && !line.startsWith("DECOR"));
oldLines[0] = oldLines[0].split("|").slice(0, 15).join("|");
const oldSave = oldLines.join("\n");
game.init_game();
load(oldSave);
assert.equal(ui().houseLevel, 0, "save antigo deve abrir com casa original");
assert.equal(ui().houseStyle, 0);
assert.match(save(), /^DECOR$/m);
console.log("Decoração: compras, reforma, persistência e save antigo OK");

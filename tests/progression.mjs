// Teste de ponta a ponta da progressão, rodando o `web/fazendinha.wasm` real no Node: níveis
// de habilidade a partir do XP, pontos e pré-requisitos da árvore de habilidades, fabricação
// do irrigador e persistência das linhas `SKILLS` e `STRUCTS` do save, inclusive em saves
// antigos sem elas. Rode com `npm test` ou `node tests/progression.mjs`, depois de
// `npm run build`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
const decoder = new TextDecoder();
const encoder = new TextEncoder();

// Ponte JS↔WASM (como em `web/app.js`): `ui()` lê o JSON de estado, `save()` o texto do save e
// `load()` importa um save, exigindo 1 (aceito).
function ui() {
  const ptr = game.build_ui_json();
  return JSON.parse(decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.ui_json_len())));
}
// Texto do save atual (`export_save`), lido da memória linear do WASM.
function save() {
  const ptr = game.export_save();
  return decoder.decode(new Uint8Array(game.memory.buffer, ptr, game.export_save_len()));
}
// Importa `text` como save pelo buffer de importação e exige que o jogo o aceite.
function load(text) {
  const data = encoder.encode(text);
  const ptr = game.alloc_import_buf(data.length);
  new Uint8Array(game.memory.buffer, ptr, data.length).set(data);
  assert.equal(game.import_save_buf(data.length), 1);
}

// Jogo novo: as quatro habilidades (Cultivo, Pesca, Culinária, Mineração) no nível 1 e nenhum
// ponto para gastar.
game.init_game();
assert.deepEqual(ui().skills.map((skill) => skill.level), [1, 1, 1, 1]);
assert.equal(game.unlock_skill(0), 0, "não permite gastar ponto sem XP");

// Save editado: `SKILLS|cultivo|pesca|culinária|pontos|nós` com 150 XP de Cultivo (nível 3) e
// 2 pontos (sem o 6º campo, a Mineração fica em 0), e nos dois primeiros espaços vazios da
// mochila (`0,...`) 8 pedras (item 61) e 3 minérios (item 62), o custo do irrigador.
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

// Árvore: o nó 1 (Irrigação Simples) exige o nó 0 (Guardião da Horta); cada nó custa 1 ponto
// e só é comprado uma vez. Com o nó 1, a receita 1 fabrica o irrigador (item 111) consumindo
// os materiais, então uma segunda fabricação falha.
assert.equal(ui().skills[0].level, 3);
assert.equal(game.unlock_skill(1), 0, "irrigação exige espantalho");
assert.equal(game.unlock_skill(0), 1);
assert.equal(game.unlock_skill(0), 0, "não gasta ponto duas vezes");
assert.equal(game.unlock_skill(1), 1);
assert.equal(ui().skillPoints, 0);
assert.equal(game.craft_item(1), 1);
assert.ok(ui().inv.some((slot) => slot.id === 111));
assert.equal(game.craft_item(1), 0, "materiais consumidos após fabricar");

// XP, nó desbloqueado e irrigador na mochila sobrevivem a salvar e recarregar.
const progressed = save();
game.init_game();
load(progressed);
assert.equal(ui().skills[0].xp, 150);
assert.equal(ui().skillNodes[1].unlocked, true);
assert.ok(ui().inv.some((slot) => slot.id === 111));

// Estrutura instalada (`STRUCTS|x,y,tipo`: irrigador, tipo 1, no tile (10, 10) da fazenda)
// persiste no save.
const withStructure = progressed.replace(/^STRUCTS.*$/m, "STRUCTS|10,10,1");
load(withStructure);
assert.match(save(), /^STRUCTS\|10,10,1$/m, "irrigador instalado deve persistir no save");

// Save antigo, sem `SKILLS` nem `STRUCTS`: progressão inicial e linha `STRUCTS` vazia.
game.init_game();
// Um save antigo de verdade também não tem o último campo do cabeçalho (o número de linhas,
// acrescentado na correção do AUD-01); sem tirá-lo, o leitor veria linhas a menos do que o
// declarado e recusaria o texto como arquivo cortado (`SaveError::Truncated`), o que é certo.
const oldLines = original.split("\n").filter((line) => !line.startsWith("SKILLS|") && !line.startsWith("STRUCTS|"));
oldLines[0] = oldLines[0].split("|").slice(0, 15).join("|");
load(oldLines.join("\n"));
assert.equal(ui().skills[0].xp, 0, "save antigo deve carregar com progressão inicial");
assert.equal(ui().skills[3].xp, 0, "save antigo deve iniciar Mineração no nível 1");
assert.match(save(), /^STRUCTS$/m, "save antigo não deve manter irrigador do carregamento anterior");
console.log("Progressão WASM: XP, requisitos, criação e save antigo/novo OK");

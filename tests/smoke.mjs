// Teste de fumaça do frontend 2D, rodando o `web/fazendinha.wasm` real no Node: troca de
// espaços da mochila, o ciclo completo da pesca (arremesso, mordida, fisgada e o minijogo
// jogado por um "robô") e as colisões do jogador com animais e moradores.
// Rode com `npm test` ou `node tests/smoke.mjs`, depois de `npm run build`.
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
  const bytes = encoder.encode(text);
  const ptr = game.alloc_import_buf(bytes.length);
  new Uint8Array(game.memory.buffer, ptr, bytes.length).set(bytes);
  assert.equal(game.import_save_buf(bytes.length), 1);
}

// Jogo novo: a vara de pesca (item 8) está no 8º espaço (índice 7); trocá-la com o 13º e
// destrocar funciona. Usá-la longe da água não arremessa nem gasta energia.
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

// Põe o jogador no centro do tile (8, 22), na margem norte do lago da fazenda (a água ocupa as
// linhas 23 a 27 de tiles, logo abaixo). O campo 14 é montado como texto: x seguido de y com 4
// dígitos, o mesmo que x·10000 + y.
const lines = save().split("\n");
const header = lines[0].split("|");
header[14] = String(8 * 16 + 8) + String(22 * 16 + 8).padStart(4, "0");
lines[0] = header.join("|");
load(lines.join("\n"));
// Na beira do lago, a vara arremessa (`fishing_mode` 1 = esperando a mordida) e gasta 4 de
// energia.
game.select_slot(7);
const energyBefore = ui().energy;
game.press_action();
assert.equal(game.fishing_mode(), 1, "a vara deve arremessar no lago");
assert.equal(ui().energy, energyBefore - 4);

// Espera a mordida (modo 2) por até 60 passos de 0,05 s; apertar a ação fisga e abre o
// minijogo (modo 3).
for (let i = 0; i < 60 && game.fishing_mode() === 1; i++) game.tick_game(0.05);
assert.equal(game.fishing_mode(), 2, "o peixe deve morder a isca");
game.press_action();
assert.equal(game.fishing_mode(), 3, "a fisgada deve iniciar o minijogo");

// Segurar (`set_reel_hold(1)`) por 10 passos de 0,05 s deve subir a barra verde.
const firstBar = game.fishing_bar_pos();
game.set_reel_hold(1);
for (let i = 0; i < 10; i++) game.tick_game(0.05);
assert.ok(game.fishing_bar_pos() > firstBar, "segurar deve levantar a barra");

// "Robô" do minijogo: segura enquanto o peixe está acima do centro da barra e solta quando está
// abaixo, até o minijogo acabar (no máximo 1600 passos). A captura entra no diário
// (`fishCaught`), dá XP de Pesca (`skills[1]`), põe um peixe (itens 90 a 97) na mochila, e o
// diário sobrevive a salvar e recarregar.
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

// Jogo novo com o jogador no mapa `map`, na posição (`x`, `y`) em pixels da simulação; e a
// posição atual lida do campo 14 da linha `FAZ1` (x·10000 + y).
function placePlayer(map, x, y) {
  game.init_game();
  const lines = save().split("\n");
  const header = lines[0].split("|");
  header[13] = String(map);
  header[14] = String(x * 10000 + y);
  lines[0] = header.join("|");
  load(lines.join("\n"));
}

// Posição X do jogador em pixels, desempacotada do campo 14 do cabeçalho (`px · 10000 + py`).
function playerX() {
  return Math.floor(Number(save().split("\n")[0].split("|")[14]) / 10000);
}

// Posição Y do jogador em pixels (resto da divisão do mesmo campo 14 por 10000).
function playerY() {
  return Number(save().split("\n")[0].split("|")[14]) % 10000;
}

// Saves importados põem a primeira vaca em (29 tiles, 8,5 tiles), mais o centro do sprite.
// Andando para leste a partir de (450, 144), o jogador para antes dela.
placePlayer(0, 450, 144);
game.set_input(8);
for (let i = 0; i < 10; i++) game.tick_game(0.05);
game.set_input(0);
assert.ok(playerX() <= 459, "o jogador não deve atravessar a vaca");

// Na diagonal, a partir de (458, 130), o jogador avança em x até a borda da vaca, mas o canto
// dela bloqueia o movimento em y.
placePlayer(0, 458, 130);
game.set_input(10); // baixo + direita (2 + 8): aproxima-se da vaca na diagonal
game.tick_game(0.05);
game.set_input(0);
assert.ok(playerX() > 458, "o jogador deve alcançar a borda da vaca");
assert.equal(playerY(), 130, "o jogador não deve atravessar o canto da vaca");

// Na Vila (mapa 1), andando para leste a partir de (324, 259), o jogador para numa moradora
// sem atravessá-la.
placePlayer(1, 324, 259);
game.set_input(8);
for (let i = 0; i < 10; i++) game.tick_game(0.05);
game.set_input(0);
assert.ok(playerX() <= 333, "o jogador não deve atravessar a moradora");
console.log("Smoke WASM: pesca, inventário e colisões com animais e moradores OK");

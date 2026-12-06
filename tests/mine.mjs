// Teste de ponta a ponta da mina, rodando o `web/fazendinha.wasm` real no Node: caminho da Vila
// até a montanha e a caverna, geração dos 100 andares, picareta, escada, nós de Mineração,
// baús de marco e elevador, conferindo a persistência no save. Os cenários são montados
// editando o texto do save. Rode com `npm test` ou `node tests/mine.mjs`, depois de
// `npm run build`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(bytes);
const game = instance.exports;
const encoder = new TextEncoder();
const decoder = new TextDecoder();
// Grade de um andar, em tiles (`MINE_W`×`MINE_H` do Rust); índice de um tile = y·W + x.
const W = 36, H = 26;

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
/**
 * Lê a grade do andar atual da linha `MINE|andar|mais fundo|quebradas|semente|baús|grade` do
 * save. A grade tem 3 dígitos hexadecimais por tile, linha a linha: os 2 primeiros são o id
 * do tile e o 3º é o dano acumulado (ignorado aqui).
 * @returns {number[]} os W·H ids de tile.
 */
function mineTiles() {
  const line = save().split("\n").find((part) => part.startsWith("MINE|"));
  const raw = line.split("|")[6];
  return Array.from({ length: W * H }, (_, i) => Number.parseInt(raw.slice(i * 3, i * 3 + 2), 16));
}
/**
 * Jogo novo com o jogador no andar `floor` da mina (mapa 9), no centro do tile (`x`, `y`);
 * o padrão (3, 4) fica logo abaixo do elevador, em (3, 3). A linha `MINE` vai com semente fixa
 * 12345 e sem grade: como a grade vazia não tem o tamanho esperado, o import gera o andar pela
 * semente, o que deixa o teste determinístico.
 */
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
// Tiles que o teste trata como bloqueio: parede (42), rocha (43), minério (44), gema (45),
// cristal (46) e baú (49). Elevador, escadas, chão e cogumelo são pisáveis.
function canWalk(tile) { return ![42, 43, 44, 45, 46, 49].includes(tile); }
/**
 * Busca em largura (BFS): existe caminho em 4 direções de `start` até `target` (índices
 * y·W + x) passando só por tiles pisáveis? Vizinhos à esquerda/direita são `±1` no índice,
 * sem checar a virada de linha.
 */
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

// Da Vila à montanha: jogador no tile (41, 16) da Vila (mapa 1), onde o elevador recusa
// (`mine_travel` só funciona na mina ou na montanha). Andando para leste (máscara 8) por até
// 30 passos de 0,05 s, ele deve chegar à montanha (mapa 10), e um save feito lá deve
// recarregar na montanha.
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
// Posição do jogador em pixels da simulação, lida do campo 14 da linha `FAZ1` (x·10000 + y).
function playerPosition() {
  const packed = Number(save().split("\n")[0].split("|")[14]);
  return [Math.floor(packed / 10000), packed % 10000];
}
// Trilha da montanha: leste até o centro do tile 20, para cima (máscara 1) até o centro da
// linha 12 e de novo para leste até entrar na caverna, que leva ao andar 1 da mina (mapa 9).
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

// Os 100 andares, gerados com a mesma semente: todos têm o elevador (47) em (3, 3) e caminho de
// (3, 4) até a escada em (32, 22); a escada começa selada (50) em todos menos o último; os
// andares múltiplos de 10 têm um baú (49) em (18, 13).
for (let floor = 1; floor <= 100; floor++) {
  setFloor(floor);
  const tiles = mineTiles();
  assert.equal(tiles.length, W * H);
  assert.equal(tiles[3 * W + 3], 47, `elevador ausente no andar ${floor}`);
  if (floor < 100) assert.equal(tiles[22 * W + 32], 50, `escada selada ausente no andar ${floor}`);
  assert.ok(reachable(tiles, 4 * W + 3, 22 * W + 32), `caminho para a escada bloqueado no andar ${floor}`);
  if (floor % 10 === 0) assert.equal(tiles[13 * W + 18], 49, `baú ausente no andar ${floor}`);
}

// Picareta (espaço 3 da mochila no jogo novo): escolhe uma rocha comum (43) com tile pisável
// logo acima, põe o jogador nesse tile e o vira para baixo (um tick curto com a máscara 2).
// Um golpe quebra a rocha (vira chão, 41), dá XP de Mineração (`skills[3]`) e custa 2 de
// energia; a rocha continua quebrada depois de salvar e recarregar.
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

// Escada: quebra 7 rochas do andar 1 (a meta sem o nó Eco da Montanha), uma por vez, sempre
// do tile de cima. A escada selada vira aberta (48); pisar nela (jogador posto em (32, 22) e
// um tick curto para baixo) desce ao andar 2.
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
  // Carregar troca o jogo inteiro (`Game::from_save`) e o espaço selecionado não é salvo:
  // ele volta ao 0 a cada `load`. Por isso a picareta é escolhida de novo aqui.
  game.select_slot(3);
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

// Nós de Mineração: 150 XP de Mineração (nível 3; o 6º campo de `SKILLS`) e 2 pontos
// desbloqueiam Olho de Garimpeiro (nó 8) e Eco da Montanha (nó 9); este reduz a meta de
// rochas da escada de 7 para 4.
const skillLines = save().split("\n");
skillLines[skillLines.findIndex((line) => line.startsWith("SKILLS|"))] = "SKILLS|0|0|0|2|0|150";
load(skillLines.join("\n"));
assert.equal(game.unlock_skill(8), 1);
assert.equal(game.unlock_skill(9), 1);
assert.equal(ui().mineNeeded, 4, "Eco da Montanha deve reduzir a meta de rochas");

// Baú de marco: jogador no tile (18, 14) do andar 10, virado para cima (máscara 1), interage
// com o baú em (18, 13): o tile vira chão, o ouro aumenta, uma gema (item 114) entra na
// mochila e o baú continua aberto depois de recarregar.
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

// Elevador, com o andar 10 como o mais fundo alcançado: o 15 ainda não foi descoberto e é
// recusado, o 10 é aceito e 0 sai da mina para a montanha (mapa 10).
assert.equal(game.mine_travel(15), 0, "elevador não pode saltar para andar não descoberto");
assert.equal(game.mine_travel(10), 1, "andar descoberto deve estar no elevador");
assert.equal(game.mine_travel(0), 1, "elevador deve sair da mina");
assert.equal(ui().mapIdx, 10);

console.log("Mina WASM: vila, montanha, caverna, 100 andares, mineração, baús, elevador e save OK");

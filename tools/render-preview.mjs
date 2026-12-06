// Gera capturas PNG do frontend 2D sem navegador: carrega `web/fazendinha.wasm` no Node,
// posiciona o jogador em cenas fixas (fazenda, pasto, lago, vila, montanha, celeiro, casa,
// mina), pede um quadro ao renderizador por software do Rust e grava cada um como PNG em
// `target/previews/<cena>.png`. Útil para conferir mudanças de arte/mapa lado a lado.
//
// Uso: `node tools/render-preview.mjs` (depois de `npm run build`, que copia o .wasm para web/).
//
// Usa a mesma ponte JS↔WASM de `web/app.js` (ponteiro + tamanho na memória linear) e escreve o
// PNG à mão — CRC-32 + zlib do Node — para não depender de nenhuma biblioteca.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { deflateSync } from "node:zlib";

// `import.meta.url` + URL relativa: o caminho funciona de qualquer pasta de onde o script for
// chamado. Instanciação sem importações, como no navegador.
const wasmBytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(wasmBytes);
const game = instance.exports;
const decoder = new TextDecoder();
const encoder = new TextEncoder();
// Tamanho do framebuffer em pixels (`SCREEN_W`×`SCREEN_H` do Rust, hoje 480×270).
const width = game.screen_w();
const height = game.screen_h();

// Tabela do CRC-32 (o mesmo do zip/PNG), polinômio refletido 0xEDB88320. Para cada byte
// possível (0–255) pré-calcula o efeito de 8 passos de "divisão" bit a bit; depois o CRC de
// uma sequência sai com uma consulta à tabela por byte em vez de 8 passos.
const table = Array.from({ length: 256 }, (_, i) => {
  let crc = i;
  for (let j = 0; j < 8; j++) crc = crc & 1 ? 0xedb88320 ^ (crc >>> 1) : crc >>> 1;
  return crc >>> 0;
});
/**
 * Monta um chunk PNG: `[tamanho dos dados, 4 bytes big-endian][tipo, 4 ASCII][dados]
 * [CRC-32 de tipo + dados, 4 bytes big-endian]`.
 *
 * CRC no algoritmo de tabela: começa em 0xFFFFFFFF, para cada byte faz
 * `crc = tabela[(crc ^ byte) & 255] ^ (crc >>> 8)` e no fim inverte todos os bits
 * (`^ 0xFFFFFFFF`). `>>> 0` mantém o número como inteiro sem sinal de 32 bits.
 *
 * @param {string} type tipo de 4 letras ("IHDR", "IDAT", "IEND").
 * @param {Buffer} data conteúdo do chunk.
 * @returns {Buffer} o chunk completo.
 */
function chunk(type, data) {
  const name = Buffer.from(type);
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  let crc = 0xffffffff;
  for (const byte of name) crc = table[(crc ^ byte) & 255] ^ (crc >>> 8);
  for (const byte of data) crc = table[(crc ^ byte) & 255] ^ (crc >>> 8);
  const check = Buffer.alloc(4);
  check.writeUInt32BE((crc ^ 0xffffffff) >>> 0);
  return Buffer.concat([length, name, data, check]);
}
/**
 * Codifica `width`×`height` pixels RGBA (8 bits por canal) como um arquivo PNG.
 *
 * ```text
 * assinatura  89 50 4E 47 0D 0A 1A 0A   ("\x89PNG\r\n\x1a\n": o byte alto, o CRLF e o ^Z
 *                                        detectam transferências que corrompem binários)
 * IHDR  largura(4) altura(4) profundidade=8 tipo de cor=6 (RGBA) compressão=0 filtro=0
 *       entrelaçamento=0                (os três últimos já são zero no Buffer.alloc)
 * IDAT  zlib( para cada linha: [filtro 0 = "None"] + largura·4 bytes RGBA )
 * IEND  vazio
 * ```
 *
 * Usar sempre o filtro 0 deixa o arquivo maior que o de um codificador que escolhe o melhor
 * filtro por linha, mas é o mais simples e continua sem perdas. `deflateSync` já produz o
 * formato zlib (cabeçalho + Adler-32) que o PNG exige.
 *
 * @param {Buffer} pixels `width·height·4` bytes em ordem R, G, B, A, linha a linha.
 * @returns {Buffer} o arquivo PNG.
 */
function png(pixels) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = 6;
  // Bytes por linha de pixels; cada linha no IDAT ganha 1 byte extra na frente (o filtro).
  const rowSize = width * 4;
  const rows = Buffer.alloc((rowSize + 1) * height);
  for (let y = 0; y < height; y++) pixels.copy(rows, y * (rowSize + 1) + 1, y * rowSize, (y + 1) * rowSize);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(rows)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
/**
 * Recomeça o jogo e teleporta o jogador para (`x`, `y`) no mapa `map`, editando o save.
 *
 * Não há exportação "teleportar" no WASM, então o script faz o caminho de ida e volta do save:
 * `export_save` → texto → altera a 1ª linha (`FAZ1|...`) → `import_save_buf`. Na linha
 * `FAZ1`, separada por `|`, o campo 13 é o mapa (`MapId`: 0 fazenda, 1 vila, 2 casa,
 * 7 celeiro, 9 mina, 10 montanha...) e o 14 é a posição compactada `x·10000 + y`, em pixels da
 * simulação (ver `Game::export_save` em `src/save.rs`).
 *
 * @param {number} map id do mapa.
 * @param {number} x posição horizontal em pixels da simulação (16 por tile).
 * @param {number} y posição vertical em pixels da simulação (cresce para o sul).
 * @throws {Error} se o Rust recusar o save alterado.
 */
function place(map, x, y) {
  game.init_game();
  const savePtr = game.export_save();
  const lines = decoder.decode(new Uint8Array(game.memory.buffer, savePtr, game.export_save_len())).split("\n");
  const header = lines[0].split("|");
  header[13] = String(map);
  header[14] = String(x * 10000 + y);
  lines[0] = header.join("|");
  // Caminho JS → Rust: buffer do tamanho exato alocado pelo Rust, cópia dos bytes UTF-8 e
  // importação (1 = aceito).
  const bytes = encoder.encode(lines.join("\n"));
  const ptr = game.alloc_import_buf(bytes.length);
  new Uint8Array(game.memory.buffer, ptr, bytes.length).set(bytes);
  if (game.import_save_buf(bytes.length) !== 1) throw new Error("save import failed");
}

// Pasta de saída (criada se faltar), dentro de `target/` para não poluir o repositório.
const output = new URL("../target/previews/", import.meta.url);
mkdirSync(output, { recursive: true });
// Cenas: [nome do arquivo, mapa, x, y]. Posições em pixels da simulação; `t * 16 + 8` é o
// centro do tile `t`.
for (const [name, map, x, y] of [
  ["farm", 0, 184, 131],
  ["pasture", 0, 510, 182],
  ["pond", 0, 120, 350],
  ["town", 1, 382, 296],
  ["town-east", 1, 44 * 16 + 8, 16 * 16 + 8],
  ["mountain", 10, 26 * 16 + 8, 12 * 16 + 8],
  ["barn", 7, 128, 128],
  ["house", 2, 128, 112],
  ["mine", 9, 18 * 16 + 8, 13 * 16 + 8],
]) {
  place(map, x, y);
  // Um quadro sem `tick_game`: o mundo exatamente como o save o deixa. Cada pixel é um `u32`
  // que, em little-endian, já está na memória como bytes R, G, B, A — o layout do PNG RGBA.
  // `Buffer.from(Uint8Array)` copia os bytes para fora da memória do WASM.
  const ptr = game.render_frame();
  const pixels = Buffer.from(new Uint8Array(game.memory.buffer, ptr, width * height * 4));
  writeFileSync(new URL(`${name}.png`, output), png(pixels));
  console.log(name);
}

import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { deflateSync } from "node:zlib";

const wasmBytes = readFileSync(new URL("../web/fazendinha.wasm", import.meta.url));
const { instance } = await WebAssembly.instantiate(wasmBytes);
const game = instance.exports;
const decoder = new TextDecoder();
const encoder = new TextEncoder();
const width = game.screen_w();
const height = game.screen_h();

const table = Array.from({ length: 256 }, (_, i) => {
  let crc = i;
  for (let j = 0; j < 8; j++) crc = crc & 1 ? 0xedb88320 ^ (crc >>> 1) : crc >>> 1;
  return crc >>> 0;
});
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
function png(pixels) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = 6;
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
function place(map, x, y) {
  game.init_game();
  const savePtr = game.export_save();
  const lines = decoder.decode(new Uint8Array(game.memory.buffer, savePtr, game.export_save_len())).split("\n");
  const header = lines[0].split("|");
  header[13] = String(map);
  header[14] = String(x * 10000 + y);
  lines[0] = header.join("|");
  const bytes = encoder.encode(lines.join("\n"));
  const ptr = game.alloc_import_buf(bytes.length);
  new Uint8Array(game.memory.buffer, ptr, bytes.length).set(bytes);
  if (game.import_save_buf(bytes.length) !== 1) throw new Error("save import failed");
}

const output = new URL("../target/previews/", import.meta.url);
mkdirSync(output, { recursive: true });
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
  const ptr = game.render_frame();
  const pixels = Buffer.from(new Uint8Array(game.memory.buffer, ptr, width * height * 4));
  writeFileSync(new URL(`${name}.png`, output), png(pixels));
  console.log(name);
}

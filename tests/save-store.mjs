// Teste unitário de `web/save-store.js` (os perfis de save do navegador), sem WASM: um
// armazenamento falso em memória (`MemoryStorage`) faz o papel do `localStorage`. Cobre a
// migração do save antigo de chave única, a troca entre perfis, o limite de três espaços, a
// exclusão e o reaproveitamento de espaços. Rode com `npm test` ou `node tests/save-store.mjs`.
import assert from "node:assert/strict";
import saves from "../web/save-store.js";

// Só os três métodos de `Storage` que o save-store usa, sobre um Map.
class MemoryStorage {
  data = new Map();
  getItem(key) { return this.data.has(key) ? this.data.get(key) : null; }
  setItem(key, value) { this.data.set(key, String(value)); }
  removeItem(key) { this.data.delete(key); }
}

// Migração: um save na chave antiga vira o primeiro perfil. Um perfil novo começa vazio, e
// trocar de perfil preserva o save de cada um.
const storage = new MemoryStorage();
storage.setItem(saves.LEGACY_KEY, "FAZ1|save-antigo");
let store = saves.createStore(storage);
store.init();
assert.equal(store.load(), "FAZ1|save-antigo", "save antigo deve migrar para o primeiro perfil");
const originalId = store.active().id;
store.create("Fazenda da Ana");
assert.equal(store.load(), null, "perfil novo deve começar vazio");
store.save("FAZ1|ana");
const anaId = store.active().id;
store.select(originalId);
assert.equal(store.load(), "FAZ1|save-antigo", "trocar de perfil deve preservar save anterior");
store.save("FAZ1|primeiro");
// "Recarregar a página": um store novo sobre o mesmo armazenamento lembra o perfil ativo.
// Nome repetido e save que não começa com `FAZ1|` são recusados.
store = saves.createStore(storage);
store.init();
assert.equal(store.load(), "FAZ1|primeiro", "perfil ativo deve sobreviver ao reload");
store.select(anaId);
assert.equal(store.load(), "FAZ1|ana", "cada perfil deve ter progresso independente");
assert.equal(store.list().length, 2);
assert.throws(() => store.create("Fazenda da Ana"), /já está em uso/);
assert.throws(() => store.save("lixo"), /inválido/);

// Armazenamento vazio: nenhum perfil ativo (o menu não cria save sozinho), salvar sem escolher
// um espaço falha e só cabem três perfis.
const freshStorage = new MemoryStorage();
const fresh = saves.createStore(freshStorage);
fresh.init();
assert.equal(fresh.active(), null, "menu novo deve iniciar sem save automático");
assert.equal(fresh.list().length, 0);
assert.equal(fresh.load(), null);
assert.throws(() => fresh.save("FAZ1|sem-espaco"), /Escolha um espaço/);
fresh.create("Primeira");
fresh.create("Segunda");
fresh.create("Terceira");
assert.equal(fresh.list().length, 3);
assert.throws(() => fresh.create("Quarta"), /três espaços/);

// Apagar o perfil do espaço 1 remove o save dele e não move os outros (o terceiro continua no
// espaço 2); o espaço livre aceita um jogo novo, que começa vazio. Com os três ocupados, criar
// falha; apagar todos deixa o store sem perfil ativo.
const erasedId = fresh.list()[1].id;
fresh.select(erasedId);
fresh.save("FAZ1|segundo");
fresh.remove(erasedId);
assert.equal(freshStorage.getItem(saves.SAVE_PREFIX + erasedId), null);
assert.equal(fresh.list().length, 2);
assert.equal(fresh.list()[1].slot, 2, "apagar não deve mover os outros espaços");
assert.notEqual(fresh.active()?.id, erasedId);
assert.throws(() => fresh.select(erasedId), /não encontrada/);
const replacement = fresh.create("Nova Segunda", 1);
assert.equal(replacement.slot, 1, "espaço apagado deve poder ser reutilizado");
assert.equal(fresh.load(), null, "novo jogo não deve carregar o save apagado");
assert.throws(() => fresh.create("Outra", 2), /três espaços/);
fresh.remove(replacement.id);
fresh.remove(fresh.list()[0].id);
fresh.remove(fresh.list()[0].id);
assert.equal(fresh.active(), null);
assert.equal(fresh.list().length, 0);

console.log("Saves locais: migração, três espaços, exclusão e reutilização OK");

import assert from "node:assert/strict";
import saves from "../web/save-store.js";

class MemoryStorage {
  data = new Map();
  getItem(key) { return this.data.has(key) ? this.data.get(key) : null; }
  setItem(key, value) { this.data.set(key, String(value)); }
  removeItem(key) { this.data.delete(key); }
}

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
store = saves.createStore(storage);
store.init();
assert.equal(store.load(), "FAZ1|primeiro", "perfil ativo deve sobreviver ao reload");
store.select(anaId);
assert.equal(store.load(), "FAZ1|ana", "cada perfil deve ter progresso independente");
assert.equal(store.list().length, 2);
assert.throws(() => store.create("Fazenda da Ana"), /já está em uso/);
assert.throws(() => store.save("lixo"), /inválido/);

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

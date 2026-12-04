import assert from "node:assert/strict";
import saves from "../web/save-store.js";

class MemoryStorage {
  data = new Map();
  getItem(key) { return this.data.has(key) ? this.data.get(key) : null; }
  setItem(key, value) { this.data.set(key, String(value)); }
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

const fresh = saves.createStore(new MemoryStorage());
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

console.log("Saves locais: migração, três espaços, perfis independentes e reload OK");

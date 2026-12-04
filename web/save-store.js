// Local profiles share this browser only. No account or server is required.
(function (root, factory) {
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  root.FazendinhaSaves = api;
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  const INDEX_KEY = "fazendinha_profiles_v2";
  const SAVE_PREFIX = "fazendinha_profile_save_v2_";
  const LEGACY_KEY = "fazendinha_vale_verde_save_v1";
  const SLOT_LIMIT = 3;

  function createStore(storage) {
    let index = null;
    const persist = () => storage.setItem(INDEX_KEY, JSON.stringify(index));
    const makeId = () => `${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 10)}`;
    const cleanName = (name) => String(name || "").trim().slice(0, 24);

    function init() {
      let parsed;
      try { parsed = JSON.parse(storage.getItem(INDEX_KEY)); } catch (_) { parsed = null; }
      if (parsed && Array.isArray(parsed.profiles)) {
        const profiles = parsed.profiles.filter((p) => p && typeof p.id === "string" && typeof p.name === "string")
          .map((p) => ({ id: p.id, name: cleanName(p.name) || "Fazenda", updatedAt: Number(p.updatedAt) || 0 }));
        index = { active: profiles.some((p) => p.id === parsed.active) ? parsed.active : profiles[0]?.id || null, profiles };
        return;
      }
      index = { active: null, profiles: [] };
      const oldSave = storage.getItem(LEGACY_KEY);
      if (oldSave && oldSave.startsWith("FAZ1|")) {
        const profile = { id: makeId(), name: "Minha Fazenda", updatedAt: Date.now() };
        index.profiles.push(profile);
        index.active = profile.id;
        storage.setItem(SAVE_PREFIX + profile.id, oldSave);
      }
      persist();
    }

    function ensure() { if (!index) init(); }
    function active() {
      ensure();
      const profile = index.profiles.find((p) => p.id === index.active);
      return profile ? { ...profile } : null;
    }
    function list() {
      ensure();
      return index.profiles.map((p) => ({ ...p, hasSave: storage.getItem(SAVE_PREFIX + p.id) !== null }));
    }
    function load() {
      ensure();
      return index.active ? storage.getItem(SAVE_PREFIX + index.active) : null;
    }
    function save(text) {
      ensure();
      if (typeof text !== "string" || !text.startsWith("FAZ1|")) throw new Error("Save inválido");
      if (!index.active) throw new Error("Escolha um espaço de save antes de jogar.");
      storage.setItem(SAVE_PREFIX + index.active, text);
      const profile = index.profiles.find((p) => p.id === index.active);
      profile.updatedAt = Date.now();
      persist();
    }
    function create(name) {
      ensure();
      const value = cleanName(name);
      if (!value) throw new Error("Digite um nome para a fazenda.");
      if (index.profiles.length >= SLOT_LIMIT) throw new Error("Os três espaços de save estão ocupados.");
      if (index.profiles.some((p) => p.name.toLocaleLowerCase() === value.toLocaleLowerCase())) {
        throw new Error("Esse nome já está em uso neste navegador.");
      }
      const profile = { id: makeId(), name: value, updatedAt: 0 };
      index.profiles.push(profile);
      index.active = profile.id;
      persist();
      return { ...profile };
    }
    function select(id) {
      ensure();
      if (!index.profiles.some((p) => p.id === id)) throw new Error("Fazenda não encontrada.");
      index.active = id;
      persist();
    }
    return { init, active, list, load, save, create, select };
  }

  return { createStore, INDEX_KEY, SAVE_PREFIX, LEGACY_KEY, SLOT_LIMIT };
});

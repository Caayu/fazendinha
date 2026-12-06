// Perfis de save locais do frontend 2D (`web/app.js`): até três fazendas por navegador.
//
// Os perfis existem só neste navegador (no `localStorage`); não há conta nem servidor. O texto
// do save em si (formato em linhas `FAZ1|...`, ver `src/save.rs`) é produzido e lido pelo
// núcleo Rust; este módulo apenas o guarda por perfil, sem interpretá-lo — a única checagem é
// o prefixo `FAZ1|`.
//
// Layout no armazenamento (chaves → valores, tudo texto):
//
//   fazendinha_profiles_v2              → índice JSON:
//       { active: id | null, profiles: [{ id, name, updatedAt, slot }] }
//   fazendinha_profile_save_v2_<id>     → o texto do save daquele perfil
//   fazendinha_vale_verde_save_v1       → save único da versão antiga (só lido, para migrar)
//
// Um perfil pode existir sem save (acabou de ser criado): `list()` informa isso em `hasSave`.
// O índice e os saves ficam em chaves separadas para que listar perfis não exija ler (nem
// analisar) cada save inteiro.
//
// O armazenamento é injetado (`createStore(storage)`): no navegador é `window.localStorage`;
// nos testes (`tests/save-store.mjs`) é um objeto em memória com `getItem/setItem/removeItem`.
// Mesmo padrão UMD de `map-art.js`: vira `globalThis.FazendinhaSaves` no navegador e
// `module.exports` no Node.
(function (root, factory) {
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  root.FazendinhaSaves = api;
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  // Chave do índice de perfis. O sufixo de versão permite mudar o formato no futuro sem ler
  // dados antigos como se fossem novos.
  const INDEX_KEY = "fazendinha_profiles_v2";
  // Prefixo das chaves de save; a chave completa é `SAVE_PREFIX + id do perfil`.
  const SAVE_PREFIX = "fazendinha_profile_save_v2_";
  // Chave da versão 1 (um único save, sem perfis), migrada uma vez para o primeiro perfil.
  const LEGACY_KEY = "fazendinha_vale_verde_save_v1";
  // Número de espaços de save oferecidos no menu (0, 1 e 2).
  const SLOT_LIMIT = 3;

  /**
   * Cria um repositório de perfis sobre um armazenamento chave→texto.
   *
   * O índice é carregado preguiçosamente (`ensure` → `init` na primeira operação) e mantido
   * em memória; toda mudança o regrava inteiro (`persist`). Operações que falham lançam
   * `Error` com mensagem pronta para mostrar ao jogador; o `localStorage` também pode lançar
   * (cota cheia, armazenamento bloqueado), e isso sobe para quem chamou.
   *
   * @param {{getItem(k: string): string|null, setItem(k: string, v: string): void,
   *   removeItem(k: string): void}} storage normalmente `window.localStorage`.
   * @returns {{init: Function, active: Function, list: Function, load: Function,
   *   save: Function, create: Function, select: Function, remove: Function}}
   */
  function createStore(storage) {
    // Índice em memória `{ active, profiles }`; `null` até a primeira operação.
    let index = null;
    // Grava o índice inteiro como JSON.
    const persist = () => storage.setItem(INDEX_KEY, JSON.stringify(index));
    // Id único: instante atual em base 36 + 8 caracteres aleatórios em base 36. Não precisa
    // ser criptográfico, só não colidir entre perfis do mesmo navegador.
    const makeId = () => `${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 10)}`;
    // Normaliza o nome digitado: texto, sem espaços nas pontas, no máximo 24 caracteres
    // (o mesmo `maxlength` dos campos do menu).
    const cleanName = (name) => String(name || "").trim().slice(0, 24);

    /**
     * Carrega (ou cria) o índice. Chamada pelo `app.js` no boot e, implicitamente, por
     * `ensure`.
     *
     * Com índice v2 válido: descarta entradas malformadas, limpa os nomes e *repara* os
     * espaços — um `slot` ausente, inválido ou repetido recebe o menor espaço livre, para que
     * dois perfis nunca disputem o mesmo lugar no menu. O perfil ativo só é mantido se ainda
     * existir; senão vira o primeiro (ou `null`).
     *
     * Sem índice (primeira visita ou JSON corrompido): começa vazio e, se houver um save da
     * versão 1 com prefixo `FAZ1|`, cria o perfil "Minha Fazenda" no espaço 0 com uma cópia
     * dele (a chave antiga não é apagada). Grava o índice novo.
     */
    function init() {
      let parsed;
      try { parsed = JSON.parse(storage.getItem(INDEX_KEY)); } catch (_) { parsed = null; }
      if (parsed && Array.isArray(parsed.profiles)) {
        // Espaços já atribuídos, na ordem do índice: o primeiro perfil a reclamar um espaço
        // fica com ele.
        const usedSlots = new Set();
        const profiles = parsed.profiles.filter((p) => p && typeof p.id === "string" && typeof p.name === "string")
          .map((p) => {
            // Mantém o espaço salvo se for inteiro ≥ 0 e livre; senão procura, a partir de 0,
            // o primeiro livre. Pode passar de `SLOT_LIMIT − 1` se houver mais de 3 perfis
            // antigos — o menu então mostra espaços extras.
            let slot = Number.isInteger(p.slot) && p.slot >= 0 && !usedSlots.has(p.slot) ? p.slot : 0;
            while (usedSlots.has(slot)) slot++;
            usedSlots.add(slot);
            return { id: p.id, name: cleanName(p.name) || "Fazenda", updatedAt: Number(p.updatedAt) || 0, slot };
          });
        index = { active: profiles.some((p) => p.id === parsed.active) ? parsed.active : profiles[0]?.id || null, profiles };
        return;
      }
      // Sem índice v2: começa do zero e tenta migrar o save da versão 1.
      index = { active: null, profiles: [] };
      const oldSave = storage.getItem(LEGACY_KEY);
      if (oldSave && oldSave.startsWith("FAZ1|")) {
        const profile = { id: makeId(), name: "Minha Fazenda", updatedAt: Date.now(), slot: 0 };
        index.profiles.push(profile);
        index.active = profile.id;
        storage.setItem(SAVE_PREFIX + profile.id, oldSave);
      }
      persist();
    }

    // Garante o índice carregado antes de qualquer operação.
    function ensure() { if (!index) init(); }
    /**
     * Perfil ativo (o que está sendo jogado), ou `null` se nenhum.
     *
     * Devolve uma *cópia* rasa (`{ ...profile }`): quem chama pode ler ou alterar o objeto
     * sem corromper o índice interno. O mesmo vale para `list` e `create`.
     *
     * @returns {{id: string, name: string, updatedAt: number, slot: number}|null}
     */
    function active() {
      ensure();
      const profile = index.profiles.find((p) => p.id === index.active);
      return profile ? { ...profile } : null;
    }
    /**
     * Todos os perfis em ordem de espaço, cada um com `hasSave` (existe texto de save
     * gravado). Faz uma leitura do armazenamento por perfil para descobrir `hasSave`.
     *
     * @returns {Array<{id: string, name: string, updatedAt: number, slot: number,
     *   hasSave: boolean}>} `updatedAt` em ms desde 1970 (0 = nunca salvo).
     */
    function list() {
      ensure();
      return [...index.profiles].sort((a, b) => a.slot - b.slot)
        .map((p) => ({ ...p, hasSave: storage.getItem(SAVE_PREFIX + p.id) !== null }));
    }
    /**
     * Texto do save do perfil ativo.
     *
     * @returns {string|null} `null` sem perfil ativo ou se ele ainda não tem save.
     */
    function load() {
      ensure();
      return index.active ? storage.getItem(SAVE_PREFIX + index.active) : null;
    }
    /**
     * Grava `text` como save do perfil ativo e atualiza o `updatedAt` dele.
     *
     * Recusa (lança `Error`) texto que não comece com `FAZ1|` — protege contra gravar lixo
     * por engano — e a ausência de perfil ativo. São duas escritas: o save e o índice.
     *
     * @param {string} text save exportado pelo WASM (`export_save`).
     */
    function save(text) {
      ensure();
      if (typeof text !== "string" || !text.startsWith("FAZ1|")) throw new Error("Save inválido");
      if (!index.active) throw new Error("Escolha um espaço de save antes de jogar.");
      storage.setItem(SAVE_PREFIX + index.active, text);
      const profile = index.profiles.find((p) => p.id === index.active);
      profile.updatedAt = Date.now();
      persist();
    }
    /**
     * Cria um perfil novo (sem save) e o torna ativo.
     *
     * Validações, na ordem: nome não vazio; menos de `SLOT_LIMIT` perfis; nome único (sem
     * diferenciar maiúsculas, com `toLocaleLowerCase`); espaço inteiro em 0–2 e livre. Sem
     * `slot`, usa o menor espaço livre.
     *
     * @param {string} name nome digitado (normalizado por `cleanName`).
     * @param {number} [slot] espaço desejado (0–2).
     * @returns {{id: string, name: string, updatedAt: number, slot: number}} cópia do perfil
     *   criado (`updatedAt = 0` até o primeiro save).
     * @throws {Error} com a mensagem para o jogador quando uma validação falha.
     */
    function create(name, slot) {
      ensure();
      const value = cleanName(name);
      if (!value) throw new Error("Digite um nome para a fazenda.");
      if (index.profiles.length >= SLOT_LIMIT) throw new Error("Os três espaços de save estão ocupados.");
      if (index.profiles.some((p) => p.name.toLocaleLowerCase() === value.toLocaleLowerCase())) {
        throw new Error("Esse nome já está em uso neste navegador.");
      }
      // Espaço pedido, ou o menor de 0..SLOT_LIMIT−1 que nenhum perfil usa.
      const freeSlot = slot === undefined ? Array.from({ length: SLOT_LIMIT }, (_, i) => i).find((i) => !index.profiles.some((p) => p.slot === i)) : slot;
      if (!Number.isInteger(freeSlot) || freeSlot < 0 || freeSlot >= SLOT_LIMIT || index.profiles.some((p) => p.slot === freeSlot)) {
        throw new Error("Escolha um espaço vazio para a fazenda.");
      }
      const profile = { id: makeId(), name: value, updatedAt: 0, slot: freeSlot };
      index.profiles.push(profile);
      index.active = profile.id;
      persist();
      return { ...profile };
    }
    /**
     * Torna ativo o perfil `id` (as próximas `load`/`save` usam o save dele).
     *
     * @param {string} id identificador do perfil.
     * @throws {Error} "Fazenda não encontrada." se o id não existir.
     */
    function select(id) {
      ensure();
      if (!index.profiles.some((p) => p.id === id)) throw new Error("Fazenda não encontrada.");
      index.active = id;
      persist();
    }
    /**
     * Apaga de vez o perfil `id` e o seu save. Os outros perfis mantêm seus espaços (o
     * espaço liberado pode ser reutilizado). Se era o ativo, o primeiro perfil restante vira
     * ativo, ou nenhum.
     *
     * @param {string} id identificador do perfil.
     * @throws {Error} "Fazenda não encontrada." se o id não existir.
     */
    function remove(id) {
      ensure();
      if (!index.profiles.some((p) => p.id === id)) throw new Error("Fazenda não encontrada.");
      storage.removeItem(SAVE_PREFIX + id);
      index.profiles = index.profiles.filter((p) => p.id !== id);
      if (index.active === id) index.active = index.profiles[0]?.id || null;
      persist();
    }
    return { init, active, list, load, save, create, select, remove };
  }

  // API pública do módulo: a fábrica e as constantes (os testes usam as chaves diretamente).
  return { createStore, INDEX_KEY, SAVE_PREFIX, LEGACY_KEY, SLOT_LIMIT };
});

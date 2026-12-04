// Fazendinha Vale Verde • WebAssembly Host, UI & WebAudio Engine
(() => {
  const CROP_CATALOG = [
    { id: 10, cropId: 30, name: "Semente de Nabo", crop: "Nabo", price: 20, sell: 60, days: 3, regrow: 0, season: "Primavera" },
    { id: 11, cropId: 31, name: "Semente de Batata", crop: "Batata", price: 35, sell: 85, days: 4, regrow: 0, season: "Primavera" },
    { id: 12, cropId: 32, name: "Semente de Morango", crop: "Morango", price: 80, sell: 115, days: 5, regrow: 2, season: "Primavera" },
    { id: 13, cropId: 33, name: "Semente de Cenoura", crop: "Cenoura", price: 30, sell: 80, days: 3, regrow: 0, season: "Outono" },
    { id: 14, cropId: 34, name: "Semente de Tomate", crop: "Tomate", price: 60, sell: 90, days: 5, regrow: 2, season: "Verão" },
    { id: 15, cropId: 35, name: "Semente de Milho", crop: "Milho", price: 90, sell: 125, days: 6, regrow: 3, season: "Verão" },
    { id: 16, cropId: 36, name: "Semente de Mirtilo", crop: "Mirtilo", price: 85, sell: 65, days: 6, regrow: 2, season: "Verão" },
    { id: 17, cropId: 37, name: "Semente de Melão", crop: "Melão", price: 95, sell: 265, days: 7, regrow: 0, season: "Verão" },
    { id: 18, cropId: 38, name: "Semente de Beringela", crop: "Beringela", price: 65, sell: 95, days: 5, regrow: 2, season: "Outono" },
    { id: 19, cropId: 39, name: "Semente de Abóbora", crop: "Abóbora", price: 110, sell: 320, days: 7, regrow: 0, season: "Outono" },
    { id: 20, cropId: 40, name: "Semente de Girassol", crop: "Girassol", price: 45, sell: 120, days: 4, regrow: 0, season: "Verão" },
    { id: 21, cropId: 41, name: "Semente de Couve-Flor", crop: "Couve-Flor", price: 75, sell: 220, days: 6, regrow: 0, season: "Primavera" },
  ];

  const FISH_CATALOG = [
    { id: 90, name: "Lambari Prateado", sell: 55, energy: 25, habitat: "Lago da Fazenda & Rio" },
    { id: 91, name: "Tilápia do Vale", sell: 85, energy: 35, habitat: "Lago da Fazenda" },
    { id: 92, name: "Truta Arco-Íris", sell: 130, energy: 45, habitat: "Rio da Vila Mineral" },
    { id: 93, name: "Carpa Rosada", sell: 105, energy: 34, habitat: "Fonte da Praça & Lago" },
    { id: 94, name: "Tucunaré Dourado", sell: 185, energy: 55, habitat: "Lago & Rio (Dias de Sol)" },
    { id: 95, name: "Salmão Rubi", sell: 225, energy: 65, habitat: "Rio da Vila Mineral" },
    { id: 96, name: "Enguia da Chuva", sell: 310, energy: 75, habitat: "Chuva ou Noite (18h+)" },
    { id: 97, name: "Rei Dourado", sell: 580, energy: 100, habitat: "Lendário • Águas do Vale & Fonte" },
  ];

  const TOOL_NAMES = ["Enxada", "Regador", "Machado", "Picareta", "Foice"];
  const TIER_LABELS = ["", "Normal", "Cobre (1x3)", "Prata (3x2)", "Ouro (3x3)", "Mithril (3x3)"];
  const TIER_COSTS = [
    null,
    null,
    { gold: 300, ore: 2, label: "Cobre (Área 1x3)" },
    { gold: 650, ore: 4, label: "Prata (Área 3x2)" },
    { gold: 1200, ore: 6, label: "Ouro (Área 3x3)" },
    { gold: 2200, ore: 8, label: "Mithril (Mestre)" },
  ];
  const WASM_URL = "fazendinha.wasm?v=cooking-20261204";

  let wasm = null;
  let saveStore = null;
  let saveError = "";
  let state = null;
  let gameStarted = false;
  let menuMode = "title"; // title | pause | slots-new | slots-load | null (playing)
  let menuOrigin = "title";
  let menuCreateSlot = -1;
  let menuDeleteId = null;
  let menuMessage = "";
  const menuScreen = document.getElementById("menu-screen");
  const menuContent = document.getElementById("menu-content");
  let stopMenuArt = FazendinhaTitleArt.start(document.getElementById("menu-art"), document.getElementById("menu-logo-art"));
  let customModal = null; // null | 'bag' | 'skills' | 'decor' | 'romance' | 'map' | 'mine' | 'profiles'
  let bagTab = "inv";     // 'inv' | 'crops' | 'animals' | 'fish'
  let skillTab = 0;        // Cultivo | Pesca | Culinária | Mineração
  const skillTreeScroll = [0, 0, 0, 0];
  const skillNodePositions = {
    0: [45, 190], 1: [450, 65], 2: [450, 325], 3: [855, 65],
    4: [45, 190], 5: [450, 190], 6: [855, 190], 7: [45, 190],
    8: [45, 190], 9: [450, 190], 10: [855, 190],
  };
  let shopTab = "buy";    // 'buy' | 'sell'
  let swapSource = null;
  let draggingSlot = false;
  let lastModalSignature = "";

  const canvas = document.getElementById("game-canvas");
  const ctx = canvas.getContext("2d", { alpha: false });
  ctx.imageSmoothingEnabled = false;

  const iconCanvas = document.createElement("canvas");
  iconCanvas.width = 16;
  iconCanvas.height = 16;
  const iconCtx = iconCanvas.getContext("2d");

  const portCanvas = document.createElement("canvas");
  portCanvas.width = 48;
  portCanvas.height = 48;
  const portCtx = portCanvas.getContext("2d");

  const iconCache = new Map();
  const portraitCache = new Map();
  const decoder = new TextDecoder("utf-8");
  const encoder = new TextEncoder();

  // --- Cozy WebAudio Synthesizer (Music + Farm & Animal SFX) ---
  class CozyAudio {
    constructor() {
      this.ctx = null;
      this.enabled = true;
      this.musicTimer = null;
      this.step = 0;
    }

    ensure() {
      if (!this.enabled) return false;
      if (!this.ctx) {
        const AC = window.AudioContext || window.webkitAudioContext;
        if (!AC) return false;
        this.ctx = new AC();
        this.startMelody();
      }
      if (this.ctx.state === "suspended") {
        this.ctx.resume();
      }
      return true;
    }

    toggle() {
      this.enabled = !this.enabled;
      if (!this.enabled && this.ctx) {
        this.ctx.suspend();
      } else if (this.enabled) {
        this.ensure();
      }
      return this.enabled;
    }

    tone(freq, dur, type = "triangle", vol = 0.08, slideTo = null) {
      if (!this.ensure()) return;
      const now = this.ctx.currentTime;
      const osc = this.ctx.createOscillator();
      const gain = this.ctx.createGain();
      osc.type = type;
      osc.frequency.setValueAtTime(freq, now);
      if (slideTo) {
        osc.frequency.exponentialRampToValueAtTime(slideTo, now + dur);
      }
      gain.gain.setValueAtTime(0.001, now);
      gain.gain.linearRampToValueAtTime(vol, now + 0.015);
      gain.gain.exponentialRampToValueAtTime(0.0008, now + dur);
      osc.connect(gain);
      gain.connect(this.ctx.destination);
      osc.start(now);
      osc.stop(now + dur + 0.02);
    }

    startMelody() {
      if (this.musicTimer) return;
      // Gentle Harvest Moon / Stardew pastoral pentatonic pluck
      const notes = [
        261.63, 329.63, 392.0, 523.25, 392.0, 329.63,
        293.66, 392.0, 440.0, 392.0, 329.63, 293.66,
        261.63, 329.63, 440.0, 523.25, 587.33, 523.25,
        392.0, 329.63, 293.66, 261.63, 0, 196.0,
      ];
      this.musicTimer = setInterval(() => {
        if (!this.enabled || !this.ctx || this.ctx.state !== "running") return;
        const f = notes[this.step % notes.length];
        this.step++;
        if (f > 0) {
          this.tone(f, 0.36, "triangle", 0.025);
        }
      }, 430);
    }

    playSfx(id) {
      if (!this.enabled) return;
      switch (id) {
        case 1: this.tone(150, 0.09, "triangle", 0.1, 85); break;         // Hoe
        case 2: this.tone(420, 0.14, "sine", 0.08, 680); break;           // Water
        case 3: this.tone(130, 0.1, "sawtooth", 0.08, 70); break;         // Axe
        case 4: this.tone(680, 0.08, "square", 0.06, 420); break;         // Pickaxe
        case 5: this.tone(540, 0.08, "triangle", 0.06, 280); break;       // Scythe
        case 6: this.tone(360, 0.09, "sine", 0.07, 520); break;           // Plant
        case 7:                                                           // Harvest
          this.tone(523, 0.1, "triangle", 0.08, 659);
          setTimeout(() => this.tone(784, 0.14, "triangle", 0.08), 70);
          break;
        case 8:                                                           // Coin
          this.tone(880, 0.08, "sine", 0.08);
          setTimeout(() => this.tone(1174, 0.16, "sine", 0.08), 65);
          break;
        case 9: this.tone(155, 0.34, "sawtooth", 0.06, 122); break;       // Cow moo!
        case 10:                                                          // Chicken cluck!
          this.tone(620, 0.06, "triangle", 0.07, 790);
          setTimeout(() => this.tone(700, 0.07, "triangle", 0.07, 520), 75);
          break;
        case 11: this.tone(290, 0.26, "triangle", 0.07, 250); break;      // Sheep baa!
        case 12:                                                          // Heart!
          this.tone(523, 0.11, "sine", 0.08);
          setTimeout(() => this.tone(659, 0.11, "sine", 0.08), 90);
          setTimeout(() => this.tone(784, 0.2, "sine", 0.09), 180);
          break;
        case 13: this.tone(240, 0.08, "triangle", 0.06, 310); break;      // Door/UI
        case 14:                                                          // Upgrade / Marriage!
          [523, 659, 784, 1046].forEach((n, idx) =>
            setTimeout(() => this.tone(n, 0.18, "triangle", 0.09), idx * 95)
          );
          break;
        case 15: this.tone(440, 0.12, "sine", 0.08, 600); break;          // Eat
        case 16: this.tone(180, 0.14, "sawtooth", 0.06, 130); break;      // Error
      }
    }
  }

  const audio = new CozyAudio();

  function getItemIconUrl(itemId) {
    if (!itemId) return "";
    const tier = (itemId >= 1 && itemId <= 5 && state) ? state.toolLevels[itemId - 1] : 1;
    const key = `${itemId}_${tier}`;
    if (iconCache.has(key)) return iconCache.get(key);
    const ptr = wasm.render_item_icon(itemId);
    const bytes = new Uint8ClampedArray(wasm.memory.buffer, ptr, 16 * 16 * 4);
    const imgData = new ImageData(new Uint8ClampedArray(bytes), 16, 16);
    iconCtx.putImageData(imgData, 0, 0);
    const url = iconCanvas.toDataURL();
    iconCache.set(key, url);
    return url;
  }

  function getPortraitUrl(npcId, mood = 1) {
    const key = `${npcId}_${mood}`;
    if (portraitCache.has(key)) return portraitCache.get(key);
    const ptr = wasm.render_portrait(npcId, mood);
    const bytes = new Uint8ClampedArray(wasm.memory.buffer, ptr, 48 * 48 * 4);
    const imgData = new ImageData(new Uint8ClampedArray(bytes), 48, 48);
    portCtx.putImageData(imgData, 0, 0);
    const url = portCanvas.toDataURL();
    portraitCache.set(key, url);
    return url;
  }

  function readStateFromWasm() {
    const ptr = wasm.build_ui_json();
    const len = wasm.ui_json_len();
    const raw = decoder.decode(new Uint8Array(wasm.memory.buffer, ptr, len));
    state = JSON.parse(raw);
  }

  function saveToBrowser() {
    if (!wasm || !saveStore || !gameStarted) return false;
    try {
      const ptr = wasm.export_save();
      const len = wasm.export_save_len();
      const str = decoder.decode(new Uint8Array(wasm.memory.buffer, ptr, len));
      saveStore.save(str);
      saveError = "";
      return true;
    } catch (error) {
      saveError = `Não foi possível salvar neste navegador: ${error.message}`;
      return false;
    }
  }

  function loadFromBrowser() {
    if (!saveStore) return false;
    try {
      const saved = saveStore.load();
      if (!saved || !saved.startsWith("FAZ1|")) return false;
      const bytes = encoder.encode(saved);
      const ptr = wasm.alloc_import_buf(bytes.length);
      new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
      return wasm.import_save_buf(bytes.length) === 1;
    } catch (error) {
      saveError = `Não foi possível carregar o save: ${error.message}`;
      return false;
    }
  }

  function escapeHtml(value) {
    return String(value).replace(/[&<>"']/g, (char) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[char]);
  }

  function showMenuError(message) {
    menuMessage = message;
    const el = menuContent.querySelector(".menu-error");
    if (el) el.textContent = message;
  }

  function showMenu(mode, origin = "title") {
    menuMode = mode;
    menuOrigin = origin;
    menuCreateSlot = -1;
    menuDeleteId = null;
    menuMessage = "";
    keys.clear();
    if (wasm) {
      wasm.set_input(0);
      wasm.set_reel_hold(0);
      wasm.close_modals();
    }
    reelByKey = false;
    reelByMouse = false;
    customModal = null;
    lastModalSignature = "";
    document.getElementById("modal-backdrop").hidden = true;
    document.getElementById("fishing-widget").hidden = true;
    canvas.inert = true;
    document.getElementById("hud-top-left").inert = true;
    menuScreen.hidden = false;
    menuScreen.setAttribute("aria-label", mode === "pause" ? "Menu do jogo" : "Menu principal");
    const showGameBehind = gameStarted && (mode === "pause" || origin === "pause");
    menuScreen.classList.toggle("is-game-backdrop", showGameBehind);
    if (showGameBehind && stopMenuArt) { stopMenuArt(); stopMenuArt = null; }
    if (!showGameBehind && !stopMenuArt) stopMenuArt = FazendinhaTitleArt.start(document.getElementById("menu-art"), document.getElementById("menu-logo-art"));
    renderGameMenu();
    menuContent.querySelector(".menu-button:not(:disabled)")?.focus();
  }

  function resumeGame() {
    if (!gameStarted) return;
    menuMode = null;
    menuScreen.hidden = true;
    canvas.inert = false;
    document.getElementById("hud-top-left").inert = false;
    if (stopMenuArt) { stopMenuArt(); stopMenuArt = null; }
    keys.clear();
    wasm.set_input(0);
    readStateFromWasm();
    syncHud();
  }

  function playProfile(id) {
    if (!saveStore) return showMenuError(saveError || "Saves indisponíveis neste navegador.");
    try {
      if (gameStarted && !saveToBrowser()) throw new Error(saveError);
      saveStore.select(id);
      wasm.init_game();
      const saved = saveStore.load();
      if (saved && !loadFromBrowser()) throw new Error(saveError || "Não foi possível carregar este save.");
      gameStarted = true;
      if (!saved && !saveToBrowser()) throw new Error(saveError);
      resumeGame();
    } catch (error) { showMenuError(error.message); }
  }

  function createProfile(name, slot) {
    if (!saveStore) return showMenuError(saveError || "Saves indisponíveis neste navegador.");
    try {
      if (gameStarted && !saveToBrowser()) throw new Error(saveError);
      saveStore.create(name, slot);
      wasm.init_game();
      gameStarted = true;
      if (!saveToBrowser()) throw new Error(saveError);
      resumeGame();
    } catch (error) { showMenuError(error.message); }
  }

  function leaveToTitle() {
    if (gameStarted && !saveToBrowser()) return showMenuError(saveError);
    gameStarted = false;
    showMenu("title");
  }

  function deleteProfile(id) {
    if (!saveStore) return showMenuError(saveError || "Saves indisponíveis neste navegador.");
    try {
      const deletingCurrentGame = gameStarted && saveStore.active()?.id === id;
      saveStore.remove(id);
      menuDeleteId = null;
      menuMessage = "Fazenda apagada. O espaço está livre para um novo jogo.";
      if (deletingCurrentGame) {
        gameStarted = false;
        showMenu("title");
        menuMessage = "Fazenda apagada. O espaço está livre para um novo jogo.";
      }
      renderGameMenu();
    } catch (error) { showMenuError(`Não foi possível apagar o save: ${error.message}`); }
  }

  function menuBack() {
    if (menuMode === "slots-new" || menuMode === "slots-load") showMenu(menuOrigin);
    else if (menuMode === "pause") resumeGame();
  }

  function renderGameMenu() {
    if (!wasm) return;
    const profiles = saveStore ? saveStore.list() : [];
    const active = saveStore?.active();
    const resumable = profiles.find((p) => p.id === active?.id && p.hasSave)
      || [...profiles].filter((p) => p.hasSave).sort((a, b) => b.updatedAt - a.updatedAt)[0];
    if (menuMode === "title") {
      menuContent.innerHTML = `
        <h2>Bem-vindo ao Vale Verde</h2>
        <p class="menu-subtitle">Escolha uma fazenda para cuidar ou comece uma nova história.</p>
        <div class="menu-actions">
          <button class="menu-button" data-menu-action="continue" ${resumable ? `data-id="${escapeHtml(resumable.id)}"` : "disabled"}>▶ Continuar${resumable ? `<span class="menu-button-hint">${escapeHtml(resumable.name)} · último save disponível</span>` : `<span class="menu-button-hint">Nenhuma fazenda salva ainda</span>`}</button>
          <button class="menu-button secondary" data-menu-action="new" ${saveStore ? "" : "disabled"}>✦ Iniciar jogo<span class="menu-button-hint">Escolher um dos três espaços de save</span></button>
          <button class="menu-button dark" data-menu-action="load" ${saveStore ? "" : "disabled"}>▣ Carregar<span class="menu-button-hint">Ver as fazendas salvas neste navegador</span></button>
        </div>
        <p class="menu-error" role="alert">${escapeHtml(menuMessage || saveError)}</p>`;
      return;
    }
    if (menuMode === "pause") {
      menuContent.innerHTML = `
        <h2>Menu do jogo</h2><p class="menu-subtitle">${escapeHtml(saveStore?.active()?.name || "Fazenda")} · seu progresso fica neste navegador.</p>
        <div class="menu-actions">
          <button class="menu-button" data-menu-action="resume">▶ Continuar</button>
          <button class="menu-button secondary" data-menu-action="save">▣ Salvar agora</button>
          <button class="menu-button dark" data-menu-action="load">↪ Carregar outro save</button>
          <button class="menu-button secondary" data-menu-action="title">⌂ Sair para o menu principal</button>
        </div><p class="menu-error" role="alert">${escapeHtml(menuMessage)}</p>`;
      return;
    }
    const isNew = menuMode === "slots-new";
    const total = Math.max(FazendinhaSaves.SLOT_LIMIT, ...profiles.map((p) => p.slot + 1));
    const slots = Array.from({ length: total }, (_, index) => {
      const profile = profiles.find((p) => p.slot === index);
      if (profile) {
        const date = profile.hasSave && profile.updatedAt ? new Date(profile.updatedAt).toLocaleString("pt-BR") : "Novo jogo";
        return `<div class="menu-slot ${profile.id === active?.id ? "is-active" : ""}">
          <span class="menu-slot-number">${index + 1}</span>
          <span class="menu-slot-info"><b>${escapeHtml(profile.name)}</b><small>${profile.hasSave ? `Salvo em ${escapeHtml(date)}` : "Fazenda ainda não iniciada"}</small></span>
          <span class="menu-slot-actions"><button class="menu-button" data-menu-action="play" data-id="${escapeHtml(profile.id)}" ${!isNew && !profile.hasSave ? "disabled" : ""}>${isNew && !profile.hasSave ? "Começar" : "Jogar"}</button>
          <button class="menu-button danger" data-menu-action="delete" data-id="${escapeHtml(profile.id)}">Apagar save</button></span>
          ${menuDeleteId === profile.id ? `<div class="menu-delete-confirm"><strong>Apagar “${escapeHtml(profile.name)}” e todo o progresso?</strong><span>Esta ação não pode ser desfeita.</span><div><button class="menu-button danger" data-menu-action="confirm-delete" data-id="${escapeHtml(profile.id)}">Sim, apagar</button><button class="menu-button dark" data-menu-action="cancel-delete">Cancelar</button></div></div>` : ""}
        </div>`;
      }
      if (!isNew) return `<div class="menu-slot is-empty"><span class="menu-slot-number">${index + 1}</span><span class="menu-slot-info"><b>Espaço vazio</b><small>Crie uma fazenda em Iniciar jogo</small></span></div>`;
      return `<div class="menu-slot is-empty"><span class="menu-slot-number">${index + 1}</span><span class="menu-slot-info"><b>Espaço vazio</b><small>Uma nova história espera por você</small></span>
        ${menuCreateSlot === index ? `<form id="menu-create-form" class="menu-slot-form" data-slot="${index}"><input name="name" maxlength="24" placeholder="Nome da fazenda" aria-label="Nome da fazenda" required autofocus /><button class="menu-button" type="submit">Criar</button></form>` : `<button class="menu-button secondary" data-menu-action="pick-empty" data-index="${index}">Criar</button>`}
      </div>`;
    }).join("");
    menuContent.innerHTML = `<h2>${isNew ? "Iniciar jogo" : "Carregar fazenda"}</h2>
      <p class="menu-subtitle">${isNew ? "Escolha um espaço vazio ou continue uma fazenda existente." : "Escolha uma fazenda para continuar de onde parou."}</p>
      <div class="menu-slot-list">${slots}</div>
      <div class="menu-bottom"><button class="menu-button dark" data-menu-action="back">← Voltar</button><span class="menu-note">${profiles.length > 3 ? "Saves antigos extras preservados" : "3 espaços · save local no navegador"}</span></div>
      <p class="menu-error" role="alert">${escapeHtml(menuMessage)}</p>`;
    menuContent.querySelector("#menu-create-form input")?.focus();
  }

  menuContent.addEventListener("click", (event) => {
    const button = event.target.closest("[data-menu-action]");
    if (!button || button.disabled || !wasm) return;
    const action = button.dataset.menuAction;
    audio.ensure();
    if (action === "continue" || action === "play") playProfile(button.dataset.id);
    else if (action === "new" || action === "load") showMenu(action === "new" ? "slots-new" : "slots-load", menuMode === "pause" ? "pause" : "title");
    else if (action === "pick-empty") { menuCreateSlot = Number(button.dataset.index); renderGameMenu(); }
    else if (action === "delete") { menuDeleteId = button.dataset.id; menuMessage = ""; renderGameMenu(); menuContent.querySelector('[data-menu-action="cancel-delete"]')?.focus(); }
    else if (action === "cancel-delete") { menuDeleteId = null; renderGameMenu(); }
    else if (action === "confirm-delete" && menuDeleteId === button.dataset.id) deleteProfile(button.dataset.id);
    else if (action === "back") menuBack();
    else if (action === "resume") resumeGame();
    else if (action === "save") showMenuError(saveToBrowser() ? "Fazenda salva neste navegador." : saveError);
    else if (action === "title") leaveToTitle();
  });
  menuContent.addEventListener("submit", (event) => {
    if (event.target.id !== "menu-create-form") return;
    event.preventDefault();
    createProfile(new FormData(event.target).get("name"), Number(event.target.dataset.slot));
  });

  function formatHearts(hearts) {
    let out = "";
    for (let i = 0; i < 10; i++) {
      out += i < hearts ? "❤️" : "🤍";
    }
    return out;
  }

  // --- HUD Updates ---
  let lastHotbarSig = "";
  function syncHud() {
    if (!state) return;

    document.getElementById("hud-farm-name").textContent = saveStore?.active()?.name || "Minha Fazenda";
    document.getElementById("hud-map-name").textContent = state.mapIdx === 9 ? `${state.map} · Andar ${state.mineFloor}/100` : state.map;
    if (state.skills) {
      document.getElementById("hud-level").textContent = `🌱 Cultivo ${state.skills[0].level} · 🎣 Pesca ${state.skills[1].level} · 🍳 Culinária ${state.skills[2].level} · ⛏️ Mineração ${state.skills[3].level} · ✨ ${state.skillPoints} ponto${state.skillPoints === 1 ? "" : "s"}`;
    }
    const foodBuff = document.getElementById("hud-food-buff");
    const buffNames = ["", "💪 Vigor", "🌾 Colheita", "🎣 Reflexos", "👟 Passo leve", "⛏️ Garimpo"];
    foodBuff.hidden = !state.buffKind || !state.buffMinutes;
    if (!foodBuff.hidden) foodBuff.textContent = `${buffNames[state.buffKind] || "Bônus"} · ${state.buffMinutes} min`;
    const mineHud = document.getElementById("mine-hud");
    mineHud.hidden = state.mapIdx !== 9;
    if (!mineHud.hidden) mineHud.textContent = `⛏️ ${state.mineBiome} · Rochas ${Math.min(state.mineBroken, state.mineNeeded)}/${state.mineNeeded} · Profundidade máxima ${state.mineDeepest}`;
    if (saveStore) document.getElementById("btn-profiles").textContent = `👤 ${saveStore.active()?.name || "Saves"}`;
    const seasonIcons = ["🌸", "☀️", "🍂", "❄️"];
    const weatherIcons = ["☀️", "🌸", "🌧️"];
    document.getElementById("hud-season-icon").textContent = seasonIcons[state.seasonIdx] || "🌸";
    document.getElementById("hud-date").textContent = `Dia ${state.day} • ${state.season} (Ano ${state.year})`;
    document.getElementById("hud-weather").textContent = `${weatherIcons[state.weatherIdx] || "☀️"} ${state.weather}`;
    document.getElementById("hud-time").textContent =
      `${String(state.hour).padStart(2, "0")}:${String(state.min).padStart(2, "0")}`;
    document.getElementById("hud-gold").textContent = `${state.gold}g`;

    const pendEl = document.getElementById("hud-pending-gold");
    if (state.pendingGold > 0) {
      pendEl.hidden = false;
      pendEl.textContent = `+${state.pendingGold}g amanhã`;
    } else {
      pendEl.hidden = true;
    }

    // Energy & Water
    const ePct = Math.max(0, Math.min(100, (state.energy / state.maxEnergy) * 100));
    const wPct = Math.max(0, Math.min(100, (state.water / state.maxWater) * 100));
    document.getElementById("bar-energy").style.height = `${ePct}%`;
    document.getElementById("bar-water").style.height = `${wPct}%`;
    document.getElementById("txt-energy").textContent = state.energy;
    document.getElementById("txt-water").textContent = state.water;

    // Toast
    const toastEl = document.getElementById("hud-toast");
    if (state.toast) {
      toastEl.hidden = false;
      toastEl.textContent = state.toast;
    } else {
      toastEl.hidden = true;
    }

    // Context Hint
    const hintEl = document.getElementById("hud-hint");
    if (state.hint && state.activeShop === 0 && state.dialogueNpc < 0 && !customModal && !state.morning) {
      hintEl.hidden = false;
      hintEl.textContent = state.hint;
    } else {
      hintEl.hidden = true;
    }

    // Hotbar (10 slots)
    const hbSig =
      state.selected +
      "|" +
      state.toolLevels.join(",") +
      "|" +
      state.inv.slice(0, 10).map((s) => `${s.id}:${s.count}`).join(",");
    if (hbSig !== lastHotbarSig) {
      lastHotbarSig = hbSig;
      const hb = document.getElementById("hotbar");
      hb.innerHTML = "";
      for (let i = 0; i < 10; i++) {
        const sl = state.inv[i];
        const cell = document.createElement("div");
        cell.className = "slot-cell" + (state.selected === i ? " active" : "");
        cell.title = sl.id ? `${sl.name} — ${sl.desc}` : `Slot ${i === 9 ? 0 : i + 1}`;
        cell.innerHTML = `<span class="slot-key">${i === 9 ? "0" : i + 1}</span>`;
        if (sl.id) {
          const img = document.createElement("img");
          img.src = getItemIconUrl(sl.id);
          img.alt = sl.name;
          cell.appendChild(img);
          if (sl.count > 1 || sl.id >= 10) {
            const cnt = document.createElement("span");
            cnt.className = "slot-count";
            cnt.textContent = sl.count;
            cell.appendChild(cnt);
          }
        }
        cell.addEventListener("click", () => {
          audio.ensure();
          wasm.select_slot(i);
          readStateFromWasm();
          syncHud();
        });
        hb.appendChild(cell);
      }
    }

    const curItem = state.inv[state.selected];
    const lbl = document.getElementById("selected-item-label");
    if (curItem && curItem.id) {
      const tierTxt =
        curItem.id >= 1 && curItem.id <= 5 && state.toolLevels[curItem.id - 1] > 1
          ? ` [${TIER_LABELS[state.toolLevels[curItem.id - 1]]}]`
          : "";
      lbl.textContent = `${curItem.name}${tierTxt} — ${curItem.desc}`;
    } else {
      lbl.textContent = "Mão Livre — Clique ou aperte E para colher, conversar ou fazer carinho!";
    }

    syncModals();
    if (customModal === "map") updateMapMarker(document.getElementById("modal-box"));
  }

  // --- Rich Modals (Morning Summary, Dialogue + Gifting, 4 Shops, Backpack, Romance Journal, Map) ---
  function closeAllModals() {
    customModal = null;
    swapSource = null;
    draggingSlot = false;
    wasm.close_modals();
    lastModalSignature = "";
    readStateFromWasm();
    syncHud();
  }

  function syncModals() {
    const backdrop = document.getElementById("modal-backdrop");
    const box = document.getElementById("modal-box");

    let mode = null;
    if (state.morning) mode = "morning";
    else if (state.dialogueNpc >= 0) mode = "dialogue";
    else if (state.activeShop > 0) mode = `shop_${state.activeShop}`;
    else if (state.kitchenOpen) mode = "kitchen";
    else if (customModal) mode = customModal;

    if (!mode) {
      backdrop.hidden = true;
      lastModalSignature = "";
      return;
    }

    // Replacing the grid during an HTML drag cancels the browser's drag operation.
    if (draggingSlot && mode === "bag") return;

    const sig = JSON.stringify({
      mode,
      bagTab,
      shopTab,
      swapSource,
      gold: mode.startsWith("shop_") ? state.gold : undefined,
      dlgNpc: mode === "dialogue" ? state.dialogueNpc : undefined,
      dlgTxt: mode === "dialogue" ? state.dialogueText : undefined,
      morning: mode === "morning" ? state.morning : undefined,
      tools: mode.startsWith("shop_") ? state.toolLevels : undefined,
      inv: state.inv.map((s) => `${s.id}:${s.count}`),
      animals: mode === "bag" && bagTab === "animals" ? state.animals : undefined,
      npcs: mode === "romance" ? state.npcs.map((n) => `${n.pts}:${n.status}:${n.location}`) : undefined,
      skills: mode === "skills" ? [state.skillPoints, state.skills, state.skillNodes.map((n) => n.unlocked), state.recipes.map((r) => r.costs.map((c) => c.have))] : undefined,
      skillTab: mode === "skills" ? skillTab : undefined,
      mine: mode === "mine" ? [state.mapIdx, state.mineFloor, state.mineDeepest, state.mineBroken] : undefined,
      decor: mode === "decor" ? [state.gold, state.houseLevel, state.houseStyle, state.inv.map((s) => `${s.id}:${s.count}`)] : undefined,
      kitchen: mode === "kitchen" ? [state.mapIdx, state.recipeUnlocks, state.skills[2], state.cookingRecipes.map((r) => r.ingredients.map((c) => c.have))] : undefined,
      profiles: mode === "profiles" && saveStore ? [saveStore.active().id, saveStore.list().map((p) => p.id), saveError] : undefined,
    });

    if (sig === lastModalSignature) return;
    lastModalSignature = sig;
    backdrop.hidden = false;
    box.classList.toggle("skill-modal", mode === "skills");
    box.classList.toggle("mine-modal", mode === "mine");
    box.classList.toggle("atlas-modal", mode === "map");
    box.classList.toggle("decor-modal", mode === "decor");
    box.classList.toggle("kitchen-modal", mode === "kitchen");

    if (mode === "morning") {
      saveToBrowser(); // Auto-save every morning!
      box.innerHTML = `
        <div class="modal-header">
          <h2>🌅 Novo Amanhecer na Fazenda Vale Verde!</h2>
          <button class="close-btn" id="m-close">Começar o Dia!</button>
        </div>
        <div class="modal-body" style="text-align:center; padding: 22px;">
          <p style="font-size:16px; font-weight:800; line-height:1.55;">${state.morning}</p>
          <p style="font-size:13px; color:#664631;">💾 Seu progresso foi salvo automaticamente no navegador.</p>
          <div>
            <button class="buy-btn" id="m-ok" style="font-size:15px; padding:8px 22px;">☀️ Levantar da Cama</button>
          </div>
        </div>
      `;
      box.querySelector("#m-close").onclick = closeAllModals;
      box.querySelector("#m-ok").onclick = closeAllModals;
      return;
    }

    if (mode === "kitchen") {
      const atHome = state.mapIdx === 2;
      const learned = state.cookingRecipes.filter((r) => r.learned).length;
      const cards = state.cookingRecipes.map((r) => {
        const ready = r.learned && atHome && r.ingredients.every((c) => c.have >= c.qty);
        return `<article class="kitchen-card ${r.learned ? "learned" : "locked"}">
          <div class="kitchen-card-heading"><div class="kitchen-dish-icon">${r.learned ? `<img src="${getItemIconUrl(r.item)}" alt="" />` : "?"}</div>
            <div><small>${r.learned ? "RECEITA APRENDIDA" : "RECEITA DESCONHECIDA"}</small><h3>${r.learned ? escapeHtml(r.name) : "Receita por descobrir"}</h3></div></div>
          <p class="kitchen-teacher">${r.learned ? `Ensinada por ${escapeHtml(r.teacher)}` : `Converse com ${escapeHtml(r.teacher)}${r.hearts ? ` quando tiver ${r.hearts} ${r.hearts === 1 ? "coração" : "corações"}` : ""}`}</p>
          ${r.learned ? `<div class="kitchen-ingredients">${r.ingredients.map((c) => `<span class="${c.have >= c.qty ? "enough" : "missing"}"><img src="${getItemIconUrl(c.item)}" alt="" />${escapeHtml(c.name)} <b>${c.have}/${c.qty}</b></span>`).join("")}</div>
          <p class="kitchen-effect">⚡ +${r.energy} energia · ${escapeHtml(r.note)}${r.minutes ? ` (${r.minutes + (state.skillNodes[7]?.unlocked ? 60 : 0)} min)` : ""}</p>
          <button class="buy-btn kitchen-cook" data-recipe="${r.id}" ${ready ? "" : "disabled"}>🍳 Preparar prato</button>` : ""}
        </article>`;
      }).join("");
      box.innerHTML = `<div class="modal-header"><h2>🍳 Caderno de Receitas <span class="kitchen-count">${learned}/${state.cookingRecipes.length} descobertas</span></h2><button class="close-btn" id="m-close">Fechar (Esc)</button></div>
        <div class="modal-body kitchen-body"><div class="kitchen-intro"><div class="kitchen-stove">♨</div><div><b>Cozinha da Fazenda</b><p>Moradores compartilham segredos conforme a amizade cresce. Colha, cuide dos animais e cozinhe pratos que ajudam nas suas aventuras.</p><small>${atHome ? "Você está em casa. Ingredientes são retirados da mochila." : "Visite sua casa para preparar os pratos."}</small></div></div>
        <div class="kitchen-grid">${cards}</div><p class="kitchen-footnote">Use o prato na barra de itens para comer. Um bônus substitui o anterior e termina ao dormir.</p></div>`;
      box.querySelector("#m-close").onclick = closeAllModals;
      box.querySelectorAll(".kitchen-cook").forEach((button) => {
        button.onclick = () => {
          if (wasm.cook_recipe(Number(button.dataset.recipe))) {
            readStateFromWasm();
            saveToBrowser();
          } else readStateFromWasm();
          lastModalSignature = "";
          syncHud();
        };
      });
      return;
    }

    if (mode === "dialogue") {
      const npc = state.npcs[state.dialogueNpc];
      const mood = npc.hearts >= 6 ? 2 : npc.hearts >= 2 ? 1 : 0;
      const giftables = state.inv
        .map((s, idx) => ({ ...s, idx }))
        .filter((s) => s.id >= 30 || s.id === 80 || s.id === 81);

      box.innerHTML = `
        <div class="modal-header">
          <h2>💬 ${npc.name} <span style="font-size:13px; font-weight:600; opacity:0.9;">• ${npc.role}</span></h2>
          <button class="close-btn" id="m-close">Fechar (Esc)</button>
        </div>
        <div class="modal-body">
          <div class="dialogue-layout">
            <img class="pixel-portrait" src="${getPortraitUrl(npc.id, mood)}" alt="${npc.name}" />
            <div style="flex:1;">
              ${npc.romance ? `<div class="hearts-row">${formatHearts(npc.hearts)} <b>(${npc.hearts}/10 • Coração ${npc.heartColor} • ${npc.status})</b></div>` : ""}
              <p style="font-size:15px; font-weight:700; margin:8px 0; line-height:1.45;">"${state.dialogueText}"</p>
              ${state.dialogueSub ? `<div class="badge-season" style="font-size:12px; padding:4px 8px;">${state.dialogueSub}</div>` : ""}
              ${npc.romance ? `<div class="shop-meta" style="margin-top:6px;">💝 <b>Presentes Favoritos:</b> ${npc.loves}</div>` : ""}
            </div>
          </div>
          ${
            npc.romance
              ? `<div>
                  <div style="font-weight:800; font-size:13px; margin-bottom:6px;">🎁 Entregar Presente / Buquê / Pena Azul da Mochila:</div>
                  ${
                    giftables.length === 0
                      ? `<div class="shop-meta">Colha plantações, ovos, flores ou compre bolos/Buquê/Pena Azul nas lojas para presentear ${npc.name}!</div>`
                      : `<div style="display:flex; flex-wrap:wrap; gap:6px;">
                          ${giftables
                            .map(
                              (g) => `
                            <button class="hud-btn gift-pick-btn" data-slot="${g.idx}" style="display:flex; align-items:center; gap:6px;">
                              <img src="${getItemIconUrl(g.id)}" style="width:20px;height:20px;image-rendering:pixelated;" />
                              <span>Dar ${g.name} (${g.count})</span>
                            </button>`
                            )
                            .join("")}
                        </div>`
                  }
                </div>`
              : ""
          }
        </div>
      `;
      box.querySelector("#m-close").onclick = closeAllModals;
      box.querySelectorAll(".gift-pick-btn").forEach((btn) => {
        btn.onclick = () => {
          wasm.gift_dialogue_npc(Number(btn.dataset.slot));
          readStateFromWasm();
          syncHud();
        };
      });
      return;
    }

    if (mode.startsWith("shop_")) {
      renderVendorModal(box, Number(mode.split("_")[1]));
      return;
    }

    if (mode === "romance") {
      renderRomanceModal(box);
      return;
    }

    if (mode === "bag") {
      renderBagModal(box);
      return;
    }

    if (mode === "skills") {
      renderSkillsModal(box);
      return;
    }

    if (mode === "decor") {
      renderDecorModal(box);
      return;
    }

    if (mode === "mine") {
      renderMineModal(box);
      return;
    }

    if (mode === "profiles") {
      renderProfilesModal(box);
      return;
    }

    if (mode === "map") {
      renderMapModal(box);
    }
  }

  function renderSellGridHtml() {
    const sellables = state.inv
      .map((s, idx) => ({ ...s, idx }))
      .filter((s) => s.id >= 10 && s.sell > 0 && s.count > 0);
    if (sellables.length === 0) {
      return `<div class="shop-meta" style="padding:14px;">Você não possui colheitas ou produtos vendáveis na mochila no momento.</div>`;
    }
    return `<div class="shop-grid">
      ${sellables
        .map(
          (s) => `
        <div class="shop-card">
          <div class="shop-card-top">
            <img src="${getItemIconUrl(s.id)}" alt="${s.name}" />
            <div>
              <div class="shop-title">${s.name} (x${s.count})</div>
              <div class="shop-meta">Valor unitário: <b>${s.sell}g</b></div>
            </div>
          </div>
          <div class="shop-actions">
            <button class="buy-btn sell-btn" data-slot="${s.idx}" data-all="0">Vender 1 (+${s.sell}g)</button>
            ${
              s.count > 1
                ? `<button class="buy-btn secondary sell-btn" data-slot="${s.idx}" data-all="1">Tudo (+${s.sell * s.count}g)</button>`
                : ""
            }
          </div>
        </div>`
        )
        .join("")}
    </div>`;
  }

  function bindSellButtons(box) {
    box.querySelectorAll(".sell-btn").forEach((btn) => {
      btn.onclick = () => {
        wasm.shop_sell_slot(Number(btn.dataset.slot), Number(btn.dataset.all));
        readStateFromWasm();
        syncHud();
      };
    });
  }

  function renderVendorModal(box, shopId) {
    const vendorMap = {
      1: { npcId: 5, title: "🌱 Armazém Geral do Jeff • 12 Sementes & Romance", greet: "Temos todas as 12 sementes para sua fazenda! Culturas na estação ideal rendem +30% de ouro!" },
      2: { npcId: 6, title: "🐄 Rancho Yodel do Barley • Vacas, Galinhas & Ovelhas", greet: "Cuide bem das suas Vacas, Galinhas e Ovelhas! Dê carinho e Feno todos os dias!" },
      3: { npcId: 7, title: "⚒️ Ferraria do Saibara • Melhoria das 5 Ferramentas", greet: "Aprimore Enxada, Regador, Machado, Picareta e Foice para aumentar o alcance na roça!" },
      4: { npcId: 8, title: "🍰 Pousada & Taverna do Doug • Refeições & Energia", greet: "Pratos quentinhos restauram sua Energia na hora ou conquistam corações na Vila Mineral!" },
    };
    const v = vendorMap[shopId];

    let bodyContent = "";
    if (shopTab === "sell") {
      bodyContent = renderSellGridHtml();
    } else if (shopId === 1) {
      // General Store: 12 seeds + Bouquet + Blue Feather
      bodyContent = `
        <div class="shop-grid">
          ${CROP_CATALOG.map((c) => {
            const isBonus = c.season === state.season;
            return `
              <div class="shop-card">
                <div class="shop-card-top">
                  <img src="${getItemIconUrl(c.cropId)}" alt="${c.crop}" />
                  <div>
                    <div class="shop-title">${c.name}</div>
                    <div class="shop-meta">Cresce: <b>${c.days}d</b> ${c.regrow ? `• 🔄 Rebrota (${c.regrow}d)` : ""} • Venda: ~${c.sell}g</div>
                    ${isBonus ? `<span class="badge-season">⭐ Estação Ideal (+30% Ouro!)</span>` : `<span class="shop-meta">Bônus em: ${c.season}</span>`}
                  </div>
                </div>
                <div class="shop-actions">
                  <button class="buy-btn item-buy" data-id="${c.id}" data-qty="1">x1 (${c.price}g)</button>
                  <button class="buy-btn secondary item-buy" data-id="${c.id}" data-qty="5">x5 (${c.price * 5}g)</button>
                </div>
              </div>`;
          }).join("")}
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(8)}" alt="Vara de Pesca" />
              <div>
                <div class="shop-title">Vara de Pesca 🎣</div>
                <div class="shop-meta">Pesque 8 espécies de peixes e baús no Lago, Rio e Fonte!</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn item-buy" data-id="8" data-qty="1">Comprar (250g)</button>
            </div>
          </div>
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(80)}" alt="Buquê" />
              <div>
                <div class="shop-title">Buquê de Flores 💕</div>
                <div class="shop-meta">Inicia namoro ao entregar com 6+ Corações!</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn item-buy" data-id="80" data-qty="1">Comprar (350g)</button>
            </div>
          </div>
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(81)}" alt="Pena Azul" />
              <div>
                <div class="shop-title">Pena Azul 🪶💍</div>
                <div class="shop-meta">Pedido de casamento oficial com 8+ Corações!</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn item-buy" data-id="81" data-qty="1">Comprar (1000g)</button>
            </div>
          </div>
        </div>`;
    } else if (shopId === 2) {
      // Ranch: Chicken, Cow, Sheep + Fodder + Milker + Shears
      bodyContent = `
        <div class="shop-grid">
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(50)}" alt="Galinha" />
              <div>
                <div class="shop-title">🐔 Comprar Galinha</div>
                <div class="shop-meta">Bota Ovos Frescos (e Ovos Dourados com 4+ ❤️) todas as manhãs!</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn animal-buy" data-kind="0">Adotar Galinha (450g)</button>
            </div>
          </div>
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(52)}" alt="Vaca" />
              <div>
                <div class="shop-title">🐄 Comprar Vaca Leiteira</div>
                <div class="shop-meta">Produz Leite Fresco diariamente usando a Ordenhadeira!</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn animal-buy" data-kind="1">Adotar Vaca (950g)</button>
            </div>
          </div>
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(54)}" alt="Ovelha" />
              <div>
                <div class="shop-title">🐑 Comprar Ovelha Lanuda</div>
                <div class="shop-meta">Produz Lã valiosa a cada 3 dias usando a Tosquiadeira!</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn animal-buy" data-kind="2">Adotar Ovelha (800g)</button>
            </div>
          </div>
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(63)}" alt="Feno" />
              <div>
                <div class="shop-title">Feno / Ração Animal</div>
                <div class="shop-meta">Abasteça o cocho do pasto para manter os animais felizes!</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn item-buy" data-id="63" data-qty="1">x1 (20g)</button>
              <button class="buy-btn secondary item-buy" data-id="63" data-qty="5">x5 (100g)</button>
            </div>
          </div>
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(6)}" alt="Ordenhadeira" />
              <div>
                <div class="shop-title">Ordenhadeira</div>
                <div class="shop-meta">Ferramenta para ordenhar suas vacas.</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn item-buy" data-id="6" data-qty="1">Comprar (250g)</button>
            </div>
          </div>
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(7)}" alt="Tosquiadeira" />
              <div>
                <div class="shop-title">Tosquiadeira</div>
                <div class="shop-meta">Ferramenta para tosquiar lã das ovelhas.</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn item-buy" data-id="7" data-qty="1">Comprar (250g)</button>
            </div>
          </div>
        </div>`;
    } else if (shopId === 3) {
      // Blacksmith: Upgrade 5 Core Tools + Buy Ore
      bodyContent = `
        <div class="shop-grid">
          ${TOOL_NAMES.map((tname, idx) => {
            const cur = state.toolLevels[idx];
            const next = TIER_COSTS[cur + 1];
            return `
              <div class="shop-card">
                <div class="shop-card-top">
                  <img src="${getItemIconUrl(idx + 1)}" alt="${tname}" />
                  <div>
                    <div class="shop-title">${tname} (${TIER_LABELS[cur]})</div>
                    <div class="shop-meta">${
                      next ? `Próximo: <b>${next.label}</b> (${next.gold}g + ${next.ore} Minérios)` : "✨ Nível Máximo (Mithril)!"
                    }</div>
                  </div>
                </div>
                <div class="shop-actions">
                  ${
                    next
                      ? `<button class="buy-btn tool-up" data-idx="${idx}">Aprimorar (${next.gold}g)</button>`
                      : `<span class="badge-season">Mestre</span>`
                  }
                </div>
              </div>`;
          }).join("")}
          <div class="shop-card">
            <div class="shop-card-top">
              <img src="${getItemIconUrl(62)}" alt="Minério" />
              <div>
                <div class="shop-title">Minério Brilhante</div>
                <div class="shop-meta">Usado para forjar melhorias nas suas 5 ferramentas!</div>
              </div>
            </div>
            <div class="shop-actions">
              <button class="buy-btn item-buy" data-id="62" data-qty="1">x1 (110g)</button>
              <button class="buy-btn secondary item-buy" data-id="62" data-qty="2">x2 (220g)</button>
            </div>
          </div>
        </div>`;
    } else {
      // Tavern: Food & Gifts
      const foods = [
        { id: 70, name: "Pão Caseiro", price: 65, desc: "+35 Energia • Amado por Cliff!" },
        { id: 71, name: "Omelete Dourado", price: 120, desc: "+65 Energia • Amado por Ann e Cliff!" },
        { id: 73, name: "Suco da Vinha", price: 130, desc: "+55 Energia • Favorito da Karen!" },
        { id: 72, name: "Bolo de Morango", price: 210, desc: "+90 Energia • Presente amado de Romance!" },
      ];
      bodyContent = `
        <div class="shop-grid">
          ${foods
            .map(
              (f) => `
            <div class="shop-card">
              <div class="shop-card-top">
                <img src="${getItemIconUrl(f.id)}" alt="${f.name}" />
                <div>
                  <div class="shop-title">${f.name}</div>
                  <div class="shop-meta">${f.desc}</div>
                </div>
              </div>
              <div class="shop-actions">
                <button class="buy-btn item-buy" data-id="${f.id}" data-qty="1">Comprar (${f.price}g)</button>
              </div>
            </div>`
            )
            .join("")}
        </div>`;
    }

    box.innerHTML = `
      <div class="modal-header">
        <h2>${v.title}</h2>
        <div style="display:flex; align-items:center; gap:12px;">
          <span style="color:#ffd447; font-weight:900;">🪙 ${state.gold}g</span>
          <button class="close-btn" id="m-close">Fechar (Esc)</button>
        </div>
      </div>
      <div class="modal-body">
        <div class="vendor-banner">
          <img class="pixel-portrait" style="width:72px;height:72px;" src="${getPortraitUrl(v.npcId, 1)}" alt="Vendor" />
          <div style="flex:1;">
            <div style="font-weight:800; font-size:14px;">"${v.greet}"</div>
            <div class="shop-meta" style="margin-top:4px;">Animais na fazenda: <b>${state.animals.length}/14</b> • Ração no cocho: <b>${state.trough}</b></div>
          </div>
        </div>
        <div class="tabs-bar">
          <button class="tab-btn ${shopTab === "buy" ? "active" : ""}" id="tab-buy">🛒 Comprar / Aprimorar</button>
          <button class="tab-btn ${shopTab === "sell" ? "active" : ""}" id="tab-sell">💰 Vender Colheitas & Produtos</button>
        </div>
        ${bodyContent}
      </div>
    `;

    box.querySelector("#m-close").onclick = closeAllModals;
    box.querySelector("#tab-buy").onclick = () => { shopTab = "buy"; lastModalSignature = ""; syncModals(); };
    box.querySelector("#tab-sell").onclick = () => { shopTab = "sell"; lastModalSignature = ""; syncModals(); };

    box.querySelectorAll(".item-buy").forEach((btn) => {
      btn.onclick = () => {
        wasm.shop_buy_item(Number(btn.dataset.id), Number(btn.dataset.qty));
        iconCache.clear();
        readStateFromWasm();
        syncHud();
      };
    });
    box.querySelectorAll(".animal-buy").forEach((btn) => {
      btn.onclick = () => {
        wasm.shop_buy_animal(Number(btn.dataset.kind));
        readStateFromWasm();
        syncHud();
      };
    });
    box.querySelectorAll(".tool-up").forEach((btn) => {
      btn.onclick = () => {
        wasm.shop_upgrade_tool(Number(btn.dataset.idx));
        iconCache.clear();
        readStateFromWasm();
        syncHud();
      };
    });
    bindSellButtons(box);
  }

  function renderRomanceModal(box) {
    const romances = state.npcs.filter((n) => n.romance);
    const vendors = state.npcs.filter((n) => !n.romance);
    box.innerHTML = `
      <div class="modal-header">
        <h2>❤️ Diário de Moradores & Romances • Vila Mineral</h2>
        <button class="close-btn" id="m-close">Fechar (Esc)</button>
      </div>
      <div class="modal-body">
        <div style="font-size:13px; color:#5c3d26;">
          Converse diariamente e entregue presentes favoritos! Aos <b>2, 4, 6 e 8 ❤️</b> ocorrem Eventos de Coração especiais.
          Com <b>6 ❤️</b> entregue o <b>Buquê</b> para namorar, e com <b>8 ❤️</b> a <b>Pena Azul</b> para casar!
        </div>
        <h3 style="margin:4px 0 0; font-size:15px;">💘 Pretendentes de Romance (5)</h3>
        <div class="npc-list">
          ${romances
            .map(
              (n) => `
            <div class="npc-card">
              <img src="${getPortraitUrl(n.id, n.hearts >= 5 ? 2 : 1)}" alt="${n.name}" />
              <div>
                <div style="font-weight:900; font-size:14px;">${n.name} <span class="badge-season">${n.status}</span></div>
                <div class="hearts-row">${formatHearts(n.hearts)}</div>
                <div class="shop-meta">📍 Agora em: <b>${n.location}</b> • Coração: <b>${n.heartColor}</b></div>
                <div class="shop-meta">💝 <b>Ama:</b> ${n.loves}</div>
                <div class="shop-meta" style="margin-top:2px;">${n.bio}</div>
              </div>
            </div>`
            )
            .join("")}
        </div>
        <h3 style="margin:6px 0 0; font-size:15px;">🏪 Comerciantes da Vila Mineral (4)</h3>
        <div class="npc-list">
          ${vendors
            .map(
              (n) => `
            <div class="npc-card">
              <img src="${getPortraitUrl(n.id, 1)}" alt="${n.name}" />
              <div>
                <div style="font-weight:900; font-size:14px;">${n.name}</div>
                <div class="shop-meta"><b>${n.role}</b> • 📍 ${n.location}</div>
                <div class="shop-meta" style="margin-top:4px;">${n.bio}</div>
              </div>
            </div>`
            )
            .join("")}
        </div>
      </div>
    `;
    box.querySelector("#m-close").onclick = closeAllModals;
  }

  function renderBagModal(box) {
    let tabHtml = "";
    if (bagTab === "inv") {
      tabHtml = `
        <div class="shop-meta">Arraste um item para outro slot ou clique nos dois slots para trocar. Use a barra rápida 1–0 para ferramentas e sementes.</div>
        <div class="inv-modal-grid">
          ${state.inv
            .map(
              (s, idx) => `
            <div class="slot-cell inv-swap-cell ${swapSource === idx ? "active" : ""}" data-idx="${idx}" draggable="${!!s.id}" style="width:100%; height:54px;" title="${s.id ? `${s.name} — ${s.desc}` : "Vazio"}">
              <span class="slot-key">${idx < 10 ? (idx === 9 ? "0" : idx + 1) : ""}</span>
              ${s.id ? `<img src="${getItemIconUrl(s.id)}" alt="${s.name}" />` : ""}
              ${s.id && (s.count > 1 || s.id >= 10) ? `<span class="slot-count">${s.count}</span>` : ""}
            </div>`
            )
            .join("")}
        </div>`;
    } else if (bagTab === "crops") {
      tabHtml = `
        <div class="shop-grid">
          ${CROP_CATALOG.map(
            (c) => `
            <div class="shop-card">
              <div class="shop-card-top">
                <img src="${getItemIconUrl(c.cropId)}" alt="${c.crop}" />
                <div>
                  <div class="shop-title">${c.crop}</div>
                  <div class="shop-meta">Semente: ${c.price}g • Venda: <b>${c.sell}g</b></div>
                  <div class="shop-meta">Tempo: ${c.days} dias ${c.regrow ? `• Rebrota a cada ${c.regrow}d` : "• Colheita única"}</div>
                  <span class="badge-season">Melhor estação: ${c.season}</span>
                </div>
              </div>
            </div>`
          ).join("")}
        </div>`;
    } else if (bagTab === "fish") {
      const counts = state.fishCaught || [0, 0, 0, 0, 0, 0, 0, 0];
      tabHtml = `
        <div class="shop-meta">Use a <b>Vara de Pesca (Slot 8)</b> no <b>Lago da Fazenda</b>, <b>Rio da Vila Mineral</b> ou <b>Fonte da Praça</b>!</div>
        <div class="shop-grid">
          ${FISH_CATALOG.map(
            (f, i) => `
            <div class="shop-card">
              <div class="shop-card-top">
                <img src="${getItemIconUrl(f.id)}" alt="${f.name}" />
                <div>
                  <div class="shop-title">${f.name}</div>
                  <div class="shop-meta">Venda: <b>${f.sell}g</b> • +${f.energy}⚡ Energia</div>
                  <div class="shop-meta">📍 ${f.habitat}</div>
                  <span class="badge-season">Pescados: ${counts[i] || 0}</span>
                </div>
              </div>
            </div>`
          ).join("")}
        </div>`;
    } else {
      tabHtml = `
        <div class="shop-meta">Ração disponível nos cochos do pasto: <b>${state.trough} porções</b>. Use Ordenhadeira nas Vacas, Tosquiadeira nas Ovelhas e recolha Ovos das Galinhas!</div>
        <div class="shop-grid">
          ${state.animals
            .map(
              (a) => `
            <div class="shop-card">
              <div class="shop-title">${a.kind === "Vaca" ? "🐄" : a.kind === "Galinha" ? "🐔" : "🐑"} ${a.name} (${a.kind})</div>
              <div class="shop-meta">Afeição: ${"❤️".repeat(a.hearts)}${"🤍".repeat(5 - a.hearts)} (${a.hearts}/5) • 📍 <b>${a.location || "Pasto"}</b></div>
              <div class="shop-meta">${a.fed ? "✅ Alimentado(a) hoje" : "⚠️ Precisa de Feno"} • ${a.ready ? "✨ Produto pronto!" : "Descansando"}</div>
            </div>`
            )
            .join("")}
        </div>`;
    }

    box.innerHTML = `
      <div class="modal-header">
        <h2>🎒 Mochila, Animais, Plantações & Pesca</h2>
        <button class="close-btn" id="m-close">Fechar (Esc)</button>
      </div>
      <div class="modal-body">
        <div class="tabs-bar">
          <button class="tab-btn ${bagTab === "inv" ? "active" : ""}" id="bt-inv">🎒 Mochila (24)</button>
          <button class="tab-btn ${bagTab === "animals" ? "active" : ""}" id="bt-ani">🐄 Rebanho (${state.animals.length})</button>
          <button class="tab-btn ${bagTab === "crops" ? "active" : ""}" id="bt-crops">🌱 12 Plantações</button>
          <button class="tab-btn ${bagTab === "fish" ? "active" : ""}" id="bt-fish">🎣 8 Peixes</button>
        </div>
        ${tabHtml}
      </div>
    `;

    box.querySelector("#m-close").onclick = closeAllModals;
    box.querySelector("#bt-inv").onclick = () => { bagTab = "inv"; lastModalSignature = ""; syncModals(); };
    box.querySelector("#bt-ani").onclick = () => { bagTab = "animals"; lastModalSignature = ""; syncModals(); };
    box.querySelector("#bt-crops").onclick = () => { bagTab = "crops"; lastModalSignature = ""; syncModals(); };
    box.querySelector("#bt-fish").onclick = () => { bagTab = "fish"; lastModalSignature = ""; syncModals(); };

    function finishSwap(idx) {
      if (swapSource === null || swapSource === idx) {
        swapSource = null;
      } else {
        wasm.swap_slots(swapSource, idx);
        wasm.select_slot(idx);
        swapSource = null;
      }
      readStateFromWasm();
      lastModalSignature = "";
      syncHud();
    }

    box.querySelectorAll(".inv-swap-cell").forEach((el) => {
      el.onclick = () => {
        const idx = Number(el.dataset.idx);
        if (swapSource === null) {
          if (!state.inv[idx].id) return;
          swapSource = idx;
          lastModalSignature = "";
          syncModals();
        } else {
          finishSwap(idx);
        }
      };
      el.ondragstart = (e) => {
        const idx = Number(el.dataset.idx);
        if (!state.inv[idx].id) { e.preventDefault(); return; }
        swapSource = idx;
        draggingSlot = true;
        el.classList.add("active");
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", String(idx));
      };
      el.ondragover = (e) => {
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        el.classList.add("drop-target");
      };
      el.ondragleave = () => el.classList.remove("drop-target");
      el.ondrop = (e) => {
        e.preventDefault();
        draggingSlot = false;
        finishSwap(Number(el.dataset.idx));
      };
      el.ondragend = () => {
        draggingSlot = false;
        if (swapSource !== null) {
          swapSource = null;
          lastModalSignature = "";
          syncModals();
        }
      };
    });
  }

  function renderSkillsModal(box) {
    const icons = ["🌱", "🎣", "🍳", "⛏️"];
    const techIcons = ["🌾", "💧", "🧺", "⚙️", "🎯", "🎁", "🐟", "🍲", "🔎", "🪜", "💎"];
    const visibleNodes = state.skillNodes.filter((node) => node.skill === skillTab);
    const connections = visibleNodes.filter((node) => node.prerequisite >= 0).map((node) => {
      const parent = state.skillNodes[node.prerequisite];
      const [fromX, fromY] = skillNodePositions[parent.id];
      const [toX, toY] = skillNodePositions[node.id];
      const x1 = fromX + 268, y1 = fromY + 75, x2 = toX, y2 = toY + 75;
      const status = parent.unlocked && node.unlocked ? "unlocked" : parent.unlocked ? "available" : "locked";
      return `<path class="skill-link ${status}" d="M ${x1} ${y1} C ${x1 + 70} ${y1}, ${x2 - 70} ${y2}, ${x2} ${y2}" />`;
    }).join("");
    const nodes = visibleNodes.map((node) => {
      const [x, y] = skillNodePositions[node.id];
      const skill = state.skills[node.skill];
      const prereq = node.prerequisite < 0 || state.skillNodes[node.prerequisite].unlocked;
      const eligible = !node.unlocked && state.skillPoints > 0 && skill.level >= node.level && prereq;
      const ready = !node.unlocked && skill.level >= node.level && prereq;
      const status = node.unlocked ? "unlocked" : ready ? "available" : "locked";
      const reason = node.unlocked ? "✓ Aprendida" : skill.level < node.level ? `Requer nível ${node.level}` : !prereq ? `Requer ${state.skillNodes[node.prerequisite].name}` : state.skillPoints === 0 ? "Falta 1 ponto" : "Aprender · 1 ponto";
      return `<article class="skill-tech-node ${status}" style="left:${x}px; top:${y}px;" aria-label="${node.name}: ${reason}">
        <div class="skill-tech-head"><span class="skill-tech-icon">${techIcons[node.id]}</span><div><div class="skill-tech-level">${skill.name} · Nível ${node.level}</div><div class="skill-tech-title">${node.name}</div></div></div>
        <div class="skill-tech-description">${node.description}</div>
        <button class="skill-tech-action skill-unlock" data-id="${node.id}" ${eligible ? "" : "disabled"}>${reason}</button>
      </article>`;
    }).join("");
    const recipes = state.recipes.map((recipe) => {
      const unlocked = state.skillNodes[recipe.node].unlocked;
      const affordable = recipe.costs.every((cost) => cost.have >= cost.qty);
      return `<div class="skill-recipe ${unlocked ? "unlocked" : "locked"}">
        <div class="skill-node-title"><img class="skill-item-icon" src="${getItemIconUrl(recipe.item)}" alt="" /> ${recipe.name}</div>
        <div class="shop-meta">${recipe.costs.map((cost) => `${cost.name}: ${cost.have}/${cost.qty}`).join(" · ")}</div>
        <button class="buy-btn skill-craft" data-id="${recipe.id}" ${unlocked && affordable ? "" : "disabled"}>${unlocked ? affordable ? "Fabricar" : "Materiais insuficientes" : "Requer habilidade"}</button>
      </div>`;
    }).join("");
    box.innerHTML = `
      <div class="modal-header"><h2>✦ Árvore de Habilidades</h2><button class="close-btn" id="m-close">Fechar (Esc)</button></div>
      <div class="modal-body skill-modal-body">
        <div class="skill-topline"><div class="skill-points-banner">✦ ${state.skillPoints} ponto${state.skillPoints === 1 ? "" : "s"} ${state.skillPoints === 1 ? "disponível" : "disponíveis"}</div><span>Cada nível conquistado concede 1 ponto</span></div>
        <div class="skill-tracks" role="tablist" aria-label="Trilhas de habilidades">
          ${state.skills.map((skill, i) => {
            const start = skill.level <= 1 ? 0 : 25 * (skill.level - 1) * skill.level;
            const percent = skill.level >= 10 ? 100 : Math.min(100, Math.max(0, (skill.xp - start) / (skill.nextXp - start) * 100));
            return `<button class="skill-track skill-track-tab ${skillTab === i ? "active" : ""}" data-skill="${i}" role="tab" aria-selected="${skillTab === i}">
              <b>${icons[i]} ${skill.name} <span>Nv. ${skill.level}</span></b>
              <div class="skill-xp-track"><div style="width:${percent}%"></div></div>
              <small>${i === 2 ? "Cozinha em desenvolvimento" : skill.level >= 10 ? "Nível máximo" : `${skill.xp} / ${skill.nextXp} XP`}</small>
            </button>`;
          }).join("")}
        </div>
        <div class="skill-tree-toolbar"><span>⟵ Arraste a árvore para explorar as habilidades ⟶</span><div><button class="skill-tree-arrow" data-direction="-1" aria-label="Ver habilidades anteriores">◀</button><button class="skill-tree-arrow" data-direction="1" aria-label="Ver próximas habilidades">▶</button></div></div>
        <div class="skill-tree-viewport" id="skill-tree-viewport" tabindex="0" role="region" aria-label="Árvore de ${state.skills[skillTab].name}, arraste ou use as setas para navegar">
          <div class="skill-tree-canvas">
            <div class="skill-stage" style="left:45px">I · Fundamentos</div><div class="skill-stage" style="left:450px">II · Especialização</div><div class="skill-stage" style="left:855px">III · Mestria</div>
            <svg class="skill-tree-links" viewBox="0 0 1200 520" aria-hidden="true">${connections}</svg>
            ${nodes}
            ${skillTab === 2 ? `<div class="skill-future-note">Converse com moradores para aprender receitas. Veja o caderno de receitas com C.</div>` : ""}
          </div>
        </div>
        ${skillTab === 0 ? `<section class="skill-workshop"><h3>🔨 Oficina da Fazenda</h3><p>Fabrique, equipe na mochila e coloque na grama. Use a picareta para recolher.</p><div class="skill-recipe-grid">${recipes}</div></section>` : ""}
      </div>`;
    box.querySelector("#m-close").onclick = closeAllModals;
    box.querySelectorAll(".skill-track-tab").forEach((button) => {
      button.onclick = () => {
        skillTab = Number(button.dataset.skill);
        lastModalSignature = "";
        syncModals();
      };
    });
    const viewport = box.querySelector("#skill-tree-viewport");
    const currentSkillTab = skillTab;
    viewport.scrollLeft = skillTreeScroll[currentSkillTab];
    viewport.addEventListener("scroll", () => { skillTreeScroll[currentSkillTab] = viewport.scrollLeft; });
    let drag = null;
    let suppressClick = false;
    viewport.addEventListener("pointerdown", (event) => {
      if (event.pointerType !== "mouse" || event.button !== 0) return;
      drag = { pointerId: event.pointerId, x: event.clientX, scroll: viewport.scrollLeft, moved: false };
    });
    viewport.addEventListener("pointermove", (event) => {
      if (!drag || drag.pointerId !== event.pointerId) return;
      const distance = event.clientX - drag.x;
      if (!drag.moved && Math.abs(distance) < 6) return;
      if (!drag.moved) viewport.setPointerCapture(event.pointerId);
      drag.moved = true;
      viewport.classList.add("dragging");
      viewport.scrollLeft = drag.scroll - distance;
      event.preventDefault();
    });
    const endDrag = () => {
      if (drag?.moved) {
        suppressClick = true;
        setTimeout(() => { suppressClick = false; }, 0);
      }
      drag = null;
      viewport.classList.remove("dragging");
    };
    viewport.addEventListener("pointerup", endDrag);
    viewport.addEventListener("pointercancel", endDrag);
    viewport.addEventListener("click", (event) => {
      if (!suppressClick) return;
      event.preventDefault();
      event.stopPropagation();
      suppressClick = false;
    }, true);
    box.querySelectorAll(".skill-tree-arrow").forEach((button) => {
      button.onclick = () => viewport.scrollBy({ left: Number(button.dataset.direction) * 380, behavior: "smooth" });
    });
    box.querySelectorAll(".skill-unlock").forEach((button) => {
      button.onclick = () => {
        wasm.unlock_skill(Number(button.dataset.id));
        readStateFromWasm();
        saveToBrowser();
        syncHud();
      };
    });
    box.querySelectorAll(".skill-craft").forEach((button) => {
      button.onclick = () => {
        wasm.craft_item(Number(button.dataset.id));
        readStateFromWasm();
        saveToBrowser();
        syncHud();
      };
    });
  }

  function renderDecorModal(box) {
    const offers = [
      { id: 120, name: "Caminho de Pedra", area: "Fazenda", price: 35, count: 5 },
      { id: 121, name: "Cerca de Jardim", area: "Fazenda", price: 45, count: 3 },
      { id: 122, name: "Tapete Floral", area: "Casa", price: 120, count: 1 },
      { id: 123, name: "Mesa Rústica", area: "Casa", price: 180, count: 1 },
      { id: 124, name: "Vaso de Flores", area: "Casa", price: 95, count: 1 },
      { id: 125, name: "Luminária Aconchegante", area: "Casa", price: 150, count: 1 },
    ];
    const upgradePrice = [300, 800][state.houseLevel];
    box.innerHTML = `
      <div class="modal-header"><h2>🎨 Ateliê de Decoração</h2><button class="close-btn" id="m-close">Fechar (Esc)</button></div>
      <div class="modal-body decor-body">
        <div class="decor-intro"><b>🏡 Dê seu estilo ao Vale Verde</b><span>Compre peças, equipe pela Mochila (I) e clique em um espaço livre perto de você. Recolha com a picareta.</span><strong>🪙 ${state.gold}g</strong></div>
        <div class="decor-section-heading">🌿 Jardim e caminhos <small>Coloque na grama da fazenda</small></div>
        <div class="decor-grid">${offers.filter((offer) => offer.area === "Fazenda").map((offer) => `
          <div class="decor-card"><img src="${getItemIconUrl(offer.id)}" alt="" /><div><b>${offer.name}</b><small>${offer.count} peça${offer.count > 1 ? "s" : ""} · ${offer.price}g</small></div><button class="buy-btn decor-buy" data-item="${offer.id}" ${state.gold < offer.price ? "disabled" : ""}>Comprar</button></div>`).join("")}</div>
        <div class="decor-section-heading">🪴 Interior da casa <small>Coloque no piso livre</small></div>
        <div class="decor-grid">${offers.filter((offer) => offer.area === "Casa").map((offer) => `
          <div class="decor-card"><img src="${getItemIconUrl(offer.id)}" alt="" /><div><b>${offer.name}</b><small>${offer.price}g</small></div><button class="buy-btn decor-buy" data-item="${offer.id}" ${state.gold < offer.price ? "disabled" : ""}>Comprar</button></div>`).join("")}</div>
        <div class="decor-section-heading">🏠 Reforma da casa <small>Melhore a fachada e escolha a cor do telhado</small></div>
        <div class="decor-house"><div><b>Nível ${state.houseLevel + 1} de 3</b><span>${["Casa clássica", "Varanda e floreiras", "Janelas de sótão e acabamento especial"][state.houseLevel]}</span></div><button class="buy-btn decor-upgrade" ${upgradePrice === undefined || state.gold < upgradePrice ? "disabled" : ""}>${upgradePrice === undefined ? "Reforma completa" : `Reformar · ${upgradePrice}g`}</button></div>
        <div class="decor-styles" aria-label="Cor do telhado">${["Terracota", "Azul", "Rosa"].map((name, i) => `<button class="decor-style ${state.houseStyle === i ? "active" : ""}" data-style="${i}" aria-pressed="${state.houseStyle === i}"><span class="decor-swatch style-${i}"></span>${name}</button>`).join("")}</div>
      </div>`;
    box.querySelector("#m-close").onclick = closeAllModals;
    box.querySelectorAll(".decor-buy").forEach((button) => button.onclick = () => {
      wasm.buy_decoration(Number(button.dataset.item));
      readStateFromWasm(); saveToBrowser(); syncHud();
    });
    box.querySelector(".decor-upgrade").onclick = () => {
      wasm.upgrade_house();
      readStateFromWasm(); saveToBrowser(); syncHud();
    };
    box.querySelectorAll(".decor-style").forEach((button) => button.onclick = () => {
      wasm.set_house_style(Number(button.dataset.style));
      readStateFromWasm(); saveToBrowser(); syncHud();
    });
  }

  function renderMineModal(box) {
    const canTravel = state.mapIdx === 10 || state.mapIdx === 9;
    const checkpoints = [1];
    for (let floor = 5; floor <= state.mineDeepest; floor += 5) checkpoints.push(floor);
    box.innerHTML = `
      <div class="modal-header"><h2>⛏️ Mina do Vale · 100 andares</h2><button class="close-btn" id="m-close">Fechar (Esc)</button></div>
      <div class="modal-body mine-modal-body">
        <div class="mine-summary"><b>Profundidade alcançada: ${state.mineDeepest}/100</b><span>${state.mapIdx === 9 ? `Andar atual: ${state.mineFloor} · ${state.mineBiome}` : "Atravesse a vila até a Montanha da Mina e siga a trilha até a caverna"}</span></div>
        <div class="mine-guide"><div><b>1 · Minere</b><span>Equipe a picareta e use Espaço ou clique nas rochas. Minérios, gemas e cristais ficam mais valiosos nas profundezas.</span></div><div><b>2 · Revele a escada</b><span>Quebre ${state.mineNeeded} rochas no andar. A escada fica no sudeste. Cogumelos recuperam energia.</span></div><div><b>3 · Conquiste marcos</b><span>A cada 5 andares, um ponto do elevador. A cada 10, um baú único com recursos, ouro e energia.</span></div></div>
        <h3>🪜 Elevador descoberto</h3>
        <p class="mine-note">Use o elevador na montanha ou dentro da mina. Os andares explorados permanecem disponíveis neste save.</p>
        <div class="mine-checkpoints">${checkpoints.map((floor) => `<button class="mine-floor-btn" data-floor="${floor}" ${canTravel ? "" : "disabled"}>${floor === 1 ? "Entrada · 1" : `Andar ${floor}`}</button>`).join("")}</div>
        ${state.mapIdx === 9 ? `<button class="buy-btn mine-exit-btn" id="mine-exit">⬆ Voltar à Montanha da Mina</button>` : ""}
        ${!canTravel ? `<p class="mine-note">Vá até a Montanha da Mina para usar o elevador.</p>` : ""}
      </div>`;
    box.querySelector("#m-close").onclick = closeAllModals;
    box.querySelectorAll(".mine-floor-btn").forEach((button) => {
      button.onclick = () => {
        if (wasm.mine_travel(Number(button.dataset.floor)) !== 1) return;
        customModal = null;
        saveToBrowser();
        readStateFromWasm();
        syncHud();
      };
    });
    const exit = box.querySelector("#mine-exit");
    if (exit) exit.onclick = () => {
      wasm.mine_travel(0);
      customModal = null;
      saveToBrowser();
      readStateFromWasm();
      syncHud();
    };
  }

  function renderProfilesModal(box) {
    const active = saveStore.active();
    const profiles = saveStore.list();
    box.innerHTML = `
      <div class="modal-header"><h2>👤 Fazendas salvas neste navegador</h2><button class="close-btn" id="m-close">Fechar (Esc)</button></div>
      <div class="modal-body profiles-modal-body">
        <p>Cada fazenda tem progresso independente neste navegador. O jogo salva automaticamente e também pelo botão Salvar.</p>
        <div class="profile-list">${profiles.map((profile) => `<div class="profile-card ${profile.id === active.id ? "active" : ""}"><div><b>🏡 ${escapeHtml(profile.name)}</b><small>${profile.hasSave ? `Último save: ${new Date(profile.updatedAt).toLocaleString("pt-BR")}` : "Nova fazenda"}</small></div><button class="buy-btn profile-select" data-id="${escapeHtml(profile.id)}" ${profile.id === active.id ? "disabled" : ""}>${profile.id === active.id ? "Em jogo" : "Jogar"}</button></div>`).join("")}</div>
        <form id="profile-create" class="profile-create"><label for="profile-name">Nova fazenda</label><input id="profile-name" name="name" maxlength="24" placeholder="Nome da fazenda" required /><button class="buy-btn" type="submit">Criar e jogar</button></form>
        <p id="profile-error" class="profile-error" ${saveError ? "" : "hidden"}>${escapeHtml(saveError)}</p>
        <small>Os saves ficam apenas neste navegador e neste dispositivo. Use o mesmo perfil do navegador para continuar.</small>
      </div>`;
    box.querySelector("#m-close").onclick = closeAllModals;
    box.querySelectorAll(".profile-select").forEach((button) => {
      button.onclick = () => {
        if (!saveToBrowser()) {
          box.querySelector("#profile-error").hidden = false;
          box.querySelector("#profile-error").textContent = saveError;
          return;
        }
        saveStore.select(button.dataset.id);
        wasm.init_game();
        loadFromBrowser();
        customModal = null;
        lastModalSignature = "";
        readStateFromWasm();
        syncHud();
      };
    });
    box.querySelector("#profile-create").onsubmit = (event) => {
      event.preventDefault();
      try {
        if (!saveToBrowser()) throw new Error(saveError);
        saveStore.create(box.querySelector("#profile-name").value);
        wasm.init_game();
        saveToBrowser();
        customModal = null;
        lastModalSignature = "";
        readStateFromWasm();
        syncHud();
      } catch (error) {
        const el = box.querySelector("#profile-error");
        el.hidden = false;
        el.textContent = error.message;
      }
    };
  }

  function renderMapModal(box) {
    box.innerHTML = `
      <div class="modal-header">
        <h2>🗺️ Atlas do Vale Verde</h2>
        <button class="close-btn" id="m-close">Fechar (Esc)</button>
      </div>
      <div class="modal-body atlas-body">
        <div class="atlas-topline"><span>✦ UM VALE INTEIRO PARA EXPLORAR ✦</span><span>OESTE → LESTE</span></div>
        <div class="atlas-scroll" aria-label="Mapa ilustrado da fazenda, vila e montanha; deslize para os lados em telas pequenas">
          <div class="atlas-stage" role="img" aria-label="Fazenda a oeste, Vila Mineral no centro e Montanha da Mina a leste, ligadas por estrada">
            <canvas id="atlas-canvas" width="528" height="204" aria-hidden="true"></canvas>
            <div id="atlas-player" class="atlas-player" aria-hidden="true"><canvas width="12" height="16"></canvas><span>VOCÊ</span></div>
          </div>
        </div>
        <div class="atlas-current"><span class="atlas-current-pin">◆</span><div><small>VOCÊ ESTÁ AQUI</small><strong id="atlas-location"></strong></div><span id="atlas-floor" class="atlas-floor" hidden></span></div>
        <div class="atlas-places">
          <div class="atlas-place" data-region="farm"><b>🏡 Fazenda Vale Verde</b><span>Casa, plantações, pasto, poço e lago.</span><small>Saída para a vila →</small></div>
          <div class="atlas-place" data-region="town"><b>⛲ Vila Mineral</b><span>Armazém, rancho, ferraria, pousada e praça.</span><small>← Fazenda · Montanha →</small></div>
          <div class="atlas-place" data-region="mountain"><b>⛰️ Montanha da Mina</b><span>Trilha, nascente e entrada da caverna.</span><small>← Vila · Mina no fim da trilha</small></div>
        </div>
        <div class="atlas-footer"><span>✨ O personagem mostra sua posição atual. Em interiores, aparece sobre o prédio correspondente.</span><button class="buy-btn secondary" id="btn-sleep-shortcut">🌙 Dormir agora</button></div>
      </div>
    `;
    FazendinhaMapArt.draw(box.querySelector("#atlas-canvas"), state.houseStyle);
    FazendinhaMapArt.drawPlayer(box.querySelector("#atlas-player canvas"));
    updateMapMarker(box);
    const atlasScroll = box.querySelector(".atlas-scroll");
    const spot = FazendinhaMapArt.locate(state);
    atlasScroll.scrollLeft = spot.x / FazendinhaMapArt.WIDTH * atlasScroll.scrollWidth - atlasScroll.clientWidth / 2;
    box.querySelector("#m-close").onclick = closeAllModals;
    box.querySelector("#btn-sleep-shortcut").onclick = () => {
      customModal = null;
      wasm.sleep_now();
      readStateFromWasm();
      syncHud();
    };
  }

  function updateMapMarker(box) {
    const marker = box.querySelector("#atlas-player");
    if (!marker || !state) return;
    const spot = FazendinhaMapArt.locate(state);
    marker.style.left = `${spot.x / FazendinhaMapArt.WIDTH * 100}%`;
    marker.style.top = `${spot.y / FazendinhaMapArt.HEIGHT * 100}%`;
    box.querySelector("#atlas-location").textContent = state.map;
    box.querySelectorAll(".atlas-place").forEach((place) => place.classList.toggle("current", place.dataset.region === spot.region));
    const floor = box.querySelector("#atlas-floor");
    floor.hidden = state.mapIdx !== 9;
    if (!floor.hidden) floor.textContent = `ANDAR ${state.mineFloor} / 100`;
  }

  // --- Input Handling ---
  const keys = new Set();
  let reelByKey = false;
  let reelByMouse = false;
  function updateReelHold() {
    if (wasm) wasm.set_reel_hold(reelByKey || reelByMouse ? 1 : 0);
  }
  function updateInputMask() {
    let mask = 0;
    if (keys.has("KeyW") || keys.has("ArrowUp")) mask |= 1;
    if (keys.has("KeyS") || keys.has("ArrowDown")) mask |= 2;
    if (keys.has("KeyA") || keys.has("ArrowLeft")) mask |= 4;
    if (keys.has("KeyD") || keys.has("ArrowRight")) mask |= 8;
    if (wasm) wasm.set_input(mask);
  }

  window.addEventListener("keydown", (e) => {
    if (e.target instanceof HTMLInputElement) {
      if (e.code === "Escape") {
        e.preventDefault();
        if (menuMode) menuBack();
        else closeAllModals();
      }
      return;
    }
    if (["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Space"].includes(e.code)) {
      e.preventDefault();
    }
    if (menuMode) {
      if (e.code === "Escape") menuBack();
      return;
    }
    if (!wasm || !gameStarted) return;
    audio.ensure();
    if (e.code === "Escape") {
      if (customModal || state?.morning || state?.dialogueNpc >= 0 || state?.activeShop > 0 || state?.kitchenOpen) closeAllModals();
      else showMenu("pause", "pause");
      return;
    }
    if (e.code === "KeyI") {
      if (e.repeat) return;
      customModal = customModal === "bag" ? null : "bag";
      wasm.close_modals();
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code === "KeyH") {
      if (e.repeat) return;
      customModal = customModal === "skills" ? null : "skills";
      wasm.close_modals();
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code === "KeyB") {
      if (e.repeat) return;
      customModal = customModal === "decor" ? null : "decor";
      wasm.close_modals();
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code === "KeyC") {
      if (e.repeat) return;
      customModal = customModal === "kitchen" ? null : "kitchen";
      wasm.close_modals();
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code === "KeyR") {
      customModal = customModal === "romance" ? null : "romance";
      wasm.close_modals();
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code === "KeyM") {
      customModal = customModal === "map" ? null : "map";
      wasm.close_modals();
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code === "KeyG") {
      if (e.repeat) return;
      customModal = customModal === "mine" ? null : "mine";
      wasm.close_modals();
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code.startsWith("Digit")) {
      const d = Number(e.code.replace("Digit", ""));
      const slot = d === 0 ? 9 : d - 1;
      wasm.select_slot(slot);
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code === "KeyE" && !e.repeat) {
      if (customModal) {
        closeAllModals();
      } else {
        wasm.press_interact();
        readStateFromWasm();
        syncHud();
      }
      return;
    }
    if (e.code === "Space") {
      if (wasm && wasm.fishing_mode() === 3) {
        reelByKey = true;
        updateReelHold();
        return;
      }
      if (!e.repeat) {
        if (state && (state.morning || state.dialogueNpc >= 0)) {
          closeAllModals();
        } else if (!customModal) {
          wasm.press_action();
          readStateFromWasm();
          syncHud();
        }
      }
      return;
    }
    keys.add(e.code);
    updateInputMask();
  });

  window.addEventListener("keyup", (e) => {
    if (e.code === "Space") {
      reelByKey = false;
      updateReelHold();
    }
    keys.delete(e.code);
    updateInputMask();
  });

  window.addEventListener("mouseup", () => {
    reelByMouse = false;
    updateReelHold();
  });

  window.addEventListener("blur", () => {
    reelByKey = false;
    reelByMouse = false;
    updateReelHold();
    keys.clear();
    updateInputMask();
  });

  function eventToPixel(e) {
    const rect = canvas.getBoundingClientRect();
    const scaleX = 480 / rect.width;
    const scaleY = 270 / rect.height;
    // Account for object-fit: contain letterboxing!
    const aspectCanvas = 480 / 270;
    const aspectRect = rect.width / rect.height;
    let drawW = rect.width;
    let drawH = rect.height;
    let offX = 0;
    let offY = 0;
    if (aspectRect > aspectCanvas) {
      drawW = rect.height * aspectCanvas;
      offX = (rect.width - drawW) / 2;
    } else {
      drawH = rect.width / aspectCanvas;
      offY = (rect.height - drawH) / 2;
    }
    const sx = Math.floor(((e.clientX - rect.left - offX) / drawW) * 480);
    const sy = Math.floor(((e.clientY - rect.top - offY) / drawH) * 270);
    return { sx, sy };
  }

  canvas.addEventListener("mousemove", (e) => {
    if (!wasm || menuMode) return;
    const { sx, sy } = eventToPixel(e);
    wasm.set_hover_pixel(sx, sy);
  });

  canvas.addEventListener("mousedown", (e) => {
    if (!wasm || menuMode) return;
    audio.ensure();
    const fmode = wasm.fishing_mode();
    if (fmode === 3 && e.button === 0) {
      reelByMouse = true;
      updateReelHold();
      return;
    }
    if ((fmode === 1 || fmode === 2) && e.button === 0) {
      wasm.press_action();
      readStateFromWasm();
      syncHud();
      return;
    }
    const { sx, sy } = eventToPixel(e);
    if (sx < 0 || sy < 0 || sx >= 480 || sy >= 270) return;
    wasm.click_canvas(sx, sy, e.button === 2 ? 1 : 0);
    readStateFromWasm();
    syncHud();
  });

  document.getElementById("fishing-widget").addEventListener("mousedown", (e) => {
    if (e.button === 0 && wasm && wasm.fishing_mode() === 3) {
      e.preventDefault();
      reelByMouse = true;
      updateReelHold();
    }
  });

  function syncFishingWidget() {
    const widget = document.getElementById("fishing-widget");
    const mode = wasm.fishing_mode();
    if (mode !== 3) {
      if (!widget.hidden) widget.hidden = true;
      return;
    }
    widget.hidden = false;
    const barPos = wasm.fishing_bar_pos();
    const barSize = wasm.fishing_bar_size();
    const fishPos = wasm.fishing_fish_pos();
    const prog = wasm.fishing_progress();
    const tState = wasm.fishing_treasure_state();
    const fishItem = wasm.fishing_fish_item();

    const barEl = document.getElementById("fish-catch-bar");
    barEl.style.bottom = `${barPos * 100}%`;
    barEl.style.height = `${barSize * 100}%`;
    const onFish = fishPos >= barPos - 0.03 && fishPos <= barPos + barSize + 0.03;
    barEl.classList.toggle("on-fish", onFish);

    const fishEl = document.getElementById("fish-target-icon");
    const iconUrl = getItemIconUrl(fishItem);
    if (fishEl.dataset.src !== iconUrl) {
      fishEl.src = iconUrl;
      fishEl.dataset.src = iconUrl;
    }
    fishEl.style.bottom = `${fishPos * 100}%`;

    const trEl = document.getElementById("fish-treasure");
    if (tState < 0) {
      trEl.hidden = true;
    } else if (tState > 1.5) {
      trEl.hidden = false;
      trEl.textContent = "✨";
    } else {
      trEl.hidden = false;
      trEl.textContent = "🎁";
      trEl.style.bottom = `${tState * 100}%`;
    }

    document.getElementById("fish-prog-fill").style.height = `${Math.max(2, prog * 100)}%`;
  }

  canvas.addEventListener("contextmenu", (e) => e.preventDefault());

  window.addEventListener("wheel", (e) => {
    if (!wasm || menuMode || customModal || (state && state.activeShop > 0)) return;
    const dir = e.deltaY > 0 ? 1 : -1;
    const next = ((state ? state.selected : 0) + dir + 10) % 10;
    wasm.select_slot(next);
    readStateFromWasm();
    syncHud();
  });

  // Top-left buttons
  document.getElementById("btn-bag").onclick = () => {
    audio.ensure();
    customModal = customModal === "bag" ? null : "bag";
    wasm.close_modals();
    readStateFromWasm();
    syncHud();
  };
  document.getElementById("btn-skills").onclick = () => {
    audio.ensure();
    customModal = customModal === "skills" ? null : "skills";
    wasm.close_modals();
    readStateFromWasm();
    syncHud();
  };
  document.getElementById("btn-decor").onclick = () => {
    audio.ensure();
    customModal = customModal === "decor" ? null : "decor";
    wasm.close_modals();
    readStateFromWasm();
    syncHud();
  };
  document.getElementById("btn-kitchen").onclick = () => {
    audio.ensure();
    customModal = customModal === "kitchen" ? null : "kitchen";
    wasm.close_modals();
    readStateFromWasm();
    syncHud();
  };
  document.getElementById("btn-romance").onclick = () => {
    audio.ensure();
    customModal = customModal === "romance" ? null : "romance";
    wasm.close_modals();
    readStateFromWasm();
    syncHud();
  };
  document.getElementById("btn-map").onclick = () => {
    audio.ensure();
    customModal = customModal === "map" ? null : "map";
    wasm.close_modals();
    readStateFromWasm();
    syncHud();
  };
  document.getElementById("btn-mine").onclick = () => {
    audio.ensure();
    customModal = customModal === "mine" ? null : "mine";
    wasm.close_modals();
    readStateFromWasm();
    syncHud();
  };
  document.getElementById("btn-profiles").onclick = () => {
    if (!saveStore) return;
    showMenu("slots-load", "pause");
  };
  document.getElementById("btn-menu").onclick = () => showMenu("pause", "pause");
  document.getElementById("btn-audio").onclick = (e) => {
    const on = audio.toggle();
    e.currentTarget.textContent = on ? "🎵 Som: ON" : "🔇 Som: OFF";
  };
  document.getElementById("btn-save").onclick = () => {
    audio.ensure();
    const saved = saveToBrowser();
    if (saved) audio.playSfx(8);
    const toastEl = document.getElementById("hud-toast");
    toastEl.hidden = false;
    toastEl.textContent = saved ? `💾 ${saveStore.active().name} salva neste navegador!` : saveError;
    setTimeout(() => { toastEl.hidden = true; }, 2200);
  };

  // --- Boot WebAssembly Engine & Main 60 FPS Loop ---
  async function boot() {
    const resp = await fetch(WASM_URL);
    let result;
    try {
      result = await WebAssembly.instantiateStreaming(resp, {});
    } catch (_) {
      const buf = await (await fetch(WASM_URL)).arrayBuffer();
      result = await WebAssembly.instantiate(buf, {});
    }
    wasm = result.instance.exports;
    wasm.init_game();
    try {
      saveStore = FazendinhaSaves.createStore(window.localStorage);
      saveStore.init();
    } catch (error) {
      saveStore = null;
      saveError = `Armazenamento local indisponível: ${error.message}`;
      document.getElementById("btn-profiles").disabled = true;
    }
    renderGameMenu();
    menuContent.querySelector(".menu-button:not(:disabled)")?.focus();

    window.addEventListener("pagehide", () => saveToBrowser());
    document.addEventListener("visibilitychange", () => { if (document.hidden) saveToBrowser(); });
    setInterval(() => { if (gameStarted) saveToBrowser(); }, 20000);

    let lastTs = performance.now();
    let uiTimer = 0;

    function frame(ts) {
      const dt = Math.min(0.05, (ts - lastTs) / 1000);
      lastTs = ts;

      if (!gameStarted || menuMode) {
        requestAnimationFrame(frame);
        return;
      }
      wasm.tick_game(dt);

      // Drain WASM sound effect queue
      let sfx = wasm.pop_sfx();
      while (sfx !== 0) {
        audio.playSfx(sfx);
        sfx = wasm.pop_sfx();
      }

      // Blit 480x270 pixel-art framebuffer directly from WASM linear memory!
      const fbPtr = wasm.render_frame();
      const pixels = new Uint8ClampedArray(wasm.memory.buffer, fbPtr, 480 * 270 * 4);
      const imgData = new ImageData(pixels, 480, 270);
      ctx.putImageData(imgData, 0, 0);

      syncFishingWidget();

      uiTimer += dt;
      if (uiTimer >= 0.12) {
        uiTimer = 0;
        readStateFromWasm();
        syncHud();
      }

      requestAnimationFrame(frame);
    }

    requestAnimationFrame(frame);
  }

  boot().catch((err) => {
    console.error("Erro ao iniciar WebAssembly:", err);
    menuContent.innerHTML = `<h2>Não foi possível iniciar</h2><p class="menu-error">${escapeHtml(err.message)}</p>`;
  });
})();

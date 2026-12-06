// Fazendinha Vale Verde • hospedeiro WebAssembly, interface (UI) e motor de áudio Web Audio.
//
// PAPEL NA ARQUITETURA
// O núcleo de simulação em Rust (`src/`) é a fonte da verdade: mundo, relógio, inventário,
// NPCs, pesca, mina e save. Ele é compilado para `web/fazendinha.wasm` e expõe funções
// `extern "C"` declaradas em `src/wasm_api.rs`. Este arquivo é o *frontend 2D*: não decide regra
// nenhuma do jogo; apenas
//   1. repassa a entrada do jogador (teclado, mouse, roda) para o WASM;
//   2. avança a simulação a cada quadro (`tick_game`);
//   3. copia o framebuffer de pixel-art (480×270) para o `<canvas>`;
//   4. desenha HUD e janelas (modais) em DOM a partir de um JSON de estado gerado pelo Rust;
//   5. toca música e efeitos sonoros sintetizados na hora (Web Audio, sem arquivos de áudio);
//   6. grava e carrega o progresso no `localStorage` através de `save-store.js`.
// Não há tratamento de toque (eventos `touch*`/`pointer` para o jogo): a entrada é de teclado
// e mouse; só a árvore de habilidades usa `pointer*` para arrastar.
//
// A PONTE JS ↔ WASM (MEMÓRIA LINEAR)
// Um módulo WebAssembly enxerga um único bloco contínuo de bytes, a *memória linear*, que o JS
// acessa como `wasm.memory.buffer` (um `ArrayBuffer`). Um ponteiro Rust (`*const u8`,
// `*const u32`) chega ao JS como um número comum: o deslocamento em bytes dentro desse buffer.
// Para ler o que o Rust escreveu, o JS cria uma *visão tipada* sobre o trecho:
//
//   ptr = wasm.build_ui_json()                  // Rust monta a string e devolve o endereço
//   len = wasm.ui_json_len()                    // tamanho em bytes (UTF-8, não em caracteres)
//   new Uint8Array(wasm.memory.buffer, ptr, len) → TextDecoder → JSON.parse
//
// Regras seguidas neste arquivo:
//   * só números atravessam a fronteira (i32, u32, f32, u8 e `usize` = u32 no wasm32); texto
//     e imagens viajam como par (ponteiro, tamanho) e são decodificados no lado JS;
//   * a visão é criada *depois* da chamada que devolve o ponteiro e usada imediatamente: se a
//     memória crescer (`memory.grow`), o `ArrayBuffer` antigo é "destacado" e visões antigas
//     passam a ter tamanho zero;
//   * os buffers apontados pertencem ao Rust e são reescritos na chamada seguinte; por isso
//     ícones e retratos são copiados (`new Uint8ClampedArray(bytes)`) antes de virar imagem;
//   * para mandar texto ao Rust (carregar um save), o JS pede um buffer com
//     `alloc_import_buf(len)`, escreve nele os bytes UTF-8 (`TextEncoder`) e chama
//     `import_save_buf(len)`;
//   * o módulo é instanciado sem importações (`{}`): o Rust não chama o JS; toda comunicação
//     de volta (sons, estado) é feita por *polling* (`pop_sfx`, `build_ui_json`).
//
// LAÇO DE JOGO
// `boot` instancia o WASM e agenda `frame` com `requestAnimationFrame` (uma vez por atualização
// da tela, tipicamente 60 Hz). A cada quadro: `tick_game(dt)` → esvazia a fila de sons
// (`pop_sfx`) → `render_frame()` + `putImageData` → widget de pesca. A cada ~0,12 s de jogo o
// JSON de estado é relido e o HUD sincronizado: o DOM não precisa de 60 atualizações por
// segundo, e montar/analisar o JSON a cada quadro seria trabalho jogado fora.
//
// ORDEM SUGERIDA DE LEITURA
//   1. catálogos e estado do módulo (logo abaixo);
//   2. `CozyAudio` (síntese de som);
//   3. ponte de dados: `getItemIconUrl`, `getPortraitUrl`, `readStateFromWasm`,
//      `saveToBrowser`, `loadFromBrowser`;
//   4. menu principal/pausa e perfis de save (`showMenu` … `renderGameMenu`);
//   5. HUD (`syncHud`) e janelas (`syncModals` e as funções `render*Modal`);
//   6. entrada: teclado, mouse, roda, `eventToPixel` e `syncFishingWidget`;
//   7. `boot` e `frame`, no fim do arquivo.
//
// Tudo fica dentro de uma IIFE `(() => { ... })()` para não vazar variáveis no escopo global. Os
// scripts carregados antes por `index.html` expõem em `globalThis` as APIs usadas aqui:
// `FazendinhaSaves` (save-store.js), `FazendinhaTitleArt` (title-art.js) e `FazendinhaMapArt`
// (map-art.js).
(() => {
  /**
   * Catálogo das 12 culturas, usado só para *exibição* (loja do Armazém e aba "Plantações").
   *
   * É uma cópia manual de `CROPS` (`src/types.rs`): o preço efetivo e o crescimento são
   * decididos pelo Rust; se a tabela de lá mudar, esta precisa ser atualizada à mão.
   * Campos: `id` = item da semente (10–21, `ITEM_SEED_BASE + i`); `cropId` = item colhido
   * (30–41, `ITEM_CROP_BASE + i`); `price` = preço da semente em ouro; `sell` = preço base de
   * venda da colheita em ouro; `days` = dias até a primeira colheita; `regrow` = dias para
   * rebrotar depois de colhida (0 = colheita única); `season` = estação ideal (rende +30%).
   */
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

  /**
   * Catálogo dos 8 peixes, para a aba "Peixes" da mochila (só exibição).
   *
   * Cópia manual da tabela de peixes de `src/types.rs`. `id` = item do peixe (90–97,
   * `ITEM_FISH_BASE + índice`; o índice também indexa `state.fishCaught`); `sell` = preço de
   * venda em ouro; `energy` = energia recuperada ao comer; `habitat` = texto de onde aparece.
   */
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

  // Nomes das 5 ferramentas melhoráveis. O índice `i` corresponde ao item `i + 1`
  // (1 = Enxada … 5 = Foice) e à posição em `state.toolLevels`.
  const TOOL_NAMES = ["Enxada", "Regador", "Machado", "Picareta", "Foice"];
  // Rótulo de cada nível de ferramenta, indexado pelo nível (1 = Normal … 5 = Mithril; o índice
  // 0 não é usado). Entre parênteses, a área afetada em tiles por golpe.
  // Cópia de `tool_tier_label` (`src/commands.rs`): mudar lá exige mudar aqui (AUD-15).
  const TIER_LABELS = ["", "Normal", "Cobre (1x3)", "Prata (área de 7)", "Ouro (3x3)", "Mithril (3x3)"];
  /**
   * Custo para chegar a cada nível de ferramenta, indexado pelo nível *de destino*
   * (`TIER_COSTS[nivelAtual + 1]`); `null` quando não há compra (níveis 0 e 1).
   *
   * `gold` em ouro, `ore` em unidades de Minério Brilhante (item 62). Espelha
   * `tool_upgrade_cost` (`src/commands.rs`), que é quem realmente cobra; aqui serve só para
   * mostrar o preço na Ferraria.
   */
  const TIER_COSTS = [
    null,
    null,
    { gold: 300, ore: 2, label: "Cobre (Área 1x3)" },
    { gold: 650, ore: 4, label: "Prata (Área de 7)" },
    { gold: 1200, ore: 6, label: "Ouro (Área 3x3)" },
    { gold: 2200, ore: 8, label: "Mithril (Mestre)" },
  ];
  // Caminho do módulo WASM. O `?v=...` é um "cache buster": trocar o valor obriga o navegador a
  // baixar o binário novo em vez de reaproveitar o que está em cache.
  const WASM_URL = "fazendinha.wasm?v=cooking-20261204";

  // ---- Estado do módulo (vive enquanto a página estiver aberta) ----

  // Exportações da instância WebAssembly (`instance.exports`): funções `extern "C"` de
  // `src/wasm_api.rs` mais `memory`. `null` até `boot` terminar.
  let wasm = null;
  // Repositório de perfis/saves de `save-store.js`; `null` se o `localStorage` estiver
  // indisponível (modo privado restrito, cota, bloqueio do navegador).
  let saveStore = null;
  // Última mensagem de erro de salvar/carregar, mostrada nos menus ("" = sem erro).
  let saveError = "";
  // Último retrato do jogo decodificado de `build_ui_json` (objeto JSON). É uma cópia: pode
  // estar até ~0,12 s atrasado em relação à simulação; ações do jogador chamam
  // `readStateFromWasm` logo depois para refletir o efeito na hora.
  let state = null;
  // `true` depois que um perfil foi aberto ou criado; enquanto `false`, `frame` não avança a
  // simulação e as teclas de jogo são ignoradas.
  let gameStarted = false;
  // Tela do menu em DOM: title | pause | slots-new | slots-load | null (jogando).
  let menuMode = "title";
  // De onde a tela de espaços de save foi aberta ("title" ou "pause"): "Voltar" retorna para lá.
  let menuOrigin = "title";
  // Índice do espaço vazio cujo formulário "nome da fazenda" está aberto (-1 = nenhum).
  let menuCreateSlot = -1;
  // `id` do perfil aguardando a confirmação "Sim, apagar" (`null` = nenhum).
  let menuDeleteId = null;
  // Mensagem de retorno exibida no rodapé do menu (sucesso ou erro).
  let menuMessage = "";
  const menuScreen = document.getElementById("menu-screen");
  const menuContent = document.getElementById("menu-content");
  // Função que para a animação da tela de título (devolvida por `FazendinhaTitleArt.start`).
  // `null` quando a animação está parada, por exemplo no menu de pausa com o jogo ao fundo.
  let stopMenuArt = FazendinhaTitleArt.start(document.getElementById("menu-art"), document.getElementById("menu-logo-art"));
  // Janela aberta pelo próprio JS, que a simulação desconhece:
  // null | 'bag' | 'skills' | 'decor' | 'kitchen' | 'romance' | 'map' | 'mine' | 'profiles'.
  // (Manhã, diálogo, lojas e cozinha aberta pelo fogão vêm do Rust, via `state`.)
  let customModal = null;
  // Aviso do próprio JS no toast do HUD (`{ text, until }`, `until` em ms de
  // `performance.now()`), com prioridade sobre o toast do Rust até vencer; `null` = nenhum.
  let jsToast = null;
  let bagTab = "inv";     // aba da mochila: 'inv' | 'crops' | 'animals' | 'fish'
  let skillTab = 0;        // trilha exibida na árvore: 0 Cultivo | 1 Pesca | 2 Culinária | 3 Mineração
  // Rolagem horizontal (px) de cada trilha da árvore, preservada quando o modal é redesenhado.
  const skillTreeScroll = [0, 0, 0, 0];
  /**
   * Posição de cada nó da árvore de habilidades, `id → [left, top]` em px dentro da tela
   * rolável de 1200×500 px (`.skill-tree-canvas` em `style.css`).
   *
   * As colunas x = 45, 450 e 855 são os estágios I (Fundamentos), II (Especialização) e
   * III (Mestria). Os ids seguem `NODES` em `src/progression.rs`: 0–3 Cultivo, 4–6 Pesca,
   * 7 Culinária, 8–10 Mineração. Cada cartão mede 268×150 px no CSS, por isso as curvas de
   * ligação em `renderSkillsModal` saem de `x + 268` (borda direita) na altura `y + 75`
   * (meia altura do cartão).
   */
  const skillNodePositions = {
    0: [45, 190], 1: [450, 65], 2: [450, 325], 3: [855, 65],
    4: [45, 190], 5: [450, 190], 6: [855, 190], 7: [45, 190],
    8: [45, 190], 9: [450, 190], 10: [855, 190],
  };
  let shopTab = "buy";    // aba das lojas: 'buy' | 'sell'
  // Índice (0–23) do slot da mochila escolhido como origem de uma troca; `null` = nenhum.
  let swapSource = null;
  // `true` durante um arrasto HTML5 na mochila: `syncModals` evita redesenhar a grade, porque
  // substituir os elementos arrastados cancelaria o arrasto no navegador.
  let draggingSlot = false;
  // Assinatura (JSON) dos dados usados no último modal desenhado; `syncModals` só reconstrói o
  // HTML quando ela muda. Atribuir "" força o próximo redesenho.
  let lastModalSignature = "";

  // Tela do jogo: 480×270 pixels da simulação (`SCREEN_W`×`SCREEN_H` em `src/types.rs`),
  // ampliada pelo CSS com `object-fit: contain` e `image-rendering: pixelated`.
  const canvas = document.getElementById("game-canvas");
  // `alpha: false` avisa o navegador de que a tela é opaca, dispensando a mistura com o fundo.
  const ctx = canvas.getContext("2d", { alpha: false });
  // Só afeta `drawImage`; o quadro chega por `putImageData`, que copia os pixels sem filtro.
  ctx.imageSmoothingEnabled = false;

  // Tela auxiliar fora do DOM (16×16) onde cada ícone de item é pintado para virar data URL.
  const iconCanvas = document.createElement("canvas");
  iconCanvas.width = 16;
  iconCanvas.height = 16;
  const iconCtx = iconCanvas.getContext("2d");

  // Tela auxiliar (48×48) para os retratos dos moradores.
  const portCanvas = document.createElement("canvas");
  portCanvas.width = 48;
  portCanvas.height = 48;
  const portCtx = portCanvas.getContext("2d");

  // Caches de data URLs ("data:image/png;base64,..."): chave `item_nível` → URL e
  // `npc_humor` → URL. Gerar um PNG custa uma chamada ao WASM mais uma codificação; o HUD e os
  // modais pedem o mesmo ícone muitas vezes.
  const iconCache = new Map();
  const portraitCache = new Map();
  // Conversores UTF-8 reutilizados: bytes da memória WASM → string JS, e string JS → bytes.
  const decoder = new TextDecoder("utf-8");
  const encoder = new TextEncoder();

  /**
   * Sintetizador "aconchegante" com Web Audio: música de fundo e efeitos sonoros (ferramentas,
   * animais, moedas), todos gerados na hora por osciladores — não há arquivos de áudio.
   *
   * Conceitos de Web Audio usados: um `AudioContext` é o "motor" de áudio; nós
   * (`OscillatorNode` gera a onda, `GainNode` controla o volume) são ligados em grafo até
   * `ctx.destination` (os alto-falantes). Os parâmetros (`AudioParam`) aceitam rampas
   * agendadas no relógio do áudio (`ctx.currentTime`, em segundos), o que dá envelopes
   * precisos sem depender de timers do JS.
   *
   * Política dos navegadores: um `AudioContext` só pode tocar depois de um gesto do usuário.
   * Por isso o contexto é criado preguiçosamente em `ensure`, chamado nos manipuladores de
   * clique e tecla.
   */
  class CozyAudio {
    /** Começa sem `AudioContext` (criado só no primeiro gesto) e com o som ligado. */
    constructor() {
      // `AudioContext` ou `null` antes do primeiro gesto do usuário.
      this.ctx = null;
      // Liga/desliga geral do som (botão "Som: ON/OFF").
      this.enabled = true;
      // Id do `setInterval` da melodia; `null` se a música ainda não começou.
      this.musicTimer = null;
      // Posição atual na sequência de notas da melodia (cresce sem limite; usa-se `% length`).
      this.step = 0;
    }

    /**
     * Garante um `AudioContext` pronto para tocar.
     *
     * Na primeira chamada cria o contexto (com o prefixo `webkit` para Safari antigo) e inicia
     * a melodia; depois só retoma o contexto se o navegador o suspendeu.
     *
     * @returns {boolean} `false` se o som estiver desligado ou o navegador não tiver Web Audio.
     */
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

    /**
     * Liga ou desliga todo o som (botão "Som" do HUD).
     *
     * Desligar suspende o `AudioContext` (a melodia para de soar e o `setInterval` passa a
     * ignorar os passos); ligar chama `ensure`, que retoma ou cria o contexto.
     *
     * @returns {boolean} o novo estado (`true` = som ligado).
     */
    toggle() {
      this.enabled = !this.enabled;
      if (!this.enabled && this.ctx) {
        this.ctx.suspend();
      } else if (this.enabled) {
        this.ensure();
      }
      return this.enabled;
    }

    /**
     * Toca uma nota curta: um oscilador passando por um envelope de volume.
     *
     * Envelope (no relógio do áudio, a partir de `now`):
     *
     *   ganho 0,001 ──(rampa linear, 15 ms: "ataque")──▶ vol
     *         vol ──(rampa exponencial até `dur`: "decaimento")──▶ 0,0008
     *   oscilador para em `dur + 0,02 s`
     *
     * A rampa exponencial soa natural ao ouvido (percebemos volume em escala logarítmica), mas
     * não pode chegar a 0 — por isso o alvo é um valor minúsculo. Com `slideTo`, a frequência
     * desliza exponencialmente de `freq` até `slideTo` durante `dur`: é o "uóp" dos efeitos.
     * Cria dois nós de áudio por nota; eles são descartados pelo navegador quando o oscilador
     * para.
     *
     * @param {number} freq frequência inicial em Hz (ex.: 440 = Lá4).
     * @param {number} dur duração em segundos.
     * @param {OscillatorType} [type] forma de onda: "sine" (suave), "triangle" (doce, de
     *   flauta), "square" (8 bits) ou "sawtooth" (áspera, usada para mugido e erro).
     * @param {number} [vol] ganho de pico, linear (1 = volume total; aqui fica entre 0,025 e 0,1).
     * @param {number|null} [slideTo] frequência final em Hz, ou `null` para tom fixo.
     */
    tone(freq, dur, type = "triangle", vol = 0.08, slideTo = null) {
      if (!this.ensure()) return;
      // Instante atual do relógio de áudio, em segundos (independente do relógio do jogo).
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

    /**
     * Inicia a música de fundo: uma melodia pastoral em laço, tocada nota a nota por timer.
     *
     * As frequências são da escala pentatônica de Dó maior (Dó, Ré, Mi, Sol, Lá), que soa
     * "tranquila" porque não tem semitons: 261,63 Hz = Dó4, 293,66 = Ré4, 329,63 = Mi4,
     * 392 = Sol4, 440 = Lá4, 523,25 = Dó5, 587,33 = Ré5, 196 = Sol3; `0` é uma pausa.
     * São 24 passos a cada 430 ms, logo o laço completo dura cerca de 10,3 s. Cada nota soa
     * 0,36 s com volume 0,025, bem abaixo dos efeitos, para ficar ao fundo.
     *
     * O `setInterval` roda sempre (não é cancelado); quando o som está desligado ou o contexto
     * não está "running", o passo é simplesmente ignorado. Chamada uma única vez por `ensure`.
     */
    startMelody() {
      if (this.musicTimer) return;
      // Melodia pastoral suave em pentatônica, no espírito de Harvest Moon / Stardew Valley.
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

    /**
     * Toca o efeito sonoro de número `id`, vindo da fila de sons da simulação (`pop_sfx`).
     *
     * Os números são as constantes `SFX_*` de `src/world/mod.rs` (1 = `SFX_HOE` …
     * 16 = `SFX_ERROR`); o JS também usa 8 (moeda) ao salvar pelo botão. Efeitos de várias notas
     * (colheita, coração, melhoria) agendam as notas seguintes com `setTimeout` em ms. Um `id`
     * desconhecido não toca nada.
     *
     * @param {number} id código do efeito (1–16).
     */
    playSfx(id) {
      if (!this.enabled) return;
      switch (id) {
        case 1: this.tone(150, 0.09, "triangle", 0.1, 85); break;         // Enxada
        case 2: this.tone(420, 0.14, "sine", 0.08, 680); break;           // Regador
        case 3: this.tone(130, 0.1, "sawtooth", 0.08, 70); break;         // Machado
        case 4: this.tone(680, 0.08, "square", 0.06, 420); break;         // Picareta
        case 5: this.tone(540, 0.08, "triangle", 0.06, 280); break;       // Foice
        case 6: this.tone(360, 0.09, "sine", 0.07, 520); break;           // Plantar
        case 7:                                                           // Colheita: Dó5→Mi5, depois Sol5
          this.tone(523, 0.1, "triangle", 0.08, 659);
          setTimeout(() => this.tone(784, 0.14, "triangle", 0.08), 70);
          break;
        case 8:                                                           // Moeda: Lá5, depois Ré6
          this.tone(880, 0.08, "sine", 0.08);
          setTimeout(() => this.tone(1174, 0.16, "sine", 0.08), 65);
          break;
        case 9: this.tone(155, 0.34, "sawtooth", 0.06, 122); break;       // Mugido da vaca
        case 10:                                                          // Cacarejo da galinha
          this.tone(620, 0.06, "triangle", 0.07, 790);
          setTimeout(() => this.tone(700, 0.07, "triangle", 0.07, 520), 75);
          break;
        case 11: this.tone(290, 0.26, "triangle", 0.07, 250); break;      // Balido da ovelha
        case 12:                                                          // Coração: arpejo Dó–Mi–Sol
          this.tone(523, 0.11, "sine", 0.08);
          setTimeout(() => this.tone(659, 0.11, "sine", 0.08), 90);
          setTimeout(() => this.tone(784, 0.2, "sine", 0.09), 180);
          break;
        case 13: this.tone(240, 0.08, "triangle", 0.06, 310); break;      // Porta / interface
        case 14:                                                          // Melhoria / casamento: Dó–Mi–Sol–Dó6
          [523, 659, 784, 1046].forEach((n, idx) =>
            setTimeout(() => this.tone(n, 0.18, "triangle", 0.09), idx * 95)
          );
          break;
        case 15: this.tone(440, 0.12, "sine", 0.08, 600); break;          // Comer
        case 16: this.tone(180, 0.14, "sawtooth", 0.06, 130); break;      // Erro (grave e áspero)
      }
    }
  }

  // Instância única do sintetizador, compartilhada por todo o arquivo.
  const audio = new CozyAudio();

  /**
   * Devolve a data URL (PNG 16×16) do ícone de um item, gerando-a no WASM na primeira vez.
   *
   * Ponte JS↔WASM: `render_item_icon` pinta o ícone num buffer do Rust (`Game::icon_buf`,
   * 256 pixels `u32`) e devolve o ponteiro. Em little-endian cada `u32` montado por `rgba()`
   * fica na memória como bytes R, G, B, A — exatamente o formato de `ImageData` —, então basta
   * uma visão `Uint8ClampedArray` de 16·16·4 = 1024 bytes. A visão é *copiada* antes do uso
   * porque o buffer é reaproveitado no próximo ícone.
   *
   * Ferramentas (itens 1–5) mudam de desenho conforme o nível, por isso a chave do cache inclui
   * o nível atual (`state.toolLevels`); para os demais itens o nível é fixo em 1. O cache é
   * esvaziado depois de compras e melhorias na loja.
   *
   * @param {number} itemId id do item (0 = slot vazio).
   * @returns {string} data URL para `<img src>`, ou "" para o item 0.
   */
  function getItemIconUrl(itemId) {
    if (!itemId) return "";
    const tier = (itemId >= 1 && itemId <= 5 && state) ? state.toolLevels[itemId - 1] : 1;
    const key = `${itemId}_${tier}`;
    if (iconCache.has(key)) return iconCache.get(key);
    // Endereço (deslocamento em bytes na memória linear) do buffer de pixels do ícone.
    const ptr = wasm.render_item_icon(itemId);
    const bytes = new Uint8ClampedArray(wasm.memory.buffer, ptr, 16 * 16 * 4);
    const imgData = new ImageData(new Uint8ClampedArray(bytes), 16, 16);
    iconCtx.putImageData(imgData, 0, 0);
    // Codifica a tela auxiliar como PNG em base64, de forma síncrona.
    const url = iconCanvas.toDataURL();
    iconCache.set(key, url);
    return url;
  }

  /**
   * Devolve a data URL (PNG 48×48) do retrato de um morador, com cache por (morador, humor).
   *
   * Mesmo protocolo de `getItemIconUrl`: `render_portrait` pinta em `Game::portrait_buf` e
   * devolve o ponteiro; o JS copia 48·48·4 bytes RGBA para um `ImageData`.
   *
   * @param {number} npcId índice do morador (o mesmo de `state.npcs[i].id`).
   * @param {number} [mood] expressão: 0 = boca reta, 1 = sorriso com bochechas (padrão),
   *   2 = sorriso com um coraçãozinho. O diálogo escolhe pelos corações (<2, 2–5, ≥6).
   * @returns {string} data URL para `<img src>`.
   */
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

  /**
   * Atualiza `state` com um retrato novo da simulação, em JSON.
   *
   * `build_ui_json` serializa dia, relógio, mapa, inventário, NPCs, habilidades etc. numa
   * `String` do Rust (`Game::ui_json`) e devolve o ponteiro; `ui_json_len` dá o tamanho em
   * *bytes* UTF-8 (acentos ocupam 2 bytes), que é o que a visão precisa. Custa uma
   * serialização no Rust e um `JSON.parse` no JS, por isso o laço principal só chama isto a
   * cada ~0,12 s; as ações do jogador chamam na hora para a UI refletir o efeito.
   */
  function readStateFromWasm() {
    const ptr = wasm.build_ui_json();
    const len = wasm.ui_json_len();
    const raw = decoder.decode(new Uint8Array(wasm.memory.buffer, ptr, len));
    state = JSON.parse(raw);
  }

  /**
   * Grava o jogo atual no perfil ativo do `localStorage`.
   *
   * `export_save` gera o texto do save (formato em linhas `FAZ1|...`, `INV|...`, `MINE|...`,
   * ver `src/save.rs`) e devolve o ponteiro; o JS decodifica e entrega a `saveStore.save`.
   * Chamada no salvamento automático (a cada 20 s, ao esconder/fechar a aba, a cada manhã),
   * pelo botão "Salvar" e depois de ações importantes (cozinhar, fabricar, mina, decoração).
   * Efeito colateral: atualiza `saveError`.
   *
   * @returns {boolean} `true` se gravou; `false` sem jogo em andamento, sem armazenamento ou
   *   se o navegador recusou (por exemplo, cota do `localStorage` esgotada).
   */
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

  /**
   * Carrega no WASM o save do perfil ativo (caminho JS → Rust da ponte).
   *
   * Passos: codifica o texto em UTF-8 (`TextEncoder`), pede ao Rust um buffer do tamanho
   * exato (`alloc_import_buf`, que redimensiona um `Vec<u8>` e devolve o ponteiro), copia os
   * bytes para a memória linear com `Uint8Array.set` e chama `import_save_buf(len)`, que valida
   * o UTF-8 e aplica o save. A visão é criada só depois de `alloc_import_buf`, porque essa
   * alocação pode fazer a memória crescer e invalidar visões antigas.
   *
   * Espera que `init_game` já tenha sido chamado (o save sobrescreve o jogo recém-criado).
   * Efeito colateral: atualiza `saveError` em caso de exceção.
   *
   * @returns {boolean} `true` se o Rust aceitou; `false` sem save, com texto que não começa por
   *   `FAZ1|` ou se a importação falhou.
   */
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

  /**
   * Escapa os 5 caracteres especiais do HTML para inserir texto do usuário (nomes de fazenda,
   * mensagens de erro) em `innerHTML` sem permitir injeção de marcação.
   *
   * @param {*} value qualquer valor; é convertido com `String`.
   * @returns {string} texto seguro para HTML.
   */
  function escapeHtml(value) {
    return String(value).replace(/[&<>"']/g, (char) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[char]);
  }

  /**
   * Mostra `message` no parágrafo de erro do menu sem redesenhar a tela inteira; também guarda
   * em `menuMessage` para o próximo `renderGameMenu`.
   *
   * @param {string} message texto já pronto para o usuário.
   */
  function showMenuError(message) {
    menuMessage = message;
    const el = menuContent.querySelector(".menu-error");
    if (el) el.textContent = message;
  }

  /**
   * Abre uma tela do menu em DOM e "congela" o jogo por trás dela.
   *
   * Zera a entrada no WASM (teclas, carretilha da pesca) e fecha os modais da simulação, para
   * que nada continue "pressionado" enquanto o menu está aberto; torna o canvas e o HUD
   * `inert` (sem foco nem clique). No menu de pausa o jogo aparece esmaecido ao fundo e a
   * animação de título é parada; nas demais telas a animação é (re)iniciada. Por fim foca o
   * primeiro botão habilitado, para navegação por teclado.
   *
   * Enquanto `menuMode` não é `null`, `frame` não chama `tick_game`: a simulação fica parada.
   *
   * @param {"title"|"pause"|"slots-new"|"slots-load"} mode tela a exibir.
   * @param {"title"|"pause"} [origin] tela para onde "Voltar" retorna.
   */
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

  /**
   * Fecha o menu e devolve o controle ao jogo (sem efeito se nenhum jogo foi iniciado).
   *
   * Reativa canvas e HUD, para a animação de título, limpa teclas presas e relê o estado para
   * o HUD aparecer atualizado já no primeiro quadro.
   */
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

  /**
   * Abre o perfil `id` e começa a jogar ("Continuar" ou "Jogar" num espaço de save).
   *
   * Sequência: salva o jogo em andamento (se houver) → seleciona o perfil → `init_game` zera a
   * simulação → carrega o save do perfil, se existir. Um perfil sem save (recém-criado) começa
   * um jogo novo e já grava o primeiro save. Qualquer falha vira mensagem no menu, e o menu
   * continua aberto.
   *
   * @param {string} id identificador do perfil em `save-store.js`.
   */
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

  /**
   * Cria um perfil novo no espaço `slot`, inicia um jogo do zero e grava o primeiro save.
   *
   * `saveStore.create` valida o nome (não vazio, único) e o espaço (livre); erros aparecem no
   * menu.
   *
   * @param {string} name nome da fazenda digitado (cortado em 24 caracteres pelo repositório).
   * @param {number} slot índice do espaço de save (0–2).
   */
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

  /**
   * "Sair para o menu principal": salva e encerra o jogo atual. Se o save falhar, fica no
   * menu de pausa mostrando o erro, para não perder progresso sem aviso.
   */
  function leaveToTitle() {
    if (gameStarted && !saveToBrowser()) return showMenuError(saveError);
    gameStarted = false;
    showMenu("title");
  }

  /**
   * Apaga de vez o perfil `id` e seu save (chamada só depois da confirmação na tela).
   *
   * Se o perfil apagado é o que está em jogo, o jogo é encerrado e volta-se ao título; a
   * mensagem de sucesso é reatribuída depois de `showMenu`, que a limpa.
   *
   * @param {string} id identificador do perfil.
   */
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

  /**
   * Ação de "Voltar"/Esc no menu: das telas de espaços volta para a origem (título ou pausa);
   * na pausa, retoma o jogo; no título não faz nada.
   */
  function menuBack() {
    if (menuMode === "slots-new" || menuMode === "slots-load") showMenu(menuOrigin);
    else if (menuMode === "pause") resumeGame();
  }

  /**
   * Redesenha o conteúdo do menu (`#menu-content`) conforme `menuMode`.
   *
   * * "title": Continuar / Iniciar jogo / Carregar;
   * * "pause": Continuar / Salvar / Carregar outro / Sair;
   * * "slots-new" e "slots-load": a lista de espaços (pelo menos `SLOT_LIMIT` = 3, ou mais se
   *   houver saves antigos em espaços além do terceiro), com jogar, apagar (com confirmação) e
   *   o formulário de nome nos espaços vazios.
   *
   * Monta o HTML com template strings; todo texto vindo do usuário passa por `escapeHtml`. Os
   * botões não recebem manipuladores próprios: um único ouvinte de clique em `menuContent`
   * (delegação de eventos) lê `data-menu-action`. Não faz nada antes de o WASM carregar.
   */
  function renderGameMenu() {
    if (!wasm) return;
    const profiles = saveStore ? saveStore.list() : [];
    const active = saveStore?.active();
    // Perfil do botão "Continuar": o ativo, se tiver save; senão o save mais recente.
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
    // "slots-new" oferece criar em espaços vazios; "slots-load" só lista o que tem save.
    const isNew = menuMode === "slots-new";
    // Número de espaços exibidos: 3, ou mais se algum perfil antigo ocupa um espaço além disso.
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

  // Delegação de eventos do menu: um único ouvinte no contêiner atende todos os botões, mesmo
  // os recriados a cada `renderGameMenu`. `closest` sobe do elemento clicado (pode ser o
  // `<span>` de dica dentro do botão) até o botão com `data-menu-action`. O clique também serve
  // de gesto do usuário para liberar o áudio (`audio.ensure`).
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
  // Envio do formulário "nome da fazenda" num espaço vazio. `preventDefault` impede o
  // comportamento padrão do `<form>` (recarregar a página).
  menuContent.addEventListener("submit", (event) => {
    if (event.target.id !== "menu-create-form") return;
    event.preventDefault();
    createProfile(new FormData(event.target).get("name"), Number(event.target.dataset.slot));
  });

  /**
   * Desenha a amizade como 10 corações em emoji (cheios até `hearts`, o resto vazios).
   *
   * @param {number} hearts corações de amizade, 0–10.
   * @returns {string} texto com 10 emojis.
   */
  function formatHearts(hearts) {
    let out = "";
    for (let i = 0; i < 10; i++) {
      out += i < hearts ? "❤️" : "🤍";
    }
    return out;
  }

  // ---- HUD (painéis fixos sobre o canvas) ----

  // Assinatura do conteúdo da barra rápida (slot selecionado, níveis das ferramentas e os 10
  // primeiros itens). A barra só é reconstruída quando ela muda.
  let lastHotbarSig = "";
  /**
   * Copia o `state` atual para o HUD em DOM e, no fim, sincroniza os modais.
   *
   * Atualiza: nome da fazenda e do mapa (com o andar na mina), níveis de habilidade, bônus de
   * comida, painel da mina, data/estação/clima/hora, ouro (e ouro pendente da caixa de envio,
   * pago na manhã seguinte), barras de energia e água, aviso (toast), dica de contexto e a
   * barra rápida de 10 slots. Chamada a cada ~0,12 s pelo laço principal e logo após cada ação
   * do jogador. Textos simples usam `textContent` (seguro e mais barato que `innerHTML`).
   *
   * A barra rápida é recriada só quando sua assinatura muda: sem isso, 10 células com `<img>` e
   * ouvintes de clique seriam refeitas ~8 vezes por segundo sem necessidade.
   */
  function syncHud() {
    if (!state) return;

    document.getElementById("hud-farm-name").textContent = saveStore?.active()?.name || "Minha Fazenda";
    document.getElementById("hud-map-name").textContent = state.mapIdx === 9 ? `${state.map} · Andar ${state.mineFloor}/100` : state.map;
    if (state.skills) {
      document.getElementById("hud-level").textContent = `🌱 Cultivo ${state.skills[0].level} · 🎣 Pesca ${state.skills[1].level} · 🍳 Culinária ${state.skills[2].level} · ⛏️ Mineração ${state.skills[3].level} · ✨ ${state.skillPoints} ponto${state.skillPoints === 1 ? "" : "s"}`;
    }
    const foodBuff = document.getElementById("hud-food-buff");
    // Rótulos indexados por `state.buffKind` = constantes `BUFF_*` de `src/cooking.rs`
    // (0 nenhum, 1 vigor, 2 colheita, 3 pesca, 4 velocidade, 5 mineração).
    const buffNames = ["", "💪 Vigor", "🌾 Colheita", "🎣 Reflexos", "👟 Passo leve", "⛏️ Garimpo"];
    foodBuff.hidden = !state.buffKind || !state.buffMinutes;
    if (!foodBuff.hidden) foodBuff.textContent = `${buffNames[state.buffKind] || "Bônus"} · ${state.buffMinutes} min`;
    const mineHud = document.getElementById("mine-hud");
    mineHud.hidden = state.mapIdx !== 9;
    if (!mineHud.hidden) mineHud.textContent = `⛏️ ${state.mineBiome} · Rochas ${Math.min(state.mineBroken, state.mineNeeded)}/${state.mineNeeded} · Profundidade máxima ${state.mineDeepest}`;
    if (saveStore) document.getElementById("btn-profiles").textContent = `👤 ${saveStore.active()?.name || "Saves"}`;
    // Indexados por `Season` (0 Primavera, 1 Verão, 2 Outono, 3 Inverno) e por `Weather`
    // (0 ensolarado, 1 brisa com pétalas, 2 chuva) de `src/types.rs`.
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

    // Energia e água do regador: altura das barras verticais em %, limitada a 0–100.
    const ePct = Math.max(0, Math.min(100, (state.energy / state.maxEnergy) * 100));
    const wPct = Math.max(0, Math.min(100, (state.water / state.maxWater) * 100));
    document.getElementById("bar-energy").style.height = `${ePct}%`;
    document.getElementById("bar-water").style.height = `${wPct}%`;
    document.getElementById("txt-energy").textContent = state.energy;
    document.getElementById("txt-water").textContent = state.water;

    // Aviso temporário (toast): o texto e seu tempo de vida são controlados pelo Rust, exceto
    // quando o próprio JS pôs um aviso (`jsToast`, ex.: "salvo") que ainda não venceu — sem
    // essa exceção, o próximo `syncHud` apagava o aviso do JS no quadro seguinte (AUD-24).
    const toastEl = document.getElementById("hud-toast");
    if (jsToast && performance.now() < jsToast.until) {
      toastEl.hidden = false;
      toastEl.textContent = jsToast.text;
    } else if (state.toast) {
      jsToast = null;
      toastEl.hidden = false;
      toastEl.textContent = state.toast;
    } else {
      jsToast = null;
      toastEl.hidden = true;
    }

    // Dica de contexto ("E para conversar"...), escondida quando há qualquer janela aberta.
    const hintEl = document.getElementById("hud-hint");
    if (state.hint && state.activeShop === 0 && state.dialogueNpc < 0 && !customModal && !state.morning) {
      hintEl.hidden = false;
      hintEl.textContent = state.hint;
    } else {
      hintEl.hidden = true;
    }

    // Barra rápida: os 10 primeiros slots da mochila (teclas 1–9 e 0 → índices 0–9).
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

    // Legenda do item na mão; ferramentas acima do nível Normal mostram o nível entre colchetes.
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
    // O atlas não é redesenhado a cada passo (a assinatura não inclui a posição); só o marcador
    // do jogador é movido.
    if (customModal === "map") updateMapMarker(document.getElementById("modal-box"));
  }

  // ---- Janelas (modais): resumo da manhã, diálogo e presentes, 4 lojas, mochila, diário de
  // ---- romances, habilidades, decoração, mina, cozinha, perfis e atlas.

  /**
   * Fecha qualquer janela: as do JS (`customModal`) e as da simulação (`close_modals` fecha
   * loja, diálogo, resumo da manhã e cozinha no Rust — e recolhe a linha de pesca, se houver).
   * Também cancela uma troca de slots em andamento e força o redesenho
   * (`lastModalSignature = ""`). Note que as teclas de atalho (I, H, B...) também chamam
   * `close_modals`, então abrir a mochila durante uma pescaria encerra a pescaria.
   */
  function closeAllModals() {
    customModal = null;
    swapSource = null;
    draggingSlot = false;
    wasm.close_modals();
    lastModalSignature = "";
    readStateFromWasm();
    syncHud();
  }

  /**
   * Decide qual janela deve estar aberta e a (re)desenha só quando seus dados mudaram.
   *
   * Algoritmo:
   *
   * ```text
   * 1. modo = primeiro que valer, por prioridade:
   *      manhã > diálogo > loja (shop_1..4) > cozinha (as quatro vêm do Rust, via `state`)
   *      > customModal (janelas do JS)
   * 2. sem modo → esconde o fundo escuro e sai
   * 3. arrasto em andamento na mochila → sai (redesenhar cancelaria o arrasto)
   * 4. sig = JSON só com os campos que aquele modo exibe
   * 5. sig igual à anterior → sai (nada a redesenhar)
   * 6. senão monta o HTML do modo e liga os botões
   * ```
   *
   * É chamada por `syncHud` a cada ~0,12 s, então o passo 5 é o que impede o DOM de ser
   * recriado o tempo todo (o que também apagaria o foco e a rolagem do usuário). O custo fixo
   * por chamada é montar e comparar a string `sig`. Efeito colateral do modo "morning": salva
   * o jogo (salvamento automático diário).
   */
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

    // Substituir a grade durante um arrasto HTML5 cancelaria o arrasto no navegador.
    if (draggingSlot && mode === "bag") return;

    // Assinatura do modal: campos que não se aplicam ao modo ficam `undefined` e são omitidos
    // por `JSON.stringify`. O inventário entra sempre (quase todo modal mostra itens).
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
    // Classes de tamanho/estilo da caixa para os modais mais largos (definidas em style.css).
    box.classList.toggle("skill-modal", mode === "skills");
    box.classList.toggle("mine-modal", mode === "mine");
    box.classList.toggle("atlas-modal", mode === "map");
    box.classList.toggle("decor-modal", mode === "decor");
    box.classList.toggle("kitchen-modal", mode === "kitchen");

    // Resumo da manhã (o texto vem pronto do Rust, com vendas da véspera, clima etc.).
    if (mode === "morning") {
      saveToBrowser(); // Salvamento automático a cada manhã.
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

    // Caderno de receitas: aberto pelo fogão (Rust) ou pela tecla C (JS). Só se cozinha dentro
    // da casa da fazenda (mapa 2, `MapId::Farmhouse`); fora dela o caderno é apenas consulta.
    if (mode === "kitchen") {
      const atHome = state.mapIdx === 2;
      const learned = state.cookingRecipes.filter((r) => r.learned).length;
      const cards = state.cookingRecipes.map((r) => {
        // Botão habilitado só com receita aprendida, em casa e com todos os ingredientes. É só
        // um atalho visual: `cook_recipe` refaz as verificações no Rust.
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
      // (No cartão, a duração do bônus soma 60 min quando o nó 7, "Tempero de Mestre", está
      // aprendido — repetindo a regra do Rust só para exibir.)
      box.querySelectorAll(".kitchen-cook").forEach((button) => {
        // `cook_recipe` devolve 1 em sucesso; só então vale salvar. Em ambos os casos o modal é
        // forçado a redesenhar para refletir ingredientes gastos ou a mensagem de erro.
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

    // Diálogo com um morador: retrato, fala, corações e (para pretendentes) a lista de
    // presentes possíveis tirada da mochila.
    if (mode === "dialogue") {
      const npc = state.npcs[state.dialogueNpc];
      // Expressão do retrato pela amizade: <2 corações boca reta, 2–5 sorriso, ≥6 com coração.
      const mood = npc.hearts >= 6 ? 2 : npc.hearts >= 2 ? 1 : 0;
      // Itens presenteáveis: tudo a partir do id 30 (colheitas, produtos animais, peixes,
      // pratos, Buquê 80, Pena Azul 81...). O teste explícito de 80 e 81 é redundante, pois
      // ambos já são ≥ 30. `idx` guarda o slot original, que é o que `gift_dialogue_npc` recebe.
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
      // Entregar presente: o Rust aplica pontos de amizade, namoro/casamento e a nova fala;
      // o modal se atualiza sozinho porque a fala entra na assinatura.
      box.querySelectorAll(".gift-pick-btn").forEach((btn) => {
        btn.onclick = () => {
          wasm.gift_dialogue_npc(Number(btn.dataset.slot));
          readStateFromWasm();
          syncHud();
        };
      });
      return;
    }

    // As demais janelas têm funções próprias. Lojas: "shop_1" … "shop_4" → id 1–4.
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

    // Hoje nenhum código atribui `customModal = "profiles"` (o botão de perfis abre a tela de
    // espaços do menu), então este ramo e `renderProfilesModal` não são alcançados.
    if (mode === "profiles") {
      renderProfilesModal(box);
      return;
    }

    if (mode === "map") {
      renderMapModal(box);
    }
  }

  /**
   * HTML da aba "Vender" (igual em todas as lojas): um cartão por slot da mochila com item
   * vendável, com botões "Vender 1" e, se houver mais de um, "Tudo".
   *
   * Vendável = item a partir do id 10 (ferramentas 1–8 nunca entram) com preço de venda
   * (`sell`) positivo. Os botões levam o índice do slot (`data-slot`), não o id do item.
   *
   * @returns {string} HTML da grade, ou um aviso se não houver nada para vender.
   */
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

  /**
   * Liga os botões gerados por `renderSellGridHtml` a `shop_sell_slot(slot, vendeTudo)`.
   *
   * @param {HTMLElement} box a caixa do modal que contém a grade.
   */
  function bindSellButtons(box) {
    box.querySelectorAll(".sell-btn").forEach((btn) => {
      btn.onclick = () => {
        wasm.shop_sell_slot(Number(btn.dataset.slot), Number(btn.dataset.all));
        readStateFromWasm();
        syncHud();
      };
    });
  }

  /**
   * Desenha a janela de uma das quatro lojas da Vila Mineral, aberta pelo Rust quando o
   * jogador fala com o balconista (`state.activeShop`).
   *
   * Cada loja tem a aba "Comprar/Aprimorar" com conteúdo próprio e a aba "Vender" comum:
   *
   * * 1 Armazém do Jeff: as 12 sementes de `CROP_CATALOG`, vara de pesca, Buquê e Pena Azul;
   * * 2 Rancho do Barley: galinha, vaca, ovelha, feno, ordenhadeira e tosquiadeira;
   * * 3 Ferraria do Saibara: melhoria das 5 ferramentas (`TIER_COSTS`) e minério;
   * * 4 Taverna do Doug: comidas prontas.
   *
   * Preços escritos no HTML são só texto: a cobrança real acontece no Rust
   * (`shop_buy_item`, `shop_buy_animal`, `shop_upgrade_tool`), que recusa a compra sem ouro.
   * Comprar ou melhorar esvazia `iconCache`, porque o desenho das ferramentas depende do nível.
   *
   * @param {HTMLElement} box caixa do modal.
   * @param {number} shopId 1–4, o valor de `state.activeShop`.
   */
  function renderVendorModal(box, shopId) {
    // Por loja: retrato do balconista (`npcId` para `getPortraitUrl`), título e saudação.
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
      // Armazém: 12 sementes (com selo de "estação ideal" para as da estação atual), vara de
      // pesca, Buquê e Pena Azul. A quantidade comprada vai em `data-qty` (x1 ou x5).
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
      // Rancho: galinha, vaca e ovelha (`data-kind` 0/1/2 → `shop_buy_animal`), feno,
      // ordenhadeira e tosquiadeira.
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
      // Ferraria: melhoria das 5 ferramentas (próximo nível = `toolLevels[i] + 1`; no nível 5
      // aparece "Mestre") e compra de minério.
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
      // Taverna: pratos prontos que recuperam energia ou servem de presente. Lista fixa só
      // para exibição (id do item, nome, preço em ouro, descrição).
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

    // Os elementos acabaram de ser criados por `innerHTML`; agora recebem seus manipuladores.
    // Trocar de aba zera a assinatura para forçar o redesenho imediato.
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

  /**
   * Diário de moradores (tecla R): os 5 pretendentes, com corações, local atual, presentes
   * favoritos e biografia, e os 4 comerciantes. Só leitura: não tem botões de ação.
   *
   * @param {HTMLElement} box caixa do modal.
   */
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

  /**
   * Mochila (tecla I), com quatro abas: itens (24 slots, com troca), rebanho, guia das 12
   * culturas e diário dos 8 peixes.
   *
   * Na aba de itens o jogador troca dois slots de dois jeitos:
   *
   * * **clique-clique**: o 1º clique marca `swapSource` (o slot fica destacado), o 2º chama
   *   `finishSwap` no destino;
   * * **arrastar e soltar** (HTML5 Drag and Drop): `dragstart` marca a origem e liga
   *   `draggingSlot`; `dragover` precisa chamar `preventDefault` para o elemento aceitar o
   *   soltar; `drop` conclui; `dragend` desfaz o destaque se o arrasto terminar fora de um slot.
   *
   * Depois da troca o slot de destino fica selecionado na mão (`select_slot`).
   *
   * @param {HTMLElement} box caixa do modal.
   */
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
      // Quantos de cada peixe já foram pescados, na ordem de `FISH_CATALOG`.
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

    /**
     * Conclui uma troca com destino `idx`: troca os slots no Rust e seleciona o destino. Se não
     * havia origem, ou origem = destino, só cancela a seleção. Sempre relê o estado e força o
     * redesenho da grade.
     *
     * @param {number} idx slot de destino (0–23).
     */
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
      // Início do arrasto: slot vazio não arrasta. O `setData` com o índice é exigido por
      // alguns navegadores (Firefox) para o arrasto começar; a troca em si usa `swapSource`.
      el.ondragstart = (e) => {
        const idx = Number(el.dataset.idx);
        if (!state.inv[idx].id) { e.preventDefault(); return; }
        swapSource = idx;
        draggingSlot = true;
        el.classList.add("active");
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", String(idx));
      };
      // Por padrão um elemento recusa "soltar"; `preventDefault` aqui o torna alvo válido.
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
      // Fim do arrasto em qualquer caso; se ninguém consumiu a origem (soltou fora de um slot),
      // cancela a seleção. Depois de um `drop` bem-sucedido `swapSource` já é `null`.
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

  /**
   * Árvore de habilidades (tecla H): abas das 4 trilhas com barra de XP, os nós da trilha
   * escolhida ligados por curvas e, na trilha de Cultivo, a oficina de fabricação.
   *
   * Cada nó tem três estados visuais: `unlocked` (aprendido), `available` (nível e
   * pré-requisito atendidos; pode faltar ponto) e `locked`. O botão só fica habilitado com
   * ponto disponível (`eligible`); o rótulo explica o que falta. O Rust (`unlock_skill`) refaz
   * todas as verificações.
   *
   * A tela da árvore é mais larga que a janela e rola na horizontal: por roda/toque nativos,
   * pelos botões ◀ ▶ (380 px por clique, rolagem suave) e arrastando com o mouse. O arrasto:
   *
   * ```text
   * pointerdown (botão esquerdo do mouse)  → guarda x inicial e scrollLeft inicial
   * pointermove: |dx| < 6 px e ainda não moveu → ignora (ainda pode ser um clique)
   *              senão → captura o ponteiro e faz scrollLeft = inicial − dx
   * pointerup/cancel → se arrastou, engole o próximo clique (fase de captura) para não
   *                    "apertar" o botão sob o cursor ao soltar
   * ```
   *
   * A posição de rolagem de cada trilha é guardada em `skillTreeScroll` e restaurada ao
   * redesenhar. Aprender um nó ou fabricar um item salva o jogo.
   *
   * Barra de XP de cada trilha: mostra o progresso *dentro* do nível atual N,
   * `(xp − início) / (nextXp − início)`, com `início = 25·(N−1)·N` — a mesma conta de
   * `xp_for_level(N)` em `src/progression.rs` (nível 2 começa em 50 XP, nível 3 em 150, nível 4
   * em 300...). No nível 10 (máximo) a barra fica cheia. A legenda da trilha 2 (Culinária)
   * ainda diz "Cozinha em desenvolvimento", embora a cozinha já exista.
   *
   * @param {HTMLElement} box caixa do modal.
   */
  function renderSkillsModal(box) {
    const icons = ["🌱", "🎣", "🍳", "⛏️"];
    // Ícone de cada nó, indexado pelo id do nó (0–10).
    const techIcons = ["🌾", "💧", "🧺", "⚙️", "🎯", "🎁", "🐟", "🍲", "🔎", "🪜", "💎"];
    const visibleNodes = state.skillNodes.filter((node) => node.skill === skillTab);
    // Ligações pré-requisito → nó como curvas de Bézier cúbicas em SVG:
    //   M x1 y1                   ponto de partida: borda direita do cartão-pai, meia altura
    //   C x1+70 y1, x2−70 y2,     dois pontos de controle 70 px "para dentro" na horizontal:
    //                             a curva sai e chega na horizontal, formando um "S" suave
    //     x2 y2                   ponto de chegada: borda esquerda do cartão-filho
    // A cor segue o estado: ambos aprendidos, só o pai aprendido, ou bloqueado.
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
      // Pré-requisito atendido (ou inexistente, `prerequisite = -1`).
      const prereq = node.prerequisite < 0 || state.skillNodes[node.prerequisite].unlocked;
      // Pode clicar agora: tudo atendido e há pelo menos 1 ponto de habilidade.
      const eligible = !node.unlocked && state.skillPoints > 0 && skill.level >= node.level && prereq;
      // Atenderia tudo se tivesse ponto (define o visual "available").
      const ready = !node.unlocked && skill.level >= node.level && prereq;
      const status = node.unlocked ? "unlocked" : ready ? "available" : "locked";
      // Texto do botão: o primeiro motivo que impede o aprendizado, na ordem nível → requisito → ponto.
      const reason = node.unlocked ? "✓ Aprendida" : skill.level < node.level ? `Requer nível ${node.level}` : !prereq ? `Requer ${state.skillNodes[node.prerequisite].name}` : state.skillPoints === 0 ? "Falta 1 ponto" : "Aprender · 1 ponto";
      return `<article class="skill-tech-node ${status}" style="left:${x}px; top:${y}px;" aria-label="${node.name}: ${reason}">
        <div class="skill-tech-head"><span class="skill-tech-icon">${techIcons[node.id]}</span><div><div class="skill-tech-level">${skill.name} · Nível ${node.level}</div><div class="skill-tech-title">${node.name}</div></div></div>
        <div class="skill-tech-description">${node.description}</div>
        <button class="skill-tech-action skill-unlock" data-id="${node.id}" ${eligible ? "" : "disabled"}>${reason}</button>
      </article>`;
    }).join("");
    // Cartões da oficina (só exibidos na trilha de Cultivo): cada receita exige o nó que a
    // libera (`recipe.node`) e os materiais (`have` = quanto há na mochila, `qty` = exigido).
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
    // Índice congelado da trilha desenhada: o ouvinte de rolagem grava sempre na trilha certa,
    // mesmo que `skillTab` mude antes de este elemento ser descartado.
    const currentSkillTab = skillTab;
    viewport.scrollLeft = skillTreeScroll[currentSkillTab];
    viewport.addEventListener("scroll", () => { skillTreeScroll[currentSkillTab] = viewport.scrollLeft; });
    // Arrasto em curso: `{ pointerId, x: clientX inicial (px), scroll: scrollLeft inicial (px),
    // moved: já passou do limiar de 6 px }`, ou `null`.
    let drag = null;
    // `true` logo após um arrasto, para engolir o clique que o navegador dispara ao soltar.
    let suppressClick = false;
    // Só mouse com botão esquerdo: toque e caneta já rolam nativamente pelo `overflow`.
    viewport.addEventListener("pointerdown", (event) => {
      if (event.pointerType !== "mouse" || event.button !== 0) return;
      drag = { pointerId: event.pointerId, x: event.clientX, scroll: viewport.scrollLeft, moved: false };
    });
    viewport.addEventListener("pointermove", (event) => {
      if (!drag || drag.pointerId !== event.pointerId) return;
      const distance = event.clientX - drag.x;
      if (!drag.moved && Math.abs(distance) < 6) return;
      // Capturar o ponteiro faz os próximos `pointermove`/`pointerup` chegarem aqui mesmo com
      // o cursor fora do elemento.
      if (!drag.moved) viewport.setPointerCapture(event.pointerId);
      drag.moved = true;
      viewport.classList.add("dragging");
      viewport.scrollLeft = drag.scroll - distance;
      event.preventDefault();
    });
    // Fim do arrasto. A trava de clique é desfeita na próxima volta do laço de eventos
    // (`setTimeout` 0), caso o navegador não chegue a disparar o clique.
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
    // Ouvinte na fase de *captura* (3º argumento `true`): roda antes de o clique chegar aos
    // botões dos nós e pode cancelá-lo.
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

  /**
   * Ateliê de decoração (tecla B): compra de peças para o jardim e para dentro de casa,
   * reforma da casa (3 níveis) e cor do telhado (3 estilos).
   *
   * A colocação das peças acontece no mundo (equipa-se a peça e clica-se num espaço livre);
   * aqui só se compra. Cada ação chama o Rust (`buy_decoration`, `upgrade_house`,
   * `set_house_style`), relê o estado e salva.
   *
   * @param {HTMLElement} box caixa do modal.
   */
  function renderDecorModal(box) {
    // Catálogo exibido: id do item, nome, área onde pode ser colocado, preço em ouro e quantas
    // peças vêm por compra. Preço e quantidade espelham `decor_offer` em `src/progression.rs`.
    const offers = [
      { id: 120, name: "Caminho de Pedra", area: "Fazenda", price: 35, count: 5 },
      { id: 121, name: "Cerca de Jardim", area: "Fazenda", price: 45, count: 3 },
      { id: 122, name: "Tapete Floral", area: "Casa", price: 120, count: 1 },
      { id: 123, name: "Mesa Rústica", area: "Casa", price: 180, count: 1 },
      { id: 124, name: "Vaso de Flores", area: "Casa", price: 95, count: 1 },
      { id: 125, name: "Luminária Aconchegante", area: "Casa", price: 150, count: 1 },
    ];
    // Preço da próxima reforma em ouro pelo nível atual (0 → 300, 1 → 800), como em
    // `Game::upgrade_house`; `undefined` no nível 2 (máximo), o que desabilita o botão.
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

  /**
   * Painel da mina (tecla G): profundidade alcançada, guia rápido e o elevador.
   *
   * O elevador só funciona na Montanha da Mina (mapa 10) ou dentro da mina (mapa 9). Os
   * andares oferecidos são a entrada (1) e todo múltiplo de 5 até o mais fundo já alcançado
   * (`mineDeepest`) — os "pontos do elevador". `mine_travel(andar)` devolve 1 se a viagem
   * aconteceu (o Rust recusa andar não descoberto); `mine_travel(0)` sai da mina para a
   * montanha. Viajar fecha o painel e salva.
   *
   * @param {HTMLElement} box caixa do modal.
   */
  function renderMineModal(box) {
    const canTravel = state.mapIdx === 10 || state.mapIdx === 9;
    // Andares do elevador: 1, 5, 10, 15, … ≤ mineDeepest.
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

  /**
   * Janela antiga de perfis dentro do jogo: lista as fazendas, troca de fazenda e cria uma nova.
   *
   * Hoje não é alcançada (nenhum código abre `customModal = "profiles"`; o botão "👤" leva à
   * tela de espaços do menu, que faz o mesmo papel). Ao trocar, salva o jogo atual, seleciona o
   * outro perfil, reinicia a simulação (`init_game`) e carrega o save dele. Ao criar, usa o
   * primeiro espaço livre (sem passar `slot`).
   *
   * @param {HTMLElement} box caixa do modal.
   */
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
        // Troca de fazenda: se a escolhida tem save e ele não carrega, volta para a anterior.
        // Ignorar a falha (como antes, AUD-24) deixava um jogo novo em andamento nesse espaço,
        // e o próximo salvamento automático gravaria por cima do save que não abriu.
        const previousId = saveStore.active().id;
        const target = saveStore.list().find((p) => p.id === button.dataset.id);
        saveStore.select(button.dataset.id);
        wasm.init_game();
        if (target?.hasSave && !loadFromBrowser()) {
          const problem = saveError || "Não foi possível carregar este save.";
          saveStore.select(previousId);
          wasm.init_game();
          loadFromBrowser();
          box.querySelector("#profile-error").hidden = false;
          box.querySelector("#profile-error").textContent = problem;
          return;
        }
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

  /**
   * Atlas ilustrado (tecla M): o mapa desenhado por `map-art.js`, o marcador "VOCÊ" e o atalho
   * "Dormir agora".
   *
   * O atlas é pintado uma vez num `<canvas>` de 528×204 px (`FazendinhaMapArt.WIDTH/HEIGHT`)
   * escalado pelo CSS; o marcador é um `<div>` posicionado em porcentagem por cima dele (ver
   * `updateMapMarker`), então não é preciso repintar o mapa quando o jogador anda. Em telas
   * estreitas o atlas rola na horizontal; a rolagem inicial centraliza o jogador:
   *
   * ```text
   * scrollLeft = (x / WIDTH) · scrollWidth − clientWidth / 2
   *              └ posição do jogador em px da tela ┘   └ metade da janela visível ┘
   * ```
   *
   * @param {HTMLElement} box caixa do modal.
   */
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
    // Dormir pelo atlas encerra o dia de onde o jogador estiver (`advance_day(false)`, sem
    // desmaio); o resumo da manhã seguinte aparece via `state.morning`.
    box.querySelector("#btn-sleep-shortcut").onclick = () => {
      customModal = null;
      wasm.sleep_now();
      readStateFromWasm();
      syncHud();
    };
  }

  /**
   * Move o marcador "VOCÊ" do atlas para a posição atual e destaca a região correspondente.
   *
   * `FazendinhaMapArt.locate` converte (mapa, posição em pixels da simulação) para pixels do
   * atlas; dividir por `WIDTH`/`HEIGHT` dá uma fração 0–1 usada como `left/top` em %, o que
   * mantém o marcador no lugar certo qualquer que seja a escala do canvas na tela. Chamada ao
   * abrir o atlas e por `syncHud` a cada ~0,12 s enquanto ele estiver aberto. Sem atlas na
   * caixa (outro modal aberto) não faz nada.
   *
   * @param {HTMLElement} box caixa do modal.
   */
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

  // ---- Entrada (teclado, mouse e roda) ----
  //
  // Modelo: o movimento é *estado* (quais teclas estão pressionadas agora), enviado ao Rust como
  // uma máscara de bits a cada mudança; ações (usar ferramenta, interagir, abrir janela) são
  // *eventos*, enviados uma vez por toque de tecla ou clique. O Rust lê a máscara a cada
  // `tick_game`.

  // Códigos físicos (`KeyboardEvent.code`, ex.: "KeyW", "ArrowUp") das teclas pressionadas
  // agora que não foram tratadas como atalho; só as de movimento entram na máscara. `code`
  // descreve a posição física da tecla, não a letra impressa nela: em qualquer layout o
  // movimento fica no mesmo lugar da mão.
  const keys = new Set();
  // Carretilha da pesca: segurada pela barra de espaço e/ou pelo botão do mouse. São duas
  // variáveis para que soltar um não solte o outro.
  let reelByKey = false;
  let reelByMouse = false;
  /** Envia ao Rust se a carretilha está segurada (1) ou solta (0) no minijogo de pesca. */
  function updateReelHold() {
    if (wasm) wasm.set_reel_hold(reelByKey || reelByMouse ? 1 : 0);
  }
  /**
   * Converte as teclas de movimento pressionadas numa máscara de 4 bits e a envia ao Rust.
   *
   * ```text
   * bit 0 (1) = cima    W ou ↑        bit 2 (4) = esquerda  A ou ←
   * bit 1 (2) = baixo   S ou ↓        bit 3 (8) = direita   D ou →
   * ```
   *
   * Diagonais são a soma (ex.: 2 + 8 = 10 = baixo-direita); `Game::input_mask` em
   * `src/world/mod.rs` usa a mesma convenção. Chamada a cada `keydown`/`keyup` e ao perder o
   * foco da janela.
   */
  function updateInputMask() {
    let mask = 0;
    if (keys.has("KeyW") || keys.has("ArrowUp")) mask |= 1;
    if (keys.has("KeyS") || keys.has("ArrowDown")) mask |= 2;
    if (keys.has("KeyA") || keys.has("ArrowLeft")) mask |= 4;
    if (keys.has("KeyD") || keys.has("ArrowRight")) mask |= 8;
    if (wasm) wasm.set_input(mask);
  }

  // Teclado. Ordem de tratamento:
  //   1. digitando num campo de texto (nome da fazenda): só Esc é tratado;
  //   2. setas e espaço nunca rolam a página;
  //   3. com o menu aberto: só Esc ("Voltar");
  //   4. sem jogo em andamento: nada;
  //   5. Esc fecha a janela aberta ou, se não houver, abre o menu de pausa;
  //   6. atalhos de janela: I mochila, H habilidades, B decoração, C cozinha, R romances,
  //      M mapa, G mina (abre ou fecha a mesma janela; `e.repeat` evita alternar sem parar
  //      com a tecla segurada);
  //   7. 1–9 e 0 escolhem o slot da barra rápida (0 → slot 10, índice 9);
  //   8. E interage (ou fecha a janela do JS); Espaço usa o item da mão ou, pescando
  //      (modo 3), segura a carretilha;
  //   9. qualquer outra tecla entra em `keys` (movimento).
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
      if (e.repeat) return;
      customModal = customModal === "romance" ? null : "romance";
      wasm.close_modals();
      readStateFromWasm();
      syncHud();
      return;
    }
    if (e.code === "KeyM") {
      if (e.repeat) return;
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
    // "Digit1"…"Digit0" = fileira numérica de cima (o teclado numérico gera "Numpad*" e cai
    // no caso genérico do fim).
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
    // Espaço: no minijogo de pesca (modo 3 = `FishingMode::Reeling`) é "segurar" — as repetições
    // automáticas da tecla só reafirmam o estado. Fora dele é um toque: fecha manhã/diálogo ou
    // usa o item da mão (`press_action`: ferramenta, semente, comida, lançar/fisgar a linha).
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

  // Soltar espaço solta a carretilha; soltar qualquer tecla a remove do conjunto de movimento.
  window.addEventListener("keyup", (e) => {
    if (e.code === "Space") {
      reelByKey = false;
      updateReelHold();
    }
    keys.delete(e.code);
    updateInputMask();
  });

  // Na janela inteira (não só no canvas): soltar o botão em qualquer lugar solta a carretilha.
  window.addEventListener("mouseup", () => {
    reelByMouse = false;
    updateReelHold();
  });

  // Ao perder o foco (Alt+Tab, clique fora), o navegador não envia `keyup` das teclas que
  // estavam seguradas; sem esta limpeza o personagem continuaria andando sozinho.
  window.addEventListener("blur", () => {
    reelByKey = false;
    reelByMouse = false;
    updateReelHold();
    keys.clear();
    updateInputMask();
  });

  /**
   * Converte a posição do mouse (px CSS da janela) em pixel da tela do jogo (0–479, 0–269).
   *
   * O canvas ocupa a janela inteira com `object-fit: contain`: a imagem 16:9 é ampliada até
   * caber e o resto vira faixa vazia ("letterbox") nas laterais ou em cima/embaixo. Por isso
   * não basta dividir pelo tamanho do elemento:
   *
   * ```text
   * aspecto da imagem = 480/270 ≈ 1,78
   * janela mais larga que a imagem → drawW = altura·1,78, faixas laterais offX = (largura−drawW)/2
   * janela mais alta  que a imagem → drawH = largura/1,78, faixas em cima/embaixo offY = (altura−drawH)/2
   * sx = ⌊(clientX − rect.left − offX) / drawW · 480⌋   (idem para sy com 270)
   * ```
   *
   * Clicar numa faixa vazia dá coordenadas fora da faixa válida (negativas ou ≥ 480/270); quem
   * chama deve filtrar. `scaleX`/`scaleY` são calculados mas não usados.
   *
   * @param {MouseEvent} e evento com `clientX`/`clientY`.
   * @returns {{sx: number, sy: number}} pixel da tela do jogo (pode estar fora da tela).
   */
  function eventToPixel(e) {
    const rect = canvas.getBoundingClientRect();
    const scaleX = 480 / rect.width;
    const scaleY = 270 / rect.height;
    // Compensa as faixas vazias de `object-fit: contain` (letterbox).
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

  // Passar o mouse: o Rust converte o pixel da tela em tile do mundo (somando a câmera) para
  // desenhar o realce do tile sob o cursor; fora da tela o realce some.
  canvas.addEventListener("mousemove", (e) => {
    if (!wasm || menuMode) return;
    const { sx, sy } = eventToPixel(e);
    wasm.set_hover_pixel(sx, sy);
  });

  // Clique no mundo. Na pesca o botão esquerdo tem papel próprio: no minijogo (modo 3) segura a
  // carretilha; com a linha na água (1 = esperando, 2 = mordeu) equivale a `press_action`
  // (fisgar ou recolher). Fora da pesca, o clique vira `click_canvas(sx, sy, direito?)`, e o
  // Rust (`Game::click_world`) decide a ação pelo que está sob o clique — morador, animal ou
  // tile —; em geral o botão direito interage e o esquerdo usa o item da mão.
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
    // Clique nas faixas vazias do letterbox: ignorado.
    if (sx < 0 || sy < 0 || sx >= 480 || sy >= 270) return;
    wasm.click_canvas(sx, sy, e.button === 2 ? 1 : 0);
    readStateFromWasm();
    syncHud();
  });

  // O widget de pesca fica por cima do canvas; sem este ouvinte, clicar nele não seguraria a
  // carretilha. `preventDefault` evita seleção de texto/arrasto da imagem do peixe.
  document.getElementById("fishing-widget").addEventListener("mousedown", (e) => {
    if (e.button === 0 && wasm && wasm.fishing_mode() === 3) {
      e.preventDefault();
      reelByMouse = true;
      updateReelHold();
    }
  });

  /**
   * Atualiza o widget do minijogo de pesca (coluna d'água, barra verde, peixe, baú e
   * progresso) a partir dos getters numéricos do WASM. Chamada por `frame` a cada quadro —
   * aqui 60 Hz importam, porque peixe e barra se movem continuamente.
   *
   * Todas as posições chegam como frações 0–1 da altura da coluna (0 = fundo) e viram
   * `bottom`/`height` em %. Não usa o JSON de estado: cada getter é uma chamada barata que
   * devolve um `f32`, sem serializar nada.
   *
   * * `fishing_bar_pos`/`fishing_bar_size`: base e altura da barra de captura;
   * * `fishing_fish_pos`: altura do peixe. "Peixe na barra" usa a mesma folga de ±0,03 que o
   *   Rust (`src/world/fishing.rs`) para encher o progresso;
   * * `fishing_progress`: 0–1; a barra lateral nunca fica abaixo de 2% para continuar visível;
   * * `fishing_treasure_state`: −1 = sem baú, 2 = baú já pego (mostra ✨), senão a altura do
   *   baú (0–1);
   * * `fishing_fish_item`: id do item do peixe (90–97), para o ícone.
   *
   * Fora do modo 3 apenas esconde o widget.
   */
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
    // Só muda a cor da barra (classe CSS); a regra de captura em si roda no Rust.
    const onFish = fishPos >= barPos - 0.03 && fishPos <= barPos + barSize + 0.03;
    barEl.classList.toggle("on-fish", onFish);

    const fishEl = document.getElementById("fish-target-icon");
    const iconUrl = getItemIconUrl(fishItem);
    // Troca o `src` só quando o peixe muda: reatribuir a mesma data URL a cada quadro faria o
    // navegador reprocessar a imagem à toa.
    if (fishEl.dataset.src !== iconUrl) {
      fishEl.src = iconUrl;
      fishEl.dataset.src = iconUrl;
    }
    fishEl.style.bottom = `${fishPos * 100}%`;

    const trEl = document.getElementById("fish-treasure");
    // Baú: −1 sem baú; > 1,5 (o Rust usa 2,0) já capturado; senão a altura atual (0–1).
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

  // O botão direito é ação de jogo (interagir), nunca o menu de contexto do navegador.
  canvas.addEventListener("contextmenu", (e) => e.preventDefault());

  // Roda do mouse percorre a barra rápida (para baixo = próximo slot), com volta circular
  // entre 0 e 9. Ignorada com qualquer janela aberta — menu, janela do JS, loja, cozinha,
  // diálogo ou resumo da manhã —, onde a roda deve rolar a janela e não trocar o item da mão
  // por trás dela (AUD-24 acrescentou as três últimas).
  window.addEventListener("wheel", (e) => {
    if (!wasm || menuMode || customModal) return;
    if (state && (state.activeShop > 0 || state.kitchenOpen || state.morning || state.dialogueNpc >= 0)) return;
    const dir = e.deltaY > 0 ? 1 : -1;
    // `+ 10` antes do `% 10` evita resto negativo quando `selected + dir` = −1.
    const next = ((state ? state.selected : 0) + dir + 10) % 10;
    wasm.select_slot(next);
    readStateFromWasm();
    syncHud();
  });

  // Botões do painel superior esquerdo: equivalem aos atalhos de teclado. Cada um alterna sua
  // janela do JS, fecha as janelas da simulação (`close_modals`) e força a sincronização.
  // Também liberam o áudio (`audio.ensure`), por serem gestos do usuário.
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
  // "👤 Saves": abre a lista de fazendas do menu; "Voltar" leva ao menu de pausa.
  document.getElementById("btn-profiles").onclick = () => {
    if (!saveStore) return;
    showMenu("slots-load", "pause");
  };
  document.getElementById("btn-menu").onclick = () => showMenu("pause", "pause");
  document.getElementById("btn-audio").onclick = (e) => {
    const on = audio.toggle();
    e.currentTarget.textContent = on ? "🎵 Som: ON" : "🔇 Som: OFF";
  };
  // Salvar manual: som de moeda no sucesso e um aviso no toast do HUD por 2,2 s. O aviso vai
  // para `jsToast`, que `syncHud` respeita até vencer (antes era escrito direto no elemento e
  // o `syncHud` seguinte o apagava — AUD-24).
  document.getElementById("btn-save").onclick = () => {
    audio.ensure();
    const saved = saveToBrowser();
    if (saved) audio.playSfx(8);
    const text = saved ? `💾 ${saveStore.active().name} salva neste navegador!` : saveError;
    jsToast = { text, until: performance.now() + 2200 };
    syncHud();
  };

  // ---- Inicialização do WebAssembly e laço principal ----

  /**
   * Carrega o WASM, prepara o armazenamento local, mostra o menu e inicia o laço de quadros.
   *
   * 1. `instantiateStreaming` compila o binário enquanto ele ainda está sendo baixado; exige
   *    que o servidor responda com `Content-Type: application/wasm`. Se falhar (servidor
   *    simples com outro MIME, por exemplo), baixa de novo como `ArrayBuffer` e usa
   *    `instantiate`. O objeto de importações é vazio: o Rust não chama funções do JS.
   * 2. `init_game` cria a simulação (necessária para desenhar ícones no menu).
   * 3. Abre o repositório de saves; se o `localStorage` falhar, o jogo continua sem saves.
   * 4. Registra os salvamentos automáticos: ao esconder ou fechar a aba (`visibilitychange`,
   *    `pagehide` — preferidos a `unload`, que nem sempre dispara) e a cada 20 s de relógio
   *    real enquanto houver um jogo iniciado (inclusive com o menu de pausa aberto).
   * 5. Agenda `frame` com `requestAnimationFrame`.
   *
   * Erros de carregamento são mostrados no menu pelo `.catch` no fim do arquivo.
   */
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

    // Carimbo (ms, `performance.now`) do quadro anterior, para medir o `dt`.
    let lastTs = performance.now();
    // Segundos acumulados desde a última sincronização do HUD.
    let uiTimer = 0;

    /**
     * Um quadro do jogo, agendado por `requestAnimationFrame` (o navegador chama antes de
     * pintar a tela, tipicamente 60 vezes por segundo, e pausa em abas ocultas).
     *
     * ```text
     * dt = min(0,05 s, (ts − tsAnterior) / 1000)
     * menu aberto ou sem jogo → só reagenda (simulação parada)
     * tick_game(dt)                    avança relógio, movimento, pesca, NPCs...
     * enquanto pop_sfx() ≠ 0: toca     esvazia a fila circular (16 posições) de sons do Rust
     * render_frame() → putImageData    copia 480·270·4 = 518 400 bytes RGBA para o canvas
     * syncFishingWidget()              a cada quadro (movimento contínuo)
     * a cada ≥ 0,12 s: readStateFromWasm + syncHud
     * ```
     *
     * O teto de 50 ms no `dt` evita que uma pausa longa (aba em segundo plano, depuração)
     * vire um salto gigante na simulação: o jogo fica mais lento em vez de "teleportar".
     * O framebuffer não é copiado para um array JS: a visão aponta direto para a memória do
     * WASM e `putImageData` copia os bytes para o canvas na hora; a visão é recriada a cada
     * quadro porque qualquer chamada ao WASM pode, em tese, ter feito a memória crescer e
     * destacado o `ArrayBuffer` anterior.
     *
     * @param {DOMHighResTimeStamp} ts instante do quadro em ms, fornecido pelo navegador.
     */
    function frame(ts) {
      const dt = Math.min(0.05, (ts - lastTs) / 1000);
      lastTs = ts;

      if (!gameStarted || menuMode) {
        requestAnimationFrame(frame);
        return;
      }
      wasm.tick_game(dt);

      // Esvazia a fila de efeitos sonoros do WASM (0 = fila vazia).
      let sfx = wasm.pop_sfx();
      while (sfx !== 0) {
        audio.playSfx(sfx);
        sfx = wasm.pop_sfx();
      }

      // Copia o framebuffer 480×270 de pixel-art direto da memória linear do WASM. Cada pixel
      // é um `u32` montado por `rgba()` (r | g<<8 | b<<16 | a<<24); em little-endian isso fica
      // na memória como os bytes R, G, B, A — o layout que `ImageData` espera.
      const fbPtr = wasm.render_frame();
      const pixels = new Uint8ClampedArray(wasm.memory.buffer, fbPtr, 480 * 270 * 4);
      const imgData = new ImageData(pixels, 480, 270);
      ctx.putImageData(imgData, 0, 0);

      syncFishingWidget();

      // HUD e janelas a ~8 Hz: suficiente para texto e barras, e poupa o JSON a cada quadro.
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

  // Ponto de entrada: qualquer falha de download/compilação aparece no lugar do menu.
  boot().catch((err) => {
    console.error("Erro ao iniciar WebAssembly:", err);
    menuContent.innerHTML = `<h2>Não foi possível iniciar</h2><p class="menu-error">${escapeHtml(err.message)}</p>`;
  });
})();

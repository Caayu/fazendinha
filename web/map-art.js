// Atlas ilustrado do Vale Verde (janela "Mapa", tecla M, do frontend 2D em `web/app.js`).
//
// Desenha em um `<canvas>` de 528×204 px um mapa em pixel-art das três áreas externas — Fazenda
// (oeste), Vila Mineral (centro) e Montanha da Mina (leste) — e converte a posição do jogador
// na simulação em um ponto desse mapa. As coordenadas seguem os mapas de tiles externos do
// núcleo Rust (`FARM_W×FARM_H`, `TOWN_W×TOWN_H`, `MOUNTAIN_W×MOUNTAIN_H` em
// `src/world/mod.rs`): cada tile vira um quadrado de `SCALE` = 4 px. O desenho não lê os tiles
// reais do jogo; é uma ilustração feita à mão que reproduz os pontos de referência (estrada,
// lago, lojas, caverna) nas mesmas coordenadas.
//
// Não depende do WASM: só de `state.mapIdx`, `state.px`, `state.py` e `state.houseStyle` do
// JSON da simulação. Por isso pode ser testado em Node (`tests/map-art.mjs`).
//
// Padrão de módulo "UMD" simplificado: a IIFE abaixo recebe o objeto global e uma fábrica.
// No navegador (`<script>` comum) a API vira `globalThis.FazendinhaMapArt`; no Node, onde
// existe `module.exports` (o arquivo é carregado como CommonJS), ela também é exportada — é
// assim que o teste faz `import atlas from "../web/map-art.js"`.
//
// API: `WIDTH`, `HEIGHT`, `REGIONS`, `locate(state)`, `draw(canvas, houseStyle)`,
// `drawPlayer(canvas)`.
(function (root, factory) {
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  root.FazendinhaMapArt = api;
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  // Tamanho do atlas em px de canvas (o `<canvas id="atlas-canvas">` de `app.js` tem o mesmo).
  const WIDTH = 528;
  const HEIGHT = 204;
  // Px de atlas por tile do jogo. Aumentar exigiria um canvas maior para caber as 3 regiões.
  const SCALE = 4;
  /**
   * Retângulo de cada região no atlas: `x`, `y` = canto superior esquerdo em px do atlas;
   * `w`, `h` = largura e altura *em tiles* (iguais às dimensões do mapa no Rust). A região
   * ocupa `w·SCALE × h·SCALE` px: Fazenda 176×128, Vila 192×136, Montanha 128×104. Entre elas
   * ficam faixas de 8 px por onde passam os trechos de estrada de ligação.
   */
  const REGIONS = {
    farm: { x: 8, y: 36, w: 44, h: 32 },
    town: { x: 192, y: 36, w: 48, h: 34 },
    mountain: { x: 392, y: 40, w: 32, h: 26 },
  };
  /**
   * Interiores não têm lugar próprio no atlas: o marcador vai para a porta do prédio na área
   * externa. Chave = `MapId` do Rust; valor = [região, tile x, tile y].
   * 2 casa, 7 celeiro, 8 galinheiro (Fazenda); 3 armazém, 4 rancho, 5 ferraria, 6 taverna
   * (Vila); 9 mina → boca da caverna na Montanha (tile fracionário para centralizar).
   */
  const interiors = {
    2: ["farm", 8, 6], 7: ["farm", 30, 5], 8: ["farm", 36, 5],
    3: ["town", 10, 8], 4: ["town", 10, 25],
    5: ["town", 31, 8], 6: ["town", 30, 25],
    9: ["mountain", 28.5, 12.5],
  };

  /**
   * Converte o estado do jogo em um ponto do atlas (px), mais a região e se é interior.
   *
   * ```text
   * tile  = (px, py) / 16                     pixels da simulação → tiles (fracionário)
   *         ou o tile fixo da porta, se for um interior
   * tile' = clamp(tile, 0, w − 1)             nunca sai da região
   * ponto = região.(x, y) + tile' · SCALE + SCALE/2   centro do quadrado do tile
   * ```
   *
   * Mapas desconhecidos caem na Fazenda; valores não numéricos viram 0. Os campos são
   * convertidos com `Number`, então também aceita strings.
   *
   * @param {{mapIdx: number, px: number, py: number}} state recorte do JSON da simulação
   *   (`px`, `py` em pixels da simulação, 16 por tile).
   * @returns {{x: number, y: number, region: string, indoors: boolean}} posição em px do atlas.
   */
  function locate(state) {
    const index = Number(state.mapIdx);
    // [região, tx, ty] se o jogador está num interior; `undefined` nas áreas externas.
    const fixed = interiors[index];
    // Áreas externas: 0 Fazenda, 1 Vila, 10 Montanha (`MapId`); o resto cai na Fazenda.
    const regionName = fixed?.[0] || ({ 0: "farm", 1: "town", 10: "mountain" })[index] || "farm";
    const region = REGIONS[regionName];
    const tx = fixed ? fixed[1] : Number(state.px) / 16;
    const ty = fixed ? fixed[2] : Number(state.py) / 16;
    const x = region.x + Math.max(0, Math.min(region.w - 1, Number.isFinite(tx) ? tx : 0)) * SCALE + SCALE / 2;
    const y = region.y + Math.max(0, Math.min(region.h - 1, Number.isFinite(ty) ? ty : 0)) * SCALE + SCALE / 2;
    return { x, y, region: regionName, indoors: !!fixed };
  }

  /**
   * Pinta o atlas inteiro no canvas (chamada uma vez por abertura da janela "Mapa").
   *
   * Ordem das camadas: moldura de pergaminho → grama das três regiões → detalhes de cada
   * região (estradas, água, plantações, prédios, árvores, flores) → trechos de estrada entre as
   * regiões → contornos → títulos e legendas. Tudo é feito com retângulos `fillRect` em
   * coordenadas inteiras e `imageSmoothingEnabled = false`, para bordas nítidas de pixel-art
   * quando o CSS amplia o canvas.
   *
   * A "aleatoriedade" (tons de grama, cascalho) vem de `hash(x, y, seed)`, uma função
   * determinística: o mapa sai idêntico em toda abertura, sem guardar nada. Custo: um
   * `fillRect` por tile de grama (44·32 + 48·34 + 32·26 = 3 872) mais os detalhes, a cada
   * abertura da janela.
   *
   * @param {HTMLCanvasElement} canvas destino de 528×204 px.
   * @param {number} [houseStyle] cor do telhado da casa da fazenda: 0 terracota, 1 azul,
   *   2 rosa (`state.houseStyle`); valor fora disso volta à terracota.
   */
  function draw(canvas, houseStyle = 0) {
    const c = canvas.getContext("2d");
    c.imageSmoothingEnabled = false;
    // Atalho de desenho: retângulo cheio, em pixels do atlas.
    const r = (x, y, w, h, color) => { c.fillStyle = color; c.fillRect(x, y, w, h); };
    // Um tile (SCALE×SCALE pixels) da região `area`, em coordenadas de tile dentro dela.
    const tile = (area, x, y, color) => r(area.x + x * SCALE, area.y + y * SCALE, SCALE, SCALE, color);
    // Hash inteiro de (x, y, seed): combinação linear com primos (37, 71, 53) misturada por XOR
    // com o produto x·y·11, para quebrar o padrão diagonal que uma soma linear produziria.
    // `>>> 0` converte para inteiro sem sinal de 32 bits, então `h % n` nunca é negativo.
    const hash = (x, y, seed) => ((x * 37 + y * 71 + seed * 53) ^ (x * y * 11)) >>> 0;
    // Preenche a região com tons de grama escolhidos pelo hash e, em ~1 de cada 9 tiles, um
    // pontinho claro de 1 px (flor/brilho).
    const grass = (area, seed, colors) => {
      for (let y = 0; y < area.h; y++) for (let x = 0; x < area.w; x++) {
        const h = hash(x, y, seed);
        tile(area, x, y, colors[h % colors.length]);
        if (h % 9 === 0) r(area.x + x * SCALE + 1, area.y + y * SCALE + 1, 1, 1, "#c3d582");
      }
    };
    // Árvore de ~8×10 px no tile (x, y): tronco, copa escura, copa clara e um brilho; `pine`
    // usa verdes azulados e copa mais alta (pinheiros da montanha).
    const tree = (area, x, y, pine = false) => {
      const px = area.x + x * SCALE, py = area.y + y * SCALE;
      r(px + 3, py + 5, 2, 5, "#5e4a32");
      r(px + 1, py + (pine ? 1 : 2), 6, 6, pine ? "#305b50" : "#3e7652");
      r(px + 2, py, 4, 4, pine ? "#52856c" : "#69a66a");
      r(px + 3, py + 1, 1, 2, "#a8c987");
    };
    // Canteiros de flores de 2×2 px, alternando amarelo e rosa, com miolo claro.
    const flowers = (area, points) => points.forEach(([x, y], i) => {
      const px = area.x + x * SCALE + 1, py = area.y + y * SCALE + 1;
      r(px, py, 2, 2, i % 2 ? "#ffe6a0" : "#e895a1");
      r(px + 1, py + 1, 1, 1, "#fff5d2");
    });
    // Prédio de `w×h` tiles com canto no tile (x, y): paredes creme, beiral escuro, telhado da
    // cor `roof`, porta centralizada embaixo e duas janelas.
    const house = (area, x, y, w, h, roof) => {
      const px = area.x + x * SCALE, py = area.y + y * SCALE;
      r(px + 1, py + 4, w * SCALE - 2, h * SCALE - 4, "#f1dcae");
      r(px, py + 2, w * SCALE, 5, "#5d3d36");
      r(px + 1, py, w * SCALE - 2, 5, roof);
      r(px + Math.floor(w * SCALE / 2) - 2, py + h * SCALE - 5, 4, 5, "#825c41");
      r(px + 3, py + 8, 3, 3, "#85b6bd");
      r(px + w * SCALE - 6, py + 8, 3, 3, "#85b6bd");
    };
    // Placa de título no topo (y = 9..25 px) com `width` px de largura a partir de `x`; o texto
    // é centralizado e escrito na linha de base y = 20.
    const label = (text, x, width) => {
      r(x, 9, width, 16, "#4d3a30");
      r(x + 1, 10, width - 2, 14, "#f2dcae");
      c.fillStyle = "#4b3a2d";
      c.font = "bold 8px monospace";
      c.textAlign = "center";
      c.fillText(text, x + width / 2, 20);
    };

    // Pergaminho: moldura marrom de 3 px, borda clara de 2 px e o fundo.
    r(0, 0, WIDTH, HEIGHT, "#654934");
    r(3, 3, WIDTH - 6, HEIGHT - 6, "#e8d4a9");
    r(5, 5, WIDTH - 10, HEIGHT - 10, "#d7c194");
    // 55 fibras de 1 px espalhadas sem aleatoriedade: multiplicar `i` por um número primo
    // (97, 53) e tirar o resto pela largura/altura útil salta pelo papel de forma irregular.
    for (let i = 0; i < 55; i++) {
      const x = 8 + (i * 97) % (WIDTH - 16), y = 27 + (i * 53) % (HEIGHT - 36);
      r(x, y, 1, 1, "#c3ac7b");
    }

    const farm = REGIONS.farm, town = REGIONS.town, mountain = REGIONS.mountain;
    grass(farm, 1, ["#7da95f", "#85af65", "#78a458", "#8db668"]);
    grass(town, 4, ["#8fb56c", "#84aa62", "#94b971", "#80a65f"]);
    grass(mountain, 8, ["#799a68", "#6f9562", "#83a472", "#789d69"]);

    // Fazenda: a longa estrada para leste, casa, pasto, plantação e lago de pesca.
    // Estrada (linhas 15–16) com cascalho em dois tons; trilha da casa até a estrada (x 8–9).
    for (let x = 8; x < 44; x++) for (let y = 15; y <= 16; y++) tile(farm, x, y, hash(x, y, 2) % 3 ? "#c59c67" : "#b88d59");
    for (let y = 7; y <= 16; y++) for (let x = 8; x <= 9; x++) tile(farm, x, y, "#c49a65");
    // Lago (6×5 tiles) com reflexos claros espalhados pelo hash.
    for (let y = 23; y <= 27; y++) for (let x = 4; x <= 9; x++) tile(farm, x, y, hash(x, y, 5) % 3 ? "#4e9bb0" : "#75b6c4");
    // Plantação 12×10: `(x + y) % 3 !== 0` deixa uma diagonal de grama a cada 3 tiles (sulcos)
    // e `(x + y) % 2` alterna dois tons de terra.
    for (let y = 19; y <= 28; y++) for (let x = 13; x <= 24; x++) if ((x + y) % 3 !== 0) tile(farm, x, y, (x + y) % 2 ? "#896944" : "#a58152");
    // Cerca do pasto (x 26–40, y 3–13), com uma porteira de 3 tiles no lado de baixo (x 27–29).
    for (let x = 26; x <= 40; x++) { tile(farm, x, 3, "#bd9464"); if (x < 27 || x > 29) tile(farm, x, 13, "#bd9464"); }
    for (let y = 3; y <= 13; y++) { tile(farm, 26, y, "#bd9464"); tile(farm, 40, y, "#bd9464"); }
    // Casa (telhado conforme `houseStyle`), celeiro e galinheiro.
    house(farm, 5, 3, 6, 4, ["#b65f4d", "#4d789f", "#b66483"][houseStyle] || "#b65f4d");
    house(farm, 27, 2, 6, 4, "#9b604d");
    house(farm, 34, 2, 5, 4, "#b87750");
    // Poço: um retângulo azul de 4×6 px no tile (15, 6).
    r(farm.x + 15 * SCALE, farm.y + 6 * SCALE, 4, 6, "#79adbc");
    for (const [x, y] of [[1, 1], [8, 1], [18, 5], [22, 7], [4, 19], [16, 25], [1, 24], [39, 22], [1, 12]]) tree(farm, x, y);
    flowers(farm, [[13, 8], [20, 11], [24, 23], [37, 19], [5, 20], [33, 9]]);

    // Vila: quatro lojas em volta da praça, fonte, rio e ponte.
    // Rua principal oeste–leste (linhas 14–17) e praça calçada (x 16–32, y 11–21) com um tom
    // mais escuro em diagonal a cada 4 tiles.
    for (let x = 0; x < 48; x++) for (let y = 14; y <= 17; y++) tile(town, x, y, "#c5b39a");
    for (let x = 16; x <= 32; x++) for (let y = 11; y <= 21; y++) tile(town, x, y, (x + y) % 4 ? "#d5c6ad" : "#b9a891");
    // Ruelas norte–sul que levam às portas das lojas.
    for (let y = 9; y <= 26; y++) for (let x of [9, 10, 11, 29, 30, 31]) tile(town, x, y, "#c9b8a0");
    // Rio (x 39–41) em xadrez de dois azuis, com a ponte de madeira onde cruza a rua.
    for (let y = 1; y < 33; y++) for (let x = 39; x <= 41; x++) tile(town, x, y, y >= 14 && y <= 17 ? "#a76d48" : (x + y) % 2 ? "#4b98ac" : "#70b5c2");
    // Lojas: armazém e rancho (oeste, norte/sul), ferraria e taverna (leste, norte/sul) — as
    // mesmas posições usadas por `interiors` para o marcador.
    house(town, 7, 4, 7, 5, "#b7794e");
    house(town, 7, 21, 7, 5, "#a85d48");
    house(town, 28, 4, 7, 5, "#667a8e");
    house(town, 27, 21, 8, 5, "#a96a54");
    // Fonte da praça: tanque azul de 8×8 px e o jato claro acima.
    r(town.x + 24 * SCALE, town.y + 16 * SCALE, 8, 8, "#598ea3");
    r(town.x + 24 * SCALE + 2, town.y + 16 * SCALE - 3, 4, 5, "#b9d7d5");
    for (const [x, y] of [[2, 3], [4, 10], [18, 4], [24, 5], [4, 24], [19, 25], [35, 10], [44, 8], [44, 23]]) tree(town, x, y);
    flowers(town, [[17, 11], [30, 11], [17, 21], [30, 21], [43, 11], [45, 20], [20, 9], [24, 24]]);

    // Montanha: trilha sinuosa, nascente, pinheiros, paredão de rocha e boca da caverna.
    // Paredão de pedra no leste (x 27–31), em dois cinzas.
    for (let y = 6; y <= 20; y++) for (let x = 27; x < 32; x++) tile(mountain, x, y, hash(x, y, 3) % 3 ? "#8b8676" : "#aaa08a");
    // Trilha em três trechos que sobem para nordeste: chega do oeste na linha 14–16 e termina
    // diante da caverna, nas linhas 11–13.
    for (let x = 0; x <= 11; x++) for (let y = 14; y <= 16; y++) tile(mountain, x, y, "#bea072");
    for (let x = 10; x <= 21; x++) for (let y = 12; y <= 15; y++) tile(mountain, x, y, "#bea072");
    for (let x = 20; x <= 27; x++) for (let y = 11; y <= 13; y++) tile(mountain, x, y, "#bea072");
    // Nascente (4×4 tiles) a sudoeste.
    for (let y = 18; y <= 21; y++) for (let x = 2; x <= 5; x++) tile(mountain, x, y, "#65acb9");
    // Rocha escura em volta da entrada e a boca da caverna (o marcador da mina fica em 28,5/12,5).
    for (let y = 11; y <= 14; y++) for (let x = 28; x <= 30; x++) tile(mountain, x, y, "#5c5c5a");
    r(mountain.x + 28 * SCALE, mountain.y + 12 * SCALE, 10, 8, "#2d3036");
    r(mountain.x + 29 * SCALE, mountain.y + 13 * SCALE, 3, 4, "#151f29");
    for (const [x, y] of [[3, 5], [6, 7], [9, 5], [14, 6], [18, 8], [22, 5], [4, 19], [8, 21], [13, 20], [18, 22], [22, 18], [24, 21]]) tree(mountain, x, y, true);
    flowers(mountain, [[5, 12], [7, 11], [15, 17], [20, 17]]);

    // Trechos de estrada nas faixas de 8 px entre as regiões (Fazenda termina em x = 184 e a
    // Vila começa em 192; a Vila termina em 384 e a Montanha começa em 392), na altura das
    // estradas internas.
    r(184, 97, 8, 12, "#be9a6c");
    r(384, 97, 8, 12, "#be9a6c");
    // Contorno de 1 px em volta de cada região. Uma linha de canvas é centrada na coordenada:
    // com x inteiro ela cobriria meio pixel de cada lado (borrada). Deslocar −0,5 alinha o
    // traço exatamente sobre uma coluna de pixels, deixando a linha nítida.
    for (const area of [farm, town, mountain]) {
      c.strokeStyle = "#6d5b43";
      c.lineWidth = 1;
      c.strokeRect(area.x - .5, area.y - .5, area.w * SCALE + 1, area.h * SCALE + 1);
    }
    // Títulos das regiões (placas no topo) e legendas no rodapé (y = 188).
    label("FAZENDA VALE VERDE", 17, 158);
    label("VILA MINERAL", 228, 120);
    label("MONTANHA DA MINA", 397, 120);
    c.fillStyle = "#5c4a35";
    c.font = "bold 7px monospace";
    c.textAlign = "center";
    c.fillText("LAGO  •  PASTO  •  PLANTAÇÕES", 96, 188);
    c.fillText("LOJAS  •  PRAÇA  •  PONTE", 288, 188);
    c.fillText("TRILHA  •  CAVERNA", 456, 188);
  }

  /**
   * Pinta o bonequinho do marcador "VOCÊ" (12×16 px): chapéu de palha, rosto com olhos,
   * camisa azul, braços e botas. O CSS amplia o canvas com `image-rendering: pixelated`.
   *
   * @param {HTMLCanvasElement} canvas destino de 12×16 px (dentro de `#atlas-player`).
   */
  function drawPlayer(canvas) {
    const c = canvas.getContext("2d");
    c.imageSmoothingEnabled = false;
    c.clearRect(0, 0, 12, 16);
    // Atalho: retângulo cheio em pixels do sprite.
    const r = (x, y, w, h, color) => { c.fillStyle = color; c.fillRect(x, y, w, h); };
    r(2, 1, 8, 2, "#70422b"); r(1, 3, 10, 2, "#c58a4e");
    r(3, 5, 6, 4, "#f1c79c"); r(4, 6, 1, 1, "#3a2c2e"); r(7, 6, 1, 1, "#3a2c2e");
    r(2, 9, 8, 4, "#4c7f9a"); r(1, 10, 1, 3, "#f1c79c"); r(10, 10, 1, 3, "#f1c79c");
    r(3, 13, 2, 3, "#604734"); r(7, 13, 2, 3, "#604734");
  }

  // API pública; `interiors`, `SCALE` e os auxiliares de desenho ficam privados ao fechamento.
  return { WIDTH, HEIGHT, REGIONS, locate, draw, drawPlayer };
});

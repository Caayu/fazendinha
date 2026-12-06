// Arte animada da tela de título do frontend 2D (`web/app.js`, menu principal).
//
// Pinta uma paisagem de entardecer em pixel-art (céu em faixas, sol, nuvens, montanhas, floresta,
// riacho, casinha, plantação, cerca, flores e pétalas) num canvas na resolução do jogo
// (480×270, `#menu-art`) e o logotipo "FAZENDINHA / VALE VERDE" com uma fonte bitmap 5×7 em
// outro canvas (440×112, `#menu-logo-art`). O CSS amplia os dois com `image-rendering:
// pixelated`, mantendo os pixels nítidos. É tudo desenho procedural com retângulos: não há
// imagens nem dependência do WASM.
//
// Exposto como `globalThis.FazendinhaTitleArt = { start }`. `app.js` chama `start` ao mostrar
// o título e chama a função devolvida para parar a animação ao entrar no jogo (ou no menu de
// pausa, que mostra o jogo ao fundo).
(function (root) {
  /**
   * Começa a animar a tela de título e devolve uma função que a interrompe.
   *
   * Laço de animação: `requestAnimationFrame` chama `draw` a cada atualização da tela, mas um
   * novo quadro só é pintado quando passaram ≥ 45 ms desde o último (≈ 22 quadros/s), o
   * bastante para o movimento lento e mais leve que 60 repinturas por segundo. Cada quadro
   * pintado incrementa `tick`, o "relógio" de todas as animações (nuvens, brilho, pétalas).
   * Se o usuário pediu menos movimento ao sistema (`prefers-reduced-motion`), a cena é pintada
   * uma única vez e fica parada.
   *
   * @param {HTMLCanvasElement} canvas tela da paisagem (480×270).
   * @param {HTMLCanvasElement} logoCanvas tela do logotipo (440×112).
   * @returns {() => void} para a animação (cancela o quadro agendado).
   */
  function start(canvas, logoCanvas) {
    const ctx = canvas.getContext("2d", { alpha: false });
    ctx.imageSmoothingEnabled = false;
    const logo = logoCanvas.getContext("2d");
    logo.imageSmoothingEnabled = false;
    const w = canvas.width, h = canvas.height;
    // Preferência de acessibilidade do sistema; `?.` tolera ambientes sem `matchMedia`.
    const reducedMotion = root.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches || false;
    // frameId: id do `requestAnimationFrame` pendente; last: instante (ms) do último quadro
    // pintado; tick: quadros pintados até agora; running: `false` depois de parar.
    let frameId = 0, last = 0, tick = 0, running = true;
    // Retângulo com a posição arredondada para o pixel inteiro: objetos que andam em frações de
    // pixel por quadro (nuvens, pétalas) "pulam" de pixel em pixel, como em um jogo retrô, em
    // vez de borrar com antisserrilhado.
    const block = (x, y, width, height, color) => {
      ctx.fillStyle = color;
      ctx.fillRect(Math.round(x), Math.round(y), width, height);
    };
    // Hash inteiro determinístico de (x, y): soma com primos + termo cruzado x·y, misturada por
    // XOR com `x << 7`; `>>> 0` deixa o resultado sem sinal (32 bits) para usar com `%`. Serve
    // de "aleatório" reprodutível para alturas de árvores e posições de flores e pétalas.
    const hash = (x, y) => ((x * 761 + y * 397 + x * y * 23) ^ (x << 7)) >>> 0;
    // Nuvem em blocos (~40×15 px por unidade de `scale`) com o canto superior esquerdo em
    // (x, y): base, corpo, sombra esverdeada embaixo e um tufo no topo.
    function cloud(x, y, scale) {
      block(x + 5 * scale, y, 25 * scale, 4 * scale, "#fff4cc");
      block(x, y + 4 * scale, 40 * scale, 8 * scale, "#fff4cc");
      block(x + 4 * scale, y + 12 * scale, 33 * scale, 3 * scale, "#d7e8db");
      block(x + 10 * scale, y - 4 * scale, 9 * scale, 4 * scale, "#fff8dc");
    }
    // Pinheiro com o tronco centrado em x e a base da copa em y: três camadas de verde que
    // estreitam para cima (meia-largura `size`, `size − 3`, `size − 6` px), ponta e um reflexo.
    function pine(x, y, size) {
      block(x - 2, y, 4, 26, "#69452f");
      block(x - size, y + 2, size * 2, 9, "#244f49");
      block(x - size + 3, y - 7, (size - 3) * 2, 10, "#326d58");
      block(x - size + 6, y - 15, (size - 6) * 2, 9, "#44835f");
      block(x - 2, y - 19, 4, 4, "#5e9d72");
      block(x - size + 3, y + 3, 5, 2, "#77aa6d");
    }
    // Fonte bitmap 5×7: cada letra são 7 linhas de 5 colunas, "1" = pixel aceso. Só tem as
    // letras de "FAZENDINHA VALE VERDE"; qualquer outra vira espaço em `pixelWord`.
    const letters = {
      " ": ["00000", "00000", "00000", "00000", "00000", "00000", "00000"],
      A: ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
      D: ["11110", "10001", "10001", "10001", "10001", "10001", "11110"],
      E: ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
      F: ["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
      H: ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
      I: ["11111", "00100", "00100", "00100", "00100", "00100", "11111"],
      L: ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
      N: ["10001", "11001", "10101", "10101", "10011", "10001", "10001"],
      R: ["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
      V: ["10001", "10001", "10001", "10001", "10001", "01010", "00100"],
      Z: ["11111", "00001", "00010", "00100", "01000", "10000", "11111"],
    };
    /**
     * Escreve `text` centralizado no canvas do logotipo, com a fonte 5×7 ampliada.
     *
     * Cada caractere ocupa 6 colunas (5 da letra + 1 de espaço), e cada célula vira um
     * quadrado de `scale` px. A largura total é `len·6·scale − scale` (sem o espaço depois da
     * última letra), logo `startX = (larguraCanvas − len·6·scale + scale) / 2` centraliza.
     *
     * Cada pixel aceso é pintado em três passadas: sombra deslocada (+3, +5) px; contorno — o
     * mesmo quadrado repetido 2 px para cima, baixo, esquerda e direita; e o preenchimento. O
     * preenchimento usa `glint` numa faixa de 3 colunas que percorre o texto
     * (`(coluna + ⌊tick/4⌋) % 34 < 3`: avança uma coluna a cada 4 quadros e se repete a cada
     * 34 colunas), `light` nas 2 linhas de cima (realce) e `main` no resto.
     *
     * @param {string} text texto em maiúsculas.
     * @param {number} y topo do texto, em px do canvas.
     * @param {number} scale px por célula da fonte.
     * @param {{shadow: string, edge: string, light: string, main: string, glint: string}} colors
     *   cores CSS de cada passada.
     */
    function pixelWord(text, y, scale, colors) {
      const startX = Math.floor((logoCanvas.width - text.length * 6 * scale + scale) / 2);
      for (let i = 0; i < text.length; i++) {
        const glyph = letters[text[i]] || letters[" "];
        for (let row = 0; row < 7; row++) for (let col = 0; col < 5; col++) {
          if (glyph[row][col] !== "1") continue;
          const x = startX + (i * 6 + col) * scale, py = y + row * scale;
          logo.fillStyle = colors.shadow; logo.fillRect(x + 3, py + 5, scale, scale);
          logo.fillStyle = colors.edge;
          for (const [dx, dy] of [[-2, 0], [2, 0], [0, -2], [0, 2]]) logo.fillRect(x + dx, py + dy, scale, scale);
          logo.fillStyle = (i * 6 + col + Math.floor(tick / 4)) % 34 < 3 ? colors.glint : row < 2 ? colors.light : colors.main;
          logo.fillRect(x, py, scale, scale);
        }
      }
    }
    // Logotipo: "FAZENDINHA" em dourado (células de 6 px), "VALE VERDE" em verde (4 px) e duas
    // estrelinhas em forma de "+" ao lado. Repintado a cada quadro por causa do brilho.
    function drawLogo() {
      logo.clearRect(0, 0, logoCanvas.width, logoCanvas.height);
      pixelWord("FAZENDINHA", 8, 6, { shadow: "#243d3a", edge: "#6d3f2c", light: "#fff1b8", main: "#f7cf75", glint: "#fff9df" });
      pixelWord("VALE VERDE", 77, 4, { shadow: "#213c39", edge: "#31533f", light: "#e9f8c1", main: "#abd77e", glint: "#ffffff" });
      logo.fillStyle = "#f6dc92";
      for (const x of [66, 370]) { logo.fillRect(x, 86, 9, 3); logo.fillRect(x + 3, 83, 3, 9); }
    }
    /**
     * Pinta um quadro completo (logotipo e paisagem, de trás para a frente) — o "algoritmo do
     * pintor": o que é desenhado depois fica por cima.
     *
     * @param {DOMHighResTimeStamp} ts instante em ms, fornecido por `requestAnimationFrame`.
     */
    function draw(ts) {
      if (!running) return;
      // Agenda o próximo antes de decidir se este quadro pinta, para o laço não parar.
      if (!reducedMotion) frameId = requestAnimationFrame(draw);
      // Limita a ~22 quadros/s (um a cada ≥ 45 ms).
      if (ts - last < 45 && !reducedMotion) return;
      last = ts;
      tick++;
      drawLogo();
      // Céu de entardecer: 15 faixas de 10 px; a cor muda a cada 25 px (`⌊y/25⌋`, 6 tons do
      // azul ao laranja), formando degraus discretos em vez de um degradê suave.
      for (let y = 0; y < 150; y += 10) {
        const colors = ["#5b9eaf", "#68a8b1", "#7db8b3", "#a7cbb0", "#d5d4a3", "#efcf91"];
        block(0, y, w, 10, colors[Math.min(colors.length - 1, Math.floor(y / 25))]);
      }
      // Sol "redondo" em pixel-art: um quadrado e dois retângulos em cruz, que juntos aparam os
      // cantos; mais um reflexo claro.
      block(369, 34, 29, 29, "#f9df9a");
      block(373, 30, 21, 37, "#ffe9ad");
      block(365, 38, 37, 21, "#ffe9ad");
      block(378, 35, 6, 4, "#fff4cf");
      // Nuvens com velocidades diferentes (1/5, 1/8 e 1/11 px por quadro): a diferença dá
      // sensação de profundidade (paralaxe). `% 560` (580, 600) faz a nuvem voltar ao início
      // depois de atravessar a tela, e `− 55` a faz entrar por fora da borda esquerda.
      cloud(((46 + tick / 5) % 560) - 55, 29, 1);
      cloud(((257 + tick / 8) % 580) - 55, 66, 1);
      cloud(((420 + tick / 11) % 600) - 55, 18, 1);
      // Montanhas em duas camadas, floresta e um riacho sinuoso. A cordilheira do fundo é mais
      // clara e azulada que a da frente (perspectiva atmosférica).
      ctx.fillStyle = "#658c8c";
      ctx.beginPath(); ctx.moveTo(0, 137); ctx.lineTo(0, 104); ctx.lineTo(46, 73); ctx.lineTo(98, 119);
      ctx.lineTo(167, 87); ctx.lineTo(232, 133); ctx.lineTo(307, 70); ctx.lineTo(390, 131);
      ctx.lineTo(450, 91); ctx.lineTo(480, 112); ctx.lineTo(480, 160); ctx.fill();
      ctx.fillStyle = "#426d66";
      ctx.beginPath(); ctx.moveTo(0, 166); ctx.lineTo(0, 128); ctx.lineTo(74, 116); ctx.lineTo(139, 145);
      ctx.lineTo(215, 110); ctx.lineTo(292, 147); ctx.lineTo(390, 109); ctx.lineTo(480, 138);
      ctx.lineTo(480, 180); ctx.fill();
      // Chão a partir de y = 157 e uma faixa de grama mais clara.
      block(0, 157, w, 113, "#4c8b59");
      block(0, 166, w, 5, "#68a369");
      // Linha de floresta no horizonte: uma árvore a cada 11 px, com 4–11 px de altura extra
      // escolhidos pelo hash.
      for (let x = 0; x < w; x += 11) {
        const height = 4 + hash(x, 12) % 8;
        block(x, 156 - height, 6, height + 8, "#2d6954");
        block(x + 3, 156 - height - 3, 3, 7, "#3f805b");
      }
      // Riacho: polígono em zigue-zague do horizonte (y ≈ 163) até a borda de baixo.
      ctx.fillStyle = "#377b98";
      ctx.beginPath(); ctx.moveTo(287, 270); ctx.lineTo(308, 217); ctx.lineTo(283, 182);
      ctx.lineTo(300, 163); ctx.lineTo(331, 163); ctx.lineTo(312, 181);
      ctx.lineTo(345, 217); ctx.lineTo(337, 270); ctx.fill();
      // Reflexos na água: 9 tracinhos em diagonal que tremulam deslocando-se 0–2 px (`tick % 3`).
      for (let i = 0; i < 9; i++) block(289 + i * 5 + (tick % 3), 185 + i * 8, 6, 2, "#83c8cb");
      // Uma casinha e fileiras de plantação ancoram o primeiro plano.
      block(52, 159, 82, 58, "#634a35");
      block(58, 164, 70, 48, "#e8c997");
      block(47, 151, 92, 12, "#944d42");
      block(56, 142, 74, 11, "#b3654c");
      block(67, 167, 17, 18, "#60492e");
      block(70, 169, 11, 13, "#b9e1cf");
      block(104, 181, 19, 31, "#80533b");
      block(108, 184, 12, 28, "#a37249");
      block(116, 199, 2, 2, "#f5d582");
      block(53, 210, 80, 4, "#6c4d35");
      // Plantação: 4 fileiras de terra com 16 mudas cada; fileiras alternadas deslocadas 3 px.
      // As folhas sobem e descem 0–2 px com `(tick + col) % 3`, defasadas por coluna, como uma
      // onda de vento.
      for (let row = 0; row < 4; row++) {
        block(7, 222 + row * 12, 177, 5, "#825f3d");
        for (let col = 0; col < 16; col++) {
          const x = 12 + col * 10 + (row % 2) * 3, y = 218 + row * 12;
          block(x, y, 3, 8, "#2f6f42");
          block(x - 2, y + (tick + col) % 3, 6, 3, "#70ae55");
        }
      }
      // Pinheiros em primeiro plano: [x, y, meia-largura da copa].
      for (const [x, y, size] of [[17, 161, 14], [161, 174, 15], [205, 160, 17], [401, 171, 18], [452, 178, 15]]) pine(x, y, size);
      // Cerca: travessa horizontal e um mourão a cada 18 px.
      block(377, 218, 86, 6, "#785d3b");
      for (let x = 382; x < 462; x += 18) block(x, 210, 4, 28, "#63472e");
      // 36 flores em posições fixas dadas pelo hash, pulando a faixa do riacho (x 291–345).
      for (let i = 0; i < 36; i++) {
        const x = hash(i, 2) % w, y = 177 + hash(i, 5) % 86;
        if (x > 290 && x < 346) continue;
        block(x, y, 2, 2, i % 3 ? "#e9c6ac" : "#f7dc7b");
        block(x + 2, y + 1, 1, 1, "#fff2cc");
      }
      // Pétalas flutuando devagar, encaixadas em pixels inteiros (via `block`). Cada uma parte
      // de uma posição do hash e anda (i % 3 + 1)/3 px por quadro na horizontal e
      // (i % 2 + 1)/5 px na vertical; `% w` e `% h` as fazem reaparecer do outro lado.
      for (let i = 0; i < 12; i++) {
        const x = (hash(i, 8) + tick * (i % 3 + 1) / 3) % w;
        const y = (hash(i, 9) + tick * (i % 2 + 1) / 5) % h;
        block(x, y, 2, 2, i % 2 ? "#ffe6bb" : "#ffcaaf");
      }
    }
    // Primeiro quadro; a partir dele `draw` se reagenda sozinho.
    frameId = requestAnimationFrame(draw);
    // Função de parada: `running = false` cobre um `draw` que já esteja na fila.
    return () => { running = false; cancelAnimationFrame(frameId); };
  }
  root.FazendinhaTitleArt = { start };
})(typeof globalThis !== "undefined" ? globalThis : this);

// Small animated landscape drawn at game resolution, then scaled with crisp pixels.
(function (root) {
  function start(canvas, logoCanvas) {
    const ctx = canvas.getContext("2d", { alpha: false });
    ctx.imageSmoothingEnabled = false;
    const logo = logoCanvas.getContext("2d");
    logo.imageSmoothingEnabled = false;
    const w = canvas.width, h = canvas.height;
    const reducedMotion = root.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches || false;
    let frameId = 0, last = 0, tick = 0, running = true;
    const block = (x, y, width, height, color) => {
      ctx.fillStyle = color;
      ctx.fillRect(Math.round(x), Math.round(y), width, height);
    };
    const hash = (x, y) => ((x * 761 + y * 397 + x * y * 23) ^ (x << 7)) >>> 0;
    function cloud(x, y, scale) {
      block(x + 5 * scale, y, 25 * scale, 4 * scale, "#fff4cc");
      block(x, y + 4 * scale, 40 * scale, 8 * scale, "#fff4cc");
      block(x + 4 * scale, y + 12 * scale, 33 * scale, 3 * scale, "#d7e8db");
      block(x + 10 * scale, y - 4 * scale, 9 * scale, 4 * scale, "#fff8dc");
    }
    function pine(x, y, size) {
      block(x - 2, y, 4, 26, "#69452f");
      block(x - size, y + 2, size * 2, 9, "#244f49");
      block(x - size + 3, y - 7, (size - 3) * 2, 10, "#326d58");
      block(x - size + 6, y - 15, (size - 6) * 2, 9, "#44835f");
      block(x - 2, y - 19, 4, 4, "#5e9d72");
      block(x - size + 3, y + 3, 5, 2, "#77aa6d");
    }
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
    function drawLogo() {
      logo.clearRect(0, 0, logoCanvas.width, logoCanvas.height);
      pixelWord("FAZENDINHA", 8, 6, { shadow: "#243d3a", edge: "#6d3f2c", light: "#fff1b8", main: "#f7cf75", glint: "#fff9df" });
      pixelWord("VALE VERDE", 77, 4, { shadow: "#213c39", edge: "#31533f", light: "#e9f8c1", main: "#abd77e", glint: "#ffffff" });
      logo.fillStyle = "#f6dc92";
      for (const x of [66, 370]) { logo.fillRect(x, 86, 9, 3); logo.fillRect(x + 3, 83, 3, 9); }
    }
    function draw(ts) {
      if (!running) return;
      if (!reducedMotion) frameId = requestAnimationFrame(draw);
      if (ts - last < 45 && !reducedMotion) return;
      last = ts;
      tick++;
      drawLogo();
      // Sunset sky with four discrete bands and a soft square sun.
      for (let y = 0; y < 150; y += 10) {
        const colors = ["#5b9eaf", "#68a8b1", "#7db8b3", "#a7cbb0", "#d5d4a3", "#efcf91"];
        block(0, y, w, 10, colors[Math.min(colors.length - 1, Math.floor(y / 25))]);
      }
      block(369, 34, 29, 29, "#f9df9a");
      block(373, 30, 21, 37, "#ffe9ad");
      block(365, 38, 37, 21, "#ffe9ad");
      block(378, 35, 6, 4, "#fff4cf");
      cloud(((46 + tick / 5) % 560) - 55, 29, 1);
      cloud(((257 + tick / 8) % 580) - 55, 66, 1);
      cloud(((420 + tick / 11) % 600) - 55, 18, 1);
      // Layered mountains, forest and a winding stream.
      ctx.fillStyle = "#658c8c";
      ctx.beginPath(); ctx.moveTo(0, 137); ctx.lineTo(0, 104); ctx.lineTo(46, 73); ctx.lineTo(98, 119);
      ctx.lineTo(167, 87); ctx.lineTo(232, 133); ctx.lineTo(307, 70); ctx.lineTo(390, 131);
      ctx.lineTo(450, 91); ctx.lineTo(480, 112); ctx.lineTo(480, 160); ctx.fill();
      ctx.fillStyle = "#426d66";
      ctx.beginPath(); ctx.moveTo(0, 166); ctx.lineTo(0, 128); ctx.lineTo(74, 116); ctx.lineTo(139, 145);
      ctx.lineTo(215, 110); ctx.lineTo(292, 147); ctx.lineTo(390, 109); ctx.lineTo(480, 138);
      ctx.lineTo(480, 180); ctx.fill();
      block(0, 157, w, 113, "#4c8b59");
      block(0, 166, w, 5, "#68a369");
      for (let x = 0; x < w; x += 11) {
        const height = 4 + hash(x, 12) % 8;
        block(x, 156 - height, 6, height + 8, "#2d6954");
        block(x + 3, 156 - height - 3, 3, 7, "#3f805b");
      }
      ctx.fillStyle = "#377b98";
      ctx.beginPath(); ctx.moveTo(287, 270); ctx.lineTo(308, 217); ctx.lineTo(283, 182);
      ctx.lineTo(300, 163); ctx.lineTo(331, 163); ctx.lineTo(312, 181);
      ctx.lineTo(345, 217); ctx.lineTo(337, 270); ctx.fill();
      for (let i = 0; i < 9; i++) block(289 + i * 5 + (tick % 3), 185 + i * 8, 6, 2, "#83c8cb");
      // A little farmhouse and orderly crop rows anchor the foreground.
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
      for (let row = 0; row < 4; row++) {
        block(7, 222 + row * 12, 177, 5, "#825f3d");
        for (let col = 0; col < 16; col++) {
          const x = 12 + col * 10 + (row % 2) * 3, y = 218 + row * 12;
          block(x, y, 3, 8, "#2f6f42");
          block(x - 2, y + (tick + col) % 3, 6, 3, "#70ae55");
        }
      }
      for (const [x, y, size] of [[17, 161, 14], [161, 174, 15], [205, 160, 17], [401, 171, 18], [452, 178, 15]]) pine(x, y, size);
      block(377, 218, 86, 6, "#785d3b");
      for (let x = 382; x < 462; x += 18) block(x, 210, 4, 28, "#63472e");
      for (let i = 0; i < 36; i++) {
        const x = hash(i, 2) % w, y = 177 + hash(i, 5) % 86;
        if (x > 290 && x < 346) continue;
        block(x, y, 2, 2, i % 3 ? "#e9c6ac" : "#f7dc7b");
        block(x + 2, y + 1, 1, 1, "#fff2cc");
      }
      // Slow floating petals, snapped to whole pixels.
      for (let i = 0; i < 12; i++) {
        const x = (hash(i, 8) + tick * (i % 3 + 1) / 3) % w;
        const y = (hash(i, 9) + tick * (i % 2 + 1) / 5) % h;
        block(x, y, 2, 2, i % 2 ? "#ffe6bb" : "#ffcaaf");
      }
    }
    frameId = requestAnimationFrame(draw);
    return () => { running = false; cancelAnimationFrame(frameId); };
  }
  root.FazendinhaTitleArt = { start };
})(typeof globalThis !== "undefined" ? globalThis : this);

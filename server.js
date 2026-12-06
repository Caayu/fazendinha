// Servidor HTTP local do jogo 2D (`npm start` → http://127.0.0.1:8080). Só serve os arquivos
// estáticos de `web/` com o tipo MIME certo (o navegador exige `application/wasm` para o
// `.wasm`) e sem cache, para que um `npm run build` apareça ao recarregar. Só desenvolvimento:
// escuta em 127.0.0.1 e não é usado em produção.
const http = require("http");
const fs = require("fs");
const path = require("path");

const PORT = process.env.PORT || 8080;
const WEB_DIR = path.join(__dirname, "web");

// Tipo MIME por extensão; o que não estiver aqui vai como `application/octet-stream`.
const MIME = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".png": "image/png",
  ".json": "application/json; charset=utf-8",
};

// Resolve a URL (sem query) para um arquivo dentro de `web/`; `/` vira `index.html`. O
// `path.normalize` + `startsWith(WEB_DIR)` recusa caminhos que tentam sair da pasta (`..`).
const server = http.createServer((req, res) => {
  const cleanUrl = (req.url || "/").split("?")[0];
  const rel = cleanUrl === "/" ? "index.html" : cleanUrl.replace(/^\/+/, "");
  const filePath = path.normalize(path.join(WEB_DIR, rel));

  if (!filePath.startsWith(WEB_DIR)) {
    res.writeHead(403);
    res.end("Forbidden");
    return;
  }

  fs.readFile(filePath, (err, data) => {
    if (err) {
      res.writeHead(404);
      res.end("Not Found");
      return;
    }
    const ext = path.extname(filePath).toLowerCase();
    res.writeHead(200, {
      "Content-Type": MIME[ext] || "application/octet-stream",
      "Cache-Control": "no-cache",
    });
    res.end(data);
  });
});

server.listen(PORT, "127.0.0.1", () => {
  console.log(`Fazendinha WebAssembly rodando em http://127.0.0.1:${PORT}`);
});

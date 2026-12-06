#!/usr/bin/env node
// Servidor de arquivos estáticos mínimo, sem dependências, para testar localmente a versão web
// do app HD-2D (`crates/cozy_hd2d/web/`, gerada por `build-web.ps1`).
//
// Por que não abrir o `index.html` direto (file://)? Navegadores bloqueiam `import` de módulos
// ES e o carregamento do `.wasm` fora de HTTP, e `WebAssembly.instantiateStreaming` exige o
// tipo `application/wasm`. Este servidor entrega cada arquivo com o MIME certo e
// `Cache-Control: no-cache` (como o servidor não envia ETag nem Last-Modified, na prática o
// navegador baixa tudo de novo a cada recarga e nunca usa um `.wasm` velho).
//
// Uso: `node crates/cozy_hd2d/serve-web.mjs [porta]` (ou `PORT=... node ...`); padrão 8090.
// Escuta apenas em 127.0.0.1, ou seja, só esta máquina acessa.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Em módulos ES não existe `__dirname`; ele é reconstruído a partir da URL do próprio arquivo.
const __dirname = path.dirname(fileURLToPath(import.meta.url));
// Pasta servida: `crates/cozy_hd2d/web`.
const root = path.join(__dirname, "web");
// Porta: variável de ambiente PORT, senão 1º argumento, senão 8090.
const port = Number(process.env.PORT || process.argv[2] || 8090);

// Tipo MIME por extensão; o resto sai como `application/octet-stream` (download genérico).
const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".png": "image/png",
  ".svg": "image/svg+xml",
};

// Cada requisição: URL → caminho de arquivo dentro de `root` → lê do disco → responde.
const server = http.createServer((req, res) => {
  // `req.url` é só o caminho (+ query); `new URL` precisa de uma base para analisá-lo. A query
  // (`?bench=1`) é descartada: ela é lida pelo jogo no navegador, não pelo servidor.
  const reqUrl = new URL(req.url || "/", `http://${req.headers.host || "localhost"}`);
  // Desfaz o percent-encoding (%20 → espaço). Observação: entrada malformada (ex.: "%E0%A4%A")
  // faz `decodeURIComponent` lançar `URIError`, que não é tratado aqui e derruba o processo.
  let relPath = decodeURIComponent(reqUrl.pathname);
  if (relPath === "/") relPath = "/index.html";
  // Proteção contra "path traversal" (`/../../segredo`): depois de normalizar, o caminho tem
  // de continuar dentro de `root`. A checagem é por prefixo de texto; uma pasta irmã cujo nome
  // comece com "web" (ex.: "web2") também passaria — hoje não existe nenhuma.
  const filePath = path.normalize(path.join(root, relPath));
  if (!filePath.startsWith(root)) {
    res.writeHead(403);
    res.end("Forbidden");
    return;
  }
  // Lê o arquivo inteiro para a memória a cada pedido (simples, aceitável para testes locais;
  // o `pkg/cozy_hd2d_bg.wasm` gerado hoje passa de 60 MB). Qualquer erro — arquivo
  // inexistente ou um diretório — vira 404.
  fs.readFile(filePath, (err, data) => {
    if (err) {
      res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
      res.end("Not found");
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

// Só a interface local (127.0.0.1): outros computadores da rede não alcançam o servidor.
server.listen(port, "127.0.0.1", () => {
  console.log(`Fazendinha Cozy HD-2D static server: http://127.0.0.1:${port}/`);
});

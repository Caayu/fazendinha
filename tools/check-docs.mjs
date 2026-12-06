// Verificação rápida da documentação, para rodar antes de cada commit e no CI (`quality.yml`).
//
// Uso (na raiz):
//   node tools/check-docs.mjs
//
// Duas checagens, as duas em poucos segundos e sem compilar nada:
//
//   1. Links relativos dos arquivos Markdown versionados: cada `[texto](caminho)` que não é URL
//      (http, https, mailto) nem âncora pura (`#seção`) precisa apontar para um arquivo ou pasta
//      que existe, resolvido a partir da pasta do próprio `.md`. Um `:linha` no fim
//      (`src/save.rs:120`) e uma âncora (`arquivo.md#seção`) são ignorados na comparação. Links
//      dentro de blocos de código (```) não contam: lá são exemplos, não links.
//   2. Cobertura de comentários do código próprio, lida de `doc-coverage.mjs --json`: todo item
//      contado (função, struct, campo, enum, variante, const...) precisa ter comentário — `///`
//      ou comum — logo acima. Funções, structs, campos, enums, tipos e módulos precisam do `///`
//      (documentação de verdade); variantes e constantes aceitam comentário comum, como o
//      projeto já faz em tabelas grandes.
//
// Sai com código 1 e lista o que falhou; 0 quando tudo passa. Não publica nada nem altera
// arquivos: é seguro em qualquer lugar.
//
// Por que um script próprio e não uma ferramenta pronta de links: o repositório não tem
// dependências npm, e a regra de "caminho relativo ao .md" com o sufixo `:linha` é específica
// daqui (os capítulos de `docs/learning` citam linhas assim).

import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, normalize } from 'node:path';

// Roda `git` com os argumentos dados e devolve a saída como texto.
const git = (...a) => execFileSync('git', a, { encoding: 'utf8', maxBuffer: 1 << 28 });
process.chdir(git('rev-parse', '--show-toplevel').trim());

const problems = [];

// ---- 1. Links relativos ----

// `[texto](alvo)`; o alvo para no primeiro espaço ou `)` (títulos `"..."` depois do espaço são
// descartados). Imagens `![...](...)` entram igual.
const LINK = /\[[^\]]*\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g;
const markdown = git('ls-files', '*.md').split('\n').filter(Boolean);
let links = 0;
for (const file of markdown) {
  let inFence = false;
  readFileSync(file, 'utf8')
    .split('\n')
    .forEach((line, i) => {
      if (/^\s*(```|~~~)/.test(line)) inFence = !inFence;
      if (inFence) return;
      // Trechos `entre crases` também são exemplo, não link.
      const text = line.replace(/`[^`]*`/g, '');
      for (const m of text.matchAll(LINK)) {
        const target = m[1];
        if (/^(https?:|mailto:|#)/.test(target)) continue;
        links++;
        const path = decodeURIComponent(target.split('#')[0]).replace(/:\d+(-\d+)?$/, '');
        if (!path) continue;
        const resolved = normalize(join(dirname(file), path));
        if (!existsSync(resolved)) problems.push(`${file}:${i + 1}: link quebrado -> ${target}`);
      }
    });
}

// ---- 2. Cobertura de comentários ----

// Categorias que exigem `///` (documentação); as outras aceitam comentário comum.
const NEEDS_DOC = new Set(['fn', 'struct', 'field', 'enum', 'type', 'mod']);
const report = JSON.parse(
  execFileSync(process.execPath, ['tools/doc-coverage.mjs', '--json'], {
    encoding: 'utf8',
    maxBuffer: 1 << 28,
  }),
);
let items = 0;
for (const f of report.files) {
  for (const [kind, v] of Object.entries(f.stats || {})) {
    items += v.total;
    const have = NEEDS_DOC.has(kind) ? v.doc : v.commented;
    if (have < v.total) {
      const what = NEEDS_DOC.has(kind) ? 'sem ///' : 'sem comentário';
      problems.push(`${f.file}: ${v.total - have} ${kind} ${what} (${have}/${v.total})`);
    }
  }
  if (f.lang === 'rust' && !f.moduleDoc) problems.push(`${f.file}: sem documentação de módulo (//!)`);
}

if (problems.length) {
  console.error(`check-docs: ${problems.length} problema(s)\n` + problems.map((p) => `  ${p}`).join('\n'));
  process.exit(1);
}
console.log(
  `check-docs: OK (${markdown.length} arquivos .md, ${links} links relativos, ${items} itens de código comentados)`,
);

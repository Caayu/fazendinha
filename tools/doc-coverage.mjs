#!/usr/bin/env node
// Mede a cobertura documental e o tamanho do código próprio do projeto.
//
// Uso:
//   node tools/doc-coverage.mjs [--json] [--rev <rev>] [caminhos...]
//
// Sem caminhos, analisa os arquivos próprios versionados (Rust, WGSL/WESL e JavaScript); código
// gerado e binários ficam de fora. Com `--rev`, lê os arquivos daquela revisão do git em vez da
// cópia de trabalho — é assim que se compara "antes" e "depois".
//
// O que é contado (Rust, a partir dos tokens de `code-lexer.mjs`):
//   * itens: `fn`, `struct`, `enum`, `trait`, `type`, `const`, `static` e `mod { … }` em linha
//     (fora de corpos de função); métodos de `impl` e de `trait` contam como funções;
//   * campos nomeados de structs e variantes de enums;
//   * "documentado" = há um comentário `///` ou `/** */` logo acima (atributos `#[…]` entre o
//     comentário e o item são permitidos); "comentado" = documentado ou com comentário comum
//     acima/na mesma linha.
//   * itens de teste (`#[cfg(test)] mod …` e arquivos `*_tests.rs`) são contados à parte.
// WGSL/WESL e JS usam heurísticas mais simples (funções, structs e campos com comentário acima).
//
// Também lista arquivos com mais de 800 linhas de código e funções Rust com mais de 80 linhas de
// código, os dois sinais de "arquivo/função grande demais" usados na auditoria. "Linha de código"
// é uma linha com pelo menos um token de código (comentários e linhas em branco não contam), para
// que documentar um arquivo não o faça parecer maior. Números são medidas, não metas: quantidade
// de comentário não substitui a qualidade do que está escrito.

import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { languageOf, tokenize } from './code-lexer.mjs';

const args = process.argv.slice(2);
let json = false;
let rev = null;
const only = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--json') json = true;
  else if (args[i] === '--rev') rev = args[++i];
  else only.push(args[i]);
}

// Roda `git` com os argumentos dados e devolve a saída como texto.
const git = (...a) => execFileSync('git', a, { encoding: 'utf8', maxBuffer: 1 << 28 });
process.chdir(git('rev-parse', '--show-toplevel').trim());

// Arquivos próprios: tudo que o git versiona e o léxico entende, menos evidências e binários.
const listed = rev ? git('ls-tree', '-r', '--name-only', rev) : git('ls-files');
const files = (only.length ? only : listed.split('\n'))
  .filter(Boolean)
  .filter((f) => languageOf(f) && !f.endsWith('.css') && !f.includes('/evidence/') && !f.startsWith('docs/'));

// Conteúdo de `f` na revisão `--rev`, ou na cópia de trabalho quando não há `--rev`.
const read = (f) => (rev ? git('show', `${rev}:${f}`) : readFileSync(f, 'utf8'));

const ITEM_KW = new Set(['fn', 'struct', 'enum', 'trait', 'type', 'const', 'static', 'mod', 'union']);
const QUALIFIERS = new Set(['pub', 'crate', 'super', 'in', 'self', '(', ')', 'unsafe', 'extern', 'async', 'const', 'default']);

/** Analisa um arquivo Rust e devolve as contagens por categoria e as funções longas. */
function analyzeRust(path, src) {
  const { tokens: t, tokenLines: tl, comments } = tokenize('rust', src);
  // Linhas que terminam um comentário de documentação ou comum (para "logo acima").
  const docEnd = new Set();
  const anyEnd = new Set();
  const sameLine = new Set();
  for (const c of comments) {
    const endLine = c.line + (c.text.match(/\n/g) || []).length;
    const isDoc = /^\/\/\/(?!\/)|^\/\*\*(?!\*)/.test(c.text);
    if (isDoc) docEnd.add(endLine);
    if (!/^\/\/!|^\/\*!/.test(c.text)) anyEnd.add(endLine);
    sameLine.add(c.line);
  }
  const moduleDoc = comments.some((c) => /^\/\/!|^\/\*!/.test(c.text));

  const stats = {};
  // Conta um item da categoria `kind` (prefixo `test_` dentro de testes): documentado com `///`
  // (`doc`) e/ou com qualquer comentário logo acima (`any`).
  const bump = (kind, test, doc, any) => {
    const k = test ? `test_${kind}` : kind;
    stats[k] ??= { total: 0, doc: 0, commented: 0 };
    stats[k].total++;
    if (doc) stats[k].doc++;
    if (doc || any) stats[k].commented++;
  };
  const longFns = [];

  // Pilha de contextos de chaves: o que abriu cada `{`.
  const stack = [];
  const allTest = /_tests\.rs$/.test(path);
  // Dentro do corpo de uma função? (itens locais não contam)
  const inFnBody = () => stack.some((s) => s.kind === 'fn');
  // Dentro de um teste? (arquivo `*_tests.rs` ou módulo/função de teste na pilha)
  const inTest = () => allTest || stack.some((s) => s.test);
  let pending = null; // cabeçalho de item aguardando sua `{` ou `;`

  // Primeira linha de um item, recuando sobre qualificadores e atributos `#[…]`.
  const startOf = (k) => {
    let j = k - 1;
    while (j >= 0) {
      if (QUALIFIERS.has(t[j]) || t[j] === '"C"') {
        j--;
        continue;
      }
      if (t[j] === ']') {
        let depth = 0;
        let m = j;
        for (; m >= 0; m--) {
          if (t[m] === ']') depth++;
          else if (t[m] === '[') {
            depth--;
            if (depth === 0) break;
          }
        }
        if (m > 0 && t[m - 1] === '#') {
          j = m - 2;
          continue;
        }
      }
      break;
    }
    return j + 1;
  };
  // Registra o item cujo token-chave está em `k`: acha onde começam os atributos, vê se é teste e
  // se há doc/comentário logo acima.
  const record = (kind, k, test) => {
    const s = startOf(k);
    const line = tl[s];
    // Atributos de teste no próprio item.
    const attrs = t.slice(s, k).join(' ');
    const isTest = test || /# \[ (test|cfg \( test \)) \]/.test(attrs);
    bump(kind, isTest, docEnd.has(line - 1), anyEnd.has(line - 1) || sameLine.has(tl[k]));
    return { line, isTest };
  };

  for (let k = 0; k < t.length; k++) {
    const tok = t[k];
    const top = stack[stack.length - 1];

    if (tok === '{') {
      const ctx = pending ?? { kind: 'block' };
      ctx.test = ctx.test || false;
      ctx.depthStart = tl[k];
      stack.push(ctx);
      pending = null;
      continue;
    }
    if (tok === '}') {
      const ctx = stack.pop();
      if (ctx && ctx.kind === 'fn' && ctx.line && !ctx.isTest) {
        const len = tl[k] - ctx.line + 1;
        // Linhas de código: linhas distintas com tokens entre o `fn` e o `}` final.
        const code = new Set(tl.slice(ctx.tokStart, k + 1)).size;
        if (code > 80) longFns.push({ name: ctx.name, line: ctx.line, len, code });
      }
      continue;
    }
    if (tok === ';' && pending) {
      pending = null;
      continue;
    }

    // Campos de struct e variantes de enum, direto dentro do corpo.
    if (top && (top.kind === 'struct' || top.kind === 'enum') && /^[A-Za-z_]\w*$/.test(tok) && !ITEM_KW.has(tok) && !QUALIFIERS.has(tok)) {
      const prev = t[startOf(k) - 1];
      if (prev === '{' || prev === ',') {
        if (top.kind === 'struct' && t[k + 1] === ':' && t[k + 2] !== ':') record('field', k, inTest());
        if (top.kind === 'enum') record('variant', k, inTest());
      }
    }

    if (!ITEM_KW.has(tok) || inFnBody()) continue;
    if (tok === 'const' && t[k + 1] === 'fn') continue; // `const fn`: conta no `fn`.
    if (tok === 'const' && t[k - 1] === '*') continue; // `*const T`: ponteiro cru, não um item.
    if (tok === 'static' && t[k - 1] === "'") continue; // `&'static T`: tempo de vida, não um item.
    // `mod x;` só declara o arquivo `x.rs`, cuja documentação é o `//!` dele: não conta aqui.
    if (tok === 'mod' && t[k + 2] !== '{') continue;
    const name = t[k + 1];
    if (!/^[A-Za-z_]\w*$/.test(name || '')) continue;
    if (tok === 'type' && top && top.kind === 'trait') continue;
    const kind = tok === 'fn' ? 'fn' : tok === 'mod' ? 'mod' : ['const', 'static'].includes(tok) ? 'const' : tok === 'union' ? 'struct' : tok;
    // `#[cfg(test)] mod x { … }` inteiro conta como teste.
    const s = startOf(k);
    const attrs = t.slice(s, k).join(' ');
    const testMod = tok === 'mod' && /cfg \( test \)/.test(attrs);
    const info = record(kind, k, inTest() || testMod);
    if (['fn', 'struct', 'enum', 'trait', 'mod'].includes(tok)) {
      pending = { kind: tok === 'mod' ? 'mod' : tok, name, line: info.line, isTest: info.isTest, test: info.isTest, tokStart: k };
    }
    if (tok === 'impl') pending = { kind: 'impl' };
  }
  return { moduleDoc, stats, longFns };
}

/** Heurística para WGSL/WESL e JS: funções, structs e campos com comentário logo acima. */
function analyzeSimple(lang, src) {
  const lines = src.split('\n');
  const stats = {};
  // Conta um item da categoria `kind`, comentado ou não.
  const bump = (kind, any) => {
    stats[kind] ??= { total: 0, doc: 0, commented: 0 };
    stats[kind].total++;
    if (any) {
      stats[kind].doc++;
      stats[kind].commented++;
    }
  };
  // A linha `i` tem comentário logo acima (pulando atributos `@…` do WGSL) ou na mesma linha?
  const commentAbove = (i) => {
    let j = i - 1;
    while (j >= 0 && /^\s*@/.test(lines[j]) && lang === 'wgsl') j--;
    // PowerShell comenta com `#` e `<# … #>`; os demais com `//`, `/* … */` ou ` * `.
    const above = lang === 'ps1' ? /^\s*(#|<#)/ : /^\s*(\/\/|\*|\/\*)/;
    return j >= 0 && above.test(lines[j]) || /\/\/|\/\*/.test(lines[i]);
  };
  let inStruct = false;
  lines.forEach((l, i) => {
    if (lang === 'wgsl') {
      if (/^\s*fn\s+\w+/.test(l)) bump('fn', commentAbove(i));
      if (/^\s*struct\s+\w+/.test(l)) {
        bump('struct', commentAbove(i));
        inStruct = true;
      } else if (inStruct && /^\s*}/.test(l)) inStruct = false;
      else if (inStruct && /^\s*\w+\s*:/.test(l)) bump('field', commentAbove(i));
      if (/^\s*(@group|var<|const\s)/.test(l)) bump('binding/const', commentAbove(i));
    } else {
      if (/^\s*(export\s+)?(async\s+)?function\s*\*?\s*\w+/.test(l) || /^\s*(export\s+)?(const|let)\s+\w+\s*=\s*(async\s*)?(\([^)]*\)|\w+)\s*=>/.test(l)) {
        bump('fn', commentAbove(i));
      }
    }
  });
  // Primeira linha com conteúdo, sem contar `#!` nem `<!DOCTYPE …>`.
  const first = lines.find((l) => l.trim() && !l.startsWith('#!') && !/^\s*<!DOCTYPE/i.test(l)) || '';
  const moduleDoc = (lang === 'ps1' ? /^\s*(#|<#)/ : /^\s*(\/\/|\/\*|<!--)/).test(first);
  return { moduleDoc, stats, longFns: [] };
}

const report = [];
for (const f of files) {
  let src;
  try {
    src = read(f);
  } catch {
    continue;
  }
  const lang = languageOf(f);
  const lines = src.split('\n').length;
  // Linhas com pelo menos um token de código.
  const codeLines = new Set(tokenize(lang, src).tokenLines).size;
  const r = lang === 'rust' ? analyzeRust(f, src) : analyzeSimple(lang, src);
  report.push({ file: f, lang, lines, codeLines, ...r });
}

const totals = {};
for (const r of report) {
  for (const [k, v] of Object.entries(r.stats)) {
    const key = `${r.lang}:${k}`;
    totals[key] ??= { total: 0, doc: 0, commented: 0 };
    totals[key].total += v.total;
    totals[key].doc += v.doc;
    totals[key].commented += v.commented;
  }
}

if (json) {
  console.log(JSON.stringify({ rev: rev ?? 'working-tree', files: report, totals }, null, 2));
} else {
  // Porcentagem com uma casa, ou "—" quando não há itens.
  const pct = (a, b) => (b ? `${((100 * a) / b).toFixed(1)}%` : '—');
  console.log(`Revisão: ${rev ?? 'cópia de trabalho'} · ${report.length} arquivos · ${report.reduce((s, r) => s + r.lines, 0)} linhas (${report.reduce((s, r) => s + r.codeLines, 0)} de código)`);
  console.log(`Arquivos com documentação de módulo: ${report.filter((r) => r.moduleDoc).length}/${report.length}`);
  console.log('\nCategoria                total   doc (///)   comentado');
  for (const [k, v] of Object.entries(totals).sort()) {
    console.log(`${k.padEnd(24)} ${String(v.total).padStart(5)}   ${pct(v.doc, v.total).padStart(9)}   ${pct(v.commented, v.total).padStart(9)}`);
  }
  console.log('\nArquivos com mais de 800 linhas de código (código / total):');
  for (const r of report.filter((r) => r.codeLines > 800).sort((a, b) => b.codeLines - a.codeLines)) {
    console.log(`  ${String(r.codeLines).padStart(5)} / ${String(r.lines).padStart(5)}  ${r.file}`);
  }
  console.log('\nFunções Rust (fora de testes) com mais de 80 linhas de código (código / total):');
  const longFns = report.flatMap((r) => r.longFns.map((f) => ({ ...f, file: r.file }))).sort((a, b) => b.code - a.code);
  for (const f of longFns) console.log(`  ${String(f.code).padStart(5)} / ${String(f.len).padStart(5)}  ${f.file}:${f.line} ${f.name}`);
}

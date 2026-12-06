#!/usr/bin/env node
// Prova mecânica de que uma mudança é só de comentários (ou de nomes de constantes).
//
// Uso:
//   node tools/verify-comment-only.mjs [--base <rev>] [--consts <arquivo.rs>]... [caminhos...]
//
// Para cada arquivo alterado em relação a `--base` (padrão `HEAD`), compara a sequência de tokens
// de código da versão base com a da cópia de trabalho, ignorando comentários e espaços (ver
// `code-lexer.mjs`). Sequências iguais ⇒ o compilador recebe o mesmo programa.
//
// `--consts` serve para refatorações do tipo "trocar número mágico por constante nomeada": as
// constantes `pub const NOME: T = valor;` do arquivo indicado que *não existiam* na versão base
// são substituídas pelo seu valor na versão nova (inclusive quando qualificadas, como
// `tiles::WATER`); as declarações delas e as declarações `use` são ignoradas. Se o resultado for
// igual ao original, cada constante nova foi colocada exatamente onde estava o número que ela
// representa — e nenhum outro token mudou.
//
// Saída: uma linha por arquivo (OK, DIFF, NEW, DELETED, SKIP). Código de saída 1 se houver DIFF.

import { execFileSync } from 'node:child_process';
import { readFileSync, existsSync } from 'node:fs';
import { languageOf, tokenize } from './code-lexer.mjs';

const args = process.argv.slice(2);
let base = 'HEAD';
const constFiles = [];
const paths = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--base') base = args[++i];
  else if (args[i] === '--consts') constFiles.push(args[++i]);
  else paths.push(args[i]);
}

// `stderr` ignorado: `git show` de um arquivo que não existe na base é esperado (arquivo novo).
const git = (...a) => execFileSync('git', a, { encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] });
const root = git('rev-parse', '--show-toplevel').trim();
process.chdir(root);

const files = paths.length
  ? paths
  : git('diff', '--name-only', base).split('\n').filter(Boolean);

// Tabela NOME -> tokens do valor: as constantes de `--consts` criadas desde `--base`.
const CONST_RE = /pub const ([A-Z][A-Z0-9_]*)\s*:\s*[^=]+=\s*([^;]+);/g;
const consts = new Map();
for (const f of constFiles) {
  let old = '';
  try {
    old = git('show', `${base}:${f.replaceAll('\\', '/')}`);
  } catch {
    old = ''; // arquivo novo: todas as constantes são novas
  }
  const existing = new Set([...old.matchAll(CONST_RE)].map((m) => m[1]));
  for (const m of readFileSync(f, 'utf8').matchAll(CONST_RE)) {
    if (!existing.has(m[1])) consts.set(m[1], tokenize('rust', m[2]).tokens);
  }
}

// Remove as declarações `pub const NOME …;` das constantes novas (o `;` final fica fora de
// colchetes, porque tipos como `[T; N]` também têm `;`).
function dropConstDecls(tokens) {
  const out = [];
  for (let i = 0; i < tokens.length; i++) {
    if (tokens[i] === 'pub' && tokens[i + 1] === 'const' && consts.has(tokens[i + 2]) && tokens[i + 3] === ':') {
      let depth = 0;
      while (i < tokens.length && !(tokens[i] === ';' && depth === 0)) {
        if (tokens[i] === '[' || tokens[i] === '(' || tokens[i] === '{') depth++;
        else if (tokens[i] === ']' || tokens[i] === ')' || tokens[i] === '}') depth--;
        i++;
      }
      continue;
    }
    out.push(tokens[i]);
  }
  return out;
}

// Remove declarações `use …;` (só no modo de constantes).
function dropUses(tokens) {
  const out = [];
  for (let i = 0; i < tokens.length; i++) {
    if (tokens[i] === 'use' && (i === 0 || [';', '}', '{', ']'].includes(tokens[i - 1]) || tokens[i - 1] === 'pub')) {
      if (out.length && out[out.length - 1] === 'pub') out.pop();
      while (i < tokens.length && tokens[i] !== ';') i++;
      continue;
    }
    out.push(tokens[i]);
  }
  return out;
}

// Substitui cada constante conhecida (com ou sem caminho `a::b::NOME`) pelos tokens do valor.
// Um caminho cujo último segmento começa com maiúscula (`LinearRgba::NONE`) é uma constante
// associada de um tipo, não uma constante de módulo: fica como está.
function inlineConsts(tokens) {
  const out = [];
  for (const t of tokens) {
    const n = out.length;
    const typePath = n >= 3 && out[n - 1] === ':' && out[n - 2] === ':' && /^[A-Z]/.test(out[n - 3]);
    if (consts.has(t) && !typePath) {
      // Desfaz o caminho já emitido: `ident : :` repetido.
      while (out.length >= 3 && out[out.length - 1] === ':' && out[out.length - 2] === ':' && /^[A-Za-z_]\w*$/.test(out[out.length - 3])) {
        out.length -= 3;
      }
      out.push(...consts.get(t));
    } else {
      out.push(t);
    }
  }
  return out;
}

let failed = 0;
for (const file of files) {
  const lang = languageOf(file);
  if (!lang) {
    console.log(`SKIP     ${file} (tipo não suportado)`);
    continue;
  }
  let before = null;
  try {
    before = git('show', `${base}:${file}`);
  } catch {
    before = null;
  }
  if (!existsSync(file)) {
    console.log(`DELETED  ${file}`);
    continue;
  }
  const after = readFileSync(file, 'utf8');
  if (before === null) {
    console.log(`NEW      ${file}`);
    continue;
  }
  let a = tokenize(lang, before).tokens;
  let b = tokenize(lang, after).tokens;
  if (consts.size && lang === 'rust') {
    a = dropUses(a);
    b = inlineConsts(dropConstDecls(dropUses(b)));
  }
  let k = 0;
  while (k < a.length && k < b.length && a[k] === b[k]) k++;
  if (k === a.length && k === b.length) {
    console.log(`OK       ${file}`);
  } else {
    failed++;
    // Os 8 tokens antes e depois da primeira diferença, para mostrar onde ela está.
    const ctx = (arr) => arr.slice(Math.max(0, k - 8), k + 8).join(' ');
    console.log(`DIFF     ${file} (token ${k} de ${a.length}/${b.length})`);
    console.log(`  base:  …${ctx(a)}…`);
    console.log(`  atual: …${ctx(b)}…`);
  }
}
process.exit(failed ? 1 : 0);

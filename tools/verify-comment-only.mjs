#!/usr/bin/env node
// Prova mecânica de que uma mudança é só de comentários (ou de nomes de constantes).
//
// Uso:
//   node tools/verify-comment-only.mjs [--base <rev>] [--consts <arquivo.rs>]... [--fmt] [caminhos...]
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
// `--fmt` serve para o commit de `cargo fmt`: além de espaços e comentários, o rustfmt (com a
// configuração padrão) só faz três mudanças de token, e todas são neutras para o compilador:
//   1. acrescenta a vírgula final em listas de várias linhas (`f(a, b,)` = `f(a, b)`);
//   2. ordena os itens de cada `use` e os `use` consecutivos (a ordem dos imports não importa);
//   3. ordena declarações `mod nome;` consecutivas (a ordem não importa sem `#[macro_use]`);
//   4. envolve em `{ }` o corpo de closures e braços de `match` que passam a ocupar várias linhas
//      (`|x| a + b` = `|x| { a + b }`; o braço perde a vírgula final) e escreve `return;` no
//      lugar de `return` antes de `}`.
// Nesse modo, os `use` e os `mod nome;` saem da sequência e são comparados como conjuntos
// ordenados de caminhos completos (`use a::{b, c::d};` vira `a::b` e `a::c::d`), e o resto é
// alinhado token a token aceitando só pontuação neutra: `{`/`}` e `;` acrescentados no atual, e
// `,` acrescentada ou removida. As chaves acrescentadas precisam fechar (mesmo número de `{` e
// `}`). O alinhamento aceitaria também trocar `(x,)` (tupla de 1) por `(x)` — o rustfmt nunca faz
// isso — por isso o modo serve só para um commit gerado pelo próprio `cargo fmt`.
//
// Saída: uma linha por arquivo (OK, DIFF, NEW, DELETED, SKIP). Código de saída 1 se houver DIFF.

import { execFileSync } from 'node:child_process';
import { readFileSync, existsSync } from 'node:fs';
import { languageOf, tokenize } from './code-lexer.mjs';

const args = process.argv.slice(2);
let base = 'HEAD';
// Modo `--fmt`: tolera as mudanças de token que o `cargo fmt` faz (ver o topo do arquivo).
let fmtMode = false;
const constFiles = [];
const paths = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === '--base') base = args[++i];
  else if (args[i] === '--consts') constFiles.push(args[++i]);
  else if (args[i] === '--fmt') fmtMode = true;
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

// Expande a árvore de um `use` (tokens entre `use` e `;`) em caminhos completos, um por item
// importado: `a : : { b , c : : { d , e } }` → `a::b`, `a::c::d`, `a::c::e`. `self` dentro de
// um grupo vira o próprio prefixo; `as x` fica junto do caminho.
function expandUseTree(tokens) {
  const paths = [];
  let i = 0;
  // Lê uma árvore a partir de `i`, com o prefixo já acumulado.
  const tree = (prefix) => {
    let path = [...prefix];
    while (i < tokens.length) {
      const t = tokens[i];
      if (t === '{') {
        i++;
        while (i < tokens.length && tokens[i] !== '}') {
          tree(path);
          if (tokens[i] === ',') i++;
        }
        i++; // `}`
        return;
      }
      if (t === ',' || t === '}') break;
      if (t === ':' && tokens[i + 1] === ':') {
        i += 2;
        continue;
      }
      if (t === 'as') {
        path = [...path, `as ${tokens[i + 1]}`];
        i += 2;
        continue;
      }
      path = t === 'self' && path.length > prefix.length - 0 && prefix.length ? path : [...path, t];
      i++;
    }
    paths.push(path.join('::'));
  };
  tree([]);
  return paths;
}

// Separa a sequência em (código sem `use`/`mod nome;`, lista ordenada desses itens), para o
// modo `--fmt`. Atributos `#[...]` logo antes de um `mod nome;` vão junto dele.
function splitFmt(tokens) {
  const code = [];
  const items = [];
  for (let i = 0; i < tokens.length; i++) {
    const startsItem = i === 0 || [';', '}', '{', ']'].includes(tokens[i - 1]) || tokens[i - 1] === 'pub';
    if (tokens[i] === 'use' && startsItem) {
      let vis = '';
      if (code.length && code[code.length - 1] === 'pub') vis = code.pop() + ' ';
      let j = i + 1;
      while (j < tokens.length && tokens[j] !== ';') j++;
      for (const p of expandUseTree(tokens.slice(i + 1, j))) items.push(`${vis}use ${p}`);
      i = j;
      continue;
    }
    if (tokens[i] === 'mod' && startsItem && tokens[i + 2] === ';') {
      let vis = '';
      if (code.length && code[code.length - 1] === 'pub') vis = code.pop() + ' ';
      // Atributos imediatamente anteriores (`# [ ... ]`), que pertencem a este `mod`.
      let attrs = '';
      while (code.length && code[code.length - 1] === ']') {
        let k = code.length - 1;
        let depth = 0;
        for (; k >= 0; k--) {
          if (code[k] === ']') depth++;
          else if (code[k] === '[') depth--;
          if (depth === 0) break;
        }
        if (k > 0 && code[k - 1] === '#') {
          attrs = code.slice(k - 1).join(' ') + ' ' + attrs;
          code.length = k - 1;
        } else break;
      }
      items.push(`${attrs}${vis}mod ${tokens[i + 1]}`);
      i += 2;
      continue;
    }
    code.push(tokens[i]);
  }
  return { code, items: items.sort() };
}

// Alinha `a` (base) e `b` (atual) aceitando só a pontuação que o rustfmt mexe (ver o topo).
// Devolve o índice da primeira diferença real, ou -1 se as sequências são equivalentes.
// Custo O(n): dois ponteiros, sem retrocesso (a pontuação acrescentada nunca é ambígua com um
// token de código, porque código diferente não é pontuação neutra).
function alignFmt(a, b) {
  let i = 0;
  let j = 0;
  let opened = 0;
  let closed = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      i++;
      j++;
    } else if (i < a.length && a[i] === ',') {
      // Primeiro a vírgula que sumiu (braço de `match` que virou bloco), depois a pontuação nova.
      i++;
    } else if (j < b.length && (b[j] === '{' || b[j] === '}' || b[j] === ';' || b[j] === ',')) {
      if (b[j] === '{') opened++;
      if (b[j] === '}') closed++;
      j++;
    } else {
      return Math.min(i, a.length);
    }
  }
  return opened === closed ? -1 : a.length;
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
  if (fmtMode && lang === 'rust') {
    const fa = splitFmt(a);
    const fb = splitFmt(b);
    if (JSON.stringify(fa.items) !== JSON.stringify(fb.items)) {
      failed++;
      const extraA = fa.items.filter((x) => !fb.items.includes(x));
      const extraB = fb.items.filter((x) => !fa.items.includes(x));
      console.log(`DIFF     ${file} (use/mod diferentes)`);
      console.log(`  só na base:  ${extraA.slice(0, 6).join(' | ')}`);
      console.log(`  só no atual: ${extraB.slice(0, 6).join(' | ')}`);
      continue;
    }
    const at = alignFmt(fa.code, fb.code);
    if (at < 0) {
      console.log(`OK       ${file}`);
    } else {
      failed++;
      console.log(`DIFF     ${file} (token ${at} da base, fora do que o rustfmt muda)`);
      console.log(`  base:  …${fa.code.slice(Math.max(0, at - 8), at + 8).join(' ')}…`);
    }
    continue;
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

// Analisador léxico mínimo, sem dependências, usado pelas ferramentas de auditoria de código
// (`verify-comment-only.mjs` e `doc-coverage.mjs`).
//
// Objetivo: transformar um arquivo-fonte numa sequência de *tokens de código* — identificadores,
// números, literais de texto e pontuação — descartando comentários e espaços. Duas versões de um
// arquivo que produzem a mesma sequência só diferem em comentários e formatação; portanto o
// compilador gera o mesmo programa (o comportamento é preservado por construção).
//
// Linguagens suportadas (pelo sufixo do arquivo):
//   * Rust (.rs): comentários `//` e `/* */` aninhados; strings normais, raw (`r#"…"#`), de bytes
//     e literais de caractere (distinguidos de lifetimes como `'a`).
//   * WGSL/WESL (.wgsl, .wesl): `//` e `/* */` aninhados.
//   * JavaScript/HTML/CSS (.js, .mjs, .html, .css): `//`, `/* */`, `<!-- -->`, strings com
//     aspas simples, duplas e crases, e expressões regulares literais por heurística.
//   * PowerShell (.ps1): `#` e `<# #>`, strings com aspas simples e duplas.
//
// Limitação consciente: não é um parser completo. Casos ambíguos (por exemplo um apóstrofo em
// texto HTML) podem gerar falsos *positivos* — a ferramenta acusa diferença onde não há —, nunca
// falsos negativos para mudanças em tokens de código fora desses casos. Na dúvida, revise o diff.

/** Linguagem inferida pelo sufixo do caminho; `null` quando o arquivo não é suportado. */
export function languageOf(path) {
  const p = path.toLowerCase();
  if (p.endsWith('.rs')) return 'rust';
  if (p.endsWith('.wgsl') || p.endsWith('.wesl')) return 'wgsl';
  if (p.endsWith('.js') || p.endsWith('.mjs') || p.endsWith('.html') || p.endsWith('.css')) return 'js';
  if (p.endsWith('.ps1')) return 'ps1';
  return null;
}

const IDENT = /[A-Za-z0-9_$]/;

/**
 * Divide `src` em tokens de código, ignorando comentários e espaços.
 *
 * Retorna `{ tokens, tokenLines, comments }`: `tokens` é a lista de strings que representa o
 * programa, `tokenLines` a linha (1-based) onde cada token começa e `comments` cada comentário
 * encontrado com a linha onde começa — os dois últimos são usados pela medição de cobertura.
 */
export function tokenize(lang, src) {
  // A cópia de trabalho pode estar em CRLF (core.autocrlf) e a versão do `git show` em LF. Os
  // compiladores de Rust, JS e WGSL tratam CRLF como uma quebra de linha só, então normalizar não
  // esconde mudança de código e evita DIFF falso em strings/templates de várias linhas.
  src = src.replace(/\r\n/g, '\n');
  const tokens = [];
  // Linha (1-based) em que cada token começa, paralela a `tokens`.
  const tokenLines = [];
  const comments = [];
  let i = 0;
  let line = 1;
  const n = src.length;
  // Último token significativo: decide, em JS, se `/` inicia uma regex ou é uma divisão.
  const last = () => (tokens.length ? tokens[tokens.length - 1] : '');

  // Registra um token de código e a linha onde ele começa.
  const emit = (t) => {
    tokens.push(t);
    tokenLines.push(line);
  };

  // Avança `k` caracteres contando quebras de linha.
  const advance = (k) => {
    for (let j = 0; j < k; j++) if (src[i + j] === '\n') line++;
    i += k;
  };

  while (i < n) {
    const c = src[i];
    const c2 = src[i + 1];

    if (c === ' ' || c === '\t' || c === '\r' || c === '\n') {
      advance(1);
      continue;
    }

    // ---- Comentários ----
    if (lang === 'ps1' && c === '<' && c2 === '#') {
      const end = src.indexOf('#>', i + 2);
      const stop = end < 0 ? n : end + 2;
      comments.push({ line, text: src.slice(i, stop) });
      advance(stop - i);
      continue;
    }
    if (lang === 'ps1' && c === '#') {
      const end = src.indexOf('\n', i);
      const stop = end < 0 ? n : end;
      comments.push({ line, text: src.slice(i, stop) });
      advance(stop - i);
      continue;
    }
    if (lang !== 'ps1' && c === '/' && c2 === '/') {
      const end = src.indexOf('\n', i);
      const stop = end < 0 ? n : end;
      comments.push({ line, text: src.slice(i, stop) });
      advance(stop - i);
      continue;
    }
    if (lang !== 'ps1' && c === '/' && c2 === '*') {
      // Rust e WGSL aninham comentários de bloco; JS/CSS não.
      const nested = lang === 'rust' || lang === 'wgsl';
      let depth = 0;
      let j = i;
      while (j < n) {
        if (src[j] === '/' && src[j + 1] === '*') {
          depth++;
          j += 2;
          if (!nested && depth > 1) depth = 1;
        } else if (src[j] === '*' && src[j + 1] === '/') {
          depth--;
          j += 2;
          if (depth === 0) break;
        } else {
          j++;
        }
      }
      comments.push({ line, text: src.slice(i, j) });
      advance(j - i);
      continue;
    }
    if (lang === 'js' && c === '<' && src.startsWith('<!--', i)) {
      const end = src.indexOf('-->', i + 4);
      const stop = end < 0 ? n : end + 3;
      comments.push({ line, text: src.slice(i, stop) });
      advance(stop - i);
      continue;
    }

    // ---- Literais de texto ----
    if (lang === 'rust') {
      // Raw strings: r"…", r#"…"#, br#"…"#.
      const raw = /^(b?r)(#*)"/.exec(src.slice(i, i + 40));
      if (raw && (i === 0 || !IDENT.test(src[i - 1]))) {
        const close = '"' + raw[2];
        const end = src.indexOf(close, i + raw[0].length);
        const stop = end < 0 ? n : end + close.length;
        emit(src.slice(i, stop));
        advance(stop - i);
        continue;
      }
      if (c === 'b' && c2 === '"' && (i === 0 || !IDENT.test(src[i - 1]))) {
        const stop = scanQuoted(src, i + 1, '"');
        emit(src.slice(i, stop));
        advance(stop - i);
        continue;
      }
      if (c === "'") {
        // Literal de caractere ('a', '\n', '\u{1F600}') ou lifetime/rótulo ('a, 'static).
        const ch = /^'(\\(u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'/u.exec(src.slice(i, i + 16));
        if (ch) {
          emit(ch[0]);
          advance(ch[0].length);
          continue;
        }
        emit("'");
        advance(1);
        continue;
      }
    }
    if (lang === 'js' && c === '`') {
      const stop = scanTemplate(src, i);
      emit(src.slice(i, stop));
      advance(stop - i);
      continue;
    }
    if (c === '"' || (lang === 'js' && c === "'") || (lang === 'ps1' && c === "'")) {
      const stop = scanQuoted(src, i, c, lang === 'ps1' ? '`' : '\\');
      emit(src.slice(i, stop));
      advance(stop - i);
      continue;
    }
    if (lang === 'js' && c === '/' && regexAllowed(last())) {
      const stop = scanRegex(src, i);
      if (stop > i) {
        emit(src.slice(i, stop));
        advance(stop - i);
        continue;
      }
    }

    // ---- Identificadores, números e pontuação ----
    if (IDENT.test(c)) {
      let j = i + 1;
      while (j < n && IDENT.test(src[j])) j++;
      emit(src.slice(i, j));
      advance(j - i);
      continue;
    }
    emit(c);
    advance(1);
  }
  return { tokens, tokenLines, comments };
}

// Fim (exclusivo) de um literal entre `quote`, respeitando o caractere de escape.
function scanQuoted(src, start, quote, escape = '\\') {
  let j = start + 1;
  while (j < src.length) {
    if (src[j] === escape) {
      j += 2;
      continue;
    }
    if (src[j] === quote) return j + 1;
    j++;
  }
  return src.length;
}

// Fim de um template literal JS que começa na crase em `start`. Acompanha as expressões `${ … }`,
// inclusive templates e strings aninhados nelas, para não fechar o template na crase de um
// template interno. O template inteiro vira um token só.
function scanTemplate(src, start) {
  let j = start + 1;
  while (j < src.length) {
    const c = src[j];
    if (c === '\\') {
      j += 2;
      continue;
    }
    if (c === '`') return j + 1;
    if (c === '$' && src[j + 1] === '{') {
      j = scanTemplateExpr(src, j + 2);
      continue;
    }
    j++;
  }
  return src.length;
}

// Posição logo depois do `}` que fecha uma expressão `${ … }` iniciada em `start`, contando as
// chaves e pulando strings e templates aninhados.
function scanTemplateExpr(src, start) {
  let depth = 1;
  let j = start;
  while (j < src.length) {
    const c = src[j];
    if (c === '`') {
      j = scanTemplate(src, j);
      continue;
    }
    if (c === '"' || c === "'") {
      j = scanQuoted(src, j, c);
      continue;
    }
    if (c === '{') depth++;
    else if (c === '}' && --depth === 0) return j + 1;
    j++;
  }
  return src.length;
}

// Em JS, `/` inicia uma regex quando aparece onde se espera uma expressão.
function regexAllowed(prev) {
  if (prev === '') return true;
  if (/^[(,=:[!&|?{};+\-*%<>~^]$/.test(prev)) return true;
  return ['return', 'typeof', 'case', 'do', 'else', 'in', 'of', 'new', 'delete', 'void', 'throw'].includes(prev);
}

// Fim de uma regex literal começando em `start`, ou `start` se não parecer uma regex.
function scanRegex(src, start) {
  let j = start + 1;
  let inClass = false;
  while (j < src.length) {
    const ch = src[j];
    if (ch === '\n') return start;
    if (ch === '\\') {
      j += 2;
      continue;
    }
    if (ch === '[') inClass = true;
    else if (ch === ']') inClass = false;
    else if (ch === '/' && !inClass) {
      j++;
      while (j < src.length && /[a-z]/i.test(src[j])) j++;
      return j;
    }
    j++;
  }
  return start;
}

# ADR 0006 · Save em texto `FAZ1`, por linhas, sem dependências

**Status:** aceito.

## Contexto

O save é produzido por `Game::export_save` e lido por `Game::from_save` /
`Game::import_save_unchecked` em `src/save.rs`. É um texto curto, uma seção por linha:

```text
FAZ1|<14 campos do cabeçalho: dia, estação, ouro, minutos, …>
NPCS|pontos,status,eventos,conversou,presenteou|…
ANIMALS|tipo,afeição,alimentado,produto,dias_de_lã|…
…
```

O jogo 2D guarda esse texto no `localStorage`; o HD-2D usa o mesmo texto em arquivos (desktop) ou
no `localStorage` com outro prefixo (web), via `SaveStore` em `crates/cozy_hd2d/src/persistence.rs`.

## Problema

Precisamos de um formato que (a) funcione em WASM sem dependências, (b) seja legível ao depurar,
(c) aceite saves antigos à medida que o jogo ganha campos.

## Alternativas consideradas

1. **JSON com `serde`**: autodescritivo e robusto, mas adiciona dependências à crate raiz (hoje sem
   nenhuma) e aumenta o `.wasm` do jogo 2D.
2. **Binário (`bincode`)**: compacto, ilegível, frágil a mudanças de struct.
3. **Texto posicional próprio** (escolhida, herdada do jogo 2D).

## Decisão

Manter `FAZ1`. A compatibilidade é feita por **campos opcionais no fim** de cada linha (ex.: a XP de
mineração lida com `parts.get(6)` e padrão `0`) e por **seções novas** que versões antigas não
escrevem. `validate_save` rejeita textos que não começam com `FAZ1|` ou com cabeçalho truncado,
antes de tocar em qualquer estado.

## Justificativa

Saves existentes de jogadores continuam abrindo; os dois frontends trocam saves por importação
explícita (D-06); nenhuma dependência nova.

## Consequências positivas

* Zero dependências; código de serialização auditável num só arquivo.
* Fácil inspecionar e editar um save à mão para reproduzir um bug.

## Consequências negativas

* Campos posicionais: trocar a ordem ou o significado de um campo corrompe saves silenciosamente.
  Só se pode **acrescentar** no fim.
* Parsing manual extenso (`import_save_unchecked` é uma das funções mais longas do projeto).
* Valores dependem de numerações internas (ids de tile da mina, `kind` de estruturas e decorações,
  índices de habilidade) — por isso essas numerações nunca mudam (ADR 0004).

## Quando reconsiderar

* Quando Living Agriculture/Production Chains/Living Economy exigirem estado aninhado (máquinas com
  filas, histórico de preços), um `FAZ2` com seções versionadas — e uma migração `FAZ1 → FAZ2`
  coberta por testes de ida e volta — passa a valer a pena.
* Se a crate raiz um dia aceitar dependências, `serde` com um formato textual é a alternativa
  natural.

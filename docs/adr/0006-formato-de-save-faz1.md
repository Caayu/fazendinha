# ADR 0006 · Save em texto `FAZ1`, por linhas, sem dependências

**Status:** aceito.

## Contexto

O save é produzido por `Game::export_save` e lido por `Game::from_save` (que valida com
`validate_save` e aplica com `Game::apply_save`) em `src/save.rs`. É um texto curto, uma seção por
linha:

```text
FAZ1|<14 campos do cabeçalho: dia, estação, ouro, minutos, …>|<nº de linhas>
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

### Leitura estrita (revisão de 2026-12, AUD-01 e AUD-02)

A primeira versão lia campo a campo com `unwrap_or(padrão)` e fatiava a grade da mina por bytes:
um caractere multibyte (`é`) no lugar errado entrava em pânico (o HD-2D fechava ao *listar* os
espaços), e valores impossíveis viravam estado impossível (baú da mina fora de um andar marco,
ids de item inexistentes, dia 0). A leitura agora é assim:

* `Game::apply_save` agrupa as linhas por etiqueta (`SECTIONS`), recusa seção repetida e chama um
  leitor por seção (`read_header`, `read_inventory`, ...) **numa ordem fixa**, que não depende da
  ordem das linhas no arquivo;
* cada leitor devolve `Result<(), SaveError>`; um campo ilegível ou fora do domínio vira
  `SaveError::Corrupt { section, detail }`, que nomeia a seção e o problema em português;
* `Game::from_save` aplica sobre um `Game::new()` **descartável**: o jogo em andamento só é trocado
  quando a leitura inteira deu certo (`import_save_buf` no 2D, `SaveStore::load` no HD-2D);
* o 16º campo do cabeçalho guarda o número de linhas que o arquivo deveria ter; menos linhas que
  isso é `SaveError::Truncated` (um arquivo cortado no meio da gravação). Saves antigos, sem o
  campo, continuam abrindo;
* inconsistências **reparáveis** sem perder nada do jogador são reparadas, não recusadas: cônjuge
  gravado como "namorando" (AUD-08), estrutura ou decoração sobre um tile ocupado (volta para a
  mochila), XP e pontos acima do teto (limitados);
* seção nova `EGGS|idx:tipo|...`: os ovos nos ninhos do galinheiro, que antes sumiam ao recarregar.

Um save que falha nunca é apagado nem sobrescrito automaticamente. No HD-2D, `SaveStore` tenta a
cópia anterior (`.bak`), guarda o texto danificado em `<chave>.corrupt` e mostra o problema no
espaço do menu sem bloquear os outros espaços.

## Justificativa

Saves existentes de jogadores continuam abrindo; os dois frontends trocam saves por importação
explícita (D-06); nenhuma dependência nova.

## Consequências positivas

* Zero dependências; código de serialização auditável num só arquivo.
* Fácil inspecionar e editar um save à mão para reproduzir um bug.

## Consequências negativas

* Campos posicionais: trocar a ordem ou o significado de um campo corrompe saves silenciosamente.
  Só se pode **acrescentar** no fim.
* Parsing manual extenso: são ~14 leitores, um por seção, com validação de domínio à mão. O teste
  `garbage_never_panics_and_always_returns_an_error` (cortes e 400 mutações aleatórias de um save
  válido) protege contra a volta dos pânicos.
* Valores dependem de numerações internas (ids de tile da mina, `kind` de estruturas e decorações,
  índices de habilidade) — por isso essas numerações nunca mudam (ADR 0004).

## Quando reconsiderar

* Quando Living Agriculture/Production Chains/Living Economy exigirem estado aninhado (máquinas com
  filas, histórico de preços), um `FAZ2` com seções versionadas — e uma migração `FAZ1 → FAZ2`
  coberta por testes de ida e volta — passa a valer a pena.
* Se a crate raiz um dia aceitar dependências, `serde` com um formato textual é a alternativa
  natural.

# ADR 0004 · Mapas são grids planos de `u8`; os ids têm nome em `src/tiles.rs`

**Status:** aceito.

## Contexto

Cada mapa é um array de tamanho fixo com um byte por célula, guardado dentro do próprio `Game` e
indexado por `y * largura + x` (`farm_tiles: [u8; FARM_W * FARM_H]`, `town_tiles`,
`mountain_tiles`, `indoor_tiles: [[u8; INDOOR_W * INDOOR_H]; 7]`, `mine_tiles`), lido por
`Game::get_tile` em `src/world/terrain.rs`. Até esta reorganização, o significado de cada número só
existia num comentário do renderizador 2D ("3 = Water", "41 floor, 42 wall…"), e as regras
escreviam `matches!(t, 3 | 4 | 6 | …)`.

## Problema

Números mágicos espalhados pelas regras (colisão, interações, mina, save) e pelas duas camadas de
desenho: difícil de ler, fácil de errar e impossível de buscar ("onde a água é tratada?").

## Alternativas consideradas

1. **`enum Tile` com `#[repr(u8)]`**: tipagem forte. Mas o código usa faixas
   (`ROCK..=CRYSTAL_VEIN`), aritmética (`SCARECROW + kind`, `DECOR_PATH + kind`) e o save grava os
   tiles da mina como números; seria preciso conversões `TryFrom<u8>` em toda leitura e
   revalidar o comportamento.
2. **Grid de structs** (`Vec<Cell { tile, flags, … }>`): mais flexível, mas muda o layout de
   memória, o save e todos os acessos.
3. **Manter `u8` e nomear os ids com `pub const`** num módulo próprio (escolhida).

## Decisão

`src/tiles.rs` é o catálogo: 55 ids (`GRASS = 0` … `STOVE = 54`) e os 8 obstáculos de canteiro
(`tiles::obstacle`), documentados com o significado e as faixas usadas como faixa. O código usa a
forma qualificada (`tiles::WATER`, `obstacle::WEED`) para deixar claro que é um id de tile.

A troca foi provada equivalente mecanicamente: `node tools/verify-comment-only.mjs --consts
src/tiles.rs <arquivos>` expande cada constante nova para o seu valor e compara os tokens com o
commit anterior.

## Justificativa

Ganha-se legibilidade e capacidade de busca sem mudar um único byte de comportamento, de layout ou
de save. As constantes `u8` têm custo zero.

## Consequências positivas

* `is_solid` passa a listar nomes (`tiles::WATER | tiles::FENCE | …`), não números.
* O grid continua contíguo e compacto: a fazenda (`FARM_W × FARM_H` = 44×32 tiles) ocupa 1 408
  bytes, bom para cache e para o save.
* Ponto de extensão natural para Farm Builder/Living Agriculture: novos tiles entram no catálogo.

## Consequências negativas

* Continua possível escrever um número cru ou comparar com um `u8` que não é tile; o compilador não
  impede.
* As faixas implícitas (`31..=33`, `34..=39`, `43..=46`) dependem da numeração; inserir um id no
  meio quebraria regras. Novos tiles devem ir para o fim (55, 56, …).

## Quando reconsiderar

* Se um tile precisar carregar dados próprios (umidade, fertilidade, dono), um grid paralelo de
  dados (como já é `farm_plots`) é preferível a inflar o `u8`.
* Se o número de tiles passar de ~200 ou surgirem bugs de id errado, vale migrar para um
  `enum Tile` com conversão validada na leitura do save — com testes de equivalência.

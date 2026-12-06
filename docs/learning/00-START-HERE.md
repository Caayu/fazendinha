# 00 · Comece aqui

Este diretório é um **curso de leitura do código** do Fazendinha Vale Verde: Rust, WebAssembly,
Bevy/ECS, gráficos e arquitetura de jogos, ensinados a partir do próprio projeto. Cada capítulo
aponta arquivos, funções e tipos reais; nada aqui é um exemplo inventado.

## O projeto em uma página

```text
                         ┌──────────────── crate raiz `fazendinha_wasm` (src/) ────────────────┐
                         │  Game (src/world/mod.rs) — a única simulação, fonte da verdade       │
                         │  regras por domínio: world/*.rs · commands.rs · mine.rs ·            │
                         │  progression.rs · cooking.rs · npcs.rs · traffic.rs · save.rs (FAZ1) │
                         │  catálogos: types.rs (itens, culturas, mapas) · tiles.rs (ids)       │
                         └──────────▲───────────────────────────────────────────▲──────────────┘
                                    │ API C (src/wasm_api.rs)                   │ dependência Rust
                ┌───────────────────┴──────────────┐          ┌─────────────────┴────────────────────┐
                │ Jogo 2D no navegador             │          │ App HD-2D (crates/cozy_hd2d), Bevy    │
                │ web/app.js + web/fazendinha.wasm │          │ desktop (Vulkan/DX12) e web (WebGPU)  │
                │ src/render/ desenha 480×270 px   │          │ cena 3D, sprites em camadas, UI, áudio│
                └──────────────────────────────────┘          └───────────────────────────────────────┘
```

* **Uma simulação, dois frontends.** Toda regra (relógio, plantio, animais, pesca, mina, lojas,
  amizade, saves) vive no `Game`. O jogo 2D e o HD-2D só enviam intenções e desenham o estado
  ([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)).
* **Sem dependências no núcleo.** O `Cargo.toml` da raiz não tem `[dependencies]`; a crate compila
  como `cdylib` (o `.wasm` do jogo 2D) e como `rlib` (biblioteca usada pelo HD-2D).
* **Tudo gerado por código.** Não há sprites nem sons em arquivo: pixel art, malhas 3D e áudio são
  produzidos em tempo de execução ([ADR 0008](../adr/0008-arte-e-audio-gerados-por-codigo.md)).

## Como compilar, rodar e testar

| O quê | Comando (na raiz, salvo indicação) |
|---|---|
| Testes das regras | `cargo test` |
| Jogo 2D (build do `.wasm` e servidor local) | `npm run build` e `npm start` → `http://127.0.0.1:8080` |
| Testes do jogo 2D (Node) | `npm test` (usa `web/fazendinha.wasm`) |
| App HD-2D no desktop | `cd crates/cozy_hd2d` e `cargo run --release` |
| Testes do HD-2D | `cd crates/cozy_hd2d` e `cargo test` |
| App HD-2D na web | `crates/cozy_hd2d/build-web.ps1` (gera `crates/cozy_hd2d/web/pkg`; no Windows PowerShell 5.1 use os dois comandos manuais de [HANDOFF.md](../hd2d-full-world/HANDOFF.md#como-rodar), ver NEXT_TASKS #10), depois `node crates/cozy_hd2d/serve-web.mjs` → `http://127.0.0.1:8090` (navegador com WebGPU) |
| Prova de que uma mudança só mexeu em comentários | `node tools/verify-comment-only.mjs [arquivos]` |
| Medir cobertura documental | `node tools/doc-coverage.mjs` |

As flags do executável HD-2D (`--dev`, `--show-perf`, `--benchmark`, `--journey`, …) estão em
[`docs/hd2d-full-world/ARCHITECTURE.md`](../hd2d-full-world/ARCHITECTURE.md#plataformas).

## Convenções usadas no código e nestes textos

* **Idioma:** comentários e documentação em português do Brasil; identificadores em inglês.
* **Unidades:**
  * *pixels da simulação* — coordenadas do núcleo; `TILE = 16` pixels por tile; `y` cresce para o
    sul;
  * *tiles* — células do grid (`tx`, `ty`); de pixel para tile: `>> 4` (divisão inteira por 16);
  * *unidades de mundo* — o espaço 3D do HD-2D: 1 unidade por tile, `X = x / 16`, `Z = y / 16`, chão
    andável em `Y = 0` (`crates/cozy_hd2d/src/coords.rs`);
  * *minutos de jogo* — o relógio anda 7 minutos de jogo por segundo real; o dia começa às 06:00
    (`minutes = 360`) e o jogador desmaia às 02:00 do dia seguinte (`minutes = 1560`).
* **Ids numéricos com nome:** tiles em `src/tiles.rs`, habilidades e nós em `src/progression.rs`
  (`SKILL_*`, `NODE_*`), estado da pesca em `FishingMode` (`src/types.rs`).

## Trilhas de leitura

Os capítulos são numerados na ordem em que um iniciante deveria lê-los, mas você pode seguir só a
trilha que interessa.

| # | Capítulo | Em uma frase |
|---|---|---|
| 01 | [GAME-LOOP](01-GAME-LOOP.md) | Os dois laços de jogo (rAF no 2D, schedule do Bevy) e o tempo da simulação |
| 02 | [RUST-OWNERSHIP](02-RUST-OWNERSHIP.md) | Quem é dono de quê, empréstimos, `Copy`, enums, `Option`/`Result`, o único `unsafe` |
| 03 | [ECS-ARCHITECTURE](03-ECS-ARCHITECTURE.md) | ECS do Bevy e a arquitetura híbrida (simulação num `Resource`) |
| 04 | [SIMULATION](04-SIMULATION.md) | O `Game`, o `tick`, a virada do dia e o RNG determinístico |
| 05 | [INPUT-AND-MOVEMENT](05-INPUT-AND-MOVEMENT.md) | Da tecla/clique/toque ao movimento do jogador |
| 06 | [COLLISION-AND-NAVIGATION](06-COLLISION-AND-NAVIGATION.md) | Tiles sólidos, corpos, tráfego, rotas e desvio |
| 07 | [ANIMATION](07-ANIMATION.md) | Clipes, quadros, o portão de impacto e o vento por shader |
| 08 | [RENDERING-PIPELINE](08-RENDERING-PIPELINE.md) | O renderizador 2D em software e a cena 3D do HD-2D |
| 09 | [MATHEMATICS](09-MATHEMATICS.md) | Coordenadas, vetores, raio–plano, interpolação, máscaras de bits |
| 10 | [SHADERS](10-SHADERS.md) | Vento, água e terreno em WGSL/WESL, linha a linha |
| 11 | [PROCEDURAL-GENERATION](11-PROCEDURAL-GENERATION.md) | Hashes, xorshift, mina procedural, arte e som por código |
| 12 | [MEMORY-AND-PERFORMANCE](12-MEMORY-AND-PERFORMANCE.md) | Stack/heap, layout, cache, draw calls, atualização incremental |
| 13 | [SAVE-SYSTEM](13-SAVE-SYSTEM.md) | O formato FAZ1 e a persistência no navegador e no desktop |
| 14 | [WEBASSEMBLY](14-WEBASSEMBLY.md) | O mesmo Rust em dois alvos; a ponte JS ↔ WASM |
| 15 | [GAMEPLAY-SYSTEMS](15-GAMEPLAY-SYSTEMS.md) | Onde vive cada regra de jogo e onde o roadmap se encaixa |
| 16 | [ARCHITECTURAL-PATTERNS](16-ARCHITECTURAL-PATTERNS.md) | Os padrões reais do projeto e como refatorar com prova |

**Trilhas sugeridas:**

* *Quero aprender Rust com um projeto real:* 02 → 04 → 05 → 06 → 13 → 16.
* *Quero entender Bevy e ECS:* 01 → 03 → 07 → 08 → 12.
* *Quero gráficos e matemática:* 09 → 08 → 10 → 11 → 12.
* *Quero mexer em gameplay:* 04 → 15 → 06 → 13 → 16.
* *Quero portar/manter a versão web:* 14 → 01 → 13 → 12.

## Seu primeiro percurso pelo código (30 minutos)

1. Abra [`src/world/mod.rs`](../../src/world/mod.rs) e leia o `//!` e o struct `Game`: é o estado
   do mundo inteiro.
2. Abra [`src/world/tick.rs`](../../src/world/tick.rs): `Game::tick(dt)` é um passo da simulação.
3. Abra [`src/commands.rs`](../../src/commands.rs): é o que os frontends podem pedir ao jogo
   (`click_world`, `press_interact`, lojas).
4. Abra [`src/wasm_api.rs`](../../src/wasm_api.rs) e procure `tick_game` e `render_frame`: é assim
   que o JavaScript move e desenha o jogo 2D.
5. Abra [`crates/cozy_hd2d/src/main.rs`](../../crates/cozy_hd2d/src/main.rs) e procure
   `add_systems(Update, …)`: é a ordem de tudo que o HD-2D faz em um quadro.
6. Abra [`crates/cozy_hd2d/src/sim.rs`](../../crates/cozy_hd2d/src/sim.rs) e procure
   `step_simulation`: o mesmo `Game::tick`, agora chamado pelo Bevy.

Se você entendeu por que os passos 4 e 6 chamam a mesma função, entendeu a arquitetura.

## Documentação de apoio

* Decisões estruturais (com alternativas e quando rever): [`docs/adr/`](../adr/README.md).
* Arquitetura e fluxo de quadro do HD-2D:
  [`docs/hd2d-full-world/ARCHITECTURE.md`](../hd2d-full-world/ARCHITECTURE.md).
* Decisões pontuais D-01 a D-31: [`docs/hd2d-full-world/DECISIONS.md`](../hd2d-full-world/DECISIONS.md).
* Medições de desempenho: [`docs/hd2d-full-world/PERFORMANCE.md`](../hd2d-full-world/PERFORMANCE.md).
* Direção de arte: [`ART_DIRECTION.md`](../hd2d-full-world/ART_DIRECTION.md) e
  [`VISUAL_UPGRADE.md`](../hd2d-full-world/VISUAL_UPGRADE.md).

## Exercícios (opcionais)

1. Rode `cargo test` na raiz e depois em `crates/cozy_hd2d`. Conte quantos testes cada crate tem e
   abra um teste de cada uma: o que ele fixa?
2. Rode `node tools/doc-coverage.mjs src/world/tick.rs` e leia a saída: quais itens estão
   documentados e quais ainda não?
3. Faça uma mudança só de comentário em qualquer arquivo `.rs` e rode
   `node tools/verify-comment-only.mjs`. Depois mude um número no mesmo arquivo e rode de novo:
   veja o `DIFF` apontando o token. Desfaça com `git checkout <arquivo>`.

## Próxima leitura

[01-GAME-LOOP](01-GAME-LOOP.md).

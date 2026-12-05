# Upgrade de arte e animação — Cozy HD-2D

Etapa de qualidade visual sobre o mundo completo já estável. **Não** mudou arquitetura, gameplay,
saves, UI nem motor: a simulação (`fazendinha_wasm::world::Game`) é a mesma, e tudo o que mudou
está no crate `crates/cozy_hd2d` (renderização, sprites, cena, iluminação). Nada foi enviado,
mesclado ou publicado.

Comparações antes/depois: `evidence/visual-upgrade/` (cada imagem tem o **antes** à esquerda e o
**depois** à direita, mesma câmera, mesma hora, mesmo save de demonstração).

## 1. Auditoria visual (antes)

Capturas do tour `--capture` no commit `f8ed3c9` (62 imagens, 1600×900):

| Área | Problema encontrado |
|---|---|
| Fazendeiro | Sprite 16×24 ampliado; sem braços separados; a ferramenta era um ícone colado na mão; "animação" de uso = o sprite inteiro balançando. Nenhuma antecipação, impacto ou recuperação |
| Moradores | Mesma base do fazendeiro com outra cor; silhuetas quase iguais, difícil distinguir à distância |
| Animais | Vaca, ovelha e galinha em 2 quadros de caminhada; sem idle, sem pastar, sem reação a carinho/ordenha/tosquia |
| Culturas e obstáculos | Blocos de poucos pixels, sem volume; estágios de crescimento pouco legíveis |
| Árvores | Copa de 5 esferas grandes (lisas, "bola de algodão"), tronco reto; outono bege desbotado |
| Celeiro/galinheiro | Paredes chapadas sem tábuas, acabamento, janelas laterais nem detalhes |
| Lago e rio | Borda reta de tile, sem vegetação de margem |
| Clima/estações | Só a chuva tinha partículas; estações mudavam apenas as cores |
| Integração 2D+3D | Sprites "colados" na frente da câmera; o golpe de frente não chegava ao tile à frente |

## 2. O que mudou

### Personagens em camadas (pixel art procedural) — `src/pixelart/`

| Módulo | Conteúdo |
|---|---|
| `canvas.rs` | `Layer` (RGBA com profundidade por pixel), `Ramp` de 6 tons com deslocamento de matiz (sombras frias, luzes quentes), contorno seletivo, codificação PNG para as folhas de sprite |
| `humanoid.rs` | Esqueleto 3D local (quadril, tronco, ombros, cotovelos com IK de 2 ossos, mãos, pés) projetado em 4 direções numa célula 64×78. Partes desenhadas por profundidade: braço/perna de trás → pernas → saia → tronco → avental → cabeça/rosto → chapéu → braço/perna da frente. Sombreamento volumétrico por pixel a partir da luz-chave |
| `tools.rs` | Enxada, regador, machado, picareta, foice, vara (com curvatura e molinete), balde, tesoura e saquinho de sementes como formas 3D seguras pela mão; cor da lâmina pelo nível da ferramenta (básica cinza, cobre, prata, ouro, cristal) |
| `anim.rs` | 19 clipes (`Idle`, `Walk`, `Hoe`, `Axe`, `Pickaxe`, `Scythe`, `Water`, `Plant`, `Harvest`, `Interact`, `Care`, `Shear`, `Milk`, `Eat`, `Cast`, `FishWait`, `FishBite`, `FishReel`, `Catch`) com quadros-chave de antecipação, impacto e recuperação, *smear* no golpe, leve *squash & stretch* e *follow-through* (chapéu, cabelo, ferramenta) |
| `looks.rs` | Visual de cada morador: penteado, chapéu, avental, barba, óculos, alça de bolsa, altura e porte — cores vêm da definição do morador na simulação |
| `creatures.rs` | Vaca, ovelha (com e sem lã) e galinha: idle com respiração, rabo, orelha e piscar; caminhada de 4 quadros; pastar/bicar mastigando; reação feliz com pulinho depois de carinho ou ração; variações de manchas na vaca |
| `crops.rs` | 12 culturas × estágios e os 7 obstáculos (mato, pedra, galho, rocha com minério, flor silvestre, capim alto, ovo) |

O fazendeiro é rasterizado a cada mudança de quadro numa única textura (`PlayerAnim` em
`animator.rs`); moradores e animais usam materiais em cache por (look, clipe, quadro, direção).

### Animação dirigida pela simulação — `src/animator.rs`

* O clipe vem de eventos reais da simulação: fila de SFX (`SFX_HOE`, `SFX_CHOP`, ...), saltos do
  `swing_timer`, transições da pesca (`fishing.mode`) e diferenças de inventário (colheita,
  plantio). Nada de estado novo na simulação.
* **Portão de impacto** (`ImpactGate`): o solo arado, a rega e a remoção de obstáculos só aparecem
  no quadro de impacto do golpe (~0,2 s), não no clique.
* Partículas de impacto: terra, lascas de madeira, pedra com faíscas, grama, gotas, sementes,
  folhas da colheita, tufos de lã.
* Linha de pesca 3D com curvatura que muda com o estado (esperando, fisgada, puxando).
* Sprite com **aba dobrada no chão** (`build_folded_sprite_quad`): os 14 pixels de baixo da célula
  deitam no chão à frente do personagem, então a enxada de frente atinge o tile à frente em vez
  de "furar" a câmera.

### Cenário — `src/scene/kit.rs`, `src/scene/farm.rs`

* `grow_tree` (compartilhada por Fazenda, Vila e Montanha): tronco de 9 lados com raízes e 3
  galhos, copa "cúmulo" com núcleo + 8 tufos baixos + 5 altos + topo, cada tufo clareado do lado
  do sol/topo e escurecido embaixo; frutas (maçã ou pera) em parte das árvores no verão e outono.
  Outono mais dourado.
* `push_boulder`: rocha principal + pedra menor encostada + seixo, com musgo (neve no inverno).
* `push_shore`: taboas, juncos inclinados sobre a água e seixos nas bordas de lago e rio (todas as
  estações, com cor sazonal).
* Celeiro: tábuas verticais, acabamento branco nos cantos e beiral, janelas laterais com "X",
  floreira, lanterna de parede, cata-vento com galo.
* Galinheiro: ripas horizontais, molduras creme, floreiras, caixa de ninhos com tampa, degraus na
  rampa, placa com ovo.

### Ambiente — `src/ambience.rs`, `src/lighting.rs`

* Partículas por estação/clima (pool fixo de 110 entidades no desktop, 70 na web; zero alocação
  por quadro): pétalas na primavera, sementes de dente-de-leão em dias de verão, folhas caindo e
  girando no outono, neve no inverno, respingos em anel no chão quando chove. As posições ficam
  ancoradas no mundo (não "andam" junto com o jogador).
* `ColorGrading` leve por hora/estação/clima: horas douradas um pouco mais quentes, noite com
  saturação mais calma, verão/outono levemente quentes, inverno levemente frio, chuva mais
  dessaturada. Valores pequenos de propósito (ver D-25). **Sem bloom**, como manda a direção de
  arte.

### Ferramentas

* `--sprite-sheet <pasta>` exporta as folhas de sprite (fazendeiro por clipe e direção,
  moradores, animais, culturas e um close do fazendeiro) em PNG, para revisar a arte sem abrir o
  jogo.
* O tour `--capture` ganhou closes (51–61): fazendeiro de frente e de lado, enxada no impacto,
  machado na antecipação, picareta, rega, foice, pesca, animais, moradores e colheita
  (`SimResource::pose_override` congela um clipe num instante).

## 3. Como estender

* **Novo morador**: acrescente um braço em `looks::npc_look` (penteado, chapéu, avental, barba,
  porte, altura). Cores vêm de `NPCS` no núcleo.
* **Nova ferramenta**: acrescente um `ToolKind`, desenhe em `tools::draw_tool` (forma 3D a partir de
  `grip`, `axis`, `edge`) e um clipe em `anim.rs` (`frames()`, `impact_time()`, pose em `pose()`).
  Ligue o evento da simulação em `animator.rs` (SFX ou diferença de inventário).
* **Nova cultura/obstáculo**: `crops::render_crop`/`render_obstacle` (célula 40×46).
* **Revisar**: `cargo run --release -- --sprite-sheet target/sheets` e
  `cargo run --release -- --capture target/visual/x --width 1600 --height 900`.

## 4. Desempenho (RX 7700 XT, 1600×900, sem vsync, `--benchmark`, mesmo roteiro)

Versão anterior (`f8ed3c9`, compilada à parte num worktree) contra a final, rodadas em sequência
na mesma máquina:

| Cena | Antes p50 (ms) | Depois p50 (ms) | Antes p99 | Depois p99 | Antes FPS | Depois FPS |
|---|---|---|---|---|---|---|
| Fazenda de dia andando | 2,60 | 2,70 | 3,88 | 4,39 | 374 | 354 |
| Fazenda à noite | 3,15 | 2,70 | 4,77 | 4,31 | 312 | 355 |
| Fazenda com chuva | 3,30 | 2,76 | 4,52 | 4,37 | 298 | 346 |
| Vila de dia | 2,38 | 2,08 | 3,37 | 4,11 | 412 | 426 |
| Vila à noite | 2,47 | 2,13 | 4,67 | 3,95 | 381 | 445 |
| Casa | 2,32 | 1,81 | 4,25 | 3,12 | 390 | 480 |
| Taverna | 2,17 | 2,04 | 3,34 | 4,33 | 449 | 419 |
| Montanha | 2,43 | 2,58 | 4,66 | 4,48 | 391 | 363 |
| Mina andar 60 | 2,03 | 1,93 | 4,12 | 3,35 | 464 | 496 |
| Fazenda com zoom afastado | 3,26 | 3,03 | 5,01 | 4,95 | 300 | 315 |

Leitura honesta: as diferenças estão dentro do ruído entre execuções (algumas cenas ficaram mais
rápidas, o que não se explica pelo código — é variação de clock/carga da máquina). O custo real
esperado é pequeno: mais vértices nas copas (Fazenda e Montanha), o sprite do fazendeiro
rasterizado na CPU só quando o quadro muda, e até 110 partículas. Nenhum quadro acima de 16,7 ms
em regime; 0 quadros > 50 ms depois do pré-aquecimento nas duas versões; pior quadro numa troca de
cena 31 ms → 43 ms.

Uma versão intermediária com **bloom** (HDR) custava ~0,3–0,8 ms em todas as cenas (Fazenda de
dia 2,60 → 3,37 ms); o bloom foi removido (D-25). JSONs: `evidence/visual-upgrade/bench_before.json`,
`bench_after.json` e `bench_after_with_bloom.json`.

## 5. Limitações conhecidas

* Copas de árvore ainda são facetadas de perto (estilo low-poly); suavizar mais custaria vértices.
* Obstáculos (mato, flores, capim) não mudam de cor no inverno.
* O fazendeiro tem um único visual (sem troca de roupa); os clipes de comer/cuidar são curtos.
* Partículas não colidem com telhados nem somem dentro de construções vistas de cima.
* Sem medição em GPU modesta/integrada; o navegador não foi medido nesta etapa.
* A jornada (`--journey`) depende da posição dos animais: numa de três execuções uma galinha ficou
  parada na frente do jogador e o passo de entrar no galinheiro esgotou o tempo (ver TEST_REPORT).

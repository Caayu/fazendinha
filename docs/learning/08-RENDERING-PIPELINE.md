# 08 · Pipeline de renderização: dois renderizadores, uma simulação

> Pré-requisitos: [01-GAME-LOOP](01-GAME-LOOP.md), [03-ECS-ARCHITECTURE](03-ECS-ARCHITECTURE.md); ajuda ter lido [09-MATHEMATICS](09-MATHEMATICS.md). Tempo de leitura: ~35 min.

## O que você vai aprender

* Como o mesmo `Game` é desenhado de dois jeitos: pixels escritos à mão num `Vec<u32>` (2D) e
  uma cena 3D do Bevy (HD-2D).
* Ordem de pintura, mistura de cor e "culling" por faixa de tiles num renderizador de software.
* Como o HD-2D transforma tiles em poucas malhas grandes, com materiais compartilhados, sprites
  como quads, uma câmera ortográfica inclinada e um sol com sombras em cascata.
* O que o código faz (e o que não foi medido) sobre draw calls, batching, culling e overdraw.
* Por que existe um pré-aquecimento de pipelines antes do título.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [src/render/frame.rs](../../src/render/frame.rs) | `Game::camera_pos`, `Game::render` (etapas 0–5) |
| [src/render/mod.rs](../../src/render/mod.rs) | `rgba`, `blend`, `Canvas::pset`/`rect`/`add_light`, `draw_*` |
| [src/wasm_api.rs](../../src/wasm_api.rs), [web/app.js](../../web/app.js) | `render_frame`; `function frame(ts)` |
| [crates/cozy_hd2d/src/scene/mod.rs](../../crates/cozy_hd2d/src/scene/mod.rs) | `SceneKey`, `Batches`, `SceneCache`, `manage_scene`, `spawn_scene` |
| [crates/cozy_hd2d/src/scene/kit.rs](../../crates/cozy_hd2d/src/scene/kit.rs), [meshes.rs](../../crates/cozy_hd2d/src/meshes.rs) | `Kit::flush`, `append`, `MeshBuilder`, quads de sprite |
| [crates/cozy_hd2d/src/materials.rs](../../crates/cozy_hd2d/src/materials.rs) | `SharedMaterials`, extensões, `GraphicsProfile`, `make_pixel_art_image` |
| [crates/cozy_hd2d/src/actors.rs](../../crates/cozy_hd2d/src/actors.rs) | câmera em `setup_actors`, `camera_transform`, `update_camera`, `sync_*` |
| [crates/cozy_hd2d/src/lighting.rs](../../crates/cozy_hd2d/src/lighting.rs) | `build_cascade_config`, `spawn_lighting`, `update_lighting` |
| [crates/cozy_hd2d/src/warmup.rs](../../crates/cozy_hd2d/src/warmup.rs) | `PipelineBacklog`, `count_pipelines`, `WarmUpPlugin` |

## 1. Uma simulação, dois "olhos"

```text
                 ┌─ 2D (navegador) ───────────────────────────────────────────────┐
                 │ Game::render() → Game::fb (480×270 u32) → app.js → <canvas>    │
  Game ──────────┤                                                                │
 (src/world)     │ HD-2D (Bevy, desktop e WebGPU)                                 │
                 └─ SimResource → manage_scene / sync_* → entidades → GPU ────────┘
```

As duas apresentações leem o mesmo `Game` ([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)).
O `fb` mora dentro do `Game` (`pub fb: Vec<u32>` em `src/world/mod.rs`), mas o HD-2D nunca chama
`Game::render`: o buffer fica lá, sem uso, no executável do Bevy. As escolhas de cada lado mostram
os dois extremos: no 2D a CPU decide cada pixel; no HD-2D a CPU monta geometria e a GPU decide os
pixels.

## 2. O 2D em software: um framebuffer de `u32`

Cada pixel é um `u32` montado por `rgba(r, g, b, a) = r | g<<8 | b<<16 | a<<24`. Numa máquina
little-endian (o WASM é sempre little-endian), esse inteiro fica na memória como os bytes
`R, G, B, A`, exatamente o layout de `ImageData`. Por isso não há conversão nenhuma na fronteira.
`src/wasm_api.rs`, `render_frame`:

```rust
#[no_mangle]
pub extern "C" fn render_frame() -> *const u32 {
    let g = game();
    g.render();
    g.fb.as_ptr()
}
```

`web/app.js`, dentro de `frame(ts)` (comentários omitidos):

```js
      wasm.tick_game(dt);
      let sfx = wasm.pop_sfx();
      while (sfx !== 0) {
        audio.playSfx(sfx);
        sfx = wasm.pop_sfx();
      }
      const fbPtr = wasm.render_frame();
      const pixels = new Uint8ClampedArray(wasm.memory.buffer, fbPtr, 480 * 270 * 4);
      const imgData = new ImageData(pixels, 480, 270);
      ctx.putImageData(imgData, 0, 0);
```

* `Uint8ClampedArray(wasm.memory.buffer, ptr, len)` é uma **visão** da memória linear do WASM,
  não uma cópia. Ela é recriada a cada quadro porque a memória pode ter crescido e destacado o
  `ArrayBuffer` anterior. A cópia de 480·270·4 = 518 400 bytes acontece em `putImageData`.
* O canvas tem 480×270 pixels lógicos e o CSS o estica com `image-rendering: pixelated` e
  `object-fit: contain` (`web/style.css`): o navegador amplia por vizinho mais próximo.
* É o equivalente a escrever num *render target* na CPU e fazer um único *blit* por quadro.

## 3. Ordem de pintura, mistura e "culling" no 2D

`Game::render` é o **algoritmo do pintor**: pinta de trás para a frente e o que vem depois cobre o
que veio antes. `render` calcula a câmera e a faixa visível uma vez (`FrameView`) e chama uma
função por etapa — `render_ground`, `render_buildings`, `render_entities`, `render_particles`,
`render_lighting` —, na ordem abaixo:

```text
0  fill com 0x181C28 (fundo em volta de mapas menores que a tela)
1  chão: tiles com auto-tiling de 4 vizinhos (N=1, L=2, S=4, O=8), canteiros e ovos
1b/1c  fachada da caverna; miras de tile
2  prédios externos e fonte
3  entidades em ordem fixa por categoria: animais, moradores, jogador (+ golpe ou pesca),
   depois TODAS as árvores e os bichinhos  (não há y-sort)
4  partículas
5  ao ar livre: tinta de tela inteira (pôr do sol, noite, chuva) e luzes aditivas
```

**"Culling" por faixa.** Só os tiles que cabem na tela são visitados:
`tx0 = cam_x >> 4`, `tx1 = ((cam_x + 480) >> 4) + 2`, limitados ao mapa (o mesmo em `y`). O `+ 2`
é margem para arte que transborda do próprio tile. São no máximo 32 × 19 tiles por quadro,
qualquer que seja o tamanho do mapa.

**Mistura.** Translucidez é aritmética inteira. `src/render/mod.rs`, `blend` (comentários
omitidos):

```rust
pub fn blend(dst: u32, src: u32, alpha: u32) -> u32 {
    let inv = 256 - alpha;
    let r = (((dst & 0xFF) * inv + (src & 0xFF) * alpha) >> 8).min(255);
    let g = ((((dst >> 8) & 0xFF) * inv + ((src >> 8) & 0xFF) * alpha) >> 8).min(255);
    let b = ((((dst >> 16) & 0xFF) * inv + ((src >> 16) & 0xFF) * alpha) >> 8).min(255);
    rgba(r as u8, g as u8, b as u8, 255)
}
```

```text
saída = (dst·(256 − α) + src·α) >> 8     α em 1/256 (0 = só dst, 256 = só src)
```

É o `lerp(dst, src, α/256)` em ponto fixo, o mesmo *alpha blending* "source over" que a GPU faz
com `SrcAlpha, OneMinusSrcAlpha`. A etapa 5 aplica isso à tela inteira (`frame.rs`, etapa 5):

```rust
            if alpha > 0 {
                for px in self.fb.iter_mut() {
                    *px = blend(*px, tint_col, alpha);
                }
            }
```

São 129 600 misturas por quadro quando há tinta. É o "pós-processamento" do 2D: uma passada de
tela cheia, como um *full-screen quad* na GPU. Depois, `Canvas::add_light` soma luz nos postes e
em volta do jogador:

```text
falloff = 256 − d²·256/r²       1 − (d/r)²  em ponto fixo; d = distância ao centro (px)
f       = falloff² / 256        (1 − (d/r)²)²: forte no centro, derivada zero na borda
canal  += canal_add · f / 256   aditivo (clareia), saturado em 255
```

O custo do 2D cresce com a área pintada (pixels), não com o número de objetos. Não há "draw
call": cada `rect` é um laço sobre pixels. O tempo do quadro 2D não foi medido.

## 4. HD-2D: a cena é construída uma vez por mapa

O HD-2D não redesenha nada "do zero": ele **constrói** uma cena 3D quando o jogador entra num mapa
e depois só a mostra. A chave da cena é `SceneKey { map, season, mine_floor, mine_seed, variant }`,
e as cenas prontas ficam num `SceneCache`. `scene/mod.rs`, `manage_scene` (comentários omitidos):

```rust
    active.just_changed = false;
    let key = SceneKey::of(&sim.game);
    let new_game = active.epoch != sim.epoch;
    if active.key == Some(key) && !new_game {
        return;
    }
    if new_game {
        cache.scenes.clear();
        active.epoch = sim.epoch;
    }
    for e in &existing {
        commands.entity(e).despawn();
    }
```

Quase todo quadro sai no primeiro `return`. Numa troca, as entidades marcadas com `SceneEntity`
são apagadas e a cena é construída (se faltar no cache) e recriada com `spawn_scene`. O cache
guarda só um andar da mina e só as cenas externas da estação atual. Os tempos de construção estão
em [PERFORMANCE](../hd2d-full-world/PERFORMANCE.md), seção "Aquecimento × travadas de jogo":
Vila 12,6–13,3 ms, Montanha 6,1–7,0 ms, interiores 0,1–0,4 ms e 0 com cache. A seção "As
transições vazam?" mostra malhas, imagens e materiais estáveis depois de 1 128 construções.

## 5. Malhas procedurais e lotes: batching feito na CPU

Toda a geometria do cenário é gerada por código num `MeshBuilder`
(`positions`, `normals`, `uvs`, `colors`, `indices`), em coordenadas de mundo
(1 unidade = 1 tile, chão em `Y = 0`). As cores são **cores por vértice** sobre materiais
brancos. Assim, um único material "madeira pintada" pinta qualquer quantidade de objetos de
cores diferentes, e objetos com o mesmo material podem ir para a mesma malha.

`Kit` tem um `MeshBuilder` por família de material, e `flush` despeja cada família no lote
certo. `scene/kit.rs`, `Kit::flush`:

```rust
        let parts = [
            ("solid", self.solid, SceneMat::Std(shared.painted.clone()), true),
            ("gloss", self.gloss, SceneMat::Std(shared.painted_gloss.clone()), true),
            ("window", self.window, SceneMat::Std(shared.window_glow.clone()), false),
            ("lantern", self.lantern, SceneMat::Std(shared.lantern_glow.clone()), false),
            ("ember", self.ember, SceneMat::Std(shared.ember_glow.clone()), false),
            ("canopy", self.canopy, SceneMat::Wind(shared.tree_canopy_wind.clone()), true),
            ("meadow", self.meadow, SceneMat::Wind(shared.meadow_foliage_wind.clone()), false),
            ("sky", self.sky, SceneMat::Std(shared.window_indoor.clone()), false),
        ];
```

O último campo diz se o lote projeta sombra: vidros, brilhos e grama não projetam. `Batches`
junta tudo pela tripla `(nome, material, grupo)`. O **grupo** existe porque um prédio que esconde
o jogador precisa ficar translúcido sozinho (`OccluderGroup`, `sync_player`): ele não pode estar
na mesma malha que o vizinho. `append` concatena dois builders deslocando os índices do segundo
pelo número de vértices do primeiro (`i + base`).

O chão é **uma** malha por mapa (`build_terrain_mesh`, grade de 0,5 tile) com o `TerrainMaterial`
e uma textura de *splat* com um texel por tile. A água é outra malha (grade de 0,25) com o
`WaterMaterial`. Os dois shaders estão em [10-SHADERS](10-SHADERS.md).

Comparação: é o que o Unity chama de *static batching* e o Unreal de *merge actors*, só que feito
à mão no momento em que a cena nasce.

## 6. Materiais compartilhados e estendidos

`create_shared_materials` cria uma vez, no `Startup`, todos os materiais do cenário (`painted`,
`painted_gloss`, `window_glow`, telhados, `shadow_disc`, `water`, `tree_canopy_wind`...) e os guarda
no recurso `SharedMaterials`. Consequências:

* trocar a cor de um material compartilhado muda todos os objetos que o usam;
* `update_lighting` altera esses materiais (brilho das janelas, cor da grama, intensidade do
  reflexo da água) só quando a chave `(tipo de cena, minutos/2, chuva, trocas de cena)` muda, ou
  seja, a cada 2 minutos de jogo (≈ 0,29 s reais). `Assets::get_mut` marca o asset como alterado e
  o Bevy o reenvia à GPU, então mexer todo quadro seria desperdício;
* quatro materiais são `ExtendedMaterial<StandardMaterial, _>`: vento, água, terreno e o raio X
  da silhueta. O raio X troca a pipeline em `specialize`
  (`depth_compare = Always`, `depth_write_enabled = false`) para desenhar o jogador através
  das paredes.

As texturas de pixel art (`make_pixel_art_image`) usam `Rgba8UnormSrgb` com
`ImageSampler::nearest()`, o equivalente ao *Filter Mode: Point* do Unity, e os sprites usam
`AlphaMode::Mask(0.5)`: cada fragmento é opaco ou descartado, sem meio-termo.

## 7. Câmera, sprites e luz

A câmera é criada em `setup_actors`. `actors.rs` (comentários omitidos):

```rust
    commands.spawn((
        Name::new("Hd2dCamera"),
        MainCamera { viewport_height: 13.5, focus },
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            near: 0.1,
            far: 160.0,
            scaling_mode: ScalingMode::FixedVertical { viewport_height: 13.5 },
            ..OrthographicProjection::default_3d()
        }),
        Msaa::Sample4,
        camera_transform(focus),
        bevy::render::view::ColorGrading::default(),
    ));
```

```text
câmera = alvo + (0, D·sin p, D·cos p),  olhando para o alvo     D = 40, p = 40°
alvo   = foco + (0; 0,45; 0)                                     (um pouco acima do chão)
foco  += (desejado − foco)·(1 − e^(−10·dt))                      suavização independente de fps
```

* **Ortográfica** com altura fixa de 13,5 unidades (o zoom vai de 9 a 19; interiores ≤ 12,5): o
  tamanho na tela não depende da distância, que é o visual de diorama.
* A câmera fica ao sul, olhando para o norte, e **nunca gira**. Por isso os sprites são quads de
  orientação fixa, não *billboards*. Cada quad se inclina −6° e é esticado por `1/cos 34°` para
  os pixels saírem quadrados na tela. A conta está em [09-MATHEMATICS](09-MATHEMATICS.md),
  seção 7, e a aba deitada do fazendeiro no D-23.
* **Sol**: uma `DirectionalLight` com sombras em cascata (`lighting.rs`, `spawn_lighting`).
  Nenhuma `PointLight` projeta sombra. Interiores e mina desligam a sombra do sol. Personagens e
  partículas têm `NotShadowCaster`: a "sombra" deles é um disco translúcido (`shadow_disc`).

`lighting.rs`, `build_cascade_config`:

```rust
    CascadeShadowConfigBuilder {
        num_cascades: profile.shadow_cascades(),
        minimum_distance: 16.0,
        maximum_distance: 58.0,
        first_cascade_far_bound: 39.0,
        overlap_proportion: 0.2,
    }
    .build()
```

Distâncias em unidades de mundo a partir da câmera. Com `D = 40`, o alvo fica a 40 de distância.
O chão visível fica a ≈ 33–49 com a altura padrão e a ≈ 29–52 no zoom 19 (cálculo, não
medição), dentro da faixa 16–58. O perfil gráfico muda só quantidades, nunca o shader:

```text
GraphicsProfile          Desktop   Web
shadow_map_size          2048      1024     texels por cascata
shadow_cascades          3         2
meadow_tufts_per_tile    4         2
gotas de chuva           420       220      (sync_weather)
```

## 8. Draw calls, batching, culling e overdraw: o que o código faz

Nenhum desses quatro números foi medido no projeto. O que dá para afirmar a partir do código e
de [PERFORMANCE](../hd2d-full-world/PERFORMANCE.md):

* **Quantidade de coisas.** A sonda do soak ("As transições vazam?") conta 1 098–1 300 entidades
  e 65–138 malhas no `World` (todas as entidades, inclusive UI). Draw calls: **não medido**.
* **Batching na CPU.** O `Kit`/`Batches` transforma centenas de props num punhado de malhas por
  mapa. O comentário de `Batches` fala em "poucas dezenas de lotes de um mapa".
* **Batching do Bevy.** As fases opacas do Bevy 0.20 (`Opaque3d`, `AlphaMask3d`) são *binned*:
  itens com a mesma pipeline, malha e material caem no mesmo *bin* e podem ser desenhados juntos
  (o componente `NoAutomaticBatching` existe para desligar isso). Culturas iguais no mesmo
  estágio compartilham `crop_mesh` e o mesmo material (`sync_plots`), então são candidatas.
  Quantas chamadas sobram: não medido.
* **Frustum culling.** O Bevy testa, na CPU, a AABB de cada entidade contra o frustum
  (`calculate_bounds`, `check_visibility_cpu_culling`). O projeto não desliga nada
  (`NoFrustumCulling` não aparece no código). Malhas de lote do tamanho do mapa quase nunca são
  descartadas inteiras, porque sempre há um pedaço na tela; a GPU recorta os triângulos fora da
  tela depois do vertex shader. Entidades pequenas (sprites, blocos de grama de 8×8 tiles em
  `sync_meadow`) são descartadas individualmente.
* **Overdraw.** Sprites em `AlphaMode::Mask` escrevem profundidade. Não há *depth prepass* na
  câmera e as fases opacas não são ordenadas por distância, então pixels escondidos ainda podem
  ser sombreados. O translúcido (`AlphaMode::Blend`: água, discos de sombra, fumaça, chuva,
  vagalumes, prédios "fantasma") vai para `Transparent3d`, ordenado de trás para a frente por
  entidade, e cada camada é sombreada. Overdraw: não medido.

## 9. Pré-aquecimento de pipelines

Uma **pipeline** é o shader compilado mais todo o estado fixo da GPU (formato dos vértices,
*blend*, profundidade, MSAA) para uma combinação de malha, material e visão. O Bevy só a cria na
primeira vez que alguém precisa dela. No navegador a compilação acontece dentro do quadro: 2,1 s
no primeiríssimo quadro (cabeçalho de `warmup.rs`). A solução (D-20) é visitar 28 visuais numa
fazenda descartável atrás de um painel até o renderizador não ter nada compilando.

O problema de engenharia é que o renderizador roda num *sub-app* (`RenderApp`) com o próprio
`World`. `warmup.rs`, `count_pipelines`:

```rust
fn count_pipelines(cache: Res<PipelineCache>, backlog: Res<PipelineBacklog>) {
    backlog.total.store(cache.pipelines().count(), Ordering::Relaxed);
    backlog.waiting.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}
```

`PipelineBacklog` guarda dois `Arc<AtomicUsize>`. `WarmUpPlugin::build` insere **o mesmo**
recurso nos dois mundos (clonar o `Arc` clona o ponteiro), agenda `count_pipelines` em
`RenderSystems::Cleanup`, e `drive_warmup` lê as contagens no mundo principal. Cada visual fica
pelo menos `MIN_FRAMES = 5` quadros, avança depois de `STABLE_FRAMES = 3` quadros sem nada
compilando e desiste após `STEP_TIMEOUT_S = 6` s.

Resultados em [PERFORMANCE](../hd2d-full-world/PERFORMANCE.md), seção "Pré-aquecimento de
shaders":

| Plataforma | Painel | Pipelines | Depois do painel |
|---|---|---|---|
| Desktop 1440p | 1,20–1,42 s | 59 | 0 quadros > 50 ms (sem pré-aquecimento: 3, pior 125,7 ms) |
| Navegador (Chrome 158) | 7,8 s | 42 | início do jogo 42,3 ms (sem: 2 213,9 ms) |

## Armadilhas e decisões

* **Um objeto novo no cenário entra numa família, não numa entidade.** Se ele precisar sumir ou
  mudar em jogo, não pode ir para o `Kit` da cena estática: os dinâmicos ficam em `actors.rs`
  (`sync_*`, [ADR 0002](../adr/0002-ecs-hibrido-simulacao-em-resource.md)).
* **Material compartilhado é estado global.** Ajustar `painted` para um prédio muda todos. Para
  variar a cor, use a cor do vértice.
* **Tiles andáveis ficam em `Y = 0`.** O picking por raio contra o plano `Y = 0`
  ([ADR 0005](../adr/0005-picking-raio-plano-y0.md)) e a base dos sprites dependem disso.
* **Sombras do vento**: copas e plantas que balançam projetam a sombra da malha parada, porque o
  shader de vento não substitui o de prepass (deduzido do código; [10-SHADERS](10-SHADERS.md)).
* **Sem HDR e sem bloom** (D-25 em [DECISIONS](../hd2d-full-world/DECISIONS.md)). O bloom custava
  ~0,3–0,8 ms em todas as cenas ([VISUAL_UPGRADE](../hd2d-full-world/VISUAL_UPGRADE.md), §4).
* **O 2D desenha copas sempre por cima.** Sem y-sort, um personagem ao norte de uma árvore fica
  escondido pela copa, e um ao sul também. É uma escolha de simplicidade do renderizador antigo.
* **Arte gerada por código** ([ADR 0008](../adr/0008-arte-e-audio-gerados-por-codigo.md)): não
  há pipeline de assets nem atlas; as texturas nascem no `Startup` ou sob demanda.

## Exercícios (opcionais)

1. **Margem do 2D.** Em `src/render/frame.rs:Game::render`, troque os dois `+ 2` da faixa visível
   por `+ 0`. Com a câmera fora do alinhamento de 16 px, a coluna e a linha parciais da
   direita e de baixo ficam com a cor de fundo, e arte alta que sobe de um tile de baixo some.
   Rode `cargo test --lib golden`: `full_frames_are_unchanged` falha, porque os pixels mudaram.
   Desfaça.
2. **Sem MSAA.** Em `actors.rs:setup_actors`, troque `Msaa::Sample4` por `Msaa::Off`. As bordas dos
   telhados e das copas ficam serrilhadas; os sprites mudam pouco, porque já são recortados por
   alfa. Desfaça.
3. **Sombras só perto.** Em `lighting.rs:build_cascade_config`, mude `maximum_distance` de `58.0`
   para `40.0`. Como o alvo da câmera fica a 40 unidades, as sombras do sol devem sumir da metade
   de cima da tela (o chão mais distante). Desfaça.
4. **Árvores sem sombra.** Em `scene/kit.rs:Kit::flush`, mude o `true` do lote `"canopy"` para
   `false`. As copas deixam de projetar sombra; troncos (lote `"solid"`) continuam. Desfaça.
5. **Sentir o pré-aquecimento.** Rode o HD-2D com `--no-warmup` (ou `?warmup=0` no navegador) e
   compare a entrada no jogo com a execução normal. Espere um engasgo no início, mais visível no
   navegador. Nada a desfazer.

## Próxima leitura

* [10-SHADERS](10-SHADERS.md): os três shaders do terreno, da água e do vento.
* [12-MEMORY-AND-PERFORMANCE](12-MEMORY-AND-PERFORMANCE.md) e
  [PERFORMANCE](../hd2d-full-world/PERFORMANCE.md): o que foi medido e como.
* [14-WEBASSEMBLY](14-WEBASSEMBLY.md): a fronteira Rust ↔ JS do 2D em detalhe.
* [ARCHITECTURE](../hd2d-full-world/ARCHITECTURE.md), seção "Cenas".

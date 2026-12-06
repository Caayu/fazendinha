# 12 · Memória e desempenho

> Pré-requisitos: [02 · Ownership em Rust](02-RUST-OWNERSHIP.md), [03 · Arquitetura ECS](03-ECS-ARCHITECTURE.md),
> [08 · Pipeline de renderização](08-RENDERING-PIPELINE.md). Tempo de leitura: ~40 min.

## O que você vai aprender

* Onde cada dado do jogo mora (pilha, memória estática, heap, GPU) e quais trechos alocam.
* Por que os mapas são arrays planos de `u8` e o que isso significa para o cache da CPU.
* AoS × SoA com um exemplo real: `Vec<Animal>` e as tabelas paralelas de `Traffic`.
* O que sobe da CPU para a GPU, quando, e como o projeto evita reenviar o que não mudou.
* Draw calls, batching, instancing, overdraw e culling no 2D e no HD-2D.
* Como medir antes de otimizar com as ferramentas que o projeto já tem.

**Regra deste capítulo:** números só de
[`docs/hd2d-full-world/PERFORMANCE.md`](../hd2d-full-world/PERFORMANCE.md) (com a seção citada) ou
contas feitas a partir do código (tamanhos em bytes). O resto é **não medido**.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [src/world/mod.rs](../../src/world/mod.rs) | `struct Game` (arrays fixos × `Vec`/`String`), `show_toast`, `spawn_particles` |
| [src/wasm_api.rs](../../src/wasm_api.rs) | `static GAME`, `render_frame` |
| [src/render/frame.rs](../../src/render/frame.rs) | `Game::render`: faixa visível de tiles, `Canvas { buf: &mut self.fb }` |
| [src/world/terrain.rs](../../src/world/terrain.rs) | `get_tile` (`y * w + x`) |
| [src/traffic.rs](../../src/traffic.rs) | `Traffic` (tabelas paralelas), `fit` |
| [crates/cozy_hd2d/src/meshes.rs](../../crates/cozy_hd2d/src/meshes.rs) | `MeshBuilder`, `into_mesh` |
| [crates/cozy_hd2d/src/scene/mod.rs](../../crates/cozy_hd2d/src/scene/mod.rs) | `SceneKey`, `Batches`, `SceneCache`, `manage_scene` |
| [crates/cozy_hd2d/src/scene/kit.rs](../../crates/cozy_hd2d/src/scene/kit.rs) | `Kit` (um construtor por família de material), `Kit::flush` |
| [crates/cozy_hd2d/src/materials.rs](../../crates/cozy_hd2d/src/materials.rs) | `SharedMaterials`, `GraphicsProfile`, `make_pixel_art_image`, `build_splat_bytes` |
| [crates/cozy_hd2d/src/actors.rs](../../crates/cozy_hd2d/src/actors.rs) | `DynamicSync`, `sync_splat`, `sync_plots`, `sync_meadow`, `npc_material` |
| [crates/cozy_hd2d/src/animator.rs](../../crates/cozy_hd2d/src/animator.rs) | `PlayerAnim::pixels` (cache de quadros), envio do quadro do jogador |
| [crates/cozy_hd2d/src/lighting.rs](../../crates/cozy_hd2d/src/lighting.rs) | `LightingState::material_key` |
| [crates/cozy_hd2d/src/ui/mod.rs](../../crates/cozy_hd2d/src/ui/mod.rs) | `FrameTelemetry`, `stats_of` |

## 1. Onde o `Game` mora

A **pilha** guarda variáveis locais de tamanho conhecido em compilação e é liberada sozinha ao
sair da função. O **heap** guarda o que cresce ou é decidido em tempo de execução (`Vec`,
`String`, `HashMap`, `Box`) e custa uma alocação. O `Game` mistura os dois (`src/world/mod.rs`, só
código):

```rust
pub farm_tiles: [u8; FARM_W * FARM_H],
pub farm_plots: [FarmPlot; FARM_W * FARM_H],
pub town_tiles: [u8; TOWN_W * TOWN_H],
pub mountain_tiles: [u8; MOUNTAIN_W * MOUNTAIN_H],
pub indoor_tiles: [[u8; INDOOR_W * INDOOR_H]; 7],
pub mine_tiles: [u8; MINE_W * MINE_H],
pub mine_damage: [u8; MINE_W * MINE_H],
```

Arrays `[T; N]` ficam **dentro** do struct, sem alocação: fazenda 44×32 = 1 408 bytes, Vila
48×34 = 1 632, Montanha 32×26 = 832, 7 interiores de 16×12 = 1 344, mina 36×26 = 936 (mais 936 de
dano). Também são fixos `particles: [Particle; 160]`, `critters: [Critter; 14]` e a fila de sons
`sfx_queue: [u8; 16]` (um buffer circular com `sfx_head`/`sfx_tail`). No heap ficam
`animals: Vec<Animal>` (criado com `Vec::with_capacity(16)`; o limite é `ANIMAL_CAPACITY = 14`),
`structures`, `decorations`, as tabelas de `traffic`, as `String` de texto e o framebuffer 2D
`fb: Vec<u32>` com `480 × 270 = 129 600` pixels, **518 400 bytes**.

No 2D (WASM), o `Game` mora numa variável estática, `static GAME: WasmCell<Option<Game>>`
([ADR 0007](../adr/0007-estado-global-na-api-wasm.md)): arrays fixos na memória estática do módulo,
`Vec` no heap da mesma memória linear. No HD-2D, dentro do recurso `SimResource { game: Game, … }`
([ADR 0002](../adr/0002-ecs-hibrido-simulacao-em-resource.md)).

Um detalhe que o código revela: `Game::new` aloca `fb` sempre, mas o crate HD-2D nunca chama
`Game::render` nem lê `fb` — no HD-2D esses ~506 KiB ficam alocados sem uso. O tamanho total de
`Game` (e o custo de movê-lo por valor em `sim.game = Game::new()`) não foi medido.

## 2. Ownership, empréstimos e alocações no dia a dia

**Reaproveitar a alocação.** `show_toast` não cria uma `String` nova: limpa e reescreve a mesma.

```rust
pub fn show_toast(&mut self, msg: &str) {
    self.toast_text.clear();
    self.toast_text.push_str(msg);
    self.toast_timer = 3.8;
}
```

`clear` mantém a capacidade; só há realocação se a mensagem nova for maior que todas as
anteriores. Na mesma linha: `ui_json` e `save_json` nascem com `String::with_capacity(8192)` e
`16384`, as partículas usam um pool fixo (slot `!active`, nunca aloca) e `FrameTelemetry` guarda
600 tempos num anel (`self.samples_ms[self.cursor % TELEMETRY_WINDOW] = ms`).

**Empréstimos disjuntos.** O renderizador 2D escreve no framebuffer enquanto lê outros campos do
mesmo `Game` (`src/render/frame.rs`):

```rust
let mut cv = Canvas {
    buf: &mut self.fb,
    w: SCREEN_W as i32,
    h: SCREEN_H as i32,
};
if map == MapId::Mine {
    let damage = self.mine_damage[ty as usize * MINE_W + tx as usize];
    draw_mine_tile(&mut cv, sx, sy, tx, ty, tile, self.mine_floor, damage, tick);
} else {
    draw_tile(&mut cv, sx, sy, tx, ty, tile, nmask, map, season, tick);
}
```

O compilador aceita `&mut self.fb` junto com a leitura de `self.mine_damage[…]` porque são campos
diferentes do struct. Não aceitaria um método `&self` (como `self.front_tile()`) enquanto `cv`
ainda for usado: o método empresta o `Game` inteiro. Por isso a retícula calcula
`let (ftx, fty) = self.front_tile();` *antes* de criar o seu `Canvas`.

**Quando a cópia é inevitável.** O quadro do fazendeiro é renderizado uma vez por `FrameKey` e
guardado num `HashMap<FrameKey, Vec<u8>>` (`PlayerAnim::pixels`). A textura do Bevy precisa *possuir*
os seus bytes, e o cache também quer ficar com os dele:

```rust
let key = FrameKey { clip, frame, dir: game.pdir & 3, extra };
if st.key != Some(key) {
    st.key = Some(key);
    let px = st.pixels(key).clone();
    if let Some(mut img) = images.get_mut(&sprites.player_image) {
        img.data = Some(px);
    }
}
```

Cada troca de quadro custa uma alocação e uma cópia de `64 × 78 × 4 = 19 968` bytes (a célula
`CELL_W × CELL_H` do humanoide) e o reenvio dessa textura para a GPU; o tempo disso não foi medido.
Já `MeshBuilder::into_mesh(self)` mostra o contrário: recebe o builder **por valor** e move os
`Vec` de posições, normais, UVs e cores para dentro da `Mesh`, sem copiar. E `sync_placed` usa
`std::mem::take(&mut ds.placed_entities)` para tirar a lista do recurso (deixando um `Vec` vazio)
e poder percorrê-la enquanto ainda escreve em `ds`.

## 3. Grids planos e localidade de cache

Um mapa é um array de uma dimensão lido como duas (`Game::get_tile`, só código):

```rust
pub fn get_tile(&self, map: MapId, tx: i32, ty: i32) -> u8 {
    let (w, h) = self.map_dims(map);
    if tx < 0 || ty < 0 || tx >= w as i32 || ty >= h as i32 {
        return tiles::TREE;
    }
    let idx = (ty as usize) * w + (tx as usize);
```

```text
índice = y·w + x            inverso: x = índice % w,  y = índice / w   (usado em sync_plots)
memória (fazenda, w = 44):  [y=0: x0 … x43][y=1: x0 … x43] …
vizinho leste/oeste: ±1 byte      vizinho norte/sul: ±44 bytes
```

Esse layout é *row-major*: `for y { for x { … } }` lê a memória em sequência, o padrão que o cache
e o prefetcher da CPU mais gostam (é o que fazem `generate_mine_floor`, `build_splat_bytes` e
`Game::render`); `for x { for y }` saltaria `w` bytes a cada passo. Com grids de 1–2 KB a diferença
não foi medida; o benefício real dos `u8` planos é simplicidade, save trivial e zero alocação
([ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md)). Fora do mapa, `get_tile` devolve `TREE`
(sólida): um sentinela que poupa testes de borda em quem chama.

O estado do canteiro mora num grid paralelo, `farm_plots: [FarmPlot; 1408]` (sete campos de 1 byte
cada): "o que é o chão" e "o que está plantado nele" já ficam separados, ao estilo SoA.

## 4. AoS × SoA: `Vec<Animal>` e as tabelas de `Traffic`

```text
AoS (array of structs)     [ {kind, name, map, x, y, vx, vy, …} {…} {…} ]          Vec<Animal>
SoA (struct of arrays)     decisions: [d0 d1 d2]  yield: [y0 y1 y2]  push: [p0 p1 p2]  Traffic
```

`Animal` é AoS: cada animal é um struct com 17 campos, e ler só `x` e `y` de todos traz o resto
junto para o cache. As regras de convivência guardam o seu estado em vetores paralelos,
indexados pelo mesmo `i` (`src/traffic.rs`):

```rust
pub struct Traffic {
    pub animal_decisions: Vec<u32>,
    pub animal_yield: Vec<Yield>,
    pub npc_yield: Vec<Yield>,
    pub player_bump: Option<(Blocker, f32, f32)>,
    pub animal_push: Vec<Option<(f32, f32, f32, f32)>>,
}
```

`fit` (chamado em todo `Game::tick`) faz `resize` para acompanhar `animals.len()` e `npcs.len()`
— só aloca quando o número muda. Com no máximo 14 animais, o motivo **não** é cache: é separação.
`Traffic` é estado de segundos, não vai para o save e não polui `Animal` (que vai). O custo é o
acoplamento por índice: só funciona porque animais apenas entram no fim (`animals.push`); se um dia
um sair do meio, cada tabela precisa remover o mesmo índice. Diferença de desempenho: não medida.
O ECS do Bevy guarda componentes de forma parecida com SoA ([capítulo 03](03-ECS-ARCHITECTURE.md)).

## 5. HD-2D: compartilhar em vez de duplicar

Um `Handle<Mesh>` ou `Handle<StandardMaterial>` é uma referência para um asset guardado em
`Assets<T>`; clonar o handle não copia vértices nem texturas. O projeto explora isso em camadas:

* **`SharedMaterials`** (`materials.rs`): 27 materiais criados uma vez (água, copas, reboco,
  telhas, vidro que brilha à noite…) e usados por todas as cenas.
* **`Kit`** (`scene/kit.rs`): um `MeshBuilder` por *família* de material sobre materiais brancos,
  com a cor em cada vértice (`ATTRIBUTE_COLOR`). Madeira pintada, reboco, pedra e tecido de cores
  diferentes vão todos para `kit.solid` e usam o mesmo material `painted`; `Kit::flush` liga cada
  família ao seu material compartilhado.
* **Malhas constantes**: `PUFF_MESH`, `MOTE_MESH` e `DROPLET_MESH` são handles fixos
  (`uuid_handle!`) compartilhados por toda fumaça, vagalume e gota de chafariz.
* **Caches de sprites**: `npc_material` e `animal_material` criam imagem + material na primeira
  vez que uma combinação (aldeão, clipe, quadro, direção) aparece e guardam o handle num `HashMap`.
  Trocar de quadro é trocar o handle do material: nada sobe para a GPU. O jogador faz o oposto (uma
  imagem só, bytes reescritos — seção 2). Os sons fazem o mesmo com `AudioState::pitches`.

O soak de transições confirma que esse compartilhamento não vaza: depois do primeiro ciclo,
malhas (114), imagens (177), materiais padrão (110) e próprios (58) ficam constantes por 677 andares
novos construídos e descartados (PERFORMANCE.md, "As transições vazam? Contagens do jogo a cada
30 s").

## 6. CPU → GPU: o que sobe e quando

Num PC com placa dedicada, CPU e GPU têm memórias separadas; todo dado que o shader lê precisa ser
copiado antes (no WebGPU também há essa fronteira). O que o Fazendinha envia:

| Dado | Tamanho (conta do código) | Quando |
|---|---|---|
| Malhas de cena (`MeshBuilder`) | 48 B por vértice nos atributos (12 posição + 12 normal + 8 UV + 16 cor) + 4 B por índice | ao construir a cena (uma vez por `SceneKey`) e por bloco de capim alterado |
| Splat do terreno (`build_splat_bytes`) | 1 texel RGBA8 por tile: fazenda 44×32×4 = 5 632 B | quando a assinatura muda (seção 8) |
| Quadro do jogador | 64×78×4 = 19 968 B | a cada troca de `FrameKey` |
| Quadro novo de aldeão/animal | 1 textura por combinação | só na primeira vez |
| Uniforms de material (luz, água, terreno) | poucos bytes por material | quando `material_key` muda |
| Framebuffer 2D | 480×270×4 = 518 400 B | todo quadro (2D) |

`into_mesh` e `make_pixel_art_image` usam `RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD`:
o Bevy mantém também a cópia na CPU (o que permite reescrever `img.data`). Memória dobrada: não medida.

No 2D, o caminho é JavaScript (`web/app.js`, só código):

```js
const fbPtr = wasm.render_frame();
const pixels = new Uint8ClampedArray(wasm.memory.buffer, fbPtr, 480 * 270 * 4);
const imgData = new ImageData(pixels, 480, 270);
ctx.putImageData(imgData, 0, 0);
```

`render_frame` devolve o ponteiro de `fb` dentro da memória linear; `Uint8ClampedArray(buffer,
ptr, len)` é uma *view* sobre esses bytes (sem cópia) e `putImageData` copia os 518 400 bytes para o
canvas. O `u32` de `render::rgba` (`r | g << 8 | b << 16 | a << 24`) em little-endian vira
exatamente os bytes R, G, B, A que o `ImageData` espera.

## 7. Draw calls, batching, instancing, overdraw e culling

* **Draw call**: um pedido "desenhe esta malha com este material" da CPU para a GPU. Cada um tem
  custo fixo de CPU; com quadros de 2–6 ms "limitados pela CPU" (hipótese registrada em
  PERFORMANCE.md, "Desktop — resultados por cena"), menos chamadas tende a ajudar.
* **Batching**: juntar geometria de muitos objetos numa malha só. O HD-2D faz isso *na construção*:
  `Batches` acumula um `MeshBuilder` por `(nome, material, grupo de oclusão)` e `finish` gera uma
  `Mesh` por chave. Um mapa inteiro vira poucas malhas grandes. O grupo de oclusão (`OccluderGroup`)
  separa cada prédio que pode ficar translúcido quando esconde o jogador: mais chamadas em troca do
  efeito. Número real de draw calls por cena: **não medido**.
* **Instancing**: N cópias da mesma malha numa chamada. Plantas do canteiro, fumaça e gotas
  compartilham malha e material, candidatas ao agrupamento automático do Bevy; se ocorre: não medido.
* **Overdraw**: o mesmo pixel pintado várias vezes. No 2D é garantido: `self.fb.fill(...)` e depois
  o `rect` 16×16 de cada tile, mais plantas, personagens e luzes por cima. No HD-2D, sprites usam
  `AlphaMode::Mask(0.5)` (escrevem profundidade como opacos) e chuva, fumaça e o prédio "fantasma"
  usam `AlphaMode::Blend`. Overdraw medido: nenhum.
* **Culling**: não desenhar o que não aparece. O 2D calcula a faixa visível de tiles:

  ```rust
  let tx0 = (cam_x >> 4).max(0);
  let ty0 = (cam_y >> 4).max(0);
  let tx1 = (((cam_x + SCREEN_W as i32) >> 4) + 2).min(mw as i32);
  let ty1 = (((cam_y + SCREEN_H as i32) >> 4) + 2).min(mh as i32);
  ```

  No HD-2D, o Bevy descarta entidades fora do frustum da câmera pela caixa envolvente da malha.
  Batching e culling puxam em sentidos opostos: uma malha que cobre o mapa inteiro nunca é
  descartada; os blocos de capim de 8×8 tiles (entidades separadas) podem ser. `NotShadowCaster` em
  brilhos, decalques e capim os tira do passe de sombra. O perfil gráfico também corta custo:
  `GraphicsProfile::Web` usa mapa de sombra 1024 com 2 cascatas e 2 tufos de capim por tile; o
  `Desktop`, 2048, 3 cascatas e 4 tufos.

## 8. Atualização incremental: refazer só o que mudou

O padrão se repete: calcule uma **assinatura** barata do estado, compare com a anterior, e só
reconstrua se mudou. O splat do terreno (`actors.rs::sync_splat`) usa um hash FNV de 64 bits:

```rust
let mut sig = 0xcbf29ce484222325u64 ^ key.map as u64;
if game.map == MapId::Farm {
    for (i, p) in game.farm_plots.iter().enumerate() {
        if p.tilled || p.watered {
            fnv(&mut sig, (i as u64) << 2 | (p.tilled as u64) << 1 | p.watered as u64);
        }
    }
    for d in &game.decorations {
        fnv(&mut sig, (d.map as u64) << 24 | (d.x as u64) << 16 | (d.y as u64) << 8 | d.kind as u64);
    }
}
if active.just_changed || sig != ds.splat_sig {
    ds.splat_sig = sig;
    if let Some(mut img) = images.get_mut(splat) {
        img.data = Some(build_splat_bytes(game, game.map));
    }
}
```

(`fnv` faz `h ^= v; h *= 0x100000001b3`, uma variante do FNV-1a que mistura uma palavra de 64 bits
por vez.) Outras aplicações do mesmo padrão:

* **`sync_meadow`**: uma assinatura por bloco de 8×8 tiles (`CHUNK`); só blocos alterados são
  refeitos, no máximo 12 por quadro (`if rebuilt >= 12`), espalhando o trabalho após uma troca de cena.
* **`sync_plots`**: compara cada `FarmPlot` com a cópia do quadro anterior e recria só o canteiro
  que mudou. Os três sistemas esperam o "quadro de impacto" (`ImpactGate`, [capítulo 07](07-ANIMATION.md)).
* **Menus** (`ui/screens.rs::signature`): `DefaultHasher` sobre o que a tela mostra (D-05).
* **Luz** (`lighting.rs`): os materiais compartilhados só são tocados quando muda a chave
  quantizada `(kind as u8, (game.minutes / 2.0) as i32, rain as u8, active.transitions as usize)`,
  no máximo uma vez a cada 2 minutos de jogo (≈ 0,29 s reais). E escritas como
  `if *tf != want { *tf = want; }` evitam marcar o componente como alterado à toa: no Bevy, escrever
  por `Mut<T>` dispara a detecção de mudança mesmo com o mesmo valor.
* **Cenas inteiras**: `manage_scene` guarda cada `SceneBuild` num `HashMap<SceneKey, SceneBuild>`.
  `SceneKey` leva mapa, estação (0 nos interiores), andar e semente da mina e a variante da casa;
  ao criar uma chave nova, `retain` descarta outros andares da mina, estações antigas e variantes
  antigas do mesmo mapa.

Quanto isso vale, segundo PERFORMANCE.md ("Aquecimento × travadas de jogo"): construir a Vila leva
12,6–13,3 ms, a Montanha 6,1–7,0 ms, interiores 0,1–0,4 ms, a mina 0,5–0,8 ms; com cache, 0. No soak
de 10 minutos ("Resultado: 10 minutos no Vulkan"), 2 213 andares novos foram construídos com média
de 0,56 ms (máx. 13,07 ms) e o cache terminou com 11 cenas.

## 9. O que já foi medido, e o que não

Medido (PERFORMANCE.md): FPS e percentis por cena em 1080p, 1440p (duas execuções que diferem em
quase 2×, "Desktop — resultados por cena"), 4K e no navegador (teto de 120 FPS da tela,
"Navegador"); 59 pipelines preparadas pelo pré-aquecimento no desktop ("Pré-aquecimento de
shaders"); memória do processo e o crescimento em degraus do OPEN-04 (~1,4 MB/min no Vulkan sem
limite de FPS, "O que faz a memória do processo subir"); memória linear do WASM de 172,1 → 158,5 MB
("Estabilização: antes × depois").

Não medido: draw calls, tempo de GPU por passe, overdraw, memória por malha ou textura e o custo
de cada sistema da cadeia de `Update` (PERFORMANCE.md não traz nada sobre eles); a memória do
navegador ("Navegador") e o hardware modesto ("Não medido") aparecem lá explicitamente como não
medidos.

## Armadilhas e decisões

* **Assinatura incompleta = tela desatualizada.** Um campo que afeta o visual e não entra no
  `fnv` nunca dispara a reconstrução. Ao mudar `build_splat_bytes` ou `push_meadow_tile`, revise a
  assinatura correspondente.
* **Caches sem despejo.** `npc_mats`, `animal_mats` e o cache do jogador nunca removem entradas:
  são limitados pelo número de combinações (as contagens do soak mostram que estabilizam).
* **`scene.clone()`** em `manage_scene` clona os `Vec` de `SceneMesh` (com uma `String` de nome
  cada) — handles são baratos, nomes nem tanto. Custo não medido.
* **Batching × culling × translucidez** é uma troca: juntar mais reduz chamadas e impede descartar
  partes; separar por `OccluderGroup` permite o efeito fantasma.
* **Ordem da cadeia `Update`** e por que a simulação mora num `Resource`:
  [ADR 0003](../adr/0003-update-serial-encadeado.md), [ADR 0002](../adr/0002-ecs-hibrido-simulacao-em-resource.md).
  Telemetria honesta, Vulkan com OPEN-04, sondas de vazamento e pré-aquecimento: D-09, D-16, D-17 e
  D-20 em [DECISIONS](../hd2d-full-world/DECISIONS.md).

## Checklist: medir antes de otimizar

> **Aviso:** nenhuma destas medições foi executada para escrever este capítulo; elas não fazem
> parte desta tarefa. Rode-as quando for de fato otimizar algo.

1. **Escolha uma pergunta** ("a troca para a Vila trava?", "o capim custa CPU?") e a cena que a
   reproduz. Otimização sem pergunta vira palpite.
2. **Overlay ao vivo**: `cargo run --release -- --show-perf` em `crates/cozy_hd2d` (ou `?perf=1`
   no navegador; F3 alterna). Mostra FPS, P50/P95/P99/máx dos últimos 600 quadros e as travadas
   > 50 ms desde o início.
3. **Benchmark reproduzível**: `cargo run --release -- --benchmark target/bench.json --width 2560
   --height 1440 --bench-seconds 10` (desliga o vsync sozinho; 12 cenas; todo quadro entra na
   conta). No navegador, `?bench=1`; para comparar com e sem pré-aquecimento, `--no-warmup` ou
   `?warmup=0`.
4. **Separe aquecimento de regime**: leia `switch_window_*` e `scene_builds_ms` à parte dos
   percentis da cena, como PERFORMANCE.md faz.
5. **Vazamento**: `cargo run --release -- --benchmark target/soak.json --soak-seconds 600`; as
   sondas a cada 30 s contam entidades, malhas, imagens e materiais. Contagens constantes com
   memória subindo apontam para fora do jogo (driver/alocador), como no OPEN-04.
6. **Antes e depois no mesmo binário e na mesma máquina, mais de uma vez.** As execuções A e B de
   1440p diferiram quase 2× sem mudança de código.
7. **Memória do processo** se mede por fora; PERFORMANCE.md cita um `bench.ps1` que amostra a
   cada 0,5 s, mas esse script não está versionado no repositório.
8. **Registre** o resultado em PERFORMANCE.md com comando, máquina e seção — e o que ficou sem medir.

## Exercícios (opcionais)

Desfaça revertendo a linha trocada (`git checkout -- <arquivo>` descartaria também outras mudanças suas).

1. **Contas de bytes.** Sem rodar nada: quanto ocupa o splat da Vila (48×34 tiles, RGBA8)? E um
   quadro de aldeão (`CELL_W × CELL_H`)? (Respostas: 6 528 B; 19 968 B.)
2. **Assinatura incompleta.** Em `actors.rs::sync_splat`, comente o laço `for d in
   &game.decorations` e rode o HD-2D. Compre um Caminho de Pedra (35 de ouro; o jogo começa com
   650) e coloque-o na fazenda. Espere: o chão de pedra só aparece quando outra mudança (arar,
   regar) alterar a assinatura ou quando você sair e voltar ao mapa.
3. **Sem espalhar trabalho.** Em `actors.rs::sync_meadow`, troque `if rebuilt >= 12` por
   `if rebuilt >= 1`. Espere: ao entrar na fazenda, o capim aparece bloco a bloco ao longo de
   vários quadros. Com `--show-perf`, compare a travada da troca de cena antes e depois (anote,
   não suponha). Desfaça.
4. **Luz sem quantização.** Em `lighting.rs::update_lighting`, troque `(game.minutes / 2.0) as i32`
   por `(game.minutes * 100.0) as i32`. Os materiais passam a ser atualizados quase todo quadro.
   Meça com `--show-perf` parado na fazenda, antes e depois. Desfaça.

## Próxima leitura

* [13 · Sistema de save](13-SAVE-SYSTEM.md): o `String::with_capacity(16384)` e o formato `FAZ1`.
* [14 · WebAssembly](14-WEBASSEMBLY.md): a memória linear e a fronteira JS ↔ Rust.
* [16 · Padrões de arquitetura](16-ARCHITECTURAL-PATTERNS.md): assinaturas e caches como padrão.

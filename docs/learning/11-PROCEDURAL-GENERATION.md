# 11 · Geração procedural e determinismo

> Pré-requisitos: [04 · Simulação](04-SIMULATION.md), [09 · Matemática](09-MATHEMATICS.md);
> [10 · Shaders](10-SHADERS.md) para a seção de ruído na GPU. Tempo de leitura: ~40 min.

## O que você vai aprender

* **Gerador com estado** (`Game::rand_u32`) × **hash sem estado** (`traffic::mix`,
  `render::tile_hash`, `hash21`), e quando usar cada um.
* Como um andar da mina nasce de uma semente: rolagem por tile, blocos, rota garantida e biomas.
* Como mapas, sprites, ruído de terreno e água e sons saem de código, sem arquivos de arte ou áudio.
* Por que o determinismo sustenta saves, testes, a jornada e os caches de cena — e onde o projeto
  ainda não é determinístico.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [src/world/mod.rs](../../src/world/mod.rs) | `rng: 0xC0FFEE42`, `rand_u32`, `spawn_particles` |
| [src/traffic.rs](../../src/traffic.rs) | `mix`, `Traffic::next_decision` |
| [src/world/livestock.rs](../../src/world/livestock.rs) | `wander_choice` (como fatiar um hash) |
| [src/mine.rs](../../src/mine.rs) | `mix`, `mine_biome`, `generate_mine_floor`, `enter_mine_floor` |
| [src/world/maps.rs](../../src/world/maps.rs) | `build_maps` (traçado e obstáculos) |
| [src/render/mod.rs](../../src/render/mod.rs) | `tile_hash`, `draw_tile` (detalhes por tile no 2D) |
| [crates/cozy_hd2d/src/meshes.rs](../../crates/cozy_hd2d/src/meshes.rs) | `hash2` (hash de ponto flutuante) |
| [crates/cozy_hd2d/src/scene/mine.rs](../../crates/cozy_hd2d/src/scene/mine.rs) | `mine_palette`, `build` (paredes, tochas) |
| [crates/cozy_hd2d/assets/shaders/terrain.wesl](../../crates/cozy_hd2d/assets/shaders/terrain.wesl) | `hash21`, `value_noise`, domain warp, nuvens |
| [crates/cozy_hd2d/assets/shaders/water.wesl](../../crates/cozy_hd2d/assets/shaders/water.wesl) | `wave_noise`, brilhos, normal perturbada |
| [crates/cozy_hd2d/src/pixelart/](../../crates/cozy_hd2d/src/pixelart/mod.rs) | `canvas.rs` (`ellipsoid_tilt`, `shade_index`, `noise`), `creatures.rs` (`vnoise`) |
| [src/hd2d_sprites.rs](../../src/hd2d_sprites.rs) | `pack_rgba_bytes`, `render_item_icon_rgba` |
| [crates/cozy_hd2d/src/audio.rs](../../crates/cozy_hd2d/src/audio.rs), [web/app.js](../../web/app.js) | `sfx_tone`, melodias; `CozyAudio.tone` |

## 1. Gerador com estado × hash sem estado

```text
gerador:  estado₀ ─next→ estado₁ ─next→ estado₂ …    cada número depende de QUANTOS vieram antes
hash:     h = f(entrada₁, entrada₂, …)               cada número depende SÓ da entrada
```

Um gerador é cômodo para "sorteie o próximo": quantos peixes, qual clima. Um hash serve quando a
pergunta é "qual é o valor *deste* tile / *deste* animal / *desta* decisão": a resposta não muda
se a ordem das perguntas mudar, se você perguntar duas vezes ou se outro sistema sortear algo no
meio. O Fazendinha usa os dois, e a escolha certa é o tema deste capítulo.

## 2. O gerador do `Game`: xorshift32

```rust
#[inline]
pub fn rand_u32(&mut self) -> u32 {
    let mut x = self.rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    self.rng = x;
    x
}
```

É o xorshift de 32 bits de Marsaglia com o trio (13, 17, 5): três XORs de `x` com cópias
deslocadas dele mesmo. De qualquer estado não nulo, a sequência percorre os 2³² − 1 valores não
nulos antes de repetir; o estado 0 é absorvente, por isso a semente é uma constante não nula:
`rng: 0xC0FFEE42` em `Game::new`.

Uso típico: `rand_u32() % n` (o viés de `% 100` é de 1 em ~43 milhões, irrelevante). Quem sorteia:
`build_maps`, `advance_day` (clima, mato novo), `farming.rs`, `fishing.rs`, `mine.rs` (semente do
andar), `shop_buy_animal`, `spawn_particles` e as partículas de clima em `Game::tick` — este último
com consequência. Ao ar livre, a cada 4 ticks, `Game::tick` sorteia a posição de uma partícula:

```rust
if !self.map.is_indoor() && self.tick_count.is_multiple_of(4) {
    let cam_x = self.camera_pos().0 as f32;
    let cam_y = self.camera_pos().1 as f32;
    let rx = cam_x + (self.rand_u32() % (SCREEN_W as u32)) as f32;
    let ry = cam_y + (self.rand_u32() % (SCREEN_H as u32)) as f32;
```

O número de ticks depende da taxa de quadros; logo, o clima do dia seguinte (sorteado do mesmo
fluxo em `advance_day`) depende de quantos quadros foram desenhados ao ar livre. A simulação é
determinística *para a mesma sequência de `dt` e entradas*, mas não entre máquinas com FPS
diferentes — o motivo de os animais terem outra fonte.

## 3. Hashes inteiros: decisões que não dependem do quadro

Os animais vagueiam com um contador próprio e um hash (`src/traffic.rs`):

```rust
pub fn next_decision(&mut self, i: usize) -> u32 {
    let n = self.animal_decisions[i];
    self.animal_decisions[i] = n.wrapping_add(1);
    mix(i as u32 ^ 0x9E37_79B9, n)
}

pub fn mix(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x85EB_CA6B) ^ b.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}
```

* Entrada: o índice do animal (misturado com `0x9E3779B9`, ⌊2³²/φ⌋, a "constante áurea") e quantas
  decisões ele já tomou. Nada de `tick_count`, nada do `rng` global.
* `wrapping_mul` por constantes ímpares grandes espalha os bits para cima; `h ^= h >> k` os traz
  de volta. As duas primeiras constantes são do `fmix32` do MurmurHash3; o resto é o `mix` de
  `src/mine.rs` (finalizador "lowbias32"). Um bit a mais na entrada muda ~metade da saída (avalanche).

Um único `u32` bem misturado rende várias decisões independentes, cada uma de um pedaço dos bits
(`wander_choice` em `livestock.rs`):

```rust
let timer = 1.2 + ((h % 20) as f32) * 0.12;
if (h & 3) == 0 {
    return (0.0, 0.0, timer);
}
let speed = if a.kind == AnimalKind::Chicken { 22.0 } else { 14.0 };
let center = (a.x + 8.0, a.y + 8.0);
let first = (h >> 8) % 8;
```

`h & 3 == 0` (1 em 4) decide ficar parado; `h % 20` dá a duração (1,2 a 3,48 s); `(h >> 8) % 8`
escolhe a primeira das 8 direções. O teste `shared_space_is_deterministic_and_ignores_the_frame_counter`
(`src/world/traffic_tests.rs`) roda o mesmo roteiro com `tick_count` 0 e 987 654 e compara as
posições finais **bit a bit** (`a.x.to_bits()`).

O renderizador 2D usa a mesma ideia para "sujar" cada tile sem guardar nada:

```rust
fn tile_hash(tx: i32, ty: i32) -> u32 {
    let mut h = (tx as u32).wrapping_mul(374761393).wrapping_add((ty as u32).wrapping_mul(668265263));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}
```

(374761393 e 668265263 são primos do xxHash32.) Em `draw_tile`, `h % 5 == 0` põe uma moita,
`h % 17 == 0` uma flor, `((h & 11) + 2)` a posição de um tufo. Repare que `& 11` (0b1011) não é
`% 12`: só produz 0–3 e 8–11. O mesmo tile desenha o mesmo tufo em todo quadro, sem tabela. O
`noise(x, y, seed)` de `pixelart/canvas.rs` é uma receita parecida (XOR em vez de soma) com um
terceiro primo, 2246822519, para a semente.

**Hashes de ponto flutuante.** O HD-2D usa a receita clássica de shader
`fract(sen(x)·43758,5…)` em `meshes::hash2` (posição de tufos, altura de paredes, tochas) e
`ambience::hash` (folhas e flocos). É barata, mas depende do `sin` da plataforma; como só decide
visual, pequenas diferenças entre nativo e WASM não afetam regras (não verificado se existem).

## 4. Ruído na GPU: value noise e domain warp

Hash dá um valor por célula; **value noise** interpola os valores dos 4 cantos com smoothstep e
vira um campo contínuo. O terreno e a água definem o mesmo par de funções
(`terrain.wesl`; `hash21` é a receita "Hash without Sine" de Dave Hoskins):

```wgsl
fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
```

`p` é a posição no mundo (`in.world_position.xz`, em tiles) vezes uma frequência: `wp * 0.45` dá
manchas largas de grama, `wp * 3.8` detalhes finos. Usos no fragment do terreno:

* **Domain warp**: o splat (1 texel por tile) é amostrado em `wp + warp`, com `warp` de dois
  `value_noise` deslocados (±0,12 tile); as bordas estrada/grama deixam de ser retas e ondulam:

  ```wgsl
  let warp = (vec2<f32>(value_noise(wp * 2.3), value_noise(wp * 2.3 + vec2<f32>(17.1, 9.4))) - 0.5) * 0.24;
  let warped_uv = clamp((wp + warp) / terrain_params.map_size, vec2<f32>(0.001), vec2<f32>(0.999));
  ```

* **Nuvens**: `value_noise(wp * 0.085 + tempo · (0.018, 0.011))` — o ruído desliza no tempo e
  `smoothstep(0.32, 0.74, …)` vira sombra de nuvem que atravessa o vale.
* **Sulcos** da terra arada: `sin(local.y * 18.849556)`, isto é, `sen(6π·y)`: 3 sulcos por tile.
* `hash21(floor(wp * 16.0))`: um valor por "pixel de textura" (16 por tile), o grão.

Na água (`water.wesl`), `wave_noise` é o mesmo value noise: duas camadas em direções diferentes
perturbam a normal, e o brilho usa `floor(t * 3.5)`, que troca o padrão 3,5 vezes por segundo.

## 5. Um andar da mina a partir de uma semente

Ao descer, `enter_mine_floor` faz `self.mine_seed = self.rand_u32();` e chama
`generate_mine_floor`, que é uma **função pura de `(mine_seed, mine_floor)`**: não chama
`rand_u32`. Por tile (36×26), a ordem das decisões é:

```rust
let h = mix(self.mine_seed ^ (self.mine_floor as u32).wrapping_mul(0x9e3779b9)
    ^ (x as u32).wrapping_mul(0x85ebca6b) ^ (y as u32).wrapping_mul(0xc2b2ae35));
let roll = h % 100;
let cluster_x = (x + self.mine_floor as usize % 5) % 10;
let cluster_y = (y + self.mine_floor as usize % 3) % 8;
let wall_cluster = cluster_x < 3 && cluster_y < 2
    && !mix(self.mine_seed ^ ((x / 10) as u32) ^ ((y / 8) as u32).wrapping_mul(7919)).is_multiple_of(4);
self.mine_tiles[idx] = if near_entry || near_stairs || route || (self.mine_floor.is_multiple_of(10) && near_chest) {
    tiles::CAVE_FLOOR
} else if wall_cluster {
    tiles::CAVE_WALL
} else if roll < 13 {
    tiles::ROCK
} else if roll < 20 {
    tiles::ORE_VEIN
} else if roll < 23 && self.mine_floor >= 12 {
    tiles::GEM_VEIN
} else if roll < 25 && self.mine_floor >= 45 {
    tiles::CRYSTAL_VEIN
} else if roll == 99 {
    tiles::MUSHROOM
```

1. **Borda**: a moldura do mapa é sempre `CAVE_WALL`.
2. **Áreas e rota garantidas** viram chão antes de qualquer sorteio: o canto da entrada
   (`x ≤ 6, y ≤ 6`), o canto da escada (`x ≥ 30, y ≥ 20`), o entorno 5×5 do baú nos andares
   múltiplos de 10 e uma rota em L:

   ```text
   (3,3) elevador ─ y=4, x 3..18 ─┐
                                  │ x=18, y 4..17   (baú em (18,13) nos andares 10, 20, …)
                                  └─ y=17, x 18..32 ─┐
                                                     │ x=32, y 17..22
                                                     └ (32,22) escada        (fora de escala)
   ```

   O truque central: *primeiro garanta o que precisa existir*, depois sorteie o resto. Nenhuma
   semente produz um andar sem saída.
3. **Blocos de parede**: um bloco de 3×2 tiles a cada 10×8, deslocado por andar (`floor % 5`,
   `floor % 3`); um segundo hash por célula (`x / 10`, `y / 8`, sem o deslocamento) mantém 3 de
   cada 4, então um bloco que cruza a fronteira `x / 10` é sorteado em duas metades.
4. **Rolagem** `roll = h % 100`:

| `roll` | Tile | Condição | Chance |
|---|---|---|---|
| 0–12 | `ROCK` | — | 13 % |
| 13–19 | `ORE_VEIN` | — | 7 % |
| 20–22 | `GEM_VEIN` | andar ≥ 12 (senão chão) | 3 % |
| 23–24 | `CRYSTAL_VEIN` | andar ≥ 45 (senão chão) | 2 % |
| 99 | `MUSHROOM` | — | 1 % |
| resto | `CAVE_FLOOR` | — | — |

5. **Especiais**: elevador em `MINE_ENTRY`, escada em `MINE_STAIRS` (selada até quebrar
   `mine_stairs_needed()` rochas: 7, ou 4 com o nó Eco da Montanha) e o baú se o bit do andar em
   `mine_chests` ainda estiver apagado.

**Biomas** são faixas de 25 andares: `mine_biome` dá o nome (Galerias de Musgo, Veios de Âmbar,
Abismo Azul, Coração da Montanha), `mine_palette` (HD-2D) as cores e a luz; as regras mudam por
limiar (gemas do 12, cristais do 45, ferro do 26 em `mine_hit`). O construtor 3D
(`scene/mine.rs::build`) também é determinístico: `floor_seed = mine_floor · 3,7 + (mine_seed % 997)`
alimenta `hash2` (altura das paredes, veios brilhantes, até 9 tochas).

## 6. Mapas construídos por código

Fazenda, Vila, Montanha e interiores não vêm de um editor: `build_maps` (`src/world/maps.rs`)
pinta o grid de `u8` com laços (bordas de árvore com abertura para a estrada, paredes das casas, a
lagoa, a cerca do pasto com o portão em `x` 27..=29). Depois espalha obstáculos com o gerador, só
sobre grama e fora da varanda (início da cadeia, comentários de fim de linha omitidos):

```rust
let r = self.rand_u32() % 100;
if r < 7 {
    self.farm_plots[idx].obstacle = obstacle::WEED;
} else if r < 12 {
    self.farm_plots[idx].obstacle = obstacle::STONE;
```

A cadeia segue com limiares acumulados 16, 19, 22 e 29: 7 % mato, 5 % pedra, 4 % galho, 3 % rocha
com minério, 3 % flor, 7 % capim; 71 % dos tiles elegíveis ficam livres. Como `Game::new` sempre parte de `0xC0FFEE42` e `build_maps`
é a primeira coisa a sortear, **toda fazenda nova é idêntica** — no 2D e no HD-2D (o menu do HD-2D
começa um jogo com `Game::new()`).

## 7. Pixel art gerada por código

Há duas gerações de desenho procedural no repositório:

1. **O renderizador 2D** (`src/render/`): `draw_humanoid`, `draw_animal` etc. pintam pixels num
   `Canvas` de `u32`. `src/hd2d_sprites.rs` reaproveita essas funções para gerar RGBA transparente
   (`pack_rgba_bytes` descarta a sombra, alfa < 120); hoje o HD-2D só usa daí
   `render_item_icon_rgba` (ícones 16×16 de item).
2. **`crates/cozy_hd2d/src/pixelart/`** (D-21 em [DECISIONS](../hd2d-full-world/DECISIONS.md)):
   personagens, animais, ferramentas e plantas como **volumes iluminados** — cada primitiva calcula
   a normal de uma superfície imaginária por pixel e escolhe um tom de uma rampa de cor.

O elipsoide é o "cavalo de batalha" (`Layer::ellipsoid_tilt`, `canvas.rs`):

```rust
let d = Vec2::new((x as f32 + 0.5 - c.x) / r.x.max(0.3), (y as f32 + 0.5 - c.y) / r.y.max(0.3));
let r2 = d.length_squared();
if r2 <= 1.0 {
    let n = Vec3::new(d.x, d.y, (1.0 - r2).sqrt()) + bias;
    self.set(x, y, ramp.lit(n));
}
```

`d` é a posição do centro do pixel normalizada pelos raios; dentro da elipse (`|d|² ≤ 1`), a normal
de um hemisfério é `(d.x, d.y, √(1 − |d|²))` — o `z` aponta para o observador. `ramp.lit(n)` chama
`shade_index`, que calcula o termo de Lambert
`let i = n.normalize_or_zero().dot(light_dir());` e o **quantiza** em 5 faixas (limiares 0,80,
0,42, −0,06 e −0,48). A quantização é o que faz parecer pixel art (poucos tons, fronteiras nítidas).
As rampas (`Ramp::from_px`) puxam as sombras para o azul (matiz 235°) e as luzes para o amarelo
(52°), e o contorno para o violeta; `humanoid::render` ordena as partes por profundidade (algoritmo
do pintor), pinta cada uma numa `Layer` própria com contorno seletivo e compõe de trás para a
frente. As manchas da vaca são value noise de CPU (`creatures.rs::vnoise`, mesma fórmula do shader,
sobre `noise`) com limiar `> 0.62` e semente `11 + variant · 7`, onde `variant = a.index % 3`:
três pelagens, sempre as mesmas para o mesmo animal.

## 8. Som sintetizado

Nenhum arquivo de áudio é carregado ([ADR 0008](../adr/0008-arte-e-audio-gerados-por-codigo.md),
D-10). No 2D, `CozyAudio.tone` em `web/app.js` monta um oscilador do Web Audio com envelope:

```js
const now = this.ctx.currentTime;
const osc = this.ctx.createOscillator();
const gain = this.ctx.createGain();
osc.type = type;
osc.frequency.setValueAtTime(freq, now);
if (slideTo) {
  osc.frequency.exponentialRampToValueAtTime(slideTo, now + dur);
}
gain.gain.setValueAtTime(0.001, now);
gain.gain.linearRampToValueAtTime(vol, now + 0.015);
gain.gain.exponentialRampToValueAtTime(0.0008, now + dur);
```

Ataque linear de 15 ms e decaimento exponencial até `dur`; `slideTo` faz a frequência deslizar.
O HD-2D usa `Pitch` do Bevy (tom senoidal com duração) com a tabela `sfx_tone` e melodias por área
(`DAY`, `NIGHT`, `INDOOR`, `MINE`); cada par `(frequência, ms)` vira um asset `Pitch` criado uma
vez e guardado em `AudioState::pitches`. As frequências são da escala temperada:

```text
f(n) = 440 · 2^((n − 69)/12)      n = número MIDI;  n = 72 → 523,25 Hz (Dó5), n = 76 → 659,25 Hz (Mi5)
```

## 9. Por que determinismo importa aqui

* **Saves.** A linha `MINE` traz `mine_floor`, `mine_seed` e o estado de cada tile do andar atual
  (3 caracteres hex: tile + dano). O carregamento chama `generate_mine_floor()` e depois
  sobrescreve os tiles válidos; `every_map_round_trips_including_the_mine` (`src/save.rs`) exige
  `back.mine_tiles == g.mine_tiles`. O `rng` **não** é salvo: `from_save` parte de `Game::new()`,
  então o gerador recomeça do estado inicial ([ADR 0006](../adr/0006-formato-de-save-faz1.md)).
* **Testes.** Tudo o que nasce de `Game::new()` é igual em toda execução: o teste de convivência
  compara posições bit a bit; `every_map_builds_in_every_season` constrói a mesma geometria.
* **Jornada.** `--journey` roda em tempo real, com `dt` variável, e *não* depende de repetição bit
  a bit: replaneja caminhos (BFS sobre `Game::is_solid`). O determinismo lhe dá o ponto de
  partida: a mesma fazenda e os mesmos obstáculos em toda execução.
* **Caches.** `SceneKey` inclui `mine_floor` e `mine_seed`: mesma chave, mesma geometria. O capim
  do HD-2D é refeito por bloco de 8×8 tiles (`sync_meadow`); como cada tufo vem de
  `hash2(tx·13,7 + k·7,1, ty·9,3)`, reconstruir um bloco recoloca a grama onde estava
  ([capítulo 12](12-MEMORY-AND-PERFORMANCE.md)).

## Armadilhas e decisões

* **Fonte compartilhada.** Qualquer `rand_u32()` novo (até num efeito visual) desloca todos os
  sorteios seguintes: clima, peixes, minério. Para algo que não deve interferir, prefira um hash
  de entradas estáveis, como `traffic::next_decision`.
* **Ordem importa no gerador.** Mudar a ordem dos laços ou das condições de `build_maps` muda toda
  fazenda nova (e a fazenda de qualquer teste que dependa de onde estão as pedras).
* **Mudar `generate_mine_floor`** não corrompe o andar atual de um save (os tiles são salvos), mas
  muda os próximos andares. A tabela de chances e os limiares de bioma são regras de jogo: ajuste
  junto com `scene/mine.rs` (testes `biome_palettes_follow_the_core_biome_ranges` e
  `every_prop_kind_is_drawn_in_every_biome`).
* **Semente zero** trava o xorshift em 0. Não use `0` como semente.
* **Hashes de `f32`** são para visual; regra de jogo usa hash inteiro com `wrapping_*`. Ver também
  [ADR 0008](../adr/0008-arte-e-audio-gerados-por-codigo.md) e [ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md).

## Exercícios (opcionais)

Desfaça revertendo a linha trocada (`git checkout -- <arquivo>` descartaria também outras mudanças suas).

1. **Outra fazenda.** Em `src/world/mod.rs::Game::new`, troque `rng: 0xC0FFEE42` por
   `rng: 0x1234_5678` e abra o jogo 2D (`npm run build` e `npm start` na raiz) ou o HD-2D num
   jogo novo. Espere: pedras, galhos e capim em outros lugares; casas, estradas e lagoa iguais.
2. **Contar rochas.** Num teste novo em `src/mine.rs`, crie `Game::new()`, chame
   `generate_mine_floor()` e conte `tiles::ROCK` em `mine_tiles`; espere algo perto de 13 % dos
   tiles sorteáveis. Troque `roll < 13` por `roll < 30` e rode de novo: a contagem sobe e os
   minérios (`13..20` virou `30..20`) somem. Desfaça o `if` e mantenha ou apague o teste.
3. **Sem domain warp.** Em `terrain.wesl`, troque `* 0.24` por `* 0.0` na linha do `warp`.
   Espere: as bordas de estrada e margem viram a interpolação bilinear do splat, retas e
   alinhadas ao grid.
4. **Decisão presa.** Em `src/traffic.rs::Traffic::next_decision`, troque `mix(i as u32 ^
   0x9E37_79B9, n)` por `mix(i as u32 ^ 0x9E37_79B9, 0)` e rode `cargo test traffic`. Espere:
   `decisions_do_not_depend_on_anything_but_the_animal_and_its_counter` falha em
   `assert_ne!(seq_a[0], seq_a[1])` — o animal repetiria sempre a mesma escolha.
5. **À mão.** Qual nota MIDI dá 783,99 Hz (`DAY` em `audio.rs`)? (Resposta: 79, Sol5.)

## Próxima leitura

* [12 · Memória e desempenho](12-MEMORY-AND-PERFORMANCE.md): o custo de gerar, guardar e enviar isso à GPU.
* [13 · Sistema de save](13-SAVE-SYSTEM.md): o formato `FAZ1` linha a linha.
* [10 · Shaders](10-SHADERS.md): o resto dos shaders de terreno e água.

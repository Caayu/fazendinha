# 09 · A matemática do jogo

> Pré-requisitos: [00 · Comece aqui](00-START-HERE.md), [04 · Simulação](04-SIMULATION.md);
> [08 · Pipeline de renderização](08-RENDERING-PIPELINE.md) ajuda nas seções de câmera.
> Tempo de leitura: ~35 min.

## O que você vai aprender

* Os três espaços do Fazendinha (pixels da simulação, tiles, unidades de mundo) e por que o
  projeto converte com `floor` + `>> 4`, e não com `/ 16`.
* Normalização, perpendiculares, produto escalar e rotação 2D, a partir do passo de lado dos animais.
* Testes de acerto (caixa, círculo, quadrado) e o cursor do HD-2D como raio contra o plano `Y = 0`.
* `lerp`, `smoothstep`, suavização exponencial e a curva do dia; seno e cosseno em animações e no vento.
* Máscaras de bits (auto-tiling, entrada, habilidades) e a curva quadrática de XP.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [crates/cozy_hd2d/src/coords.rs](../../crates/cozy_hd2d/src/coords.rs) | `sim_to_world`, `world_to_sim`, `world_to_tile` |
| [src/wasm_api.rs](../../src/wasm_api.rs) | `set_hover_pixel`, `click_canvas` (tela 2D → mundo) |
| [src/world/tick.rs](../../src/world/tick.rs) | movimento do jogador (`len`, `speed`) |
| [src/traffic.rs](../../src/traffic.rs) | `sidesteps` (vetores), `Zone::contains` |
| [src/world/livestock.rs](../../src/world/livestock.rs) | `wander_choice`, `zone_exit_direction` (rotação) |
| [src/commands.rs](../../src/commands.rs) | `npc_at_click`, `animal_at_click`, `click_target` |
| [crates/cozy_hd2d/src/sim.rs](../../crates/cozy_hd2d/src/sim.rs) | `update_hover` (raio → plano) |
| [crates/cozy_hd2d/src/actors.rs](../../crates/cozy_hd2d/src/actors.rs) | `camera_transform`, `clamp_focus`, `update_camera` |
| [crates/cozy_hd2d/src/lighting.rs](../../crates/cozy_hd2d/src/lighting.rs) | `KEYFRAMES`, `sample_keyframe`, `grade` |
| [crates/cozy_hd2d/src/pixelart/anim.rs](../../crates/cozy_hd2d/src/pixelart/anim.rs) | `lerp`, `seg`, `smooth`, `Clip::Walk` em `sample` |
| [crates/cozy_hd2d/src/meshes.rs](../../crates/cozy_hd2d/src/meshes.rs) | `build_folded_sprite_quad` (cos 34°, sen 40°) |
| [crates/cozy_hd2d/assets/shaders/wind_foliage.wesl](../../crates/cozy_hd2d/assets/shaders/wind_foliage.wesl) | `h_factor`, `bend`, `gust` |
| [src/world/terrain.rs](../../src/world/terrain.rs) | `tile_neighbors`, `soil_neighbors` |
| [src/progression.rs](../../src/progression.rs) | `xp_for_level`, `level_for_xp`, `has_node` |

## 1. Três espaços e uma regra de arredondamento

| Espaço | Unidade | Eixos | Quem usa |
|---|---|---|---|
| Pixels da simulação | 1 px; 16 por tile | `x` leste, `y` **sul** | `Game::px/py`, animais, aldeões, cliques |
| Tiles | 1 célula do grid | `tx` leste, `ty` sul | grids de `u8`, colisão, alcance |
| Mundo HD-2D | 1 unidade por tile | `X` leste, `Y` para cima, `Z` sul | Bevy: malhas, câmera, luz |

```text
pixel (x, y)  ──÷16──►  mundo (X = x/16, Y = 0, Z = y/16)
pixel (x, y)  ──floor, >>4──►  tile (tx, ty)          tile (tx, ty) cobre [tx, tx+1] × [ty, ty+1] em XZ
```

O HD-2D nunca divide por 16 "na mão": `coords.rs` define `T = TILE as f32` (16,0),
`sim_to_world` faz `Vec3::new(px / T, 0.0, py / T)`, `world_to_sim` faz `(p.x * T, p.z * T)` e:

```rust
pub fn world_to_tile(p: Vec3) -> (i32, i32) {
    ((p.x * T).floor() as i32 >> 4, (p.z * T).floor() as i32 >> 4)
}
```

**Por que `floor` + `>> 4` e não `/ 16`?** Em Rust, `/` entre inteiros trunca em direção a zero;
o deslocamento aritmético `>>` de um `i32` arredonda para baixo (−∞). Para valores ≥ 0 dá no mesmo;
para negativos, não. E há coordenadas negativas: nos interiores (16×12 tiles = 256×192 px, menores
que a tela 2D de 480×270), `Game::camera_pos` centraliza o mapa com `cx = -(480 - 256) / 2 = -112`.
O 2D converte o pixel da tela assim (`src/wasm_api.rs`):

```rust
let (cx, cy) = g.camera_pos();
g.hover_tx = (sx + cx) >> 4;
g.hover_ty = (sy + cy) >> 4;
```

Com o mouse em `sx = 100`: `100 − 112 = −12`. `−12 >> 4 = −1` (fora do mapa, correto);
`−12 / 16 = 0` poria a retícula dentro do mapa. `f32 as i32` também trunca (`-0.5 as i32 == 0`):
por isso `Game::click_world` faz `(wx.floor() as i32) >> 4` — `floor` primeiro.

## 2. Vetores: comprimento, direção e perpendiculares

**Normalizar** é dividir um vetor pelo comprimento `|v| = √(x² + y²)`. O movimento do jogador
(`Game::tick`):

```rust
if dx != 0.0 || dy != 0.0 {
    let len = (dx * dx + dy * dy).sqrt();
    let speed = if self.buff_active(BUFF_SPEED) { 110.4 } else { 96.0 };
    let vx = (dx / len) * speed * dt;
    let vy = (dy / len) * speed * dt;
```

Com W+D, `(dx, dy) = (1, −1)` e `len = √2`; sem a divisão a diagonal andaria `96·√2 ≈ 135,8` px/s
em vez de 96 px/s (6 tiles/s). `dt` (segundos reais) transforma "px por segundo" em "px neste quadro".

O passo de lado (`src/traffic.rs::sidesteps`) junta quase tudo de vetores 2D:

```rust
pub fn sidesteps(push: (f32, f32), rel: (f32, f32)) -> [(f32, f32); 2] {
    let len = (push.0 * push.0 + push.1 * push.1).sqrt().max(1e-6);
    let (px, py) = (push.0 / len, push.1 / len);
    let left = (-py, px);
    let right = (py, -px);
    let side = rel.0 * left.0 + rel.1 * left.1;
    let blend = |d: (f32, f32)| {
        let v = (d.0 * 0.88 + px * 0.35, d.1 * 0.88 + py * 0.35);
        let l = (v.0 * v.0 + v.1 * v.1).sqrt();
        (v.0 / l, v.1 / l)
    };
    if side >= 0.0 {
        [blend(left), blend(right)]
    } else {
        [blend(right), blend(left)]
    }
}
```

* `.max(1e-6)` evita dividir por zero com empurrão nulo.
* `(-py, px)` e `(py, -px)` são as **perpendiculares** de `(px, py)` (rotação de ±90°); com `y`
  para o sul, `left`/`right` ficam invertidos na tela, mas quem escolhe é o sinal de `side`.
* `side` é o **produto escalar** `rel · left`: o sinal diz de que lado da linha o personagem está,
  e ele desvia para esse lado (o teste `sidestep_prefers_the_side_the_character_is_already_on` fixa isso).
* `blend` mistura 0,88 de lateral com 0,35 de avanço e renormaliza: a direção fica
  `atan(0,35 / 0,88) ≈ 21,7°` à frente do "de lado", e o animal sai do caminho em vez de parar.

**Rotação 2D.** `zone_exit_direction` (`livestock.rs`) gira a direção de saída com a matriz
`[cos −sen; sen cos]` e testa 0°, ±45° e ±90°; `wander_choice` usa `ang = k · π/4` e
`(cos ang, sen ang)` para as 8 direções da rosa dos ventos, já unitárias. Em 3D,
`MeshBuilder::push_quad` calcula a normal pelo **produto vetorial** de duas arestas:
`(p1 - p0).cross(p2 - p0).normalize_or_zero()`.

## 3. Distâncias e testes de acerto

O clique só vale para quem está sob o cursor **e** perto do jogador (`src/commands.rs`, só código):

```rust
pub fn npc_at_click(&self, wx: f32, wy: f32) -> Option<usize> {
    (0..NPC_COUNT).find(|&i| {
        let n = &self.npcs[i];
        if n.map != self.map {
            return false;
        }
        let dx_click = (n.x - wx).abs();
        let dy_click = ((n.y - NPC_CLICK_LIFT) - wy).abs();
        let dist_player = ((n.x - self.px).powi(2) + (n.y - self.py).powi(2)).sqrt();
        dx_click <= NPC_CLICK_HALF_W && dy_click <= NPC_CLICK_HALF_H && dist_player <= NPC_CLICK_REACH
    })
}
```

Aldeão é uma **caixa alinhada aos eixos (AABB)** de 28×36 px (`|dx| ≤ 14`, `|dy| ≤ 18`) centrada
6 px acima dos pés; animal é um **círculo** de raio 14 em volta de `(x + 8, y + 8)` (a posição
guardada é o canto do sprite). O alcance euclidiano é 48 px (aldeões), 44 px (animais) e 26 px
(`ANIMAL_CARE_REACH`, ordenhar). Os limites são inclusivos: o teste
`click_hit_tests_cover_exactly_the_documented_areas` acerta na borda e erra meio pixel além.

```text
euclidiana     √(dx² + dy²) ≤ r      círculo          animal_at_click, alcance dos cliques
ao quadrado    dx² + dy² < r²        círculo, sem √   find_nearby_animal, pardais (d2 < 36.0 * 36.0)
Chebyshev      max(|dx|, |dy|) ≤ r   quadrado         click_target (r = 2 tiles, 4 com a vara), espantalho (r = 3)
```

Alcance Chebyshev 2 dá um quadrado de 5×5 tiles em volta do jogador. A distância ao quadrado serve
quando só importa *comparar*: `√` é monotônica, então `d < r ⇔ d² < r²`, sem a raiz.

## 4. Do cursor ao tile: raio contra o plano `Y = 0`

No HD-2D, `update_hover` (`crates/cozy_hd2d/src/sim.rs`) transforma o pixel do cursor num raio e o
intersecta com o chão:

```rust
if let Ok(ray) = camera.viewport_to_world(cam_tf, pos) {
    if let Some(d) = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y)) {
        let hit = ray.get_point(d);
        hover.cursor_sim = Some(world_to_sim(hit));
    }
}
```

```text
raio   P(t) = O + t·D        O = origem do raio, D = direção (unitária)
plano  y = 0                 normal N = (0, 1, 0)
       O.y + t·D.y = 0   ⇒   t = −O.y / D.y      (sem acerto se D.y ≈ 0 ou t < 0)
acerto P = O + t·D  →  world_to_sim(P) em pixels  →  world_to_tile em tiles
```

A derivação está no [ADR 0005](../adr/0005-picking-raio-plano-y0.md). Aqui, a geometria da câmera
(`actors.rs`):

```rust
pub fn camera_transform(focus: Vec3) -> Transform {
    let pitch = PITCH_DEG.to_radians();
    let target = focus + Vec3::Y * 0.45;
    Transform::from_translation(target + Vec3::new(0.0, CAMERA_DIST * pitch.sin(), CAMERA_DIST * pitch.cos())).looking_at(target, Vec3::Y)
}
```

Com `PITCH_DEG = 40` e `CAMERA_DIST = 40`, a câmera fica `40·sen 40° ≈ 25,7` acima e
`40·cos 40° ≈ 30,6` ao sul do alvo: `D ≈ (0, −0,643, −0,766)`. A projeção é **ortográfica**
(altura visível `viewport_height = 13.5` tiles): todos os raios têm a mesma `D`. O raio do centro da tela passa pelo alvo, 0,45 acima do chão; para descer 0,45 anda
`0,45 / sen 40° ≈ 0,70` ao longo de `D`, ou seja `0,70 · cos 40° ≈ 0,54` tile para o norte. O
centro da tela aponta ~0,54 tile (≈ 8,6 px) ao norte dos pés do jogador. `clamp_focus` usa a conta
inversa: chão de profundidade `L` ocupa `L · sen 40°` na tela, então 13,5 tiles de tela cobrem
`13,5 / sen 40° ≈ 21` tiles de chão (`half_d = viewport_h * 0.5 / PITCH_DEG.to_radians().sin()`).

## 5. Interpolação: `lerp`, `smoothstep` e suavização exponencial

```text
lerp(a, b, t)   = a + (b − a)·t          t = 0 → a, t = 1 → b
seg(u, a, b)    = clamp((u − a)/(b − a), 0, 1)   "lerp inverso": em que fração de [a, b] está u
smooth(t)       = t²·(3 − 2t)            smoothstep: derivada 6t(1 − t) = 0 nas pontas
```

`crates/cozy_hd2d/src/pixelart/anim.rs` tem `lerp`, `lerp3`, `seg`, `ease_in` (`t²`, acelera),
`ease_out` (`1 − (1 − t)²`, freia) e o smoothstep, que faz os dois:

```rust
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}
```

`seg(u, 0.32, 0.64)` vai de 0 a 1 enquanto `u` percorre 32–64 % do clipe. A barra de XP do HD-2D
(`ui/screens.rs`) é um lerp inverso: `(xp − start) / (next − start) · 100`. O 2D faz lerp de cor em
**ponto fixo**: `render::blend` usa alfa em 0..256 e `(dst · (256 − α) + src · α) >> 8` (÷256).

**Suavização exponencial.** A câmera segue o jogador com (`update_camera`):

```rust
let a = 1.0 - (-10.0 * dt).exp();
rig.focus = rig.focus.lerp(desired, a);
```

Um `lerp(…, 0.15)` fixo por quadro andaria mais rápido a 240 FPS que a 60. Com `a = 1 − e^(−10·dt)`,
a fração que *falta* depois de dois quadros é `e^(−10·dt₁)·e^(−10·dt₂) = e^(−10·(dt₁+dt₂))`: só
depende do tempo total. A 60 FPS, `a ≈ 0,154`; em 0,3 s resta `e^(−3) ≈ 5 %` da distância. A
direção do sol usa um "nlerp": `a.sun_dir.lerp(b.sun_dir, s).normalize_or_zero()`.

## 6. A curva do dia (`lighting.rs`)

O dia de jogo vai de 360 (06:00) a 1560 min (02:00), a 7 min de jogo por segundo real. A luz vem de
8 quadros-chave (`KEYFRAMES`) interpolados; a luz do sol de cada um:

```text
min        0      300    375    540     750     960     1065   1200
hora       00:00  05:00  06:15  09:00   12:30   16:00   17:45  20:00
sol (lux)  1550   2200   7400   11200   13200   10600   7200   1750
```

```rust
fn sample_keyframe(minutes: f32) -> TimeKeyframe {
    let m = minutes.rem_euclid(1440.0);
    let len = KEYFRAMES.len();
    for i in 0..len {
        let a = KEYFRAMES[i];
        let b = KEYFRAMES[(i + 1) % len];
        let b_min = if i + 1 == len { 1440.0 } else { b.minutes };
        if m >= a.minutes && m <= b_min {
            let span = (b_min - a.minutes).max(1.0);
            let t = ((m - a.minutes) / span).clamp(0.0, 1.0);
            let s = t * t * (3.0 - 2.0 * t);
```

`rem_euclid(1440.0)` dobra a madrugada (01:00 do jogo = 1500 min → 60) e `(i + 1) % len` liga
20:00 ao quadro de 00:00. `t` é o lerp inverso no intervalo e `s` o smoothstep de `t`; cada grandeza
faz `a + (b − a)·s`, e como a derivada de `s` é zero nas pontas a luz não "quebra" nos quadros. Às 08:00 (480 min), entre 375 e 540: `t = 105/165 ≈ 0,636`, `s ≈ 0,699`, sol
`7400 + 3800·0,699 ≈ 10 058 lux` (o lerp linear daria ≈ 9 818). A graduação de cor (`grade`) usa
uma **função tenda** para a hora dourada: `max(0, 1 − |m − c| / w)` vale 1 no centro `c` e cai até
0 a `w` minutos, com picos às 06:30 (`c = 390`, `w = 70`) e às 18:00 (`c = 1080`, `w = 80`).

## 7. Seno e cosseno: ciclos, vento e câmera

Um clipe tem fase `u ∈ [0, 1)`; `a = 2π·u` vira ângulo. A caminhada (`Clip::Walk` em `anim.rs::sample`):

```rust
let a = u * std::f32::consts::TAU;
let (s, c) = (a.sin(), a.cos());
let stride = if dir >= 2 { 4.0 } else { 3.0 };
p.foot_r = Vec3::new(2.5, (c.max(0.0)) * 2.0, stride * s);
p.foot_l = Vec3::new(-2.5, ((-c).max(0.0)) * 2.0, -stride * s);
p.bob = 0.9 * c * c - 0.5;
```

Os pés usam `+s` e `−s` (fase oposta); `c.max(0.0)` levanta um pé por meia volta; `c²` tem período
π, então o corpo sobe e desce **duas vezes** por ciclo, uma por passada.

O vento das plantas é um shader de vértice (`wind_foliage.wesl`):

```wgsl
let h_factor = clamp((vertex.position.y - wind.anchor_y) / max(wind.height_scale, 0.05), 0.0, 1.5);
let bend = h_factor * h_factor;
let t = globals.time * wind.speed;
let phase = world_pos.x * 0.65 + world_pos.z * 0.45;
let gust = sin(t + phase) * 0.7 + sin(t * 2.1 + phase * 1.7) * 0.3;
```

`bend = h²` deixa a raiz parada e a ponta solta. `phase` depende da posição: a senoide chega a cada
planta com atraso, uma onda que atravessa o campo; a segunda (frequência 2,1) quebra a regularidade.

**Compensação de perspectiva dos sprites.** Com a câmera a 40° de pitch, um segmento do sprite de
comprimento `L`, inclinado 6° para trás, projeta `L·cos 34°` na tela; um segmento de chão `A`
projeta `A·sen 40°`. `build_folded_sprite_quad` divide por essas contas
(`upright_visual / SPRITE_COMP_DEG.to_radians().cos()` e `apron_visual / 40.0_f32.to_radians().sin()`):
a parte em pé é esticada `1/cos 34° ≈ 1,206` e a aba no chão (D-23 em
[DECISIONS](../hd2d-full-world/DECISIONS.md)) `1/sen 40° ≈ 1,556`, para os pixels saírem quadrados.

## 8. Máscaras de bits

Uma máscara guarda vários sim/não num inteiro, um por bit. O auto-tiling consulta os 4 vizinhos
(`src/world/terrain.rs::tile_neighbors`; comentários de fim de linha omitidos):

```rust
let mut m = 0u8;
if same(self.get_tile(map, tx, ty - 1)) { m |= 1; }
if same(self.get_tile(map, tx + 1, ty)) { m |= 2; }
if same(self.get_tile(map, tx, ty + 1)) { m |= 4; }
if same(self.get_tile(map, tx - 1, ty)) { m |= 8; }
m
```

```text
        N=1            m |= bit    liga o bit       (m & 4) != 0   testa "conectado ao sul"
   W=8  [ ]  E=2       16 combinações (0..15)
        S=4            caminho com vizinhos N e S: m = 1 | 4 = 5 → bordas de grama só a leste e oeste
```

O renderizador 2D lê bit a bit (`if (neighbors & 1) == 0 { ... }` desenha a borda norte de uma
estrada de terra); `soil_neighbors` faz o mesmo para a terra arada. `input_mask` tem bit 0 = cima,
1 = baixo, 2 = esquerda, 3 = direita. As habilidades são um `u16`, um bit por nó (`src/progression.rs`):

```rust
pub fn has_node(&self, node: usize) -> bool {
    node < NODES.len() && self.skill_unlocks & (1 << node) != 0
}
```

`unlock_node` liga o bit com `self.skill_unlocks |= 1 << node`. São 11 nós, então o save descarta
bits desconhecidos com `& ((1 << NODES.len()) - 1)` (`& 0b111_1111_1111`). Mesma técnica:
`mine_chests` (um bit por andar múltiplo de 10, `1 << (floor / 10 - 1)`, salvo com `& 0x03ff`), a
estação seguinte com `(season + 1) & 3` (igual a `% 4` para potências de 2) e a cor RGBA do 2D em
`u32` por `render::rgba`: `r | (g << 8) | (b << 16) | (a << 24)`.

## 9. A curva de XP

```rust
pub fn xp_for_level(level: u8) -> u32 {
    let n = level.saturating_sub(1) as u32;
    25 * n * (n + 1)
}

pub fn level_for_xp(xp: u32) -> u8 {
    let mut level = 1;
    while level < 10 && xp >= xp_for_level(level + 1) {
        level += 1;
    }
    level
}
```

| Nível | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---|---|---|---|---|---|---|---|---|---|
| XP total | 0 | 50 | 150 | 300 | 500 | 750 | 1050 | 1400 | 1800 | 2250 |
| Custo do nível | — | 50 | 100 | 150 | 200 | 250 | 300 | 350 | 400 | 450 |

`25·n·(n + 1) = 50·(1 + 2 + … + n)`: cada nível custa 50 XP a mais que o anterior e o total cresce
com o quadrado do nível. Com 6 XP por rocha comum (`mine_hit`), o nível 10 de Mineração exige 375
rochas. Cada nível dá 1 ponto; 4 habilidades × 9 níveis = 36 pontos, o limite do save (`.min(36)`).

## Armadilhas e decisões

* **`/ 16` e `as i32` truncam; `>> 4` e `floor` arredondam para baixo.** A diferença só aparece com
  coordenadas negativas (bordas, interiores centralizados) — bug raro, logo difícil de achar.
  `coords::sim_to_tile` usa `as i32`, mas só existe nos testes (`#[cfg(test)]`), com coordenadas ≥ 0.
* **Normalizar o vetor nulo** dá `NaN`: o projeto usa `.max(1e-6)` (`sidesteps`) ou
  `normalize_or_zero()` (Bevy). **`smoothstep` só faz sentido em [0, 1]**: `sample_keyframe` aplica `clamp` antes.
* **Constantes de câmera duplicadas.** `SPRITE_COMP_DEG = 34` é `40 − 6` escrito à mão, e
  `build_folded_sprite_quad`/`build_grounded_sprite_quad` têm `40.0_f32` e `34.0_f32` literais.
  Mudar `PITCH_DEG` sem mudar esses números distorce todos os sprites.
* **Picking só no plano `Y = 0`**: tile andável com altura erra o clique ([ADR 0005](../adr/0005-picking-raio-plano-y0.md), D-03).
* **Curva de XP e máscara de habilidades moram no save** ([ADR 0006](../adr/0006-formato-de-save-faz1.md)):
  o save guarda XP bruto e `skill_points` à parte (outra curva desalinha os dois), e `skill_unlocks: u16`
  comporta 16 nós. Os grids do auto-tiling são os do [ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md).

## Exercícios (opcionais)

Desfaça revertendo a linha trocada (`git checkout -- <arquivo>` descartaria também outras mudanças suas).

1. **Lerp linear no dia.** Em `crates/cozy_hd2d/src/lighting.rs::sample_keyframe`, troque
   `let s = t * t * (3.0 - 2.0 * t);` por `let s = t;` e rode o HD-2D com `--dev`; use F5–F8 e
   espere alguns minutos de jogo. Espere: transições com "cotovelos" ao passar pelos quadros-chave
   (sobretudo ao amanhecer).
2. **Desvio mais lateral.** Em `src/traffic.rs::sidesteps`, troque `0.35` por `0.0` nas duas
   ocorrências de `blend` e rode `cargo test traffic` na raiz. Espere: o teste
   `sidestep_prefers_the_side_the_character_is_already_on` falha em `first.0 > 0.0` (sem avanço).
3. **Curva de XP.** Em `src/progression.rs::xp_for_level`, troque `25` por `10` e rode
   `cargo test progression`. Espere: `levels_award_points_and_prerequisites_guard_unlocks` falha
   já na primeira asserção (`level_for_xp(49)` passa a ser 2; com a curva nova, 150 XP valeria o
   nível 4, não o 3).
4. **Arredondamento à mão.** Sem rodar nada: em que tile cai o pixel `(-12, 40)` com `>> 4`? E com
   `/ 16`? (Resposta: `(-1, 2)` e `(0, 2)`.)

## Próxima leitura

* [10 · Shaders](10-SHADERS.md): `smoothstep`, ruído e normais perturbadas na GPU.
* [11 · Geração procedural](11-PROCEDURAL-GENERATION.md): hashes e sementes usam esta matemática.
* [06 · Colisão e navegação](06-COLLISION-AND-NAVIGATION.md): as mesmas distâncias, aplicadas a quem anda onde.

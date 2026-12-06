# 06 · Colisão e navegação: tiles, corpos, tráfego e rotas

> Pré-requisitos: [04-SIMULATION](04-SIMULATION.md), [05-INPUT-AND-MOVEMENT](05-INPUT-AND-MOVEMENT.md). Tempo de leitura: ~35 min.

## O que você vai aprender

* Como a colisão com o cenário se resume a uma pergunta ao grid: `Game::is_solid`.
* Os dois corpos de cada personagem e a regra que bloqueia entrar numa sobreposição mas deixa sair.
* O tráfego (`src/traffic.rs`): faixas livres, passo de lado, empurrão encadeado, sorteio dos animais.
* Rotas de aldeões, a busca em largura (BFS) da jornada, e por que não há A* nem *navmesh*.

Nos trechos, comentários do código foram omitidos e `// …` marca linhas de código puladas.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [src/world/terrain.rs](../../src/world/terrain.rs) | `get_tile`, `is_solid` |
| [src/tiles.rs](../../src/tiles.rs) | os ids de tile e o submódulo `obstacle` |
| [src/world/movement.rs](../../src/world/movement.rs) | `actor_blocker`, `actor_can_move`, `deepens_overlap`, `pick_sidestep` |
| [src/world/livestock.rs](../../src/world/livestock.rs) | `animal_radius`, `animal_body`, `tick_animal`, `wander_choice` |
| [src/traffic.rs](../../src/traffic.rs) | `ZONES`, `keep_clear_at`, `Blocker`, `Traffic`, `sidesteps`, `mix` |
| [src/world/villagers.rs](../../src/world/villagers.rs) | `npc_town_route`, `update_npc_schedules`, `tick_villager` |
| [src/world/traffic_tests.rs](../../src/world/traffic_tests.rs) | cenários de portas e passagens a 60 Hz |
| [crates/cozy_hd2d/src/journey.rs](../../crates/cozy_hd2d/src/journey.rs) | `bfs`, `steer`, `Ctx::go` |

## 1. O cenário é um grid: `is_solid`

Cada mapa é um vetor de `u8`, um id de [src/tiles.rs](../../src/tiles.rs) por tile
([ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md)). Colidir com o cenário é perguntar se um tile
é sólido ([src/world/terrain.rs](../../src/world/terrain.rs)):

```rust
    pub fn is_solid(&self, map: MapId, tx: i32, ty: i32) -> bool {
        let (w, h) = self.map_dims(map);
        if tx < 0 || ty < 0 || tx >= w as i32 || ty >= h as i32 {
            if map == MapId::Farm && tx >= w as i32 && (14..=17).contains(&ty) {
                return false;
            }
            // …
            return true;
        }
        let t = self.get_tile(map, tx, ty);
        if matches!(
            t,
            tiles::WATER
                | tiles::FENCE
                | tiles::WALL
                // …
        ) {
            return true;
        }
```

* **Fora do mapa é sólido**, exceto as faixas `ty ∈ 14..=17` das estradas Fazenda → Vila → Montanha:
  o jogador pisa um pouco além da borda e `check_warps` o leva ao mapa vizinho. (`get_tile` devolve
  `tiles::TREE` fora dos limites: a borda se comporta como uma fileira de árvores.)
* **O `matches!` usa faixas de ids** (`tiles::BERRY_BUSH..=tiles::POTTED_PLANT`,
  `tiles::CAVE_WALL..=tiles::CRYSTAL_VEIN`), o que só é seguro porque os números dos tiles nunca
  mudam (o save guarda os ids da mina).
* **Obstáculos da fazenda** moram num grid paralelo, `farm_plots[i].obstacle`: `obstacle::STONE`,
  `BRANCH` e `ORE_ROCK` bloqueiam; erva, capim e flor não. Tirar a pedra abre o caminho sem mexer no
  tile de grama embaixo.

## 2. Dois corpos por personagem

`actor_blocker` ([src/world/movement.rs](../../src/world/movement.rs)) responde "o que impediria este
personagem de ir de `from` para `to`?" e devolve um `Blocker` (`Solid`, `Player`, `Npc(i)`,
`Animal(i)`) ou `None`:

```rust
        let corners = [
            ((to.0 - radius).floor() as i32 >> 4, (to.1 - radius).floor() as i32 >> 4),
            ((to.0 + radius).floor() as i32 >> 4, (to.1 - radius).floor() as i32 >> 4),
            ((to.0 - radius).floor() as i32 >> 4, (to.1 + radius).floor() as i32 >> 4),
            ((to.0 + radius).floor() as i32 >> 4, (to.1 + radius).floor() as i32 >> 4),
        ];
        if corners.iter().any(|&(tx, ty)| self.is_solid(map, tx, ty)) {
            return Some(Blocker::Solid);
        }
        if collide_player && map == self.map && Self::deepens_overlap(from, to, (self.px, self.py), body.0 + 7.0, body.1 + 6.0) {
            return Some(Blocker::Player);
        }
```

Depois vêm laços iguais para aldeões (meia-caixa `(7.0, 6.0)`) e animais (`animal_body`).

**Contra o cenário, um quadrado de lado `2·radius`** testado pelos quatro cantos. `as` tem
precedência maior que `>>`, então cada canto é `(coordenada.floor() as i32) >> 4`; o deslocamento
aritmético arredonda para baixo também nos negativos (`-1 >> 4 = -1`), e o tile −1 é "fora do mapa".
Com lado `2·radius ≤ 16` px o quadrado toca no máximo 2 tiles por eixo, exatamente os dos cantos,
então nenhum tile sólido escapa da amostragem.

**Contra personagens, caixas alinhadas (AABB) e a soma de Minkowski.** Caixas centradas em `p` e
`q`, com meias-dimensões `a` e `b`, se sobrepõem quando `|p.x − q.x| < a.x + b.x` e
`|p.y − q.y| < a.y + b.y`. Somar as meias-dimensões (`body.0 + 7.0`) troca "caixa contra caixa" por
"ponto contra uma caixa maior".

| Personagem | `radius` (cenário) | meia-caixa (personagens) | Ponto de referência |
|---|---|---|---|
| jogador | 5 | (7, 6) | `(px, py)`, os pés |
| aldeão | 6 | (7, 6) | `(x, y)` |
| vaca, ovelha | 8 | (9, 8) | `(x + 8, y + 8)`: o núcleo guarda o canto do sprite de 16 px |
| galinha | 5 | (6, 6) | `(x + 8, y + 8)` |

(`animal_radius` e `animal_body` devolvem os valores dos animais.) Jogador contra aldeão: os centros
param a 14 px na horizontal e 12 na vertical; contra uma vaca, 16 e 14.

### Entrar não, sair sim: `deepens_overlap`

```rust
        let area = |p: (f32, f32)| {
            (half_width - (p.0 - other.0).abs()).max(0.0)
                * (half_height - (p.1 - other.1).abs()).max(0.0)
        };
        let old_area = area(from);
        let new_area = area(to);
        new_area > 0.0 && (old_area == 0.0 || new_area > old_area + 0.001)
```

```text
área(p) = max(0, A − |p.x − o.x|) · max(0, B − |p.y − o.y|)     (A, B = meias-dimensões somadas)
bloqueia se: área_nova > 0  e  (área_antiga = 0  ou  área_nova > área_antiga + 0,001)
```

A área de sobreposição mede "quão dentro" um está do outro. O passo é bloqueado se **entra** (de
zero para positivo) ou **aprofunda**; se a área diminui, passa, e encostar (área 0) é permitido.
Quem começou sobreposto (save carregado, aldeão posto pela agenda) sempre consegue sair; o teste
`player_stops_at_characters_but_can_slide_and_leave_an_overlap` fixa isso. Toda essa colisão vive
no núcleo; o HD-2D nunca colide com as malhas 3D ([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)).

## 3. O tráfego: dividir o espaço sem teletransporte

Colidir resolve "não atravessar", não "não travar": uma galinha parada na porta do galinheiro
prendia o jogador (D-27). [src/traffic.rs](../../src/traffic.rs) acrescenta regras de **intenção**
— para onde cada um *quer* ir — sem mudar a colisão.

**Faixas livres** (*keep-clear zones*): retângulos em tiles na frente de portas, na porteira do
pasto, nas saídas de mapa e na ponte.

```rust
pub const ZONES: [Zone; 13] = [
    Zone::new(MapId::Farm, 29.0, 5.6, 32.0, 8.4, SOUTH),
    Zone::new(MapId::Farm, 35.0, 5.6, 38.0, 8.4, SOUTH),
    Zone::new(MapId::Farm, 26.6, 11.6, 30.4, 14.0, NORTH),
    // …
];

pub fn keep_clear_at(map: MapId, x: f32, y: f32) -> Option<&'static Zone> {
    ZONES.iter().find(|z| z.map == map && z.contains(x, y))
}
```

O último campo é a direção de saída para um animal que se descubra dentro (`NONE`: o lado mais
próximo). Animais nunca passeiam para dentro de uma faixa; aldeões a atravessam sem parar.

**Dar passagem.** Quando o passo do jogador bate num animal ou aldeão, `try_move_player` registra
`player_bump` ([05](05-INPUT-AND-MOVEMENT.md)). No mesmo tick o personagem atingido anda de lado por
`YIELD_SECS = 0.6` s em velocidade de caminhada (34 px/s galinha, 24 vaca/ovelha, 30 aldeão):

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

```text
p̂ = push / |push|                           direção do empurrão (unitária; max(1e-6) evita ÷0)
left = (−p̂.y, p̂.x),  right = (p̂.y, −p̂.x)    as duas perpendiculares (girar ±90°)
side = rel · left                           > 0: o personagem está do lado "left" da linha
saída = normalizar(0,88·lateral + 0,35·p̂)   ângulo com o empurrão = atan(0,88 / 0,35) ≈ 68°
```

O produto escalar diz de que lado da linha do empurrão o personagem já está, e a primeira opção é
fugir **para esse lado**. A pitada de `p̂` leva o passo um pouco para a frente, abrindo caminho em vez
de arrastar o pé no lugar. Com `y` para o sul, o `left` de um empurrão para leste aponta para o sul:
os nomes seguem a convenção matemática, não a tela. `pick_sidestep` (em `movement.rs`) sonda cada
opção 10 px adiante e prefere um lado livre **e** fora das faixas, depois qualquer lado livre, depois
reto.

**Empurrão encadeado.** E se a vaca empurrada está espremida entre outra vaca e uma ovelha? Ela não
anda e o jogador segue preso. Em `tick_animal`, quem dá passagem e não conseguiu andar pede ao
animal que o bloqueou para abrir espaço:

```rust
                    if let Some(j) = in_the_way {
                        self.traffic.animal_push[j] = Some((vx, vy, center.0, center.1));
                    }
```

O animal `j` trata o pedido como um empurrão vindo do centro de `i` e escolhe o próprio passo de
lado pelas mesmas regras — no mesmo tick se `j > i`, no seguinte se `j < i`. Só aceita quem não está
dando passagem naquele momento, então pedidos não formam laço. Os testes
`a_cow_boxed_in_by_resting_animals_passes_the_push_on` e
`a_hen_boxed_in_by_resting_hens_in_front_of_the_coop_passes_the_push_on` travam sem essa regra (D-27).

## 4. Animais: máquina de estados e sorteio sem `rng`

Cada animal está, a cada tick, em um de três modos, por prioridade
([src/world/livestock.rs](../../src/world/livestock.rs), `tick_animal`):

```rust
        let (mode, vx, vy) = if self.traffic.animal_yield[i].timer > 0.0 {
            let y = &mut self.traffic.animal_yield[i];
            y.timer -= dt;
            (Mode::Yield, y.vx, y.vy)
        } else if let Some(zone) = keep_clear_at(map, center.0, center.1) {
            let d = self.zone_exit_direction(map, center, zone, radius, body, i);
            (Mode::Leave, d.0 * yield_speed, d.1 * yield_speed)
        } else {
            self.animals[i].move_timer -= dt;
            if self.animals[i].move_timer <= 0.0 {
                let h = self.traffic.next_decision(i);
                let (wx, wy, timer) = self.wander_choice(i, h);
                let a = &mut self.animals[i];
                a.move_timer = timer;
                a.vx = wx;
                a.vy = wy;
            }
            (Mode::Wander, self.animals[i].vx, self.animals[i].vy)
        };
```

Dando passagem > saindo de uma faixa > passeando. Depois, como o jogador, o animal anda um eixo de
cada vez contra `actor_blocker`, preso à caixa do pasto (ou do celeiro/galinheiro) por
`clamp(min_x, max_x)` com os limites de `animal_bounds`. Bateu passeando: zera a velocidade naquele
eixo e antecipa a próxima decisão (`move_timer.min(0.25)`).

**O sorteio** não usa `Game::rng` ([04](04-SIMULATION.md#4-o-rng-determinístico)):
`Traffic::next_decision(i)` devolve `mix(i as u32 ^ 0x9E37_79B9, n)`, em que `n` conta só as
decisões do animal `i`. `mix` é um *hash* de inteiros (multiplicações por constantes ímpares e
*xor-shifts*); `0x9E37_79B9` é a constante da razão áurea (2³²/φ), comum para espalhar índices
pequenos. `wander_choice` fatia os bits do resultado:

```text
h & 3 == 0           → fica parado (25 %)
1,2 + (h % 20)·0,12  → duração da decisão: 1,2 a 3,48 s
(h >> 8) % 8         → primeira das 8 direções a tentar, ângulo k·π/4 (de 45° em 45°)
velocidade           → 22 px/s galinha, 14 px/s vaca e ovelha
```

Direções cuja ponta a 24 px cai numa faixa livre são puladas. O teste
`shared_space_is_deterministic_and_ignores_the_frame_counter` roda o mesmo roteiro com `tick_count`
0 e 987 654 e exige posições idênticas bit a bit.

## 5. Aldeões: agenda, rota e educação

**Agenda.** `update_npc_schedules` roda uma vez por hora de jogo. Os 4 vendedores ficam nos
balcões; os 5 aldeões que namoram vão para dentro (taverna, ou rancho no caso de Popuri) a partir das
18:00 ou com chuva, e para a vila de dia, por **teletransporte** (`place_npc`). **Rota:** na vila,
cada um percorre um laço fixo de *waypoints* em tiles ([src/world/villagers.rs](../../src/world/villagers.rs)):

```rust
    pub(super) fn npc_town_route(id: usize) -> &'static [(f32, f32)] {
        match id {
            NPC_KAREN => &[(21.5, 16.2), (17.5, 16.2), (10.5, 15.5), (10.5, 10.2), (10.5, 15.5), (21.5, 19.5)],
            // …
            _ => &[(31.5, 10.2), (30.5, 14.8), (25.0, 14.2), (19.5, 14.2), (25.0, 14.2), (30.5, 14.8)],
        }
    }
```

Os segmentos são retas desenhadas à mão sobre chão andável; quem garante é o teste
`villagers_follow_walkable_routes_without_overlapping` (1200 ticks, nenhum canto em parede, nenhum
par a menos de 12 px). O passo é um "buscar alvo" (*seek*) clássico:

```rust
        let step = (28.0 * dt).min(dist);
        let mx = (dx / dist) * step;
        let my = (dy / dist) * step;
        let from = (n.x, n.y);
        let to = (n.x + mx, n.y + my);
        let moved_to = if self.actor_can_move(MapId::Town, from, to, 6.0, body, None, Some(i), true) {
            Some(to)
        } else {
            let side = if i & 1 == 0 { (-my, mx) } else { (my, -mx) };
            let next = (from.0 + side.0, from.1 + side.1);
            self.actor_can_move(MapId::Town, from, next, 6.0, body, None, Some(i), true).then_some(next)
        };
```

```text
direção = (alvo − posição) / |alvo − posição|
passo   = min(28 px/s · dt, distância)              nunca passa do alvo
chegou  = distância < 3 px → route_step = (route_step + 1) % len
```

Bloqueado à frente, o aldeão tenta o mesmo passo girado 90°; o lado é fixo pela paridade do índice,
então ele não oscila de um lado para o outro a cada quadro. Três regras de convivência completam:
espera 2,6 + 0,6·i s em cada *waypoint*; para e vira para o jogador a menos de 30 px; e **nunca**
faz nenhuma das duas dentro de uma faixa livre.

## 6. A única busca de caminho: BFS na jornada

Nenhum personagem do jogo busca caminho. Quem busca é a jornada automática (`--journey`,
[crates/cozy_hd2d/src/journey.rs](../../crates/cozy_hd2d/src/journey.rs)), que joga como uma pessoa:
vai a portas, canteiros e animais apertando W/A/S/D. Ela faz uma busca em largura sobre o mesmo
`Game::is_solid`:

```rust
    let mut prev = vec![usize::MAX; (w * h) as usize];
    prev[idx(start)] = idx(start);
    let mut queue = VecDeque::from([start]);
    while let Some(at) = queue.pop_front() {
        if goal(g, at.0, at.1) {
            let mut path = vec![at];
            let mut i = idx(at);
            while i != idx(start) {
                i = prev[i];
                path.push(((i as i32) % w, (i as i32) / w));
            }
            path.reverse();
            return Some(path);
        }
        for n in neighbours(at) {
            if inside(n) && prev[idx(n)] == usize::MAX && !g.is_solid(g.map, n.0, n.1) && !avoid.contains(&n) {
                prev[idx(n)] = idx(at);
                queue.push_back(n);
            }
        }
    }
    None
```

* **Fila FIFO** (`VecDeque`): os tiles saem em ordem de distância, então o primeiro que satisfaz
  `goal` está no menor número de passos (4 vizinhos, custo 1 cada).
* **`prev` faz dois papéis**: `usize::MAX` = não visitado; outro valor = de onde se chegou. O caminho
  é reconstruído do fim e invertido; `% w` e `/ w` voltam do índice plano `y·w + x` a `(x, y)`.
* **Custo:** O(L·A) em tempo e memória, com L·A ≤ 48 × 34 = 1632 tiles (a vila). Tempo: não medido.

O caminho vira teclas: `steer` aperta a direção horizontal até o centro do próximo tile ficar a
1,5 px, depois a vertical. Parado por mais de 1,2 s, `Ctx::go` replaneja com `blocked_by_actors` como
`avoid` (até 10 vezes); sem caminho, `back_off` se afasta dos aldeões e espera.

## 7. Sem A* nem *navmesh*: por que basta hoje, e quando não bastará

Não há A*, Dijkstra, *navmesh* nem *flow field* no código; a BFS acima roda só na automação de
teste. Basta porque **ninguém no jogo precisa achar caminho**:

* o **jogador** é guiado por uma pessoa; colisão por eixo e deslize resolvem o resto;
* **animais** não têm destino: passeiam ao acaso numa caixa, evitando faixas livres;
* **aldeões** seguem laços fixos numa vila que o jogador não edita (`place_decoration` só aceita a
  Fazenda e a casa da fazenda), validados por teste; entre mapas, teletransporte;
* os **mapas são pequenos**: o maior tem 1632 tiles.

A* é a BFS com fila de prioridade por `g + h` (custo até aqui + estimativa, como `|Δx| + |Δy|`):
visita menos tiles quando o alvo está longe num mapa grande. *Navmesh* é para espaços contínuos; aqui
o mundo **é** um grid. O cabeçalho de `src/traffic.rs` chama o módulo de semente de *Animal Life* e
*Living Village* ([15-GAMEPLAY-SYSTEMS](15-GAMEPLAY-SYSTEMS.md)), onde a busca passaria a valer:

* ***Living Village*:** aldeões com destinos variáveis (lojas, a fazenda) e andando entre mapas.
  Rotas à mão não escalam; o natural seria A* por mapa sobre `is_solid` mais um grafo de portas.
* ***Animal Life*:** animais indo ao cocho ou ao abrigo **contornando o que o jogador construiu**
  (`DECOR_FENCE` é sólido e vai na fazenda). Um *flow field* por destino comum — uma BFS a partir do
  destino, refeita só quando `farm_tiles` muda — serviria o rebanho inteiro.

Nos dois casos a divisão clássica se mantém: o planejador global escolhe a rota pelos tiles, e o
`traffic.rs` atual continua cuidando do desvio local entre personagens.

## Armadilhas e decisões

* **Raio maior que meio tile** (`2·radius > 16`) quebra a amostragem de quatro cantos.
* **Tile novo** dentro de uma faixa do `matches!` vira sólido sem ninguém notar; renumerar ids exige
  migrar saves ([ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md)).
* **Teletransportar para "consertar" sobreposições** foi rejeitado (D-27): `deepens_overlap` já deixa
  sair, e `traffic_tests.rs` confere em cada tick que ninguém anda mais rápido que caminhando.
* **`Game::rng` no passeio** faria os caminhos dependerem de partículas e da taxa de quadros; mantenha
  decisões de IA em contadores próprios. Rota nova de aldeão precisa passar no teste de rotas.

## Exercícios (opcionais)

1. **Jogador largo.** Em `try_move_player`, troque o raio `5.0` por `9.0` e tente entrar em casa no
   2D: a porta tem 1 tile entre paredes e o quadrado de 18 px não cabe. Volte para `5.0`.
2. **Sem empurrão encadeado.** Comente a linha `self.traffic.animal_push[j] = Some((vx, vy, center.0, center.1));`
   em `tick_animal` e rode `cargo test passes_the_push_on`: os dois testes falham. Descomente.
3. **Propriedades da BFS.** No `mod tests` de `crates/cozy_hd2d/src/journey.rs`, chame
   `bfs(&Game::new(), &|_, x, y| (x, y) == (30, 15), &HashSet::new())` e confira: o primeiro tile é
   o do jogador, o último é `(30, 15)` (a estrada), e tiles consecutivos diferem em 1 num só eixo.
   Rode `cargo test` em `crates/cozy_hd2d` e apague o teste.
4. **No papel.** O jogador anda para leste contra uma ovelha parada: a que distância entre centros
   ele para? (7 + 9 = 16 px.) Com a ovelha 2 px ao norte da linha do empurrão, para onde `sidesteps`
   a manda? (Norte e um pouco para leste.)

## Próxima leitura

[07-ANIMATION](07-ANIMATION.md): como o HD-2D transforma essas posições em passos e golpes.

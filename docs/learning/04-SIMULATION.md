# 04 · A simulação: o `Game`, o `tick` e a virada do dia

> Pré-requisitos: [01-GAME-LOOP](01-GAME-LOOP.md), [02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md).
> Tempo de leitura: ~30 min.

## O que você vai aprender

* Como um único struct, `Game`, guarda o mundo inteiro, e como o comportamento dele é espalhado em
  vários arquivos `impl Game` por domínio.
* A ordem exata das etapas dentro de `Game::tick` e por que ela importa.
* Como o jogo sorteia números de forma determinística (`rand_u32`) e onde isso falha.
* Como a simulação "avisa" os frontends (sons, avisos, partículas) sem conhecer nenhum deles.
* O que acontece, passo a passo, quando o dia vira (`advance_day`).
* Por que o núcleo não depende de Bevy nem de JavaScript.

Nos trechos, comentários do código foram omitidos e `// …` marca linhas de código puladas.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [src/world/mod.rs](../../src/world/mod.rs) | `struct Game`, `Game::new`, `rand_u32`, `push_sfx`/`pop_sfx`, `show_toast`, `spawn_particles` |
| [src/world/tick.rs](../../src/world/tick.rs) | `Game::tick`: as etapas de um passo |
| [src/world/calendar.rs](../../src/world/calendar.rs) | `Game::advance_day` |
| [src/world/*.rs](../../src/world/) | um `impl Game` por domínio (movimento, animais, aldeões, pesca…) |
| [src/commands.rs](../../src/commands.rs) | comandos do jogador e consultas para os frontends |
| [src/mine.rs](../../src/mine.rs), [src/progression.rs](../../src/progression.rs), [src/cooking.rs](../../src/cooking.rs), [src/save.rs](../../src/save.rs) | domínios fora de `world/` |
| [crates/cozy_hd2d/src/audio.rs](../../crates/cozy_hd2d/src/audio.rs) | `update_audio`: o HD-2D esvaziando a fila de sons |
| [docs/adr/0001](../adr/0001-simulacao-unica-compartilhada.md) | a decisão de ter uma só simulação |

## 1. Um struct, o mundo inteiro

Tudo que o jogo sabe sobre o mundo está em `Game` ([src/world/mod.rs](../../src/world/mod.rs)):

```rust
pub struct Game {
    pub rng: u32,
    pub tick_count: u32,
    pub traffic: crate::traffic::Traffic,

    pub day: u32,
    pub season: Season,
    pub year: u32,
    pub weather: Weather,
    pub minutes: f32,
    // …
    pub sfx_queue: [u8; 16],
    pub sfx_head: usize,
    pub sfx_tail: usize,

    pub fb: Vec<u32>,
```

De cima para baixo: sorteio e contadores; calendário; jogador (`map`, `px`, `py`, `pdir`, energia,
ouro); ferramentas, pesca, habilidades; inventário; entrada (`input_mask`); mapas como grids planos
de `u8` ([ADR 0004](../adr/0004-tiles-u8-em-grids-planos.md)); animais (`Vec<Animal>`) e aldeões
(`[NpcState; NPC_COUNT]`); partículas e bichinhos em arrays fixos (`[Particle; 160]`,
`[Critter; 14]`); janelas e textos; fila de sons; buffers do jogo 2D (`fb`, `ui_json`, `save_json`…).

Três escolhas aparecem aqui e se repetem no projeto inteiro:

* **Campos públicos.** Os frontends leem `game.px`, `game.minutes`, `game.animals` direto. É uma
  concessão consciente (ver [16-ARCHITECTURAL-PATTERNS](16-ARCHITECTURAL-PATTERNS.md)): simples de
  usar, mas qualquer mudança de campo afeta os dois frontends.
* **Índices em vez de referências.** Um aldeão é `npcs[i]`, um animal é `animals[i]`; nada guarda
  `&Animal` entre quadros ([02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md)).
* **Memória previsível.** Pools fixos (`particles`, `critters`, `sfx_queue`) não alocam durante o
  jogo. `Game::new` já reserva `fb` (480 × 270 `u32`), `ui_json` e `save_json`. O HD-2D carrega esses
  buffers do 2D sem usá-los (nada em `crates/cozy_hd2d/src` lê `.fb`) — o preço de um struct só.

## 2. Um tipo, vários arquivos: `impl Game` por domínio

Em Rust um tipo pode ter quantos blocos `impl` quiser, em quantos módulos da mesma crate quiser. O
`Game` usa isso para separar domínios sem separar o estado. Em `src/world/mod.rs`:

```rust
mod actions;
mod calendar;
mod farming;
mod fishing;
mod livestock;
mod maps;
mod movement;
mod terrain;
mod tick;
mod villagers;
mod warps;
```

Cada um desses arquivos tem, logo depois do comentário de módulo, `use super::*;` (enxerga tudo de
`world/mod.rs`) e um `impl Game { … }`. Hoje são 18 arquivos com `impl Game` (`grep -rn "^impl Game" src`):

| Arquivo | Domínio | Métodos principais |
|---|---|---|
| `world/tick.rs` | o passo da simulação | `tick` |
| `world/calendar.rs` | virada do dia | `advance_day` |
| `world/movement.rs` | colisão e movimento | `actor_blocker`, `try_move_player`, `front_tile` |
| `world/terrain.rs` | consultas ao grid | `map_dims`, `get_tile`, `is_solid` |
| `world/livestock.rs` | animais | `tick_animal`, `care_for_animal`, `sync_animal_locations` |
| `world/villagers.rs` | aldeões | `update_npc_schedules`, `tick_villager`, `talk_to_npc`, `gift_to_npc` |
| `world/actions.rs` | usar item / interagir | `use_active_item`, `interact`, `update_context_hint` |
| `world/farming.rs`, `fishing.rs`, `warps.rs`, `maps.rs` | lavoura, pesca, portas, construção dos mapas | `apply_tool_on_tile`, `tick_fishing`, `check_warps`, `build_maps` |
| `commands.rs` | API dos frontends | `click_world`, `press_interact`, `modal_open`, lojas |
| `mine.rs`, `progression.rs`, `cooking.rs`, `save.rs` | mina, árvore de habilidades, cozinha, save `FAZ1` | `enter_mine_floor`, `unlock_node`, `cook_recipe`, `export_save` |
| `render/frame.rs` | desenho do jogo 2D | `render`, `camera_pos` |

A visibilidade conta a história de quem pode chamar o quê: `pub fn tick` (qualquer frontend),
`pub(crate) fn actor_blocker` (qualquer módulo da crate raiz), `pub(super) fn try_move_player` (só
dentro de `world`), `fn deepens_overlap` (só o próprio arquivo). Em C#, o equivalente seria uma
*partial class* espalhada em arquivos.

## 3. A ordem das etapas dentro de `Game::tick`

O capítulo [01](01-GAME-LOOP.md) mostrou o começo do `tick` (limite do `dt`, relógio). O passo
completo, na ordem do código de [src/world/tick.rs](../../src/world/tick.rs):

```text
 1. tick_count += 1 (wrapping);  dt = clamp(dt, 0, 0.05)
 2. toast_timer e swing_timer descem                       (sempre, mesmo com modal)
 3. paused_modal = modal_open()
 4. se !paused_modal:
      relógio += 7·dt; bônus −= 7·dt; troca de hora → update_npc_schedules
      minutes ≥ 1560 → advance_day(true); return           (desmaio: o resto do tick não roda)
      pescando → tick_fishing          senão → movimento do jogador + check_warps
 5. tráfego: animais (tick_animal) e aldeões (tick_villager), com o esbarrão do jogador
 6. bichinhos (borboletas em "8", pardais que fogem do jogador)
 7. fumaça de chaminé (a cada 28 ticks) e partículas de clima (a cada 4 ticks)
 8. todas as partículas ativas andam e envelhecem
 9. update_context_hint (a dica "E: falar", "Espaço: regar"…)
```

O trecho da etapa 5:

```rust
        self.traffic.fit(self.animals.len(), self.npcs.len());
        let bump = self.traffic.player_bump.take();
        for i in 0..self.animals.len() {
            self.tick_animal(i, dt, bump);
        }
        for i in 0..ROMANCE_COUNT {
            self.tick_villager(i, dt, bump);
        }
```

Por que essa ordem:

* **Jogador antes dos animais.** Se o passo do jogador bateu num animal, `try_move_player` grava o
  esbarrão em `traffic.player_bump`; o `take()` logo depois o entrega aos animais **no mesmo tick**,
  e o animal começa a dar passagem sem um quadro de atraso
  ([06-COLLISION-AND-NAVIGATION](06-COLLISION-AND-NAVIGATION.md)). `take()` também zera o campo:
  o esbarrão vale uma vez.
* **`traffic.fit` a cada tick.** Comprar um animal aumenta `animals`; `fit` redimensiona as tabelas
  por animal antes de alguém indexá-las.
* **`check_warps` depois do movimento.** A porta é testada na posição nova; se o jogador mudou de
  mapa, animais e aldeões já rodam sabendo disso (`self.map`).
* **Só os 5 aldeões que namoram andam** (`0..ROMANCE_COUNT`); os 4 vendedores ficam fixos nos
  balcões (`update_npc_schedules`).
* **A dica de contexto por último**, porque depende da posição final de todo mundo.

## 4. O RNG determinístico

O jogo inteiro sorteia com um único gerador *xorshift* de 32 bits:

```rust
    pub fn rand_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }
```

```text
x ← x ⊕ (x << 13);  x ← x ⊕ (x >> 17);  x ← x ⊕ (x << 5)
```

Três *xor-shifts* embaralham os bits; com as constantes (13, 17, 5) de Marsaglia a sequência
percorre todos os 2³² − 1 valores não nulos antes de repetir. O zero é um ponto fixo (0 vira 0 para
sempre), por isso a semente é `rng: 0xC0FFEE42` em `Game::new`. Para tirar um número numa faixa o
código usa `% n`: `self.rand_u32() % 100` tem um viés de 96 / 2³² (2³² mod 100 = 96), desprezível.

**Determinístico** quer dizer: mesmo estado inicial + mesma sequência de chamadas = mesmos números.
Quem chama `rand_u32`: o clima e a vegetação nova em `advance_day`, a quantidade colhida
(`farming.rs`), a pesca (`fishing.rs`), a semente de cada andar da mina (`enter_mine_floor`), a
posição de animais comprados (`shop_buy_animal`) — e as **partículas de clima do `tick`**, a cada 4
ticks ao ar livre ([01](01-GAME-LOOP.md#5-timestep-variável--fixo)).

Esse último uso é a armadilha: um efeito cosmético compartilha o fluxo com as regras. Quantos
números o clima de amanhã "pula" depende de quantos quadros você passou fora de casa, então a mesma
partida jogada a 60 FPS e a 144 FPS sorteia climas diferentes. O projeto conhece o problema e o
contornou onde mais doía, com duas técnicas sem estado compartilhado:

* **Contador próprio por animal + *hash*** (`Traffic::next_decision`, `src/traffic.rs`): a decisão
  de passeio do animal `i` é `mix(i ^ 0x9E37_79B9, n)`, onde `n` conta só as decisões *desse*
  animal. Nada do resto do jogo a perturba (D-27; detalhes no capítulo [06](06-COLLISION-AND-NAVIGATION.md)).
* ***Hash* de coordenadas** na mina (`generate_mine_floor`): cada tile é
  `mix(mine_seed ^ andar·0x9e3779b9 ^ x·0x85ebca6b ^ y·0xc2b2ae35)`, uma função pura de semente,
  andar e posição ([11-PROCEDURAL-GENERATION](11-PROCEDURAL-GENERATION.md)).

Persistência: `mine_seed` vai para o save; `rng` não (o nome não aparece em `src/save.rs`).
`Game::from_save` cria um `Game::new()` e aplica o save por cima; nesse caminho o gerador recomeça
do estado de um jogo novo.

## 5. Eventos para os frontends

A simulação não chama ninguém: ela **deixa recados** em campos que os frontends leem quando
querem (*polling*). São três formatos diferentes.

**Fila circular de sons.** `sfx_queue` tem 16 posições, `sfx_head` aponta o mais antigo e
`sfx_tail` a próxima posição livre:

```rust
    pub fn push_sfx(&mut self, sfx: u8) {
        let next = (self.sfx_tail + 1) % self.sfx_queue.len();
        if next != self.sfx_head {
            self.sfx_queue[self.sfx_tail] = sfx;
            self.sfx_tail = next;
        }
    }

    pub fn pop_sfx(&mut self) -> u8 {
        if self.sfx_head == self.sfx_tail {
            return 0;
        }
        let s = self.sfx_queue[self.sfx_head];
        self.sfx_head = (self.sfx_head + 1) % self.sfx_queue.len();
        s
    }
```

```text
head == tail            → fila vazia (pop devolve 0, que não é um SFX: os ids começam em SFX_HOE = 1)
(tail + 1) % 16 == head → fila cheia: o som novo é descartado em silêncio
capacidade útil         = 16 − 1 = 15 sons (uma posição fica livre para distinguir cheia de vazia)
```

O jogo 2D esvazia a fila a cada quadro em `frame` (`while (sfx !== 0)`). O HD-2D faz o mesmo em
`update_audio` ([crates/cozy_hd2d/src/audio.rs](../../crates/cozy_hd2d/src/audio.rs)), mesmo mudo ou
pausado, para os sons não se acumularem:

```rust
    loop {
        let sfx = sim.game.pop_sfx();
        if sfx == 0 {
            break;
        }
        if volume <= 0.0 || ui.screen != Screen::Playing {
            continue;
        }
```

Antes disso, na mesma cadeia, `animate_player` **espia** a fila de `sfx_head` até `sfx_tail` sem
consumir, para escolher o clipe de animação (D-22). A ordem dos sistemas é o que faz isso funcionar
([03-ECS-ARCHITECTURE, seção 7](03-ECS-ARCHITECTURE.md#7-a-cadeia-serial-do-update)).

**Aviso com validade.** O *toast* não é fila, é "último valor vence":

```rust
    pub fn show_toast(&mut self, msg: &str) {
        self.toast_text.clear();
        self.toast_text.push_str(msg);
        self.toast_timer = 3.8;
    }
```

Dois avisos no mesmo tick: só o segundo aparece. O 2D o recebe pelo JSON de estado (`"toast"` vem
vazio quando `toast_timer` chegou a zero); o HUD do HD-2D testa `g.toast_timer > 0.0`. `clear()` +
`push_str` reaproveita a capacidade já alocada da `String`.

**Pool de partículas.** `spawn_particles` procura posições com `active == false` no array de 160 e
para quando criou `count` ou o array acabou; partícula que não coube simplesmente não nasce. Só o
renderizador 2D desenha `Game::particles`; o HD-2D tem as próprias (`FxParticle` em
`crates/cozy_hd2d/src/animator.rs`) e nunca lê esse array.

Outros "recados" são estado puro: `morning_summary` (texto não vazio = janela aberta),
`active_dialogue_npc`, `context_hint`. E alguns eventos o frontend **deduz por comparação**: o
`autosave_system` do HD-2D guarda `(day, season, year)` e salva quando muda; o animador compara
`energy` e `water_charges` com o quadro anterior. O [ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)
registra o custo disso e quando valeria trocar por uma fila de eventos tipada **dentro** do `Game`.

## 6. A virada do dia: `advance_day`

[src/world/calendar.rs](../../src/world/calendar.rs) roda quando o jogador dorme
(`advance_day(false)`) ou desmaia às 02:00 (`advance_day(true)`). Em ordem:

1. Desliga bônus de comida e fecha a cozinha.
2. Paga a caixa de envio: `pending_shipping_gold` vai para `gold` e `total_earned`.
3. Avança o calendário e sorteia o clima:

   ```rust
        self.day += 1;
        if self.day > 14 {
            self.day = 1;
            let next_s = (self.season as u8 + 1) & 3;
            self.season = Season::from_u8(next_s);
            if self.season == Season::Primavera {
                self.year += 1;
            }
        }

        let wr = self.rand_u32() % 100;
        self.weather = if wr < 58 {
            Weather::Sunny
        } else if wr < 80 {
            Weather::Breezy
        } else {
            Weather::Rainy
        };
   ```

   14 dias por estação; `& 3` é `% 4` para as quatro estações (só vale porque 4 é potência de 2).
   Probabilidades: `Sunny` ("Ensolarado") 58 %, `Breezy` ("Brisa Florida") 22 % (58–79),
   `Rainy` ("Chuvoso") 20 % (80–99).
4. Cresce as culturas: cada canteiro com planta **regada ontem** ganha um dia; chega a
   `days_to_grow` → pronta. Só depois a rega é refeita: `p.watered = self.weather == Weather::Rainy && p.tilled`
   (chuva rega tudo que está arado). Em seguida os irrigadores (`water_with_sprinklers`).
5. Até 5 tentativas de nascer capim alto ou flor silvestre em grama livre (posições sorteadas).
6. Animais: alimentado = comeu hoje ou há ração no cocho (que gasta uma porção); afeto +10 (máx.
   500); galinha põe ovo no ninho do galinheiro (dourado com afeto ≥ 350) ou, sem ninho livre, na
   mochila; vaca fica pronta para ordenha; ovelha conta dias até a lã.
7. Zera "conversou hoje" e "presenteou hoje" de todos os aldeões; cônjuge pode deixar um presente.
8. Acorda o jogador:

   ```rust
        self.minutes = 360.0;
        self.energy = if passed_out { (self.max_energy * 3) / 4 } else { self.max_energy };
        self.map = MapId::Farmhouse;
        self.px = 4.2 * 16.0;
        self.py = 4.5 * 16.0;
        self.pdir = 0;
        self.active_shop = 0;
        self.active_dialogue_npc = -1;
        self.update_npc_schedules();
        self.push_sfx(SFX_COIN);
   ```

9. Escreve `morning_summary`. Como ele torna `modal_open()` verdadeiro, **o dia novo começa com o
   relógio parado** até o jogador fechar o resumo.

A ordem dentro da etapa 4 é a regra de jogo "a planta cresce pela água de ontem": inverter as duas
linhas faria a chuva de hoje contar para o crescimento de hoje.

## 7. Por que o núcleo não depende de Bevy nem de JS

O `Cargo.toml` da raiz não tem seção `[dependencies]`:

```toml
[lib]
crate-type = ["cdylib", "rlib"]
```

`cdylib` gera o `.wasm` do jogo 2D; `rlib` é a biblioteca que `crates/cozy_hd2d` importa como
`fazendinha_wasm = { path = "../.." }`. A fronteira é estreita e igual para os dois frontends
([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)):

```text
frontend ──intenções──►  Game::click_world / press_interact / press_action / shop_buy_item / input_mask
frontend ──tempo─────►   Game::tick(dt)
frontend ◄──estado────   campos públicos, get_tile, is_solid, click_target, npc_at_click, pop_sfx
```

Ganhos: regras testadas com `cargo test` sem janela nem GPU (`traffic_tests.rs` roda milhares de
ticks em memória); `.wasm` do 2D sem bibliotecas; saves `FAZ1` idênticos nos dois jogos. O 2D usa um
`Game` global ([ADR 0007](../adr/0007-estado-global-na-api-wasm.md)); o HD-2D guarda o seu num
`Resource` ([ADR 0002](../adr/0002-ecs-hibrido-simulacao-em-resource.md)).

## Armadilhas e decisões

* **Um sorteio cosmético muda o jogo.** Qualquer `rand_u32` novo dentro do `tick` desloca todos os
  sorteios seguintes (clima, colheita, pesca). Para algo visual, prefira um *hash* de posição/tempo
  ou um contador próprio, como `Traffic::next_decision`.
* **Ordem no `tick`.** Mover o bloco dos animais para antes do movimento do jogador atrasaria o
  esbarrão em um tick; pôr uma regra nova depois do `return` do desmaio a faria pular o quadro da
  virada.
* **Fila cheia perde som em silêncio** (mais de 15 entre duas leituras); hoje ela é lida a cada quadro.
* **Campo novo no `Game`** precisa entrar em `Game::new`, e — se for persistente — em `export_save`
  e no leitor da seção dele em `apply_save` (`read_header`, `read_inventory`...,
  [13-SAVE-SYSTEM](13-SAVE-SYSTEM.md)), senão some ao recarregar.
* **Regra no frontend é proibida** (D-01): se o HD-2D precisa de uma regra, ela vira método de `Game`.

## Exercícios (opcionais)

1. **Veja o RNG divergir.** Num teste em `src/world/mod.rs` (crie um `#[cfg(test)] mod rng_demo`
   com `use super::*;`), crie `a` e `b` com `Game::new()` e chame `a.tick(0.016)` quatro vezes.
   `assert_ne!(a.rng, b.rng)` passa: o quarto tick ao ar livre (`tick_count % 4 == 0`) consumiu dois
   números para partículas. Chame `advance_day(false)` nos dois e imprima `a.weather` e
   `b.weather`: agora o clima de amanhã vem de pontos diferentes da sequência. Apague o módulo ao
   terminar.
2. **Encha a fila.** No mesmo módulo: esvazie a fila (`while g.pop_sfx() != 0 {}`), chame
   `g.push_sfx(SFX_COIN)` 20 vezes e conte quantos `pop_sfx()` devolvem algo diferente de 0. Espere 15.
3. **Só chuva.** Em `advance_day`, troque `wr < 58` por `wr < 0` e `wr < 80` por `wr < 0`. Durma no
   jogo 2D: o resumo da manhã diz "Plantações regadas pela chuva!" todo dia, e os animais ficam no
   celeiro (`sync_animal_locations`). Desfaça voltando os números.
4. **Conte os domínios.** Rode `grep -rn "^impl Game" src` e, para cada arquivo, ache um método
   `pub(super)`: quem o chama? (Dica: sempre outro arquivo de `src/world/`.)

## Próxima leitura

[05-INPUT-AND-MOVEMENT](05-INPUT-AND-MOVEMENT.md): como a tecla e o clique chegam a esse `Game`.

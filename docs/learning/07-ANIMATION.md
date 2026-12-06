# 07 · Animação: do evento da simulação ao quadro na tela

> Pré-requisitos: [03-ECS-ARCHITECTURE](03-ECS-ARCHITECTURE.md), [04-SIMULATION](04-SIMULATION.md); ajuda ter lido a seção 5 de [09-MATHEMATICS](09-MATHEMATICS.md). Tempo de leitura: ~30 min.

## O que você vai aprender

* Como o HD-2D deduz o que o jogador fez (sons, `swing_timer`, energia, inventário, `FishingMode`)
  sem a simulação contar (D-22 em [DECISIONS](../hd2d-full-world/DECISIONS.md)), e a máquina de
  estados do fazendeiro: clipes de uma vez (*one-shot*) por cima de laços.
* O **portão de impacto**: a simulação muda no clique, a tela só no quadro do golpe (D-28).
* Como um quadro nasce: tabela `(u, hold)` → curva → `Pose` → IK → projeção → camadas → cache.
* Vento como animação na GPU, e `animator_tests.rs` como especificação executável.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [src/world/tick.rs](../../src/world/tick.rs) | desconto de `swing_timer`, `walk_anim += dt * 9.0` |
| [src/world/actions.rs](../../src/world/actions.rs), [src/world/livestock.rs](../../src/world/livestock.rs) | `swing_timer = 0.32` (ferramentas) e `0.22` (ordenha, tosquia) |
| [src/world/mod.rs](../../src/world/mod.rs), [src/types.rs](../../src/types.rs) | `push_sfx`/`pop_sfx` (fila circular de 16), `FishingMode` |
| [crates/cozy_hd2d/src/animator.rs](../../crates/cozy_hd2d/src/animator.rs) | `PlayerAnim::observe`, `current`, `land_now`, `ImpactGate`, `animate_player` |
| [crates/cozy_hd2d/src/sim.rs](../../crates/cozy_hd2d/src/sim.rs) | `HeldCommands::submit`/`dispatch` |
| [crates/cozy_hd2d/src/pixelart/anim.rs](../../crates/cozy_hd2d/src/pixelart/anim.rs) | `Clip::frames`, `impact_time`, `frame_at`, `sample` |
| [crates/cozy_hd2d/src/pixelart/humanoid.rs](../../crates/cozy_hd2d/src/pixelart/humanoid.rs) | `View::p`, `ik`, `solve`, `render` |
| [crates/cozy_hd2d/src/animator_tests.rs](../../crates/cozy_hd2d/src/animator_tests.rs) | `Rig::frame` e os dez testes de ação |
| [crates/cozy_hd2d/assets/shaders/wind_foliage.wesl](../../crates/cozy_hd2d/assets/shaders/wind_foliage.wesl) | vento por vértice |

## 1. O lado da simulação: três sinais e uma fila

O `Game` ([04-SIMULATION](04-SIMULATION.md)) não sabe que existe animação. Ele expõe quatro sinais
que o 2D já usava e que o HD-2D reaproveita:

* **`swing_timer`** (s reais): `0.32` ao usar ferramenta, `0.22` na ordenha e tosquia; `tick` o
  desconta até zero. O 2D desenha o golpe com `progress = 1 - swing_timer / 0.32`.
* **`walk_anim`**: cresce 9/s com tecla de movimento e volta a 0 parado ou pescando (aldeões: 6,5/s).
  Avança por `advance_phase`, que dá a volta ao passar de `WALK_ANIM_PERIOD` (36), múltiplo dos
  ciclos de 4 quadros do 2D e de 8 do HD-2D, então nenhum quadro visível muda na volta.
* **`fishing.mode`**: `Idle → WaitingBite → BiteAlert → Reeling → Idle`.
* **`sfx_queue`**: fila circular onde cada ação deixa um `SFX_*`.

A ordem em que a ferramenta mexe neles é o que o animador decifra. Em `src/world/actions.rs`,
`self.swing_timer = 0.32;` vem **antes** de aplicar a ferramenta aos tiles, e a energia só é cobrada
depois, dentro de `if worked_any { ... }`. Golpe no vazio = `swing_timer` sem gasto de energia: é
por essa diferença que o animador separa golpe válido de golpe no ar. A fila tem dois leitores: o animador **espia** de
`sfx_head` a `sfx_tail` sem avançar, e `update_audio` depois a esvazia com `pop_sfx` (garantia 7
em [03-ECS-ARCHITECTURE](03-ECS-ARCHITECTURE.md), [ADR 0003](../adr/0003-update-serial-encadeado.md)).

## 2. O diretor: `PlayerAnim::observe`

`PlayerAnim` é um `Resource` que guarda o quadro anterior (`prev_swing`, `prev_energy`,
`prev_water`, `prev_inv`, `prev_fish`, `prev_map`) e o compara com o `Game` atual. A simulação não
emite eventos tipados, então o animador os deriva de diferenças (*dirty checking* manual).
`crates/cozy_hd2d/src/animator.rs`, `PlayerAnim::observe`:

```rust
        let fishing = game.fishing.mode != FishingMode::Idle || self.prev_fish != FishingMode::Idle;
        let swung = game.swing_timer > self.prev_swing + 0.05;
        let mut best: Option<(Clip, u8)> = None;
        let mut i = if fishing { game.sfx_tail } else { game.sfx_head };
        while i != game.sfx_tail {
            if let Some(c) = clip_for_sfx(game.sfx_queue[i], held, swung) {
                if best.is_none_or(|b| c.1 > b.1) {
                    best = Some(c);
                }
            }
            i = (i + 1) % game.sfx_queue.len();
        }
        if best.is_none() && swung && !fishing {
            best = Some((clip_for_item(held), 1));
        }
```

* **`swung`**: entre quadros `swing_timer` só desce; subir mais de 0,05 é golpe novo.
* **Pesca**: o laço começa em `sfx_tail` e não lê nada, então o respingo e o sino da mordida não
  viram colheita ou carinho (D-28).
* **Prioridade** (`clip_for_sfx`): ferramentas 9; `Plant`/`Harvest` 8; `Milk`/`Shear` 7 (só se
  `swung`); `Care` 6; `Eat` 5; `Interact` (porta, moeda) 2. Mugido com o balde na mão sem golpe é
  carinho (teste `milking_shearing_and_petting_give_one_product_and_show_on_impact`).
* **Validade**: golpes só valem se a energia caiu (o regador, também se `water_charges` mudou). Um
  clipe inválido toca, mas sem partículas e sem fechar o portão
  (`a_swing_at_nothing_swings_but_costs_nothing_and_throws_nothing`).

## 3. A máquina de estados: o que `current` mostra

Um **one-shot** (golpe, plantio, colheita, comida, lançamento, captura) manda enquanto durar. Sem
ele, o estado da simulação escolhe um **laço**: `FishWait`/`FishBite`/`FishReel`, `Walk` ou `Idle`.
Uma troca de mapa em `observe` cancela o one-shot e as partículas pendentes e abre o portão.
`animator.rs`, `PlayerAnim::current` (comentário omitido):

```rust
        let (clip, frame) = if let Some(os) = self.oneshot.filter(|os| {
            let t = now - os.start;
            t < os.clip.duration() && !(moving && t > os.clip.impact_time() + 0.05)
        }) {
            extra.tier = os.tier;
            (os.clip, os.clip.frame_at(now - os.start))
        } else {
            self.oneshot = None;
            self.shown_item = None;
            match game.fishing.mode {
                FishingMode::WaitingBite => (Clip::FishWait, Clip::FishWait.frame_at(now)),
                FishingMode::BiteAlert => (Clip::FishBite, Clip::FishBite.frame_at(now)),
                FishingMode::Reeling => (Clip::FishReel, Clip::FishReel.frame_at(now)),
                _ if moving => (Clip::Walk, Clip::Walk.frame_at_phase(game.walk_anim / 4.5)),
                _ => {
                    extra.blink = now.rem_euclid(3.7) < 0.12;
                    (Clip::Idle, Clip::Idle.frame_at(now))
                }
            }
        };
```

* **Andar cancela o golpe só depois do impacto**: a confirmação da ação sempre aparece.
* **O nível da ferramenta fica congelado** em `OneShot.tier`: trocar a enxada de prata pelo machado
  no meio do golpe mantém a enxada de prata (`switching_tools_mid_swing_keeps_the_swing_and_its_tool`).
* **Piscada**: 0,12 s a cada 3,7 s, um campo de `Extra`; vira outro quadro no cache, não um shader.

Os aldeões (`actors.rs::sync_npcs`) usam `Walk` com `n.walk_anim / 3.6` ou `Idle` com o relógio
deslocado em `npc.id * 0.37`, para não respirarem em uníssono.

## 4. O portão de impacto e "um comando, um impacto"

Clicar com a enxada muda o `Game` **na hora**: o tile é arado e a energia cai no mesmo quadro. Se a
tela mostrasse isso na hora, a terra viraria antes de a enxada descer. Para evitar isso, o animador
usa `ImpactGate { until: f32 }`, com `closed(now) = now < until`.

`observe` faz `gate.until = now + impact` para clipes válidos com impacto, exceto `Interact`. Os
sistemas que mostram o mundo dinâmico consultam `gate.closed(...)` e pulam a atualização enquanto
ele está fechado: `sync_plots`, `sync_splat`, `sync_coop_eggs`, `sync_mine_props`, `sync_meadow`, e
a lã e a reação em `sync_animals`. A simulação não espera; só a apresentação atrasa.

```text
t (s)    0,000          0,035   0,085       0,175   0,210                0,445
quadro   pronto         erguer  antecipação borrão  IMPACTO  assentar …  fim
Game     arado, -2 energia ───────────────────────────────────────────────────►
portão   fechado ──────────────────────────────────┤ aberto
tela     grama          grama   grama       grama   terra arada + partículas
```

Se o jogador clicar três vezes em 0,1 s, quem resolve é `crates/cozy_hd2d/src/sim.rs`,
`HeldCommands::submit`:

```rust
    pub fn submit(&mut self, cmd: WorldCommand, game: &mut Game, anim: &mut PlayerAnim, gate: &mut ImpactGate, now: f32) {
        if !self.0.is_empty() || anim.impact_pending(now, gate) {
            anim.land_now(now, gate);
            self.0.push(cmd);
        } else {
            cmd.apply(game);
        }
    }
```

Se o impacto anterior ainda não aconteceu, `land_now` o antecipa para este quadro. As partículas
voam, o portão abre e o clipe pula para o quadro de impacto (`os.start = now - impact_time`). O
comando novo fica guardado e `dispatch` o executa no quadro seguinte. Nenhum clique se perde ou se
funde, e o atraso máximo é de um quadro. O teste
`rapid_commands_each_get_their_own_swing_impact_and_energy` verifica três golpes, três impactos em
ordem, cada um no seu tile, 6 de energia gasta e nenhuma espera maior que um quadro.

**Como os testes simulam o app.** `Rig::frame` (`animator_tests.rs`) refaz à mão a ordem da cadeia
do `Update`: comandos guardados (`dispatch`), comandos novos (`submit`), `tick` opcional,
`observe`, `take_due_impact`, leitura do portão, `pop_sfx` até esvaziar e `now += 1/60`. Não há
Bevy, janela nem GPU: é o benefício direto da arquitetura híbrida
([ADR 0002](../adr/0002-ecs-hibrido-simulacao-em-resource.md)). A verificação comum a toda ação
válida, `assert_one_clip_landing_on_impact`, exige um clipe só, partículas uma vez no tile certo e
o mundo fechado até o quadro `ceil(impact_time / DT)` (±1), quando ele abre.

## 5. Tempo: tabela de quadros, impacto e duração

Cada clipe é uma tabela `(u, hold)`: `u` (0..1) é o instante da curva contínua que o quadro mostra;
`hold`, quanto tempo ele fica na tela (s reais). A da enxada, em `Clip::frames`:

```text
Hoe/Axe/Pickaxe  (0.0,0.035) (0.15,0.05) (0.28,0.09) (0.39,0.035) (0.48,0.085) (0.58,0.06) (0.78,0.05) (1.0,0.04)
                  pronto      erguer      antecipação borrão       IMPACTO      assentar    recuperar ×2
```

`impact_time` soma os holds **antes** do índice de impacto; `duration` soma todos (calculado a
partir de `Clip::frames`):

```text
clipe              índice  impacto (s)                       duração (s)
Hoe/Axe/Pickaxe    4       0,035+0,05+0,09+0,035 = 0,210      0,445
Scythe             4       0,200                              0,420
Water              3       0,150                              0,520
Plant              3       0,180                              0,420
Harvest            3       0,170                              0,720
Care/Shear/Milk    2       0,120                              0,510
Interact           2       0,100 (não fecha o portão)         0,300
Cast               3       0,220 (vem da pesca, sem portão)   0,465
Idle (laço)        –       –                                  4 × 0,55 = 2,2
```

O borrão dura 0,035 s (~2 quadros a 60 Hz): quase não se vê, mas vende a velocidade. O teste
`tool_impact_lands_after_a_visible_anticipation` (`pixelart/mod.rs`) trava o impacto dos quatro
golpes em 0,15–0,3 s e a duração abaixo de 0,5 s. O D-22 fala em atraso "no máximo ~0,22 s"; pela
tabela, o maior impacto que fecha o portão é 0,21 s (o 0,22 s é do `Cast`, que não usa o portão).

`frame_at(t)` percorre a tabela subtraindo holds; laços dão a volta com `rem_euclid`, one-shots
param em `total - 1e-4` (último quadro). O andar usa `frame_at_phase(walk_anim / 4.5)`, que ignora
os holds: `walk_anim` cresce 9/s, a fase 2/s, ou seja, dois ciclos de 8 quadros por segundo
(62,5 ms por quadro). A 96 px/s (6 tiles/s), cada ciclo de duas passadas cobre 3 tiles. Aldeões:
6,5 / 3,6 ≈ 1,8 ciclo/s.

## 6. Do instante `u` à pose: coreografia contínua

`sample(clip, u, dir, extra)` devolve uma `Pose`. Ela tem mãos e pés como alvos de IK, inclinação
(`lean`), achatamento (`squash`), agachamento, cabeça, atraso do cabelo e a ferramenta. As
posições ficam em pixels de sprite no referencial do personagem (x direita, y cima, z frente).
O golpe de enxada em `sample` (comentários omitidos):

```rust
let (th, grip, smear) = if u <= 0.28 {
    let t = smooth(seg(u, 0.0, 0.28));
    (lerp(ready_th, raise, t), lerp3(ready, high, t), None)
} else if u <= 0.48 {
    let t = ease_in(seg(u, 0.28, 0.48));
    let th = lerp(raise, strike, t);
    let s = if u > 0.3 && u < 0.47 { Some(sagittal(deg(raise), 0.45).0) } else { None };
    (th, lerp3(high, low, t), s)
} else if u <= 0.58 {
    let t = seg(u, 0.48, 0.58);
    (strike + 5.0 * (t * std::f32::consts::PI).sin(), low, None)
} else {
    let t = ease_out(seg(u, 0.58, 1.0));
    (lerp(strike, ready_th, t), lerp3(low, ready, t), None)
};
```

```text
seg(u,a,b)  = clamp((u-a)/(b-a), 0, 1)  recorta o trecho a..b do clipe e o leva a 0..1
smooth(t)   = 3t² - 2t³                 sai e chega devagar (antecipação)
ease_in(t)  = t²                        acelera: o golpe ganha velocidade até o chão
ease_out(t) = 1 - (1-t)²                freia (recuperação)
th          ângulo do cabo em graus: 12 (pronto) → 118 (erguido) → -42 (impacto, abaixo do chão)
recuo       strike + 5·sin(π·t)         a ferramenta quica 5° e volta, entre u = 0,48 e 0,58
```

* O quadro de impacto amostra `u = 0.48`, fim do trecho `ease_in`: o golpe chega no ponto mais rápido.
* O quadro de borrão (`u = 0.39`) leva `smear_from`, o eixo erguido; o desenho pinta o rastro.
* As mãos seguem a ferramenta: `p.hand_r = grip`, `p.hand_l = grip - axis * 4.2`
  (teste `arms_follow_the_tool_through_the_swing`).
* O corpo usa envelopes `smooth(seg(u, a, b)) * (1 - seg(u, c, d))`: `up` estica na antecipação,
  `hit` achata e agacha no impacto (*squash & stretch*), `hair_lag` atrasa o cabelo (*follow-through*).

## 7. Da pose ao pixel: IK, projeção e camadas

`humanoid::solve` posiciona o tronco com fórmulas diretas e resolve braços e pernas com IK de dois
ossos. `crates/cozy_hd2d/src/pixelart/humanoid.rs`, `ik` (comentários omitidos):

```rust
fn ik(root: Vec3, target: Vec3, l1: f32, l2: f32, pole: Vec3) -> (Vec3, Vec3) {
    let to = target - root;
    let mut d = to.length();
    let reach = (l1 + l2) * 0.995;
    let dir = if d > 1e-4 { to / d } else { Vec3::NEG_Y };
    let end = if d > reach {
        d = reach;
        root + dir * reach
    } else {
        target
    };
    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d.max(1e-3))).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).sqrt();
    let mut perp = pole - dir * pole.dot(dir);
    if perp.length_squared() < 1e-5 {
        perp = Vec3::Z - dir * dir.z;
    }
    let perp = perp.normalize_or_zero();
    (root + dir * (l1 * cos_a) + perp * (l1 * sin_a), end)
}
```

```text
d      distância raiz→alvo em px, limitada a 99,5% de l1+l2 (o membro nunca fica 100% reto)
cos a  lei dos cossenos: ângulo, na raiz, entre o primeiro osso e a reta raiz→alvo
perp   o polo sem a parte paralela a dir (Gram-Schmidt): o lado para onde a junta dobra
junta  raiz + dir·l1·cos a + perp·l1·sin a
```

Os polos são escolhas de anatomia. Os joelhos usam `(0, 0, 1)` ± `0.15` em x, ou seja, para a
frente e um pouco para fora. Os cotovelos usam `(±0.7, -0.3, -1.0)`, para trás e para fora. É o
mesmo IK do nó *Two Bone IK* do Unreal ou do `TwoBoneIKConstraint` do Unity, só que roda na CPU para
gerar pixel art.

A projeção para as quatro direções (`View::p`) é ortográfica e fixa, com `cx = 32` e `FEET_Y = 63`:

```text
dir 0 (de frente):  tela = (cx - x, FEET_Y - y + 0,5·z)    y sobe; o que vem para a câmera desce
dir 1 (de costas):  tela = (cx + x, FEET_Y - y - 0,5·z)
dir 3 (direita):    tela = (cx + z, FEET_Y - y + 0,22·x)   de perfil a inclinação é menor
dir 2 (esquerda):   tela = (cx - z, FEET_Y - y - 0,22·x)
```

`render` pinta cada parte numa `Layer` 64×78 própria, contorna (`sel_outline`) e compõe (`over`)
de trás para a frente (algoritmo do pintor). Braços e ferramenta vão para `back` se a profundidade
for menor que -1,2 px, senão para `front`; a ferramenta fica sempre logo atrás da mão que a segura.
O sombreamento quantizado (`shade_index`) está em [11-PROCEDURAL-GENERATION](11-PROCEDURAL-GENERATION.md), seção 7.

## 8. Cache e envio para a GPU

Desenhar um quadro aloca e varre até 11 camadas 64×78, então `PlayerAnim::pixels` guarda num
`HashMap` cada `FrameKey { clip, frame, dir, extra }` (`frames_rendered` conta as vezes em que
desenhou). O jogador tem **uma** textura, reescrita só quando a chave muda. `animate_player`:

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

* **O `.clone()` é obrigatório**: o cache continua dono do `Vec<u8>` e `Image::data` quer o seu.
  São 64 × 78 × 4 = 19 968 bytes reenviados à GPU por troca de quadro (custo não medido).
* **A silhueta** vista através das paredes usa a mesma `player_image` e acompanha sozinha.
* **Os aldeões** fazem o contrário: um `StandardMaterial` por `(id, clip, frame, dir)`
  (`npc_material` em `actors.rs`) e só o *handle* é trocado. Sem upload, mais memória (não medido).

## 9. Partículas e vento: animação sem quadros

**Partículas.** São entidades com `FxParticle`; `spawn_fx` sorteia direção e tamanho por um hash
inteiro do índice e do tempo, e `update_fx_particles` integra com Euler explícito: gravidade de
9 unidades/s², quique em `y = 0.03` com 25% da velocidade vertical e 40% da horizontal, e escala
que encolhe nos últimos 35% da vida.

**Vento.** Não passa pela CPU. Copas, prado, culturas e mato usam um `WindMaterial`, cujo vertex
shader desloca cada vértice por senoides do tempo e da posição no mundo. O Rust só escolhe os
parâmetros, gravados uma vez quando o material é criado:

```text
material             strength                speed (rad/s)  anchor_y  height_scale  teto em X (bend = 2,25)
copa de árvore       0,085                   1,55           1,15      2,35          ≈ 0,19 tile
tufos do prado       0,065                   2,15           0,0       0,42          ≈ 0,15 tile
cultura, estágio 0   0,015                   2,1            0,05      0,95          ≈ 0,03 tile
cultura, estágio 1+  0,045                   2,1            0,05      0,95          ≈ 0,10 tile
mato/flor/capim      0,05 (0,015 no inverno) 2,1            0,05      0,95          ≈ 0,11 tile
```

Os valores vêm de `create_shared_materials` em `materials.rs` (copa e prado) e de `wind_sprite` em
`actors.rs` (culturas e mato). O 2,25 é o teto de `bend = h²` com `h` limitado a 1,5. Ele só é
atingido se a malha subir `1,5 × height_scale` acima de `anchor_y`, então plantas mais baixas
balançam menos. Cada termo do shader está em [10-SHADERS](10-SHADERS.md).

Compare com o 2D (`frame.rs`): `let sway = (((tick / 45) & 1) as i32) - 0;` alterna a árvore entre
duas posições a cada 45 chamadas de `tick`, num ritmo que depende da taxa de quadros. No HD-2D, a
GPU calcula uma onda contínua em segundos, com fase diferente por planta.

## Armadilhas e decisões

* **Mudar um `hold` muda a jogabilidade percebida**: `impact_time` sai da tabela, então alongar a
  antecipação atrasa partículas, portão e terra arada.
* **A ordem da cadeia faz parte do contrato.** `observe` precisa ver o `Game` depois de
  `step_simulation` e a fila de sons antes de `update_audio`. Os `sync_*` com portão vêm depois de
  `animate_player` ([ADR 0003](../adr/0003-update-serial-encadeado.md)).
* **O portão segura só a cena.** O `Game` já mudou; quem ler `sim.game` sem consultar o portão
  mostra o estado novo antes do impacto. É uma convenção dos `sync_*`, não do sistema de tipos.
* **`walk_anim` não mede distância.** Cresce `dt * 9.0` sempre que há tecla de movimento, mesmo com
  o jogador parado contra uma parede ou acelerado pelo bônus de velocidade (`tick.rs`). O
  comentário de `frame_at_phase` promete pés que "não patinam", e isso só vale na velocidade
  normal e sem obstáculo.
* **Conversão saturante (AUD-16, corrigido).** O 2D usa `(self.walk_anim as u8) & 3`, e em Rust
  `f32 as u8` **satura** em 255 em vez de dar a volta. Com o contador crescendo sem limite, depois
  de ~28 s andando sem soltar a tecla (255 / 9) o quadro ficava preso em `255 & 3 = 3` (aldeões em
  ~39 s; a fase dos animais também crescia sem limite). A correção foi na origem, não no
  desenho: `advance_phase(fase, delta, período)` mantém a fase em (0, período], com o período
  múltiplo dos ciclos de quadros. O teste `a_long_walk_keeps_cycling_the_walk_frames` simula 60 s
  de caminhada a 60 Hz sem janela nem GPU. Regra geral: contador de animação que cresce para
  sempre precisa de volta (`rem_euclid`, `wrapping_add`) antes de qualquer `as` inteiro.
* **Derivar eventos de diferenças é frágil.** Um som novo que reutilize `SFX_HOE`, ou uma ação que
  gaste energia sem mexer em `swing_timer`, muda o que o animador entende. O D-22 aceita essa
  fragilidade em troca de não tocar no `Game` nem no save
  ([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)).
* **Pixel art gerada por código** ([ADR 0008](../adr/0008-arte-e-audio-gerados-por-codigo.md),
  D-21): um quadro novo é uma linha na tabela, não um PNG; o preço é CPU no primeiro uso.

## Exercícios (opcionais)

1. **Antecipação longa.** Em `pixelart/anim.rs:Clip::frames`, troque o hold do terceiro quadro da
   enxada de `0.09` para `0.2`. Rode `cargo test -p fazendinha_cozy_hd2d tool_impact`. O teste
   falha com `Hoe impact at 0.32…`. Os testes de `animator` devem continuar passando, porque leem
   `impact_time()` em vez de números fixos. Desfaça voltando a `0.09`.
2. **Sem antecipar o impacto.** Em `sim.rs:HeldCommands::submit`, comente
   `anim.land_now(now, gate);` e rode `cargo test -p fazendinha_cozy_hd2d rapid_commands`. Espere a
   falha `a command waited 2 frames`, porque o segundo clique só roda dois quadros depois. Desfaça
   removendo o comentário.
3. **Piscada exagerada.** Em `animator.rs:PlayerAnim::current`, troque `< 0.12` por `< 1.5`. Parado
   no jogo, o fazendeiro fica de olhos fechados cerca de 40% do tempo (1,5 s a cada 3,7 s), e nada
   mais muda. Desfaça.
4. **Pés patinando.** Em `actors.rs:sync_npcs`, troque `n.walk_anim / 3.6` por `/ 7.2`: os aldeões
   dão metade dos passos para a mesma distância e parecem deslizar. Desfaça.
5. **Sombra que não balança.** Em `materials.rs:create_shared_materials`, mude o `strength` de
   `tree_canopy_wind` de `0.085` para `0.4`. As copas balançam muito, mas a sombra no chão deve
   ficar parada, porque a extensão não troca o shader de prepass (deduzido do código, não
   observado; ver [10-SHADERS](10-SHADERS.md)). Desfaça.

## Próxima leitura

* [08-RENDERING-PIPELINE](08-RENDERING-PIPELINE.md): o quad do jogador e os materiais na cena 3D.
* [10-SHADERS](10-SHADERS.md): o vento termo a termo.
* [15-GAMEPLAY-SYSTEMS](15-GAMEPLAY-SYSTEMS.md): as regras que produzem os eventos lidos aqui.
* [DECISIONS](../hd2d-full-world/DECISIONS.md) (D-21–D-23, D-28), [VISUAL_UPGRADE](../hd2d-full-world/VISUAL_UPGRADE.md).

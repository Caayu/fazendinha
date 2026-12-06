# 05 · Entrada e movimento: da tecla ao passo do jogador

> Pré-requisitos: [01-GAME-LOOP](01-GAME-LOOP.md), [04-SIMULATION](04-SIMULATION.md). Tempo de leitura: ~30 min.

## O que você vai aprender

* Os dois tipos de entrada do `Game`: **estado** (`input_mask`) e **comandos** (`press_interact`,
  `press_action`, `click_world`), e como o 2D (DOM) e o HD-2D (Bevy) chegam a eles.
* As camadas de entrada do HD-2D (`ui_pointer_system`, `cursor_over_ui`, `click_consumed`) e o
  picking pelo plano `Y = 0`.
* O movimento do jogador: velocidade, diagonal normalizada, deslize em paredes, bônus.

Nos trechos, comentários do código foram omitidos e `// …` marca linhas de código puladas.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [web/app.js](../../web/app.js) | `updateInputMask`, `keydown`/`keyup`/`blur`, `eventToPixel`, `mousedown` do canvas |
| [src/wasm_api.rs](../../src/wasm_api.rs) | `set_input`, `set_hover_pixel`, `click_canvas`, `press_interact`, `press_action` |
| [src/commands.rs](../../src/commands.rs) | `press_interact`, `press_action`, `click_world`, `click_target`, `npc_at_click` |
| [crates/cozy_hd2d/src/ui/mod.rs](../../crates/cozy_hd2d/src/ui/mod.rs) | `ui_pointer_system`, `UiBlocker`, `TouchGesture` |
| [crates/cozy_hd2d/src/sim.rs](../../crates/cozy_hd2d/src/sim.rs) | `update_hover`, `gameplay_input`, `WorldCommand`, `HeldCommands` |
| [src/world/tick.rs](../../src/world/tick.rs) | bloco "movimento do jogador" dentro de `Game::tick` |
| [src/world/movement.rs](../../src/world/movement.rs) | `try_move_player`, `front_tile` |
| [docs/adr/0005](../adr/0005-picking-raio-plano-y0.md) | picking por raio contra o plano do chão |

## 1. Estado × comando

O `Game` recebe entrada de duas maneiras, e entender a diferença evita metade dos bugs de controle:

```text
ESTADO (nível)                                    COMANDO (borda)
"W está apertado agora"                           "E foi apertado agora"
input_mask: u8 e fishing.reel_hold, lidos no tick método chamado uma vez: press_interact()
vale enquanto a tecla estiver baixa               acontece na hora, fora do tick
andar, segurar a linha de pesca                   falar, usar ferramenta, clicar no mundo

input_mask: bit 0 (1) = cima, bit 1 (2) = baixo, bit 2 (4) = esquerda, bit 3 (8) = direita
            W + D → 0b1001 = 9;  nenhuma → 0
```

Uma máscara de bits atravessa a fronteira JS ↔ WASM como um único `u8` e torna combinações como
"cima + direita" naturais: `mask |= 4` liga o bit, `(mask & 4) != 0` testa.

## 2. Jogo 2D: eventos do DOM → `Game`

O navegador entrega eventos a qualquer momento entre dois quadros. O `app.js` mantém um `Set` das
teclas seguradas e recalcula a máscara a cada mudança ([web/app.js](../../web/app.js)):

```js
  function updateInputMask() {
    let mask = 0;
    if (keys.has("KeyW") || keys.has("ArrowUp")) mask |= 1;
    if (keys.has("KeyS") || keys.has("ArrowDown")) mask |= 2;
    if (keys.has("KeyA") || keys.has("ArrowLeft")) mask |= 4;
    if (keys.has("KeyD") || keys.has("ArrowRight")) mask |= 8;
    if (wasm) wasm.set_input(mask);
  }
```

`e.code` identifica a **posição** da tecla (no AZERTY, `KeyW` é a tecla do Z), então W/A/S/D
funciona em qualquer layout. Quando a janela perde o foco, o `keyup` nunca chega; por isso:

```js
  window.addEventListener("blur", () => {
    reelByKey = false;
    reelByMouse = false;
    updateReelHold();
    keys.clear();
    updateInputMask();
  });
```

Sem isso, o jogador andaria sozinho depois de um Alt+Tab. Comandos vão direto: `E` (com
`!e.repeat`, contra a repetição automática do teclado) chama `wasm.press_interact()`; `Espaço` chama
`wasm.press_action()`, ou segura a linha quando `fishing_mode() === 3` (`Reeling`).

**Mouse.** O canvas tem 480 × 270 pixels lógicos mas é exibido esticado, com faixas pretas quando a
proporção da janela não é 16:9. `eventToPixel` desfaz isso:

```text
aspecto = 480 / 270 = 16/9
se caixa mais larga que 16:9:  drawW = altura·16/9,  offX = (largura − drawW)/2,  drawH = altura
senão:                         drawH = largura·9/16, offY = (altura − drawH)/2,   drawW = largura
sx = ⌊(clientX − left − offX) / drawW · 480⌋        sy = ⌊(clientY − top − offY) / drawH · 270⌋
```

Depois o Rust soma a posição da câmera para ir de tela a mundo ([src/wasm_api.rs](../../src/wasm_api.rs)):

```rust
#[no_mangle]
pub extern "C" fn click_canvas(sx: i32, sy: i32, right_click: u8) {
    let g = game();
    let (cx, cy) = g.camera_pos();
    g.click_world((sx + cx) as f32, (sy + cy) as f32, right_click != 0);
}
```

`camera_pos` ([src/render/frame.rs](../../src/render/frame.rs)) centraliza o jogador e prende a
câmera nas bordas do mapa (`clamp(0, largura_do_mapa − 480)`); `set_hover_pixel` faz a mesma soma e
`>> 4` para saber o tile sob o cursor. O jogo 2D não trata toque: a entrada é teclado e mouse.

## 3. Os comandos dentro do `Game`

Todos vivem em [src/commands.rs](../../src/commands.rs) e começam respeitando as janelas modais:

```rust
    pub fn press_action(&mut self) {
        if self.modal_open() {
            return;
        }
        let (ftx, fty) = self.front_tile();
        self.use_active_item(ftx, fty);
    }
```

`press_interact` faz o contrário: se houver janela aberta, **fecha** a de cima (resumo da manhã →
diálogo → loja → cozinha) e só sem nenhuma chama `interact()`. `click_world` converte pixels em
tile e dá prioridade a personagens:

```rust
    pub fn click_world(&mut self, wx: f32, wy: f32, right_click: bool) {
        if self.modal_open() {
            return;
        }
        let tx = (wx.floor() as i32) >> 4;
        let ty = (wy.floor() as i32) >> 4;

        if let Some(i) = self.npc_at_click(wx, wy) {
```

Ordem: aldeão sob o clique (loja, presente ou conversa) → animal sob o clique (ferramenta de
cuidado ou interação) → botão direito interage / botão esquerdo usa o item no tile. `>> 4` é a
divisão inteira por 16 (pixels → tile); o `floor()` antes garante que `-0,5` vire o tile `-1`.

O alcance é decidido por `click_target`: até 2 tiles do jogador em cada eixo (4 com a vara de
pesca), um quadrado de 5 × 5 (ou 9 × 9) tiles centrado nele:

```rust
        let reach = if held == ITEM_FISHING_ROD { 4 } else { 2 };
        if (tx - ptx).abs() <= reach && (ty - pty).abs() <= reach {
            Some((tx, ty))
        } else {
            None
        }
```

## 4. HD-2D: camadas de entrada

No Bevy a entrada não chega por eventos soltos: antes do `Update` o Bevy preenche recursos como
`ButtonInput<KeyCode>`, `ButtonInput<MouseButton>` e `Touches`, e os sistemas os consultam com
`just_pressed` (borda) ou `pressed` (nível). A cadeia do `Update` (capítulo [01](01-GAME-LOOP.md))
garante a ordem: **UI → `update_hover` → `gameplay_input` → `step_simulation`**.

### 4.1 A UI fala primeiro

`ui_pointer_system` ([crates/cozy_hd2d/src/ui/mod.rs](../../crates/cozy_hd2d/src/ui/mod.rs))
descobre a camada mais alta sob o ponteiro. Painéis e cartões são `UiBlocker(camada)`, botões têm
`UiButton.layer`; confirmação (2) > painel (1) > HUD (0) > mundo:

```rust
    let mut top: Option<u8> = None;
    for (b, rel, vis) in &blockers {
        if vis.get() && rel.cursor_over() {
            top = Some(top.map_or(b.0, |t| t.max(b.0)));
        }
    }
    for (_, b, rel, vis, _) in &buttons {
        if vis.get() && rel.cursor_over() {
            top = Some(top.map_or(b.layer, |t| t.max(b.layer)));
        }
    }
    ui.cursor_over_ui = top.is_some();
    ui.click_consumed = false;
```

Mais adiante, `if ghost || ((mouse_click || finger_down.is_some()) && top.is_some())` liga
`ui.click_consumed = true`: um clique sobre qualquer nó da UI, mesmo um botão desabilitado, não vai
ao mundo. Os dois *flags* são o recado da UI para os sistemas que rodam depois; sem eles, clicar na
hotbar também usaria a ferramenta no chão atrás dela. Botões não mudam o `Game` aqui: enfileiram uma
`Action` em `PendingActions`, que `apply_actions` executa em seguida.

**Toque.** O mouse clica ao pressionar; o dedo dispara o botão **ao levantar sem ter arrastado**
(`DRAG_START_PX = 10.0` px lógicos) e arrastar rola a lista (D-18). O clique de mouse "fantasma" que
telas de toque geram é ignorado (`ghost`) até `GHOST_CLICK_SECS = 0.5` s depois de o dedo sair.

### 4.2 O ponteiro vira um tile: `update_hover`

O cursor (ou o primeiro dedo: "o dedo vence o cursor", D-15) gera um raio da câmera, intersectado
com o chão `Y = 0` ([crates/cozy_hd2d/src/sim.rs](../../crates/cozy_hd2d/src/sim.rs)):

```rust
        if let Some(pos) = touches.first_pressed_position().or_else(|| window.cursor_position()) {
            if let Ok(ray) = camera.viewport_to_world(cam_tf, pos) {
                if let Some(d) = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y)) {
                    let hit = ray.get_point(d);
                    hover.cursor_sim = Some(world_to_sim(hit));
                }
            }
        }
```

```text
raio P(t) = O + t·D;   plano y = 0   →   t = −O.y / D.y   (sem acerto se D.y ≈ 0 ou t < 0)
ponto no chão (unidades de mundo) = O + t·D;   pixels da simulação = (X·16, Z·16)
```

A dedução completa, as alternativas (raycast em malhas, ids na GPU) e o limite da ideia (não há
relevo andável) estão no [ADR 0005](../adr/0005-picking-raio-plano-y0.md). Depois o sistema decide
o tile da retícula:

```rust
    if ui.mouse_mode && !ui.cursor_over_ui {
        if let Some(t) = cursor_tile.filter(|t| inside(*t)) {
            hover.tile = Some(t);
            hover.in_reach = game.click_target(t.0, t.1).is_some();
            game.hover_tx = t.0;
            game.hover_ty = t.1;
            return;
        }
    }
    let front = game.front_tile();
```

Com o mouse, a retícula segue o cursor e fica vermelha fora do alcance (`in_reach == false`); com o
teclado (`mouse_mode` vira `false` ao apertar W/A/S/D, setas ou Espaço), ela mostra o tile à frente.

### 4.3 O mundo: `gameplay_input`

`gameplay_input` zera tudo se a janela perdeu o foco (`WindowFocused`), aplica a prioridade do
`Esc` (confirmação, depois painel, modal da simulação e, por último, pausa), trata atalhos e só
então olha o mundo:

```rust
    let world = ui.panel.is_none() && !ui.cursor_over_ui && !ui.click_consumed && !game.modal_open();
    if world && !reeling {
        if left_pressed {
            ui.mouse_mode = true;
            if game.fishing.mode != FishingMode::Idle {
                let (fx, fy) = game.front_tile();
                game.use_active_item(fx, fy);
            } else if let Some((wx, wy)) = hover.cursor_sim {
                let tile = ((wx.floor() as i32) >> 4, (wy.floor() as i32) >> 4);
                if game.click_target(tile.0, tile.1).is_some() || character_under(game, wx, wy) {
                    submit(WorldCommand::Click { wx, wy, right: false }, game);
                }
            }
        }
```

`left_pressed` é `mouse.just_pressed(MouseButton::Left) || touches.any_just_pressed()`: um toque é
um clique esquerdo. Diferença para o 2D: lá, um clique fora do alcance chega a `use_active_item`,
que troca o alvo pelo tile à frente; aqui ele **não faz nada** — a retícula vermelha já avisou
(D-04). `character_under` usa os `Game::npc_at_click`/`animal_at_click` do núcleo, então os dois
frontends concordam sobre o que está sob o cursor.

`submit` passa por `HeldCommands` (D-28): se o golpe anterior ainda não "aterrissou" na animação, o
impacto dele é antecipado e o comando novo espera um quadro — um comando, um impacto:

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

Por fim, a máscara de direções, montada do zero a cada quadro e bloqueada sob painéis e modais:

```rust
    let mut mask = 0u8;
    if ui.panel.is_none() && !game.modal_open() {
        if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
            mask |= 1;
        }
        // …
        if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
            mask |= 8;
        }
    }
    game.input_mask = mask | scripted;
```

`scripted` são bits injetados pelo benchmark (`SimResource::scripted_mask`). Andar é só pelo
teclado: não há joystick virtual nem "toque para andar"; a jornada automática anda injetando
W/A/S/D ([06](06-COLLISION-AND-NAVIGATION.md#6-a-única-busca-de-caminho-bfs-na-jornada)).

## 5. O movimento do jogador

Dentro de `Game::tick`, sem janela modal e sem pesca em andamento
([src/world/tick.rs](../../src/world/tick.rs)):

```rust
                let mut dx = 0.0f32;
                let mut dy = 0.0f32;
                if (self.input_mask & 1) != 0 {
                    dy -= 1.0;
                    self.pdir = 1;
                }
                // …
                if dx != 0.0 || dy != 0.0 {
                    let len = (dx * dx + dy * dy).sqrt();
                    let speed = if self.buff_active(BUFF_SPEED) { 110.4 } else { 96.0 };
                    let vx = (dx / len) * speed * dt;
                    let vy = (dy / len) * speed * dt;
                    self.walk_anim = advance_phase(self.walk_anim, dt * 9.0, WALK_ANIM_PERIOD);

                    self.try_move_player(vx, 0.0);
                    self.try_move_player(0.0, vy);
                    self.check_warps();
                } else {
                    self.walk_anim = 0.0;
                }
```

**Direção como vetor.** `(dx, dy)` ∈ {−1, 0, 1}²; `y` cresce para o sul ("cima" é `dy = −1`) e
teclas opostas se anulam (W + S → `dy = 0`).

**Normalização da diagonal.**

```text
v = (d / |d|) · velocidade · dt          |d| = √(dx² + dy²)
reto:      |d| = 1   → 96 px/s no eixo
diagonal:  |d| = √2  → 96/√2 ≈ 67,9 px/s em cada eixo, 96 px/s no total
sem normalizar, a diagonal andaria 96·√2 ≈ 135,8 px/s (41 % mais rápido)
96 px/s = 6 tiles/s;  a 60 FPS, 1,6 px por quadro
```

**Bônus de velocidade.** Com `BUFF_SPEED` ativo (pão da cozinha, nota "Caminhe 15% mais rápido" em
`src/cooking.rs`) a velocidade vira 110,4 = 96 × 1,15. O bônus dura `buff_minutes` minutos de
jogo (capítulo [01](01-GAME-LOOP.md)). Andar **não gasta energia**: nem `tick.rs` nem `movement.rs`
tocam `energy`; quem gasta são ferramentas, mineração e pesca.

**Para onde olha.** Cada `if` grava `pdir` (0 baixo, 1 cima, 2 esquerda, 3 direita) e o último
vence: na diagonal W + D o jogador olha para a direita. `front_tile` usa `pdir` para achar o tile à
frente — o alvo de Espaço e E.

**Deslizar nas paredes.** O passo é tentado **um eixo de cada vez**:

```rust
    pub(super) fn try_move_player(&mut self, dx: f32, dy: f32) {
        let nx = self.px + dx;
        let ny = self.py + dy;
        match self.actor_blocker(self.map, (self.px, self.py), (nx, ny), 5.0, (7.0, 6.0), None, None, false) {
            None => {
                self.px = nx;
                self.py = ny;
            }
            Some(b @ (Blocker::Animal(_) | Blocker::Npc(_))) => {
                self.traffic.player_bump = match self.traffic.player_bump {
                    Some((prev, x, y)) if prev == b => Some((b, x + dx, y + dy)),
                    _ => Some((b, dx, dy)),
                };
            }
            Some(_) => {}
        }
    }
```

Na diagonal contra uma parede ao norte, o passo em `y` é bloqueado e o em `x` passa: o jogador
escorrega ao longo da parede a 67,9 px/s (a componente já normalizada); testando os dois eixos
juntos, qualquer encostada o pararia. Bater num animal ou aldeão não empurra ninguém: só registra o
esbarrão (`player_bump`, somando os eixos quando é o mesmo personagem), e o personagem decide dar
passagem ([06](06-COLLISION-AND-NAVIGATION.md)). Por fim, `check_warps` testa portas e saídas.

## Armadilhas e decisões

* **Foco perdido.** Os dois frontends zeram a máscara e o "segurar" da pesca (`blur` no 2D,
  `WindowFocused` no HD-2D). Um frontend novo precisa fazer o mesmo.
* **Clique fora do alcance diverge entre frontends.** O 2D age no tile à frente (comportamento de
  `use_active_item`); o HD-2D ignora (D-04). Mudar `use_active_item` muda o 2D.
* **Ordem UI → mundo** impede o clique duplo na hotbar ([ADR 0003](../adr/0003-update-serial-encadeado.md));
  o picking pressupõe chão plano em `Y = 0` ([ADR 0005](../adr/0005-picking-raio-plano-y0.md)).
* **Teste por eixo** só confere o destino de cada passo; `player_cannot_cut_through_an_animals_corner`
  fixa que, mesmo assim, ninguém entra num animal pela diagonal.
* **Normalizar antes de colidir** deixa o deslize diagonal mais lento que o reto; para velocidade
  cheia ao deslizar, seria preciso redistribuir o vetor depois da colisão.

## Exercícios (opcionais)

1. **Sem normalização.** Em `Game::tick`, troque `let len = (dx * dx + dy * dy).sqrt();` por
   `let len = 1.0f32;`. Ande na diagonal no 2D e compare com uma linha reta: ~41 % mais rápido.
   Desfaça voltando a linha original.
2. **Sem deslize.** Em `Game::tick`, troque as duas chamadas por uma só,
   `self.try_move_player(vx, vy);`. Encoste numa cerca andando na diagonal: o jogador para em vez de
   escorregar. Desfaça.
3. **Máscara na mão.** Num teste em `src/commands.rs`: `let mut g = Game::new(); g.input_mask = 9;`
   e `g.tick(0.05)` uma vez. Confira `g.pdir == 3`, `px` cerca de 3,39 px maior e `py` 3,39 px menor
   (67,9 × 0,05; a grama em volta da posição inicial está livre).
4. **Camadas.** No HD-2D, abra a mochila (`I`) e clique no mundo atrás dela: nada acontece. Ache em
   `gameplay_input` qual dos quatro termos de `world` barrou o clique.

## Próxima leitura

[06-COLLISION-AND-NAVIGATION](06-COLLISION-AND-NAVIGATION.md): o que `actor_blocker` testa e como
animais e aldeões se movem.

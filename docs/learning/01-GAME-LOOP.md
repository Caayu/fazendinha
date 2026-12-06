# 01 · O laço de jogo: dois frontends, um `Game::tick`

> Pré-requisitos: [00-START-HERE](00-START-HERE.md). Tempo de leitura: ~25 min.

## O que você vai aprender

* Os dois laços de jogo do Fazendinha (`requestAnimationFrame` no 2D, o `App` do Bevy no HD-2D) e
  como ambos chamam o mesmo `Game::tick(dt)`.
* O tempo da simulação: `dt` variável e limitado, 7 minutos de jogo por segundo real, pausa por
  modal, desmaio às 02:00.
* *Timestep* variável × fixo, e o que o projeto realmente usa.

Nos trechos, comentários do código foram omitidos e `// …` marca linhas de código puladas.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [web/app.js](../../web/app.js) | `boot` e `frame` (fim do arquivo): o laço do jogo 2D |
| [src/wasm_api.rs](../../src/wasm_api.rs) | `tick_game`, `render_frame`, `pop_sfx` |
| [src/world/tick.rs](../../src/world/tick.rs) | `Game::tick`: limite do `dt`, relógio, pausa, desmaio |
| [src/commands.rs](../../src/commands.rs) | `Game::modal_open`: o que pausa o relógio |
| [crates/cozy_hd2d/src/main.rs](../../crates/cozy_hd2d/src/main.rs) | `main`: janela, `PresentMode`, `add_systems(Update, …)` |
| [crates/cozy_hd2d/src/sim.rs](../../crates/cozy_hd2d/src/sim.rs) | `step_simulation`: o `tick` chamado pelo Bevy |
| [crates/cozy_hd2d/src/recorder.rs](../../crates/cozy_hd2d/src/recorder.rs) | `time_step`: o único passo fixo do projeto (gravação de vídeo) |
| [src/world/calendar.rs](../../src/world/calendar.rs) | `advance_day`: o que acontece quando o dia vira |

## 1. Anatomia de um laço de jogo

Todo jogo em tempo real repete, dezenas de vezes por segundo, o mesmo ciclo:

```text
entrada (teclas, mouse) ──► atualizar o mundo por dt segundos (Game::tick) ──► desenhar ──► (próximo quadro)
```

`dt` (*delta time*) é quanto tempo real passou desde o quadro anterior, em segundos. A regra de ouro
é: **tudo que se move multiplica a velocidade por `dt`**. Assim o jogador anda 96 pixels da
simulação por segundo, seja a tela de 60 Hz (`dt ≈ 0,0167 s`, 1,6 px por quadro) ou de 120 Hz
(`dt ≈ 0,0083 s`, 0,8 px por quadro).

No Fazendinha a etapa do meio é **uma única função** do núcleo, `Game::tick(dt)`, e os dois
frontends só cuidam da entrada e do desenho
([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)).

## 2. O laço do jogo 2D: `requestAnimationFrame`

O navegador chama a função passada a `requestAnimationFrame` uma vez antes de cada repintura da
tela (normalmente na taxa do monitor) com o carimbo de tempo `ts`, em milissegundos. A função
agenda a si mesma de novo no fim, formando o laço. Em [web/app.js](../../web/app.js), dentro de
`boot`:

```js
    let lastTs = performance.now();
    let uiTimer = 0;

    function frame(ts) {
      const dt = Math.min(0.05, (ts - lastTs) / 1000);
      lastTs = ts;

      if (!gameStarted || menuMode) {
        requestAnimationFrame(frame);
        return;
      }
      wasm.tick_game(dt);
```

Três detalhes importam:

* `(ts - lastTs) / 1000` converte milissegundos em segundos; `Math.min(0.05, …)` impede um `dt`
  gigante quando a aba volta do segundo plano (o navegador pausa o `requestAnimationFrame` em abas
  escondidas).
* `lastTs = ts` é atualizado **antes** do teste de menu: enquanto o menu de pausa está aberto o laço
  continua girando sem chamar `tick_game`, e ao voltar o `dt` é o de um quadro só.
* Com `menuMode` ativo nada da simulação anda — nem relógio, nem animais. É a pausa "total".

O resto do quadro esvazia a fila de sons e desenha:

```js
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

Depois vêm o widget de pesca, a sincronização do HUD a cada ~0,12 s (`uiTimer += dt`; o DOM não
precisa de 60 atualizações por segundo) e o `requestAnimationFrame(frame)` que fecha o laço.

Do lado Rust, as duas exportações são finas — a regra está toda no `Game`
([src/wasm_api.rs](../../src/wasm_api.rs)):

```rust
#[no_mangle]
pub extern "C" fn tick_game(dt: f32) {
    game().tick(dt);
}

#[no_mangle]
pub extern "C" fn render_frame() -> *const u32 {
    let g = game();
    g.render();
    g.fb.as_ptr()
}
```

`render_frame` desenha por software no `Vec<u32>` `Game::fb` (480 × 270 = 129 600 pixels) e devolve
o endereço dele na memória linear do WebAssembly. O JS cria uma *visão* de
`480 × 270 × 4 = 518 400` bytes sobre esse endereço — sem copiar — e a entrega a `putImageData`.
Funciona porque `rgba()` em [src/render/mod.rs](../../src/render/mod.rs) empacota o vermelho no
byte baixo (`(r as u32) | ((g as u32) << 8) | …`) e o WebAssembly é *little-endian*: na memória os
bytes ficam R, G, B, A, a ordem que `ImageData` espera. A ponte JS ↔ WASM é o assunto de
[14-WEBASSEMBLY](14-WEBASSEMBLY.md); o renderizador, de [08-RENDERING-PIPELINE](08-RENDERING-PIPELINE.md).
Teclas e cliques chegam por `addEventListener` a qualquer momento entre dois quadros
([05](05-INPUT-AND-MOVEMENT.md)), mas o mundo só avança dentro de `frame`.

## 3. O laço do HD-2D: o `App` do Bevy

No Bevy você não escreve o laço: `App::run()` é o laço. A cada quadro o Bevy executa o schedule
`Main`, que roda em ordem `First`, `PreUpdate`, `Update`, `PostUpdate` e `Last` (entre outros); a
entrada do teclado e do mouse é lida para `ButtonInput` antes do `Update`, e a renderização acontece
depois. O projeto põe **toda a sua lógica de quadro no `Update`**.

A cadência dos quadros vem da janela ([crates/cozy_hd2d/src/main.rs](../../crates/cozy_hd2d/src/main.rs), `main`):

```rust
    let mut window = Window {
        // …
        present_mode: if launch.vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync },
        // …
    };
```

Com *vsync* (o padrão) o quadro espera a atualização do monitor; `--benchmark` desliga o vsync
para medir o máximo (`parse_launch_args`). Nas medições de
[PERFORMANCE.md](../hd2d-full-world/PERFORMANCE.md#desktop--resultados-por-cena) os quadros do
desktop duram 2–6 ms e são limitados pela CPU.

### A cadeia serial do `Update`

O `Update` inteiro é uma cadeia `.chain()` de seis grupos — o ciclo da seção 1, explícito:

```text
 1. UI ............ drive_warmup → record_frame_time → ui_scale_system → ui_pointer_system →
                    ui_scroll_system → menu_keys → apply_actions → import_picked_saves
 2. Mundo ......... recorder::drive_recorder → update_hover → gameplay_input → step_simulation →
                    autosave_system → save_on_close
 3. Cena .......... manage_scene
 4. Sincronização . sync_player → animate_player → update_fx_particles → sync_reticle → sync_npcs → …
 5. Apresentação .. update_camera → animate_scene_fx → update_lighting → update_ambience → update_audio
 6. HUD/automação . update_hud → update_fishing_widget → refresh_overlay → soak_probe →
                    drive_automation → drive_journey → recorder::capture_recorder
```

Em palavras: **entrada (grupos 1–2, até `gameplay_input`) → atualização (`step_simulation`) →
desenho (grupos 3–6)**. Por que cada aresta precisa estar nessa ordem — a UI consumir o clique antes
do mundo, o animador espiar a fila de sons antes de o áudio esvaziá-la — está em
[03-ECS-ARCHITECTURE, seção 7](03-ECS-ARCHITECTURE.md#7-a-cadeia-serial-do-update) e no
[ADR 0003](../adr/0003-update-serial-encadeado.md).

### `step_simulation`: o mesmo `tick`

Em [crates/cozy_hd2d/src/sim.rs](../../crates/cozy_hd2d/src/sim.rs):

```rust
pub fn step_simulation(time: Res<Time>, ui: Res<UiState>, mut sim: ResMut<SimResource>) {
    if ui.screen != Screen::Playing {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let minutes = sim.game.minutes;
    let (day, season) = (sim.game.day, sim.game.season);
    sim.game.tick(dt);
    if sim.clock_frozen && sim.game.day == day && sim.game.season == season {
        sim.game.minutes = minutes;
    }
}
```

Título ou pausa (`Screen` ≠ `Playing`) congelam tudo, como o `menuMode` do 2D. O `.min(0.1)` é
redundante hoje: o próprio `tick` limita a 0,05 s (seção 4). `clock_frozen` (tecla `P` com `--dev`)
desfaz só o avanço dos minutos: animais e moradores continuam andando.

## 4. O tempo dentro de `Game::tick`

O começo de `Game::tick` ([src/world/tick.rs](../../src/world/tick.rs)) concentra todas as decisões
de tempo:

```rust
    pub fn tick(&mut self, dt: f32) {
        self.tick_count = self.tick_count.wrapping_add(1);
        let dt = dt.clamp(0.0, 0.05);

        if self.toast_timer > 0.0 {
            self.toast_timer = (self.toast_timer - dt).max(0.0);
        }
        if self.swing_timer > 0.0 {
            self.swing_timer = (self.swing_timer - dt).max(0.0);
        }

        let paused_modal = self.modal_open();
```

### O limite de 50 ms

`dt.clamp(0.0, 0.05)` é a última palavra sobre o passo, valendo para os dois frontends (o JS já
limita a 0,05 e o Bevy a 0,1, mas quem decide é o núcleo). Dois efeitos:

```text
deslocamento máximo por tick = velocidade × 0,05 s
  jogador: 96 px/s  × 0,05 = 4,8 px   (bem menos que um tile de 16 px)

velocidade aparente do jogo = min(1, 0,05 × FPS)
  60 FPS → 1,0 (tempo real)    20 FPS → 1,0    10 FPS → 0,5 (câmera lenta)
```

* **Estabilidade:** nenhum passo atravessa um tile inteiro, então a colisão por amostragem de cantos
  do capítulo [06](06-COLLISION-AND-NAVIGATION.md) continua válida mesmo depois de uma travada.
* **Câmera lenta abaixo de 20 FPS:** se o quadro demora mais de 50 ms, o mundo avança só 50 ms. O
  jogo fica lento em vez de "pular". O limite inferior `0.0` descarta um `dt` negativo.

### O relógio de jogo

Logo depois, só se nenhuma janela modal da simulação estiver aberta:

```rust
        if !paused_modal {
            let prev_hour = (self.minutes as u32) / 60;
            self.minutes += dt * 7.0;
            self.buff_minutes = (self.buff_minutes - dt * 7.0).max(0.0);
            if self.buff_minutes == 0.0 { self.buff_kind = BUFF_NONE; }
            let new_hour = (self.minutes as u32) / 60;
            if new_hour != prev_hour {
                self.update_npc_schedules();
            }
            if self.minutes >= 1560.0 {
                self.fishing.mode = FishingMode::Idle;
                self.advance_day(true);
                return;
            }
```

`minutes` é a hora do dia em minutos de jogo: 360 = 06:00 (quando o dia começa, `Game::new` e
`advance_day`) e 1560 = 26 × 60 = 02:00 da madrugada seguinte.

```text
minutos de jogo por segundo real = 7
duração de um dia jogável        = (1560 − 360) / 7 = 171,4 s ≈ 2 min 51 s reais
uma hora de jogo                 = 60 / 7 ≈ 8,6 s reais
por quadro a 60 FPS              = 7 × (1/60) ≈ 0,117 min de jogo
```

* **Troca de hora → agendas.** `update_npc_schedules` roda só quando a parte inteira de
  `minutes / 60` muda: uma vez por hora de jogo, não a cada quadro. É um *evento derivado de
  estado*: o laço compara "antes" e "depois".
* **Bônus de comida** (`buff_minutes`) contam em minutos de jogo, no mesmo ritmo do relógio.
* **Desmaio às 02:00.** `advance_day(true)` vira o dia (pagamento, colheitas, animais — ver
  [04-SIMULATION](04-SIMULATION.md)) e acorda o jogador às 06:00 em casa com 3/4 da energia máxima;
  dormir na cama chama `advance_day(false)` (energia cheia). O `return` encerra o `tick` aqui:
  nada mais anda nesse quadro.

### A pausa por modal

"Modal" aqui é uma janela que pertence à **simulação** ([src/commands.rs](../../src/commands.rs)):

```rust
    pub fn modal_open(&self) -> bool {
        self.active_shop != 0
            || self.active_dialogue_npc >= 0
            || self.kitchen_open
            || !self.morning_summary.is_empty()
    }
```

Note o resumo da manhã: depois de `advance_day`, `morning_summary` fica preenchido, então o dia
novo começa **parado** até o jogador fechar o resumo. A tabela resume quem congela o quê:

| Situação | Relógio e bônus | Jogador e pesca | Animais, moradores, bichinhos, partículas | Avisos (`toast_timer`) |
|---|---|---|---|---|
| Jogando | anda | anda | anda | descem |
| Loja, diálogo, cozinha, resumo da manhã (`modal_open`) | **parado** | **parado** | anda | descem |
| Painéis do frontend (mochila, habilidades, atlas…) | anda | 2D: W/A/S/D seguem indo para `set_input`; HD-2D: máscara zerada | anda | descem |
| Menu de pausa / título (`menuMode`, `Screen` ≠ `Playing`) | parado | parado | parado | parados |

A linha dos painéis surpreende: eles não são `modal_open`, então **o dia continua passando com a
mochila aberta** nos dois jogos. O HD-2D só zera o movimento (`gameplay_input` monta a máscara de
direções apenas com `ui.panel.is_none() && !game.modal_open()`).

## 5. *Timestep* variável × fixo

Há duas maneiras clássicas de avançar uma simulação:

```text
VARIÁVEL (o que o Fazendinha faz)        FIXO COM ACUMULADOR
a cada quadro:                            a cada quadro:
    dt = agora − antes                        acc += agora − antes
    tick(min(dt, 0.05))                       enquanto acc >= PASSO:
    desenhar()                                    tick(PASSO); acc −= PASSO
                                              alfa = acc / PASSO
                                              desenhar(interpolando com alfa)
```

| | Variável (limitado) | Fixo + acumulador |
|---|---|---|
| Ticks por quadro | exatamente 1 | 0, 1 ou vários |
| Reprodutibilidade | depende da sequência de `dt` | mesma entrada → mesmo resultado em qualquer máquina |
| Física/colisão | passo muda a cada quadro | passo sempre igual, mais estável |
| Desenho | posição já é a do quadro | precisa interpolar entre dois estados para não "engasgar" |
| Complexidade | mínima | acumulador, interpolação, limite de "espiral da morte" |

Em outras engines: o Unity separa `Update` (`Time.deltaTime`, variável) de `FixedUpdate`
(`Time.fixedDeltaTime`, 0,02 s por padrão); o Unreal entrega `DeltaSeconds` ao `Tick` de cada ator
e usa *substepping* opcional na física; o Bevy oferece o schedule `FixedUpdate` (com
`Time<Fixed>`, 64 Hz por padrão).

**O que o projeto usa:** *timestep* **variável, limitado a 0,05 s, um `tick` por quadro**, nos dois
frontends. Não há `FixedUpdate` em `crates/cozy_hd2d` (procure: só aparece `ScalingMode::FixedVertical`,
que é da câmera). O passo fixo aparece em três lugares, todos fora do jogo normal:

* **Gravação de vídeo** (`--record`): `main` insere `recorder::time_step()`, que devolve
  `TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / FPS))` com `FPS = 30.0`
  ([crates/cozy_hd2d/src/recorder.rs](../../crates/cozy_hd2d/src/recorder.rs)). Não é um
  acumulador: o relógio do Bevy "mente" de propósito e cada quadro vale 1/30 s, por mais que demore
  para ser salvo em PNG.
* **Testes do núcleo:** `game.tick(0.05)` em laços (`src/world/movement.rs`), `DT = 1.0 / 60.0` em
  `src/world/traffic_tests.rs`.
* **Teste de determinismo** `shared_space_is_deterministic_and_ignores_the_frame_counter`: mesma
  sequência de `dt` e de teclas, mesmas posições, bit a bit.

Por que isso basta: é um jogo de fazenda sem física de corpos rígidos, sem rede e sem *replay*; as
velocidades são pequenas e o limite de 50 ms já garante passos curtos. O preço é que uma partida
real não é reproduzível entre máquinas — e há temporizadores que contam **quadros**, não segundos.
A fumaça das chaminés sai quando `self.tick_count % 28 == 0` (≈ 0,47 s a 60 FPS, ≈ 0,23 s a
120 FPS); o pulinho dos pardais usa `(self.tick_count + i as u32 * 13) % 90`; e as partículas de
clima, a cada 4 ticks, sorteiam a posição com o RNG do jogo:

```rust
        if !self.map.is_indoor() && self.tick_count.is_multiple_of(4) {
            let cam_x = self.camera_pos().0 as f32;
            let cam_y = self.camera_pos().1 as f32;
            let rx = cam_x + (self.rand_u32() % (SCREEN_W as u32)) as f32;
            let ry = cam_y + (self.rand_u32() % (SCREEN_H as u32)) as f32;
```

Isso faz a sequência aleatória do jogo inteiro depender de quantos quadros passaram ao ar livre
([04-SIMULATION](04-SIMULATION.md#4-o-rng-determinístico)).

## Armadilhas e decisões

* **Esquecer o `dt`.** Qualquer `x += velocidade` sem `* dt` roda duas vezes mais rápido num monitor
  de 120 Hz. Os contadores por `tick_count` acima são exemplos reais disso (cosméticos hoje).
* **Mexer no limite de 0,05 s.** Aumentar deixa passos maiores (o jogador a 96 px/s ainda não
  atravessa um tile com 0,1 s, mas qualquer velocidade nova precisa respeitar
  `velocidade × limite < 16 px`); diminuir faz o jogo entrar em câmera lenta mais cedo.
* **Uma só fonte de tempo para regras.** Regras usam o `dt` recebido pelo `tick`. Sistemas de
  apresentação do HD-2D que leem `Time` diretamente (por exemplo `autosave_system`, que soma
  `time.delta_secs()`) não passam pelo limite — o que está certo para eles, mas não para regras.
* **Pausar o mundo × pausar o relógio.** `modal_open` congela relógio e jogador, mas não os animais.
  Se uma regra nova precisar parar durante uma loja, ela tem de ficar dentro do `if !paused_modal`.
* **Custo do laço 2D** (desenho por software de 518 400 bytes por quadro): **não medido**.

## Exercícios (opcionais)

1. **Dia expresso.** Em `src/world/tick.rs`, `Game::tick`, troque `self.minutes += dt * 7.0;` por
   `dt * 70.0`. Rode o jogo 2D (`npm run build` e `npm start`): o dia agora dura ~17 s e você vê o
   desmaio e o resumo da manhã logo. Desfaça voltando para `7.0` (não use `git checkout` no
   arquivo: ele pode ter outras mudanças não commitadas).
2. **Quem manda no `dt`?** Em `web/app.js`, `frame`, troque `Math.min(0.05, …)` por
   `Math.min(0.5, …)`. Ponha um *breakpoint* no DevTools dentro de `frame` enquanto anda, espere 2 s
   e continue: o jogador não "teleporta". Explique pela seção 4 por que, e desfaça.
3. **Fixe a pausa num teste.** No `mod tests` de `src/commands.rs`, acrescente:

   ```text
   #[test]
   fn modal_freezes_the_clock_but_not_the_toast() {
       let mut g = Game::new();
       g.active_shop = 1;
       let (minutes, toast) = (g.minutes, g.toast_timer);
       for _ in 0..20 { g.tick(0.05); }
       assert_eq!(g.minutes, minutes);
       assert!(g.toast_timer < toast);
   }
   ```

   Rode `cargo test modal_freezes`; apague `g.active_shop = 1;` e veja o primeiro `assert` falhar.
   Remova o teste ao terminar.
4. **Relógio congelado, mundo vivo.** Rode o HD-2D com `--dev`, aperte `P` perto do pasto: a hora
   não muda, mas os animais seguem passeando. Ache em `step_simulation` a linha responsável.
5. **Contadores por quadro.** Liste em `src/world/tick.rs` todo uso de `tick_count` e classifique:
   depende da taxa de quadros? É regra ou cosmético? Esboce (sem implementar) como trocar a fumaça
   da chaminé por um acumulador em segundos.

## Próxima leitura

[02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md) para a linguagem; ou direto
[04-SIMULATION](04-SIMULATION.md) para ver o que acontece dentro do resto do `tick`.

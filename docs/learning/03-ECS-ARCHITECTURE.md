# 03 · ECS no Bevy 0.20 e a arquitetura híbrida do Fazendinha

> Pré-requisitos: [01-GAME-LOOP](01-GAME-LOOP.md), [02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md). Tempo de leitura: ~30 min.

## O que você vai aprender

* As peças do ECS do Bevy 0.20 (entidade, componente, recurso, sistema, consulta, filtro,
  `Commands`, mensagens, plugins) a partir do código de `crates/cozy_hd2d`.
* Por que o Fazendinha **não** modela a fazenda como entidades: a simulação é um `Game` em Rust
  puro guardado num recurso, e o ECS só cuida da apresentação.
* O que a cadeia serial do `Update` em `main.rs` garante, sistema a sistema.
* O padrão `sync_*` com assinaturas por hash, que atualiza só o que mudou.
* Quando valeria migrar regras para o ECS, e por que hoje não vale.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [crates/cozy_hd2d/src/main.rs](../../crates/cozy_hd2d/src/main.rs) | `App::new()`, `insert_resource`, `init_resource`, `add_systems(Startup/Update, ...)` |
| [crates/cozy_hd2d/src/sim.rs](../../crates/cozy_hd2d/src/sim.rs) | `SimResource`, `update_hover` (mensagens), `step_simulation` |
| [crates/cozy_hd2d/src/actors.rs](../../crates/cozy_hd2d/src/actors.rs) | componentes marcadores, `DynamicSync`, `fnv`, todos os `sync_*` |
| [crates/cozy_hd2d/src/animator.rs](../../crates/cozy_hd2d/src/animator.rs) | `animate_player` (consultas com `With`/`Without`), `ImpactGate` |
| [crates/cozy_hd2d/src/scene/mod.rs](../../crates/cozy_hd2d/src/scene/mod.rs) | `SceneEntity`, `manage_scene`, `Local<T>` em `animate_scene_fx` |
| [crates/cozy_hd2d/src/materials.rs](../../crates/cozy_hd2d/src/materials.rs) | `CozyMaterialsPlugin` (um plugin pequeno) |
| [crates/cozy_hd2d/src/warmup.rs](../../crates/cozy_hd2d/src/warmup.rs) | `WarmUpPlugin`: sistema no sub-app de renderização |
| [crates/cozy_hd2d/src/ui/screens.rs](../../crates/cozy_hd2d/src/ui/screens.rs) | `apply_actions`: fila de ações num recurso |

## 1. O vocabulário do ECS com peças reais

**Entidade** é só um identificador. **Componente** é um dado preso a ela. **Sistema** é uma função
comum cujos parâmetros dizem ao Bevy o que ela lê e escreve. **Recurso** é um dado global (um por
tipo).

Componentes do projeto vão de marcadores vazios a structs com dados
(`crates/cozy_hd2d/src/actors.rs`, tipos `MainCamera` e `PlayerSprite`):

```rust
#[derive(Component)]
pub struct MainCamera {
    pub viewport_height: f32,
    pub focus: Vec3,
}

#[derive(Component)]
pub struct PlayerSprite;
```

`PlayerSprite` não guarda nada: serve para **achar** a entidade do jogador numa consulta. Criar
uma entidade é passar uma tupla de componentes para `spawn` (`actors.rs`, função `setup_actors`):

```rust
    commands
        .spawn((Name::new("Player"), PlayerSprite, Mesh3d(quad.clone()), MeshMaterial3d(player_mat.clone()), NotShadowCaster, Transform::IDENTITY))
        .with_children(|p| {
            p.spawn((Mesh3d(shadow), MeshMaterial3d(shared.shadow_disc.clone()), NotShadowCaster, Transform::from_xyz(0.0, 0.005, -0.08)));
        });
```

`Mesh3d` e `MeshMaterial3d` dizem **o que** desenhar e `Transform` diz **onde**. `with_children`
cria a sombra de contato como filha, que herda o `Transform` do pai, e `NotShadowCaster` é outro
marcador, lido pelo renderizador ([08-RENDERING-PIPELINE](08-RENDERING-PIPELINE.md)).

Recursos entram no `App` de duas formas (`main.rs`, função `main`): `insert_resource(valor)`
quando o valor depende dos argumentos de linha de comando, e `init_resource::<T>()` quando
`T: Default` basta. O recurso mais importante é o `SimResource` (`crates/cozy_hd2d/src/sim.rs`,
comentários omitidos):

```rust
#[derive(Resource)]
pub struct SimResource {
    pub game: Game,
    pub epoch: u32,
    pub clock_frozen: bool,
    pub scripted_mask: u8,
    pub pose_override: Option<(u16, f32)>,
}
```

`epoch` sobe quando o `Game` inteiro é trocado (jogo novo, save carregado); os outros campos servem
ao modo de desenvolvedor, ao benchmark e ao tour de capturas.

Um sistema declara acesso pelos tipos dos parâmetros: `Res<T>` (leitura), `ResMut<T>` (escrita),
`Query<...>` (componentes), `Commands` (mudanças estruturais adiadas), `Local<T>` (estado privado do
sistema, como o `last_mode: Local<Option<u8>>` de `animate_scene_fx` em `scene/mod.rs`). O Bevy usa
essas declarações para decidir quais sistemas podem rodar em paralelo e para recusar, quando o
sistema é inicializado, parâmetros do **mesmo** sistema que se sobrepõem.

## 2. Consultas e filtros

Uma `Query<D, F>` itera entidades: `D` é o que você recebe, `F` filtra sem entregar dados. Em
`animate_player` (`animator.rs`) aparecem as duas consultas abaixo no mesmo sistema:

```rust
    player_q: Query<&Transform, (With<PlayerSprite>, Without<HeldIcon>)>,
    mut icon_q: Query<(&mut Transform, &mut MeshMaterial3d<StandardMaterial>, &mut Visibility), With<HeldIcon>>,
```

Por que o `Without<HeldIcon>` na primeira? Uma lê `&Transform` e a outra escreve `&mut Transform`.
Sem provar que nenhuma entidade casa com as duas, o Bevy entra em pânico ao inicializar o sistema
(erro `B0001`): o Rust não permite um `&T` e um `&mut T` para o mesmo dado ao mesmo tempo, e o
Bevy aplica a mesma regra às consultas, só que em tempo de execução.
`Without<HeldIcon>` torna os conjuntos disjuntos. `sync_player` (`actors.rs`) faz o mesmo com três
consultas de `Transform` e uma cadeia de `Without`.

Outros formatos: `Query<Entity, Or<(With<AnimalSprite>, With<AnimalEmote>)>>` em `sync_animals`
("um **ou** outro marcador"), `Query<Entity, With<SceneEntity>>` em `manage_scene` (toda a cena
atual) e `q.single()`/`q.single_mut()`, que no Bevy 0.20 devolvem `Result`.

## 3. `Commands`: mudanças estruturais adiadas

Criar, destruir, inserir ou remover componentes muda a **estrutura** do mundo, e isso não pode
acontecer enquanto outros sistemas iteram. `Commands` grava pedidos numa fila; o Bevy os aplica num
ponto de sincronização (`ApplyDeferred`). Em `sync_player`, o material de um prédio é trocado pelo
"fantasma" translúcido e o original é guardado num componente:

```rust
            (Some(mut m), None, true) => {
                commands.entity(e).insert(Ghosted(m.0.clone()));
                m.0 = shared.painted_ghost.clone();
            }
            (Some(mut m), Some(orig), false) => {
                m.0 = orig.0.clone();
                commands.entity(e).remove::<Ghosted>();
            }
```

Repare na diferença: `m.0 = ...` muda um componente **já existente** na hora (via `&mut`); o
`insert(Ghosted(..))` só vale depois da sincronização.

Quando essa sincronização acontece? No Bevy 0.20, `.chain()` insere um `ApplyDeferred` em cada
aresta cuja origem tem parâmetros adiados (documentado em `IntoScheduleConfigs::chain`, no
`bevy_ecs`; `chain_ignore_deferred` é a versão sem isso). O `Startup` do projeto depende disso
(`main.rs`):

```rust
        .add_systems(Startup, (setup_materials, setup_actors, setup_animator, ambience::setup_ambience, setup_ui).chain())
```

`setup_materials` termina com `commands.insert_resource(shared)`, e `setup_actors` recebe
`shared: Res<SharedMaterials>`. Sem a sincronização entre os dois, o recurso ainda não existiria.

## 4. Mensagens

No Bevy 0.20, eventos "em fila" são **mensagens** (`Message`), lidas com `MessageReader<T>` e
escritas com `MessageWriter<T>`; o nome `Event` ficou para os observers, que reagem na hora. Cada
leitor tem o próprio cursor, então dois sistemas podem ler a mesma mensagem. Em `update_hover`
(`sim.rs`):

```rust
    if cursor_moved.read().count() > 0 || touches.any_just_pressed() {
        ui.mouse_mode = true;
    }
```

Outros usos: `MouseWheel` e `WindowFocused` em `gameplay_input`, `WindowCloseRequested` em
`save_on_close` e `MessageWriter<AppExit>` para sair. Para as ações da UI o projeto usa uma fila
própria num recurso (`PendingActions`, `ui/mod.rs`), drenada por `apply_actions` (`ui/screens.rs`):

```rust
    let actions: Vec<Action> = pending.0.drain(..).collect();
    for action in actions {
        apply(action, &mut sim, &mut ui, &mut menu, &mut store, &mut autosave, &mut exit);
    }
```

Funciona porque `apply_actions` roda logo depois de `ui_pointer_system` na mesma cadeia; o `Vec`
deixa a ordem e o esvaziamento explícitos.

## 5. Plugins

Um plugin é um `impl Plugin` com `build(&self, app)`: agrupa registros. O
`CozyMaterialsPlugin` (`materials.rs`) registra os shaders e chama `app.add_plugins((...))` com um
`MaterialPlugin::<M>::default()` para cada material próprio (`TerrainMaterial`, `WaterMaterial`,
`WindMaterial`, `XrayMaterial`). O `WarmUpPlugin` (`warmup.rs`) mostra algo que o tutorial típico não mostra: o Bevy roda a
renderização num **sub-app** com mundo próprio (`RenderApp`). O plugin adiciona um sistema lá e
compartilha contadores atômicos (`Arc<AtomicUsize>`) com o mundo principal:

```rust
        let backlog = PipelineBacklog::default();
        app.insert_resource(backlog.clone());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.insert_resource(backlog).add_systems(Render, count_pipelines.in_set(RenderSystems::Cleanup));
        }
```

`drive_warmup` lê esses números no mundo principal ([08-RENDERING-PIPELINE](08-RENDERING-PIPELINE.md)).

## 6. A arquitetura híbrida

Num jogo "ECS puro", cada canteiro, animal e aldeão seria uma entidade com componentes, e as regras
seriam sistemas. O Fazendinha não faz isso (ADR [0002](../adr/0002-ecs-hibrido-simulacao-em-resource.md)):
a simulação inteira é o `Game` do crate raiz, **o mesmo** que o jogo 2D do navegador usa
(ADR [0001](../adr/0001-simulacao-unica-compartilhada.md)), e mora inteiro dentro do `SimResource`.

```text
          escrevem no Game                          só leem o Game
  ┌────────────────────────────────┐        ┌───────────────────────────────────┐
  │ gameplay_input  (entrada)      │        │ manage_scene  → entidades da cena │
  │ apply_actions   (UI)           │ ─────► │ sync_*        → atores, culturas  │
  │ step_simulation (Game::tick)   │  Game  │ animate_player→ sprite, partículas│
  │ drive_warmup / automação       │        │ update_lighting, update_hud ...   │
  └────────────────────────────────┘        └───────────────────────────────────┘
        (update_audio também escreve: ele drena a fila de sons com pop_sfx)
```

O único lugar onde o tempo da simulação anda é `step_simulation` (`sim.rs`):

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

Consequências práticas:

* **As regras são testáveis sem Bevy**: `animator_tests.rs` monta `Game` e `PlayerAnim` à mão,
  sem `App` ([07-ANIMATION](07-ANIMATION.md)).
* **As entidades são descartáveis**: tudo se reconstrói a partir do `Game`; carregar um save só
  incrementa `epoch`, e `manage_scene` refaz a cena.
* **Não dá para usar `Changed<T>`.** A detecção de mudança do Bevy funciona por componente ou
  recurso inteiro. Como `step_simulation` pega `ResMut<SimResource>` e chama `tick` a cada quadro
  jogando, o recurso fica "mudado" todo quadro; e não há componente por canteiro para marcar. Daí
  as assinaturas da seção 8.

## 7. A cadeia serial do `Update`

Todo o `Update` é uma cadeia explícita (`main.rs`, função `main`; ADR
[0003](../adr/0003-update-serial-encadeado.md)):

```rust
        .add_systems(
            Update,
            (
                (drive_warmup, record_frame_time, ui_scale_system, ui_pointer_system, ui_scroll_system, menu_keys, apply_actions, import_picked_saves).chain(),
                (recorder::drive_recorder, update_hover, gameplay_input, step_simulation, autosave_system, save_on_close).chain(),
                manage_scene,
                (sync_player, animate_player, update_fx_particles, sync_reticle, sync_npcs, sync_animals, sync_plots, sync_splat, sync_placed, sync_coop_eggs, sync_mine_props, sync_meadow, sync_critters, sync_fishing, sync_weather).chain(),
                (update_camera, animate_scene_fx, update_lighting, ambience::update_ambience, update_audio).chain(),
                (update_hud, update_fishing_widget, refresh_overlay, soak_probe, drive_automation, drive_journey, recorder::capture_recorder).chain(),
            )
                .chain(),
        )
```

Os grupos internos existem também porque o Bevy limita o tamanho de uma tupla de sistemas; o
`.chain()` de fora encadeia os grupos. O que cada aresta garante, com o motivo no código:

1. **UI antes do mundo.** `ui_pointer_system` define `ui.cursor_over_ui` e `ui.click_consumed`,
   que `gameplay_input` respeita; invertidos, um clique na hotbar usaria a ferramenta no chão.
2. **`update_hover` antes de `gameplay_input`.** O clique usa `hover.cursor_sim`, o ponto do chão
   sob o cursor calculado neste quadro.
3. **Entrada antes do passo.** `gameplay_input` escreve `game.input_mask`; `step_simulation` move o
   jogador com ela no mesmo quadro.
4. **Passo antes da cena.** Se o `tick` atravessou uma porta, `manage_scene` vê o novo
   `SceneKey` no mesmo quadro e troca a cena; o `ApplyDeferred` depois dele faz os `sync_*` já
   verem as entidades novas e `active.just_changed == true`.
5. **`sync_player` antes de `animate_player`.** O animador lê o `Transform` do jogador para
   posicionar a ponta da vara e o item erguido.
6. **`animate_player` antes de `sync_splat`, `sync_plots`, `sync_meadow`, `sync_animals`...** É a
   aresta mais delicada. O comando muda o `Game` **na hora** (o canteiro já está arado), e é
   `animate_player` quem fecha o `ImpactGate` ao reconhecer o golpe. Como ele roda antes,
   `sync_splat` (solo arado e regado), `sync_plots` (culturas e obstáculos) e `sync_meadow` (grama)
   já encontram o portão fechado e seguram a mudança até o impacto. A guarda é a mesma nos três:

   ```rust
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
   ```

7. **`animate_player` antes de `update_audio`.** O animador **espia** a fila circular de sons da
   simulação (`sfx_head..sfx_tail`) sem consumi-la; `update_audio` a esvazia com `pop_sfx`. Na
   ordem inversa, o animador nunca veria `SFX_HOE` e o clipe da enxada não começaria.
8. **`animate_player` antes de `sync_fishing`.** A linha de pesca usa `anim.rod_tip` deste quadro.
9. **Câmera, luz e áudio depois dos atores; HUD, automação e gravação por último**, para verem o
   estado final do quadro.

O custo: sistemas independentes (por exemplo `update_lighting` e `update_audio`) não rodam em
paralelo no desktop. Isso **não foi medido**; no navegador o Bevy roda numa thread só.

## 8. O padrão `sync_*`: atualização incremental por assinatura

Cada `sync_*` lê o `Game` e mantém entidades em dia, mas **só refaz trabalho quando o dado de
origem muda**. O estado de comparação mora no recurso `DynamicSync` (`actors.rs`). A ferramenta é
um hash FNV-1a de 64 bits sobre palavras inteiras: `fnv(h, v)` faz `h ^= v` e depois
`h = h.wrapping_mul(0x100000001b3)`, partindo da semente `0xcbf29ce484222325`. Em `sync_placed`, cada estrutura e decoração vira uma palavra com posição e tipo empacotados em
bits, e a reconstrução só acontece se a assinatura mudou:

```rust
    let mut sig = 0xcbf29ce484222325u64 ^ game.map as u64;
    if game.map == MapId::Farm {
        for s in &game.structures {
            fnv(&mut sig, 1 << 32 | (s.x as u64) << 16 | (s.y as u64) << 8 | s.kind as u64);
        }
    }
    for d in game.decorations.iter().filter(|d| d.map == game.map) {
        fnv(&mut sig, 2 << 32 | (d.x as u64) << 16 | (d.y as u64) << 8 | d.kind as u64);
    }
    fnv(&mut sig, game.season as u64);
    if !active.just_changed && sig == ds.placed_sig {
        return;
    }
    ds.placed_sig = sig;
```

O hash percorre todos os itens a cada quadro (dezenas de inteiros); o caro (malhas, entidades) só
acontece na mudança. Os prefixos `1 << 32` e `2 << 32` impedem que estruturas e decorações gerem
as mesmas palavras.

O padrão tem variações conforme a granularidade:

| Sistema | O que compara | O que refaz |
|---|---|---|
| `sync_placed`, `sync_coop_eggs`, `sync_mine_props` | uma assinatura da lista toda | todas as malhas daquela camada |
| `sync_splat` | assinatura de canteiros arados/regados e decorações | reescreve os bytes da textura de splat |
| `sync_meadow` | uma assinatura por bloco de 8×8 tiles | só os blocos que mudaram, no máximo 12 por quadro |
| `sync_plots` | cópia do `FarmPlot` anterior, canteiro a canteiro | a entidade daquele canteiro |
| `sync_npcs`, `sync_critters`, `sync_weather` | nada: entidades criadas uma vez (pool) | só `Transform`, `Visibility` e material |

O orçamento do `sync_meadow` (`if rebuilt >= 12`) remove a assinatura do bloco excedente, que
continua "diferente" e é refeito no quadro seguinte. Mais um idioma, usado em vários sistemas: **só escrever se mudou**
(`if mat.0 != want { mat.0 = want; }` em `sync_npcs`). Atribuir por `&mut` marca o componente como
mudado e o renderizador o reprocessa; a comparação evita isso quando o valor é o mesmo.

## 9. Quando valeria migrar regras para o ECS (e por que não agora)

Argumentos **contra** migrar hoje, todos verificáveis no repositório:

* **Há dois frontends.** O jogo 2D (`web/app.js`) chama o mesmo `Game` pelas funções
  `extern "C"` de `src/wasm_api.rs`. Regras no ECS do Bevy não existiriam no 2D: ou se duplicam,
  ou o 2D morre.
* **O save é o `Game`.** O formato `FAZ1` (`src/save.rs`, ADR
  [0006](../adr/0006-formato-de-save-faz1.md)) serializa os campos do `Game`; com o estado espalhado
  em componentes, seria preciso um passo de coleta e outro de reconstrução.
* **A escala não pede.** São 9 moradores (`NPC_COUNT`), 14 bichinhos (`critters: [Critter; 14]`) e
  um mapa de 44×32 tiles. O benchmark em [PERFORMANCE.md](../hd2d-full-world/PERFORMANCE.md)
  ("Desktop — resultados por cena") mostra quadros de 2 a 6 ms; a mesma seção registra a hipótese
  (não comprovada) de que eles são limitados pela CPU. Não há medição isolando o custo da
  simulação.
* **Paralelismo rende pouco aqui.** Quase todo sistema acessa `SimResource`, e no navegador o Bevy
  roda numa thread só.

A conta mudaria com milhares de agentes e uma medição mostrando o laço sobre `Vec` do `Game` como
gargalo (mesmo aí, o ADR 0002 sugere antes dados em colunas **dentro** do `Game`), com o 2D
aposentado (migrar não duplicaria regra, desde que com testes de equivalência), ou com regras
genuinamente paralelas e independentes, comprovadas por perfil.

## Armadilhas e decisões

* **Mexer na ordem da cadeia quebra coisas sem erro de compilação.** Pôr `sync_splat` antes de
  `animate_player` faz o solo arado aparecer no clique, antes do golpe; pôr `update_audio` antes
  dele mata os clipes. Os testes de `animator_tests.rs` reproduzem essa ordem à mão (`Rig::frame`),
  mas não leem `main.rs`: uma troca lá passa nos testes. Ver ADR
  [0003](../adr/0003-update-serial-encadeado.md).
* **`Changed<T>` não serve para o `Game`.** Qualquer `ResMut<SimResource>` marca o recurso inteiro.
  Use assinatura ou cópia anterior (ADR [0002](../adr/0002-ecs-hibrido-simulacao-em-resource.md)).
* **Colisão de hash.** Duas configurações com a mesma assinatura de 64 bits não refazem a camada:
  chance desprezível, e o custo seria visual, nunca a regra do jogo.
* **Entidades guardadas por `Entity`.** Os `Vec<Entity>` de `DynamicSync` podem apontar para
  entidades já despachadas pela troca de cena (elas têm `SceneEntity`). Por isso `get_entity` e
  `ds.plots.clear()` quando `active.just_changed`.

## Exercícios (opcionais)

1. **Quebre a disjunção.** Em `animator.rs:animate_player`, apague `, Without<HeldIcon>` do tipo
   de `player_q`. `cargo check` passa (o compilador não vê o conflito); rode o jogo
   (`cargo run` em `crates/cozy_hd2d`) e o Bevy entra em pânico na inicialização com
   `error[B0001]`, citando `Transform` e `animate_player`. Desfaça restaurando a linha.
2. **Conte reconstruções.** `DynamicSync::rebuilds` só é incrementado em `sync_mine_props`.
   Incremente-o também em `sync_placed`, logo depois de `ds.placed_sig = sig;`, e mostre o valor
   num `info!`. Ao decorar a fazenda, o número sobe uma vez por decoração; parado, não sobe.
   Desfaça removendo as duas linhas.
3. **Veja a cadeia importar.** Na tupla de `main.rs`, mova `sync_splat` para antes de
   `animate_player`. Arando com a enxada, o solo escuro aparece no clique, antes do golpe descer.
   Em `crates/cozy_hd2d`, `cargo test animator` continua passando: os testes têm a própria ordem,
   o que mostra que a ordem do app é uma decisão de `main.rs`. Desfaça a mudança.
4. **Um `Local` no lugar de um campo.** Em `scene/mod.rs:animate_scene_fx`, `last_mode` é um
   `Local<Option<u8>>`. Explique por escrito por que ele não precisa estar num recurso (dica: quem
   mais lê esse valor?).

## Próxima leitura

* [07-ANIMATION](07-ANIMATION.md): o `ImpactGate` e a máquina de estados do jogador em detalhe.
* [08-RENDERING-PIPELINE](08-RENDERING-PIPELINE.md): o que acontece com as entidades depois dos
  `sync_*`.
* [16-ARCHITECTURAL-PATTERNS](16-ARCHITECTURAL-PATTERNS.md): os padrões deste capítulo vistos lado
  a lado com os do jogo 2D.

//! Auditoria da animação: cada ação do jogador contra a simulação real, quadro a quadro, na mesma
//! ordem do app (comandos guardados e entrada nova → tick da simulação → diretor de animação →
//! partículas de impacto e liberação do mundo → o áudio esvazia a fila de sons).
//!
//! É o módulo `tests` de `animator.rs` (incluído lá com
//! `#[cfg(test)] #[path = "animator_tests.rs"]`), por isso `use super::*` enxerga os itens
//! privados do animador (`PlayerAnim`, `ImpactGate`,
//! `Observed`, `Clip`...). Não abre janela nem cria `App` do Bevy: o `Rig` abaixo reproduz à mão
//! a parte da cadeia de `Update` de `main.rs` que importa aqui (`HeldCommands` →
//! `Game::tick` → `PlayerAnim::observe` → `take_due_impact` → portão de impacto → fila de sons).
//! Isso é possível porque a simulação é um `Game` comum em Rust puro e o animador expõe métodos
//! que não dependem do ECS.
//!
//! O que cada ação precisa fazer (decisão D-28, "um comando, um impacto", em
//! `docs/hd2d-full-world/DECISIONS.md`):
//! * iniciar exatamente um clipe no quadro em que o comando roda, e nunca um segundo para ele;
//! * mudar o mundo (solo, culturas, rochas, ovos, lã) no quadro de impacto do clipe, não antes;
//! * lançar as partículas uma única vez, nesse quadro, sobre o próprio tile;
//! * gastar energia exatamente uma vez quando funcionou, e nada quando não fez nada;
//! * nunca entregar um produto duas vezes;
//! * manter a ferramenta com que começou se o jogador trocar de ferramenta no meio do golpe;
//! * nunca ser descartada nem fundida com outra quando os comandos chegam mais rápido que os
//!   clipes;
//! * descartar as partículas se o jogador trocar de mapa antes do impacto.
//!
//! Ordem sugerida de leitura: `Rig::frame` (o quadro simulado), `farm` (o cenário),
//! `assert_one_clip_landing_on_impact` (o formato esperado de toda ação) e então os testes.

use fazendinha_wasm::{
    types::{
        AnimalKind, CropKind, FarmPlot, FishingMode, InvSlot, ITEM_CROP_BASE, ITEM_FISH_BASE,
        ITEM_FODDER, ITEM_MILK, ITEM_NONE, ITEM_STONE, ITEM_WOOD, ITEM_WOOL,
    },
    world::{Game, FARM_H, FARM_W},
};

use super::*;
use crate::sim::{HeldCommands, WorldCommand};

/// Duração de um quadro simulado, em segundos (60 quadros por segundo).
///
/// Avança tanto o relógio do animador (`Rig::now`) quanto o `Game::tick` (quando ligado). As
/// contas de "em que quadro cai o impacto" dividem `Clip::impact_time` por este valor.
const DT: f32 = 1.0 / 60.0;

/// O resultado de um quadro.
#[derive(Debug, Default, Clone, Copy)]
struct Frame {
    /// O que `PlayerAnim::observe` relatou neste quadro (clipe iniciado, ação válida, cancelada).
    obs: Observed,
    /// Partículas lançadas neste quadro, no centro deste tile (unidades de mundo).
    landed: Option<Vec3>,
    /// Se as camadas do mundo (canteiros, solo, ovos, rochas, capim, lã) podem atualizar neste
    /// quadro, isto é, se o portão de impacto está aberto.
    world_open: bool,
}

/// Bancada de teste: a simulação, o animador e a fila de comandos, sem o Bevy.
///
/// Faz o papel dos recursos `SimResource`, `PlayerAnim`, `ImpactGate` e `HeldCommands` do app;
/// `Rig::frame` executa o mesmo pipeline que `gameplay_input` + `step_simulation` +
/// `animate_player` + `update_audio` executariam num quadro.
struct Rig {
    /// A simulação real.
    game: Game,
    /// O diretor de animação do jogador sob teste.
    anim: PlayerAnim,
    /// O portão que segura a apresentação do mundo até o impacto.
    gate: ImpactGate,
    /// Comandos que chegaram com um impacto ainda pendente (fila FIFO de D-28).
    held: HeldCommands,
    /// Relógio do app, em segundos; começa em 5 s (como se o app já estivesse aberto) e anda
    /// `DT` por quadro.
    now: f32,
    /// Centro do tile da última ação executada (unidades de mundo): onde as partículas devem
    /// cair. No app, quem o fornece é a retícula (`Hover`).
    target: Vec3,
    /// Se `Game::tick` roda a cada quadro. Desligado por padrão para que só os comandos mudem o
    /// mundo; a pesca precisa dele (mordida e minijogo andam no tick).
    tick_sim: bool,
}

/// Centro do tile `(tx, ty)` em unidades de mundo (1 por tile, chão em `Y = 0`).
fn tile_centre(tx: i32, ty: i32) -> Vec3 {
    Vec3::new(tx as f32 + 0.5, 0.0, ty as f32 + 0.5)
}

/// Clique esquerdo no centro do tile `(tx, ty)`, em pixels da simulação (16 por tile).
fn click(tx: i32, ty: i32) -> WorldCommand {
    WorldCommand::Click {
        wx: tx as f32 * 16.0 + 8.0,
        wy: ty as f32 * 16.0 + 8.0,
        right: false,
    }
}

/// Onde as partículas de `cmd` devem cair: o tile clicado ou, para teclas (Espaço, E), o tile à
/// frente do jogador (`Game::front_tile`).
///
/// `>> 4` divide os pixels por 16 arredondando para baixo, dando o tile.
fn target_of(cmd: WorldCommand, game: &Game) -> Vec3 {
    match cmd {
        WorldCommand::Click { wx, wy, .. } => tile_centre((wx as i32) >> 4, (wy as i32) >> 4),
        _ => {
            let (tx, ty) = game.front_tile();
            tile_centre(tx, ty)
        }
    }
}

impl Rig {
    /// Monta a bancada sobre `game` e roda um quadro vazio.
    ///
    /// O quadro vazio deixa o animador tirar as primeiras fotografias (energia, água,
    /// inventário, mapa), para que a primeira ação do teste seja comparada com o estado real e
    /// não com zeros.
    fn new(game: Game) -> Self {
        let mut rig = Rig {
            game,
            anim: PlayerAnim::default(),
            gate: ImpactGate::default(),
            held: HeldCommands::default(),
            now: 5.0,
            target: Vec3::ZERO,
            tick_sim: false,
        };
        rig.frame(&[]);
        rig
    }

    /// Um quadro do app com estes comandos novos.
    ///
    /// Passos, na ordem da cadeia de `Update` do app:
    ///
    /// ```text
    /// 1. HeldCommands::dispatch: adianta um impacto pendente ou roda o comando guardado mais
    ///    antigo; se rodou (a fila encolheu), o alvo das partículas passa a ser o dele;
    /// 2. cada comando novo passa por HeldCommands::submit: roda já (fila do mesmo tamanho →
    ///    novo alvo) ou entra na fila;
    /// 3. Game::tick(DT), se tick_sim;
    /// 4. PlayerAnim::observe: detecta o clipe novo e fecha o portão até o impacto;
    /// 5. take_due_impact: partículas que caem neste quadro;
    /// 6. world_open = portão aberto agora;
    /// 7. esvazia a fila de sons (no app, papel de audio::update_audio);
    /// 8. now += DT.
    /// ```
    ///
    /// Retorna o `Frame` observado. Efeitos: muda `game`, `anim`, `gate`, `held` e `now`.
    fn frame(&mut self, cmds: &[WorldCommand]) -> Frame {
        if let Some(&next) = self.held.0.first() {
            let before = self.held.0.len();
            self.held
                .dispatch(&mut self.game, &mut self.anim, &mut self.gate, self.now);
            if self.held.0.len() < before {
                self.target = target_of(next, &self.game);
            }
        }
        for &cmd in cmds {
            let before = self.held.0.len();
            self.held.submit(
                cmd,
                &mut self.game,
                &mut self.anim,
                &mut self.gate,
                self.now,
            );
            if self.held.0.len() == before {
                self.target = target_of(cmd, &self.game);
            }
        }
        if self.tick_sim {
            self.game.tick(DT);
        }
        let obs = self
            .anim
            .observe(&self.game, self.now, self.target, &mut self.gate);
        let landed = self.anim.take_due_impact(self.now).map(|(_, p)| p);
        let world_open = !self.gate.closed(self.now);
        // O animador lê a fila de sons sem consumi-la; no app quem a esvazia é o áudio, depois.
        while self.game.pop_sfx() != 0 {}
        self.now += DT;
        Frame {
            obs,
            landed,
            world_open,
        }
    }

    /// `n` quadros sem comandos novos (a animação e a fila seguem andando).
    fn frames(&mut self, n: usize) -> Vec<Frame> {
        (0..n).map(|_| self.frame(&[])).collect()
    }
}

/// Uma fazenda com o jogador num tile de grama livre, olhando para baixo, para outro tile livre.
///
/// Procura, na região de tiles x 6..24, y 17..28, o primeiro ponto onde três colunas seguidas
/// (`tx..tx + 3`) têm grama livre em duas linhas (`ty` e `ty + 1`): sem tile especial, sem
/// obstáculo, sem arado e sem colisão. Põe o jogador no centro de `(tx, ty)` com `pdir = 0`
/// (baixo) e devolve o tile da frente, `(tx, ty + 1)`. As três colunas servem ao teste de cliques
/// rápidos, que trabalha três tiles lado a lado.
///
/// Pânico: se o mapa não tiver esse espaço livre.
fn farm() -> (Game, (i32, i32)) {
    let mut game = Game::new();
    game.map = MapId::Farm;
    let w = FARM_W as i32;
    for ty in 17..28 {
        for tx in 6..24 {
            let free = |g: &Game, x: i32, y: i32| {
                let i = (y * w + x) as usize;
                g.farm_tiles[i] == 0
                    && g.farm_plots[i].obstacle == 0
                    && !g.farm_plots[i].tilled
                    && !g.is_solid(MapId::Farm, x, y)
            };
            if (tx..tx + 3).all(|x| free(&game, x, ty) && free(&game, x, ty + 1)) {
                game.px = tx as f32 * 16.0 + 8.0;
                game.py = ty as f32 * 16.0 + 8.0;
                game.pdir = 0;
                return (game, (tx, ty + 1));
            }
        }
    }
    panic!("no free grass on the farm");
}

/// Índice linear do tile `t` nos vetores da fazenda (`linha * FARM_W + coluna`).
fn idx(t: (i32, i32)) -> usize {
    (t.1 * FARM_W as i32 + t.0) as usize
}

/// Acesso mutável ao canteiro do tile `t`, para preparar o cenário de um teste.
fn plot(game: &mut Game, t: (i32, i32)) -> &mut FarmPlot {
    &mut game.farm_plots[idx(t)]
}

/// Os números que uma ação pode mudar (fotografia para comparar antes/depois).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Snap {
    /// Energia do jogador (pontos).
    energy: i32,
    /// Cargas de água do regador.
    water: i32,
    /// Madeira na mochila (unidades).
    wood: u32,
    /// Pedra na mochila (unidades).
    stone: u32,
    /// Feno (ração) na mochila (unidades).
    fodder: u32,
}

/// Fotografa os números de `Snap` do jogo agora.
fn snap(g: &Game) -> Snap {
    Snap {
        energy: g.energy,
        water: g.water_charges,
        wood: g.item_count(ITEM_WOOD),
        stone: g.item_count(ITEM_STONE),
        fodder: g.item_count(ITEM_FODDER),
    }
}

/// Seleciona o primeiro espaço da mochila que tem `item`.
///
/// Pânico: se o item não estiver na mochila.
fn select(game: &mut Game, item: u16) {
    let slot = game
        .inv
        .iter()
        .position(|s| s.item == item)
        .expect("item in the bag");
    game.select_slot(slot);
}

/// Roda um comando e o segundo seguinte; devolve os quadros a partir do quadro do comando.
///
/// São 61 quadros: o do comando mais 60 (1 s), tempo de sobra para qualquer clipe de ação chegar
/// ao impacto e terminar.
fn run_action(rig: &mut Rig, cmd: WorldCommand) -> Vec<Frame> {
    let mut out = vec![rig.frame(&[cmd])];
    out.extend(rig.frames(60));
    out
}

/// Confere o formato que toda ação válida precisa ter e devolve o índice do quadro de impacto.
///
/// Verifica, em `frames` (o primeiro é o do comando):
///
/// ```text
/// 1. o clipe `clip` começa no quadro 0 e a ação é válida;
/// 2. só um clipe começa em todos os quadros;
/// 3. as partículas caem uma única vez, no quadro i, sobre `at`;
/// 4. i fica a no máximo 1 quadro de ceil(impact_time / DT) (arredondamento do relógio);
/// 5. o portão segura o mundo em todos os quadros antes de i e o libera em i.
/// ```
fn assert_one_clip_landing_on_impact(frames: &[Frame], clip: Clip, at: Vec3) -> usize {
    assert_eq!(
        frames[0].obs.started,
        Some(clip),
        "the clip starts on the command's frame"
    );
    assert!(frames[0].obs.valid);
    let starts = frames.iter().filter(|f| f.obs.started.is_some()).count();
    assert_eq!(starts, 1, "exactly one clip per action");
    let landed: Vec<usize> = frames
        .iter()
        .enumerate()
        .filter(|(_, f)| f.landed.is_some())
        .map(|(i, _)| i)
        .collect();
    assert_eq!(landed.len(), 1, "particles fly exactly once");
    let i = landed[0];
    assert_eq!(
        frames[i].landed,
        Some(at),
        "particles fly on the action's own tile"
    );
    let expected = (clip.impact_time() / DT).ceil() as usize;
    assert!(
        i.abs_diff(expected) <= 1,
        "impact on frame {i}, clip impact is frame {expected}"
    );
    // O mundo fica como estava até o quadro de impacto e então atualiza.
    assert!(
        frames[..i].iter().all(|f| !f.world_open),
        "the world changed before the impact"
    );
    assert!(
        frames[i].world_open,
        "the world updates on the impact frame"
    );
    i
}

/// Fixa que cada ferramenta de lavoura mostra um golpe com impacto no quadro certo e cobra a
/// energia uma única vez.
#[test]
fn each_farm_tool_shows_one_swing_landing_on_its_impact_and_costs_energy_once() {
    // (ferramenta, como preparar o tile, clipe, custo de energia, o que a ação precisa ter
    // produzido). Obstáculos: 3 = galho, 2 = pedra, 6 = capim alto (`tiles::obstacle`).
    type Prep = fn(&mut Game, (i32, i32));
    type Check = fn(&Game, (i32, i32), Snap) -> bool;
    let cases: [(u16, Prep, Clip, i32, Check); 5] = [
        (
            ITEM_HOE,
            |_, _| {},
            Clip::Hoe,
            2,
            |g, t, _| g.farm_plots[idx(t)].tilled,
        ),
        (
            ITEM_WATERING_CAN,
            |g, t| plot(g, t).tilled = true,
            Clip::Water,
            2,
            |g, t, b| g.farm_plots[idx(t)].watered && g.water_charges == b.water - 1,
        ),
        (
            ITEM_AXE,
            |g, t| plot(g, t).obstacle = 3,
            Clip::Axe,
            2,
            |g, t, b| g.farm_plots[idx(t)].obstacle == 0 && g.item_count(ITEM_WOOD) == b.wood + 2,
        ),
        (
            ITEM_PICKAXE,
            |g, t| plot(g, t).obstacle = 2,
            Clip::Pickaxe,
            2,
            |g, t, b| g.farm_plots[idx(t)].obstacle == 0 && g.item_count(ITEM_STONE) == b.stone + 2,
        ),
        (
            ITEM_SCYTHE,
            |g, t| plot(g, t).obstacle = 6,
            Clip::Scythe,
            1,
            |g, t, b| {
                g.farm_plots[idx(t)].obstacle == 0 && g.item_count(ITEM_FODDER) == b.fodder + 2
            },
        ),
    ];
    for (tool, prep, clip, cost, check) in cases {
        let (mut game, t) = farm();
        prep(&mut game, t);
        select(&mut game, tool);
        let mut rig = Rig::new(game);
        let before = snap(&rig.game);
        let frames = run_action(&mut rig, click(t.0, t.1));
        assert_one_clip_landing_on_impact(&frames, clip, tile_centre(t.0, t.1));
        assert_eq!(
            rig.game.energy,
            before.energy - cost,
            "{clip:?}: energy spent exactly once"
        );
        assert!(
            check(&rig.game, t, before),
            "{clip:?}: the action worked once"
        );
    }
}

/// Fixa que um golpe no vazio (enxada em solo já arado, regador vazio) ainda balança, mas não
/// cobra energia, não lança partículas e não segura o mundo.
#[test]
fn a_swing_at_nothing_swings_but_costs_nothing_and_throws_nothing() {
    let (mut game, t) = farm();
    plot(&mut game, t).tilled = true; // já arado: a enxada não tem o que fazer
    select(&mut game, ITEM_HOE);
    let mut rig = Rig::new(game);
    let energy = rig.game.energy;
    let frames = run_action(&mut rig, click(t.0, t.1));
    assert_eq!(
        frames[0].obs.started,
        Some(Clip::Hoe),
        "the press is acknowledged with a swing"
    );
    assert!(!frames[0].obs.valid);
    assert!(
        frames.iter().all(|f| f.landed.is_none()),
        "no soil flies from a hoe that hit nothing"
    );
    assert!(frames.iter().all(|f| f.world_open), "nothing is held back");
    assert_eq!(rig.game.energy, energy, "no energy for nothing");

    // Um regador vazio.
    let (mut game, t) = farm();
    plot(&mut game, t).tilled = true;
    game.water_charges = 0;
    select(&mut game, ITEM_WATERING_CAN);
    let mut rig = Rig::new(game);
    let frames = run_action(&mut rig, click(t.0, t.1));
    assert!(
        frames.iter().all(|f| f.landed.is_none()),
        "no water from an empty can"
    );
    assert!(!rig.game.farm_plots[idx(t)].watered);
}

/// Fixa que trocar de ferramenta no meio do golpe não interrompe o golpe nem troca a ferramenta
/// desenhada (o nível guardado no início do one-shot).
#[test]
fn switching_tools_mid_swing_keeps_the_swing_and_its_tool() {
    let (mut game, t) = farm();
    game.tool_levels[0] = 3; // enxada de prata
    select(&mut game, ITEM_HOE);
    let mut rig = Rig::new(game);
    let first = rig.frame(&[click(t.0, t.1)]);
    assert_eq!(first.obs.started, Some(Clip::Hoe));
    rig.frames(3);
    select(&mut rig.game, ITEM_AXE);
    let (clip, _, extra) = rig.anim.current(&rig.game, rig.now);
    assert_eq!(clip, Clip::Hoe, "the swing goes on after the switch");
    assert_eq!(
        extra.tier, 3,
        "and it is still the silver hoe, not the basic axe"
    );
    let frames = rig.frames(60);
    assert!(
        frames.iter().all(|f| f.obs.started.is_none()),
        "switching tools starts nothing"
    );
    assert_eq!(
        frames.iter().filter(|f| f.landed.is_some()).count(),
        1,
        "the hoe's soil still flies once"
    );
    let (clip, _, _) = rig.anim.current(&rig.game, rig.now);
    assert_eq!(clip, Clip::Idle, "and then the farmer rests with the axe");
}

/// Fixa que cliques mais rápidos que o golpe não se fundem nem se perdem: cada um ganha clipe,
/// impacto no próprio tile e cobrança de energia, com no máximo um quadro de espera.
#[test]
fn rapid_commands_each_get_their_own_swing_impact_and_energy() {
    let (mut game, t) = farm();
    select(&mut game, ITEM_HOE);
    let mut rig = Rig::new(game);
    let energy = rig.game.energy;
    let tiles = [(t.0, t.1), (t.0 + 1, t.1), (t.0 + 2, t.1)];
    // Três cliques com três quadros de intervalo: bem mais rápido que os 0,21 s até o impacto.
    let mut frames = vec![rig.frame(&[click(tiles[0].0, tiles[0].1)])];
    frames.extend(rig.frames(2));
    frames.push(rig.frame(&[click(tiles[1].0, tiles[1].1)]));
    frames.extend(rig.frames(2));
    frames.push(rig.frame(&[click(tiles[2].0, tiles[2].1)]));
    frames.extend(rig.frames(60));

    let starts = frames
        .iter()
        .filter(|f| f.obs.started == Some(Clip::Hoe))
        .count();
    assert_eq!(starts, 3, "one swing per click, none merged");
    let landed: Vec<Vec3> = frames.iter().filter_map(|f| f.landed).collect();
    assert_eq!(
        landed,
        tiles
            .iter()
            .map(|&(x, y)| tile_centre(x, y))
            .collect::<Vec<_>>(),
        "each click lands on its own tile, in order"
    );
    assert_eq!(rig.game.energy, energy - 6, "energy spent once per click");
    for (x, y) in tiles {
        assert!(
            rig.game.farm_plots[idx((x, y))].tilled,
            "tile ({x}, {y}) tilled"
        );
    }
    // Nenhum comando esperou mais de um quadro pelo impacto anterior.
    let cmd_frames = [0usize, 3, 6];
    let start_frames: Vec<usize> = frames
        .iter()
        .enumerate()
        .filter(|(_, f)| f.obs.started.is_some())
        .map(|(i, _)| i)
        .collect();
    for (c, s) in cmd_frames.iter().zip(&start_frames) {
        assert!(s - c <= 1, "a command waited {} frames", s - c);
    }
    // E cada tile mudou no próprio impacto ou depois, nunca junto com o do seguinte.
    for w in landed.windows(2) {
        assert_ne!(w[0], w[1]);
    }
}

/// Fixa que trocar de mapa durante a preparação do golpe cancela as partículas pendentes e
/// libera o mundo da cena nova.
#[test]
fn changing_map_mid_swing_drops_the_particles_and_releases_the_world() {
    let (mut game, t) = farm();
    select(&mut game, ITEM_HOE);
    let mut rig = Rig::new(game);
    let first = rig.frame(&[click(t.0, t.1)]);
    assert_eq!(first.obs.started, Some(Clip::Hoe));
    rig.frames(2);
    rig.game.map = MapId::Farmhouse; // passou pela porta durante a preparação do golpe
    rig.game.px = 6.0 * 16.0;
    rig.game.py = 6.0 * 16.0;
    let frames = rig.frames(40);
    assert!(frames[0].obs.cancelled);
    assert!(
        frames.iter().all(|f| f.landed.is_none()),
        "no farm soil flying in the farmhouse"
    );
    assert!(
        frames.iter().all(|f| f.world_open),
        "the new scene is not held back"
    );
    let (clip, _, _) = rig.anim.current(&rig.game, rig.now);
    assert_ne!(clip, Clip::Hoe);
}

/// Fixa que plantar gasta uma semente com impacto no quadro certo e que dois toques rápidos numa
/// cultura madura colhem uma única vez.
#[test]
fn planting_and_harvesting_change_the_plot_on_impact_and_give_one_crop() {
    let (mut game, t) = farm();
    plot(&mut game, t).tilled = true;
    select(
        &mut game,
        fazendinha_wasm::types::ITEM_SEED_BASE + CropKind::Turnip as u16,
    );
    let seeds = game.inv[game.selected_slot].count;
    let mut rig = Rig::new(game);
    let frames = run_action(&mut rig, click(t.0, t.1));
    assert_one_clip_landing_on_impact(&frames, Clip::Plant, tile_centre(t.0, t.1));
    assert_eq!(
        rig.game.inv[rig.game.selected_slot].count,
        seeds - 1,
        "one seed per planting"
    );

    // Agora madura; dois cliques rápidos com a mão vazia: uma colheita, uma cultura.
    {
        let p = plot(&mut rig.game, t);
        p.harvest_ready = true;
        p.days_grown = 10;
    }
    let crop = ITEM_CROP_BASE + CropKind::Turnip as u16;
    let have = rig.game.item_count(crop);
    let empty = rig
        .game
        .inv
        .iter()
        .position(|s| s.item == ITEM_NONE)
        .unwrap();
    rig.game.select_slot(empty);
    let mut frames = vec![rig.frame(&[click(t.0, t.1)])];
    frames.push(rig.frame(&[click(t.0, t.1)]));
    frames.extend(rig.frames(60));
    assert_eq!(
        rig.game.item_count(crop),
        have + 1,
        "a crop is harvested once"
    );
    assert_eq!(
        frames
            .iter()
            .filter(|f| f.obs.started == Some(Clip::Harvest))
            .count(),
        1
    );
}

/// Fixa que ordenhar, tosquiar e fazer carinho entregam um produto (ou afeição) uma vez por dia e
/// que a reação do animal espera o quadro de impacto.
#[test]
fn milking_shearing_and_petting_give_one_product_and_show_on_impact() {
    let mut game = Game::new();
    game.map = MapId::Farm;
    let cow = game
        .animals
        .iter()
        .position(|a| a.kind == AnimalKind::Cow)
        .unwrap();
    // Centro da vaca em pixels (`x`, `y` do animal são o canto superior esquerdo do sprite de 16
    // px); o jogador fica 20 px a oeste dela.
    let (cx, cy) = (game.animals[cow].x + 8.0, game.animals[cow].y + 8.0);
    game.px = cx - 20.0;
    game.py = cy;
    select(&mut game, fazendinha_wasm::types::ITEM_MILKER);
    let mut rig = Rig::new(game);
    let milk = rig.game.item_count(ITEM_MILK);
    let frames = run_action(&mut rig, WorldCommand::Action);
    assert_eq!(frames[0].obs.started, Some(Clip::Milk));
    let gated: Vec<bool> = frames.iter().map(|f| f.world_open).collect();
    let impact = (Clip::Milk.impact_time() / DT).ceil() as usize;
    assert!(
        !gated[1] && gated[impact + 1],
        "the cow reacts on the milking stroke, not the click"
    );
    // De novo: a vaca já foi ordenhada hoje.
    let frames = run_action(&mut rig, WorldCommand::Action);
    assert!(
        frames.iter().all(|f| f.obs.started.is_none()),
        "no milking motion without milk"
    );
    assert_eq!(
        rig.game.item_count(ITEM_MILK),
        milk + 1,
        "one milk per cow per day"
    );
    // Carinho (E) com a ordenhadeira ainda na mão: um afago, não uma ordenha.
    let frames = run_action(&mut rig, WorldCommand::Interact);
    assert_eq!(
        frames[0].obs.started,
        Some(Clip::Care),
        "petting with the milker in hand is a pat"
    );
    assert_eq!(rig.game.item_count(ITEM_MILK), milk + 1);

    // Tosquia.
    let mut game = Game::new();
    game.map = MapId::Farm;
    let sheep = game
        .animals
        .iter()
        .position(|a| a.kind == AnimalKind::Sheep)
        .unwrap();
    let (sx, sy) = (game.animals[sheep].x + 8.0, game.animals[sheep].y + 8.0);
    game.px = sx - 20.0;
    game.py = sy;
    select(&mut game, fazendinha_wasm::types::ITEM_SHEARS);
    let mut rig = Rig::new(game);
    let frames = run_action(&mut rig, WorldCommand::Action);
    assert_eq!(frames[0].obs.started, Some(Clip::Shear));
    run_action(&mut rig, WorldCommand::Action);
    assert_eq!(
        rig.game.item_count(ITEM_WOOL),
        1,
        "one fleece per sheep until it grows back"
    );
    let frames = run_action(&mut rig, WorldCommand::Interact);
    assert_eq!(
        frames[0].obs.started,
        Some(Clip::Care),
        "petting with the shears in hand is a pat"
    );

    // Carinho: uma reação feliz toda vez, afeição uma vez por dia (+35 no primeiro do dia).
    let mut game = Game::new();
    game.map = MapId::Farm;
    game.px = cx - 20.0;
    game.py = cy;
    let empty = game.inv.iter().position(|s| s.item == ITEM_NONE).unwrap();
    game.select_slot(empty);
    let mut rig = Rig::new(game);
    let before = rig.game.animals[cow].affection;
    let frames = run_action(&mut rig, WorldCommand::Interact);
    assert_eq!(frames[0].obs.started, Some(Clip::Care));
    run_action(&mut rig, WorldCommand::Interact);
    assert_eq!(
        rig.game.animals[cow].affection,
        before + 35,
        "affection from petting once a day"
    );
}

/// Fixa que uma pescaria completa mostra um único lançamento e uma única captura, só clipes de
/// pesca no caminho, e cobra a energia só no lançamento.
#[test]
fn fishing_casts_once_and_catches_once() {
    let mut game = Game::new();
    game.map = MapId::Farm;
    let w = FARM_W as i32;
    // Um tile de água (id 3) cuja linha de cima não é água e com chão livre duas linhas acima:
    // a margem norte de um lago, onde o jogador fica de frente para a água.
    let (wx, wy) = (0..FARM_H as i32)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .find(|&(x, y)| {
            game.get_tile(MapId::Farm, x, y) == 3
                && !game.is_solid(MapId::Farm, x, y - 2)
                && game.get_tile(MapId::Farm, x, y - 1) != 3
        })
        .expect("a pond");
    game.px = wx as f32 * 16.0 + 8.0;
    game.py = (wy - 2) as f32 * 16.0 + 8.0;
    select(&mut game, fazendinha_wasm::types::ITEM_FISHING_ROD);
    let mut rig = Rig::new(game);
    rig.tick_sim = true;
    let energy = rig.game.energy;
    // Peixes na mochila somando as 12 espécies (ids `ITEM_FISH_BASE..+12`).
    let fish_before: u32 = (0..12)
        .map(|i| rig.game.item_count(ITEM_FISH_BASE + i))
        .sum();
    let mut started = Vec::new();
    let f = rig.frame(&[click(wx, wy)]);
    started.extend(f.obs.started);
    assert_eq!(
        rig.game.fishing.mode,
        FishingMode::WaitingBite,
        "line in the water"
    );
    assert_eq!(rig.game.energy, energy - 4, "a cast costs energy once");
    // Espera a mordida (até 5 s), fisga e joga o minijogo com perfeição.
    for _ in 0..(5.0 / DT) as usize {
        if rig.game.fishing.mode == FishingMode::BiteAlert {
            break;
        }
        started.extend(rig.frame(&[]).obs.started);
    }
    assert_eq!(rig.game.fishing.mode, FishingMode::BiteAlert, "a bite");
    // Fisgar passa por `use_active_item`, como o Espaço e o clique do app durante a pesca.
    started.extend(rig.frame(&[WorldCommand::Action]).obs.started);
    assert_eq!(rig.game.fishing.mode, FishingMode::Reeling, "hooked");
    for _ in 0..(8.0 / DT) as usize {
        if rig.game.fishing.mode != FishingMode::Reeling {
            break;
        }
        // Trapaça do teste: centraliza a barra no peixe a cada quadro (posições 0..1 da
        // trilha), para que a captura não dependa de sorte.
        let fishing = &mut rig.game.fishing;
        fishing.bar_pos =
            (fishing.fish_pos - fishing.bar_size * 0.5).clamp(0.0, 1.0 - fishing.bar_size);
        fishing.bar_vel = 0.0;
        started.extend(rig.frame(&[]).obs.started);
    }
    started.extend(rig.frames(90).iter().filter_map(|f| f.obs.started));
    let fish_after: u32 = (0..12)
        .map(|i| rig.game.item_count(ITEM_FISH_BASE + i))
        .sum();
    assert_eq!(fish_after, fish_before + 1, "one fish per catch");
    assert!(
        started
            .iter()
            .all(|c| matches!(c, Clip::Cast | Clip::Catch)),
        "only fishing clips while fishing: {started:?}"
    );
    assert_eq!(
        started.iter().filter(|&&c| c == Clip::Cast).count(),
        1,
        "one cast clip"
    );
    assert_eq!(
        started.iter().filter(|&&c| c == Clip::Catch).count(),
        1,
        "one catch clip"
    );
    assert_eq!(rig.game.energy, energy - 4, "reeling costs nothing more");
}

/// Fixa que comer um item restaura a energia do item uma vez, com um único clipe e um único item
/// consumido.
#[test]
fn eating_restores_energy_once() {
    let (mut game, _) = farm();
    game.energy = 40;
    let crop = ITEM_CROP_BASE + CropKind::Turnip as u16;
    let empty = game.inv.iter().position(|s| s.item == ITEM_NONE).unwrap();
    game.inv[empty] = InvSlot {
        item: crop,
        count: 2,
    };
    game.select_slot(empty);
    let mut rig = Rig::new(game);
    let frames = run_action(&mut rig, WorldCommand::Action);
    assert_eq!(frames[0].obs.started, Some(Clip::Eat));
    assert_eq!(frames.iter().filter(|f| f.obs.started.is_some()).count(), 1);
    assert_eq!(
        rig.game.energy,
        40 + fazendinha_wasm::types::item_edible_energy(crop)
    );
    assert_eq!(rig.game.item_count(crop), 1, "one turnip eaten");
}

/// Fixa que o fazendeiro se vira para o tile clicado antes de trabalhar nele (`pdir`: 0 baixo,
/// 1 cima, 2 esquerda, 3 direita).
#[test]
fn the_farmer_turns_to_the_tile_he_works_on() {
    let (mut game, t) = farm();
    select(&mut game, ITEM_HOE);
    let me = (t.0, t.1 - 1);
    let mut rig = Rig::new(game);
    for (dx, dy, dir) in [(0, 1, 0u8), (1, 0, 3), (0, -1, 1), (-1, 0, 2)] {
        let frames = run_action(&mut rig, click(me.0 + dx, me.1 + dy));
        assert_eq!(frames[0].obs.started, Some(Clip::Hoe));
        assert_eq!(rig.game.pdir, dir, "facing ({dx}, {dy})");
    }
}

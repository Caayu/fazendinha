//! Cenários de espaço compartilhado: animais e aldeões em portas e passagens estreitas.
//!
//! Cada cenário roda o `Game::tick` de verdade a 60 Hz fixos, com teclas de movimento seguradas
//! (o mesmo `input_mask` que o teclado preenche), e confere a cada passo (`step`):
//!
//! * ninguém anda mais rápido que a velocidade de caminhada ou de desvio (sem teletransporte
//!   nem saltos de posição);
//! * nenhum animal ou aldeão fica dentro de parede, cerca ou outro tile sólido;
//! * o jogador nunca se sobrepõe a um animal ou aldeão.
//!
//! Além dessas invariantes, cada teste fixa um comportamento de alto nível — o jogador consegue
//! passar, e em quanto tempo. São testes de regressão para as regras de `src/traffic.rs`
//! (zonas de passagem livre, desvio, empurrão encadeado, vagar determinístico).
//!
//! As posições dos cenários são dadas em tiles (o centro de um tile é `x.5`) e convertidas para
//! pixels (× 16) pelos auxiliares.

use super::*;
use crate::traffic::{keep_clear_at, ZONES};

/// Passo fixo dos cenários, em segundos: 1/60 (60 Hz).
const DT: f32 = 1.0 / 60.0;
/// Bit de `input_mask` para cima.
const UP: u32 = 1;
/// Bit de `input_mask` para baixo.
const DOWN: u32 = 2;
/// Bit de `input_mask` para a direita (a esquerda, 4, aparece literal no teste de determinismo).
const RIGHT: u32 = 8;

/// O maior deslocamento permitido a um animal num passo, em px.
///
/// É a galinha desviando (`YIELD_SPEED_SMALL`, 34 px/s) × `DT`, mais uma folga de ponto
/// flutuante.
const ANIMAL_MAX_STEP: f32 = 34.0 * DT + 1e-3;
/// O maior deslocamento permitido a um aldeão num passo, em px.
///
/// É o desvio (`YIELD_SPEED_VILLAGER`, 30 px/s; andando é 28) × `DT`, mais uma folga de ponto
/// flutuante.
const NPC_MAX_STEP: f32 = 30.0 * DT + 1e-3;

/// Uma cópia do primeiro animal inicial do tipo `kind` (criado por `setup_starter_state`).
fn template(game: &Game, kind: AnimalKind) -> Animal {
    game.animals
        .iter()
        .find(|a| a.kind == kind)
        .expect("starting animal of each kind")
        .clone()
}

/// Um jogo só com os animais pedidos, estacionados nos centros dados (em tiles).
///
/// `move_timer` enorme faz com que nunca tomem uma decisão de vagar: só se mexem para dar
/// passagem ou sair de uma zona livre. `player` é a posição do jogador em tiles, no mapa `map`.
fn scene(map: MapId, player: (f32, f32), animals: &[(AnimalKind, MapId, f32, f32)]) -> Game {
    let mut game = Game::new();
    let list = animals
        .iter()
        .map(|&(kind, amap, cx, cy)| {
            let mut a = template(&game, kind);
            a.map = amap;
            a.x = cx * 16.0 - 8.0;
            a.y = cy * 16.0 - 8.0;
            a.vx = 0.0;
            a.vy = 0.0;
            a.move_timer = 1.0e6;
            a
        })
        .collect();
    game.animals = list;
    game.map = map;
    game.px = player.0 * 16.0;
    game.py = player.1 * 16.0;
    game
}

/// Põe o aldeão `id` na vila em `at` (tiles), indo para o waypoint `route_step`, sem espera.
fn park_villager(game: &mut Game, id: usize, at: (f32, f32), route_step: u8) {
    let route = Game::npc_town_route(id);
    let n = &mut game.npcs[id];
    n.map = MapId::Town;
    n.x = at.0 * 16.0;
    n.y = at.1 * 16.0;
    n.route_step = route_step;
    n.target_x = route[route_step as usize].0 * 16.0;
    n.target_y = route[route_step as usize].1 * 16.0;
    n.wait_timer = 0.0;
}

/// Se duas caixas centradas em `a` e `b` se sobrepõem.
///
/// `half` são as meias-medidas somadas; há 0,01 px de tolerância (encostar não conta).
fn overlaps(a: (f32, f32), b: (f32, f32), half: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < half.0 - 0.01 && (a.1 - b.1).abs() < half.1 - 0.01
}

/// Se algum canto do quadrado de meia-largura `r` em volta de `c` cai num tile sólido.
///
/// É o mesmo teste contra o cenário que `actor_blocker` faz.
fn corners_solid(game: &Game, map: MapId, c: (f32, f32), r: f32) -> bool {
    [
        (c.0 - r, c.1 - r),
        (c.0 + r, c.1 - r),
        (c.0 - r, c.1 + r),
        (c.0 + r, c.1 + r),
    ]
    .iter()
    .any(|&(x, y)| game.is_solid(map, x.floor() as i32 >> 4, y.floor() as i32 >> 4))
}

/// Um passo com as teclas `mask` seguradas, mais a conferência das invariantes do topo.
///
/// Compara as posições antes e depois do `tick` (só para quem ficou no mesmo mapa: um warp não
/// conta como salto).
fn step(game: &mut Game, mask: u32) {
    let animals_before: Vec<(MapId, f32, f32)> =
        game.animals.iter().map(|a| (a.map, a.x, a.y)).collect();
    let npcs_before: Vec<(MapId, f32, f32)> = game.npcs.iter().map(|n| (n.map, n.x, n.y)).collect();
    game.input_mask = mask as _;
    game.tick(DT);
    for (i, a) in game.animals.iter().enumerate() {
        let (m, x, y) = animals_before[i];
        if m == a.map {
            let d = ((a.x - x).powi(2) + (a.y - y).powi(2)).sqrt();
            assert!(
                d <= ANIMAL_MAX_STEP,
                "animal {i} jumped {d:.2}px in one tick"
            );
        }
        let c = (a.x + 8.0, a.y + 8.0);
        assert!(
            !corners_solid(game, a.map, c, Game::animal_radius(a.kind)),
            "animal {i} inside a solid at {c:?}"
        );
        if a.map == game.map {
            let body = Game::animal_body(a.kind);
            assert!(
                !overlaps(c, (game.px, game.py), (body.0 + 7.0, body.1 + 6.0)),
                "player overlaps animal {i}"
            );
        }
    }
    let romance = game.npcs.iter().zip(&npcs_before).take(ROMANCE_COUNT);
    for (i, (n, &(m, x, y))) in romance.enumerate() {
        if m == n.map && n.map == MapId::Town {
            let d = ((n.x - x).powi(2) + (n.y - y).powi(2)).sqrt();
            assert!(
                d <= NPC_MAX_STEP,
                "villager {i} jumped {d:.2}px in one tick"
            );
            assert!(
                !corners_solid(game, MapId::Town, (n.x, n.y), 6.0),
                "villager {i} inside a solid"
            );
            if game.map == MapId::Town {
                assert!(
                    !overlaps((n.x, n.y), (game.px, game.py), (14.0, 12.0)),
                    "player overlaps villager {i}"
                );
            }
        }
    }
}

/// Segura `mask` até `done` valer ou acabarem `secs` segundos; devolve quanto tempo levou.
fn hold_until(game: &mut Game, mask: u32, secs: f32, done: impl Fn(&Game) -> bool) -> Option<f32> {
    let ticks = (secs / DT).round() as u32;
    for t in 0..ticks {
        step(game, mask);
        if done(game) {
            return Some((t + 1) as f32 * DT);
        }
    }
    None
}

/// Uma galinha parada em frente ao galinheiro dá passagem e o jogador entra em menos de 1,8 s.
#[test]
fn chicken_parked_in_front_of_the_coop_lets_the_player_in() {
    // Logo fora da faixa livre e parada para sempre: só o desvio pode abrir caminho.
    let mut game = scene(
        MapId::Farm,
        (36.5, 10.6),
        &[(AnimalKind::Chicken, MapId::Farm, 36.5, 8.7)],
    );
    let t = hold_until(&mut game, UP, 3.0, |g| g.map == MapId::Coop);
    assert!(
        t.is_some(),
        "the chicken kept the player out; player at ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0
    );
    // Andando livre leva ~0,8 s; dar passagem deve custar bem menos de um segundo a mais.
    assert!(t.unwrap() < 1.8, "took {:.2}s", t.unwrap());
}

/// Vaca e ovelha paradas em frente ao celeiro dão passagem: o jogador entra em menos de 2,5 s.
#[test]
fn cow_and_sheep_parked_in_front_of_the_barn_let_the_player_in() {
    let mut game = scene(
        MapId::Farm,
        (30.5, 11.0),
        &[
            (AnimalKind::Cow, MapId::Farm, 30.5, 8.9),
            (AnimalKind::Sheep, MapId::Farm, 31.8, 8.9),
        ],
    );
    let t = hold_until(&mut game, UP, 4.0, |g| g.map == MapId::Barn);
    assert!(
        t.is_some(),
        "blocked at ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0
    );
    assert!(t.unwrap() < 2.5, "took {:.2}s", t.unwrap());
}

/// Uma vaca encurralada por animais parados repassa o empurrão e o jogador entra no celeiro.
#[test]
fn a_cow_boxed_in_by_resting_animals_passes_the_push_on() {
    // A cena gravada que travava: a vaca na frente do jogador tem uma vaca parada de um lado e
    // uma ovelha parada do outro (as duas um pouco sobrepostas a ela), então não consegue
    // desviar. Ela pede ao animal no caminho que abra espaço, em vez de empurrar para sempre o
    // mesmo lado bloqueado (empurrão encadeado).
    let mut game = scene(
        MapId::Farm,
        (30.5, 11.2),
        &[
            (AnimalKind::Cow, MapId::Farm, 31.0, 9.5),
            (AnimalKind::Cow, MapId::Farm, 30.5, 8.9),
            (AnimalKind::Sheep, MapId::Farm, 31.8, 8.9),
        ],
    );
    let t = hold_until(&mut game, UP, 6.0, |g| g.map == MapId::Barn);
    assert!(
        t.is_some(),
        "jammed at ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0
    );
    assert!(t.unwrap() < 4.5, "took {:.2}s", t.unwrap());
}

/// Uma galinha encurralada por outras em frente ao galinheiro repassa o empurrão (menos de 4 s).
#[test]
fn a_hen_boxed_in_by_resting_hens_in_front_of_the_coop_passes_the_push_on() {
    // O mesmo engarrafamento em frente ao galinheiro: galinhas paradas dos dois lados daquela
    // em que o jogador esbarra (na mesma linha, com a parede logo acima) e mais uma na porta,
    // atrás dela.
    let mut game = scene(
        MapId::Farm,
        (36.5, 10.8),
        &[
            (AnimalKind::Chicken, MapId::Farm, 36.5, 9.4),
            (AnimalKind::Chicken, MapId::Farm, 35.8, 9.4),
            (AnimalKind::Chicken, MapId::Farm, 37.2, 9.4),
            (AnimalKind::Chicken, MapId::Farm, 36.5, 8.6),
        ],
    );
    let t = hold_until(&mut game, UP, 6.0, |g| g.map == MapId::Coop);
    assert!(
        t.is_some(),
        "jammed at ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0
    );
    assert!(t.unwrap() < 4.0, "took {:.2}s", t.unwrap());
}

/// Um animal parado numa porta ou na porteira sai sozinho em até 3 s e não volta por 20 s.
#[test]
fn animal_standing_in_a_doorway_walks_out_by_itself() {
    // Dentro da faixa em frente a cada porta e dentro da porteira do pasto, sem ninguém perto.
    for (kind, cx, cy) in [
        (AnimalKind::Chicken, 36.5, 7.8),
        (AnimalKind::Cow, 30.5, 7.9),
        (AnimalKind::Sheep, 28.5, 12.3),
    ] {
        let mut game = scene(MapId::Farm, (20.0, 16.0), &[(kind, MapId::Farm, cx, cy)]);
        let out = hold_until(&mut game, 0, 3.0, |g| {
            let a = &g.animals[0];
            keep_clear_at(MapId::Farm, a.x + 8.0, a.y + 8.0).is_none()
        });
        assert!(out.is_some(), "{kind:?} stayed in the doorway");
        // ...e não volta vagando para dentro.
        for _ in 0..(20.0 / DT) as u32 {
            step(&mut game, 0);
            let a = &game.animals[0];
            assert!(
                keep_clear_at(MapId::Farm, a.x + 8.0, a.y + 8.0).is_none(),
                "{kind:?} wandered back into a doorway"
            );
        }
    }
}

/// O jogador sai do galinheiro por entre várias galinhas e se afasta da porta lá fora.
#[test]
fn player_leaves_the_coop_through_a_crowd_of_chickens_and_walks_away() {
    let mut game = scene(
        MapId::Coop,
        (8.0, 6.0),
        &[
            (AnimalKind::Chicken, MapId::Coop, 8.0, 8.2),
            (AnimalKind::Chicken, MapId::Coop, 7.2, 7.4),
            (AnimalKind::Chicken, MapId::Coop, 8.9, 7.4),
            // E mais uma logo do lado de fora da porta.
            (AnimalKind::Chicken, MapId::Farm, 36.5, 8.8),
        ],
    );
    let t = hold_until(&mut game, DOWN, 4.0, |g| g.map == MapId::Farm);
    assert!(
        t.is_some(),
        "stuck inside the coop at ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0
    );
    let t2 = hold_until(&mut game, DOWN, 3.0, |g| g.py >= 10.0 * 16.0);
    assert!(
        t2.is_some(),
        "stuck outside the coop door at ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0
    );
}

/// O jogador sai do celeiro passando por uma vaca e uma ovelha perto da saída.
#[test]
fn player_leaves_the_barn_past_cows_near_the_exit() {
    let mut game = scene(
        MapId::Barn,
        (8.0, 5.5),
        &[
            (AnimalKind::Cow, MapId::Barn, 8.0, 8.0),
            (AnimalKind::Sheep, MapId::Barn, 6.8, 7.0),
        ],
    );
    let t = hold_until(&mut game, DOWN, 4.0, |g| g.map == MapId::Farm);
    assert!(
        t.is_some(),
        "stuck inside the barn at ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0
    );
}

/// Uma aldeã indo para a porta de uma loja deixa o jogador sair e não fica parada na porta.
#[test]
fn villager_walking_into_a_shop_door_lets_the_player_out() {
    // O jogador acabou de sair do armazém; Karen está subindo até a porta dele.
    let mut game = scene(MapId::Town, (10.5, 9.6), &[]);
    park_villager(&mut game, NPC_KAREN, (10.5, 10.6), 3);
    let t = hold_until(&mut game, DOWN, 3.0, |g| g.py >= 12.0 * 16.0);
    assert!(
        t.is_some(),
        "Karen kept the player at the door; player ({:.1}, {:.1}) Karen ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0,
        game.npcs[NPC_KAREN].x / 16.0,
        game.npcs[NPC_KAREN].y / 16.0
    );
    // Karen também não para na porta: em poucos segundos ela sai da faixa livre.
    let clear = hold_until(&mut game, 0, 4.0, |g| {
        keep_clear_at(MapId::Town, g.npcs[NPC_KAREN].x, g.npcs[NPC_KAREN].y).is_none()
    });
    assert!(clear.is_some(), "Karen lingered at the door");
}

/// Um aldeão vindo no sentido contrário na ponte deixa o jogador atravessar.
#[test]
fn villager_coming_the_other_way_on_the_bridge_lets_the_player_cross() {
    let mut game = scene(MapId::Town, (37.0, 14.5), &[]);
    park_villager(&mut game, NPC_CLIFF, (40.0, 14.5), 1);
    let t = hold_until(&mut game, RIGHT, 4.0, |g| g.px >= 43.0 * 16.0);
    assert!(
        t.is_some(),
        "Cliff blocked the bridge; player ({:.1}, {:.1}) Cliff ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0,
        game.npcs[NPC_CLIFF].x / 16.0,
        game.npcs[NPC_CLIFF].y / 16.0
    );
}

/// O jogador entra no pasto pela porteira passando por uma vaca.
#[test]
fn player_walks_through_the_pasture_gate_past_a_cow() {
    let mut game = scene(
        MapId::Farm,
        (28.5, 15.5),
        &[(AnimalKind::Cow, MapId::Farm, 28.5, 11.3)],
    );
    let t = hold_until(&mut game, UP, 4.0, |g| g.py <= 9.5 * 16.0);
    assert!(
        t.is_some(),
        "blocked at the gate at ({:.1}, {:.1})",
        game.px / 16.0,
        game.py / 16.0
    );
}

/// Em 60 s sem o jogador, nenhum animal de um rebanho cheio fica 1,5 s seguidos numa porta.
#[test]
fn herds_left_alone_never_linger_in_doorways() {
    let mut game = Game::new();
    let cow = template(&game, AnimalKind::Cow);
    let chicken = template(&game, AnimalKind::Chicken);
    let sheep = template(&game, AnimalKind::Sheep);
    let mut herd = vec![
        cow.clone(),
        cow,
        chicken.clone(),
        chicken.clone(),
        sheep.clone(),
        sheep,
    ];
    // Com celeiro e galinheiro ocupados também.
    for (k, base) in [chicken.clone(), chicken].into_iter().enumerate() {
        let mut a = base;
        a.map = MapId::Coop;
        a.x = (5.0 + k as f32 * 3.0) * 16.0;
        a.y = 7.5 * 16.0;
        herd.push(a);
    }
    for (i, a) in herd.iter_mut().enumerate().take(6) {
        a.map = MapId::Farm;
        a.x = (28.5 + ((i * 3) % 10) as f32) * 16.0;
        a.y = (8.0 + (i % 4) as f32) * 16.0;
    }
    game.animals = herd;
    game.map = MapId::Town; // O jogador está longe (na vila).
    game.px = 20.0 * 16.0;
    game.py = 16.0 * 16.0;
    let mut inside = vec![0.0f32; game.animals.len()];
    let mut worst = 0.0f32;
    for _ in 0..(60.0 / DT) as u32 {
        step(&mut game, 0);
        for (i, a) in game.animals.iter().enumerate() {
            if keep_clear_at(a.map, a.x + 8.0, a.y + 8.0).is_some() {
                inside[i] += DT;
                worst = worst.max(inside[i]);
            } else {
                inside[i] = 0.0;
            }
        }
    }
    assert!(worst < 1.5, "an animal stood in a doorway for {worst:.2}s");
    // Sanidade: o galinheiro tem mesmo uma zona livre (senão o teste não provaria nada lá).
    assert!(ZONES.iter().any(|z| z.map == MapId::Coop));
}

/// Mesmas entradas dão os mesmos caminhos, bit a bit, qualquer que seja o contador de quadros.
#[test]
fn shared_space_is_deterministic_and_ignores_the_frame_counter() {
    // Roda um roteiro de teclas a partir de `tick_count = tick_offset` e devolve as posições
    // finais de todos como bits de `f32` (`to_bits`), para comparar com igualdade exata.
    fn run(tick_offset: u32) -> Vec<(u32, u32)> {
        let mut game = Game::new();
        game.tick_count = tick_offset;
        game.map = MapId::Farm;
        game.px = 33.0 * 16.0;
        game.py = 10.0 * 16.0;
        // Anda pelo pasto esbarrando no que houver lá (`DOWN | 4` = baixo + esquerda).
        let script = [
            (UP, 1.0),
            (RIGHT, 1.2),
            (DOWN, 1.5),
            (UP | RIGHT, 0.8),
            (0, 4.0),
            (DOWN | 4, 1.0),
            (0, 6.0),
        ];
        for (mask, secs) in script {
            for _ in 0..(secs / DT) as u32 {
                step(&mut game, mask);
            }
        }
        let mut out: Vec<(u32, u32)> = game
            .animals
            .iter()
            .map(|a| (a.x.to_bits(), a.y.to_bits()))
            .collect();
        out.extend(game.npcs.iter().map(|n| (n.x.to_bits(), n.y.to_bits())));
        out.push((game.px.to_bits(), game.py.to_bits()));
        out
    }
    let a = run(0);
    assert_eq!(a, run(0), "same inputs, same paths");
    assert_eq!(
        a,
        run(987_654),
        "paths must not depend on the frame counter"
    );
}

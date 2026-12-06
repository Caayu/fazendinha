//! `--record <dir>`: vídeos curtos do jogo rodando, para revisão humana.
//!
//! **Para que serve.** É ferramental de evidência, não regra de jogo: grava o que um jogador
//! veria ao usar cada ferramenta, pescar, colher, cuidar dos animais, passar por portas e andar
//! em cada estação, para que alguém confira a animação contra os números (um golpe, um impacto e
//! uma cobrança de energia por ação, como pede a decisão D-28).
//!
//! **Como se ativa.** `--record <dir>` na linha de comando (`main.rs`, campo `record_dir`). Com
//! ele o app começa na fazenda de demonstração com saves só em memória, insere o recurso
//! `TimeUpdateStrategy` de `time_step` *antes* dos plugins (o `TimePlugin` usa `init_resource`,
//! que não substitui um recurso existente) e cria o recurso `Recorder` com a pasta. Sem a opção,
//! `Recorder::active` é falso e os dois sistemas daqui retornam na primeira linha.
//!
//! **Como funciona.** Cada clipe monta uma cena (uma fazenda de vitrine nova, um lugar, uma
//! estação, os animais que importam estacionados por perto) e então toca um roteiro de teclas
//! pelo `ButtonInput<KeyCode>` do Bevy, o recurso que o teclado preenche e que `gameplay_input`
//! lê. As teclas numéricas escolhem a ferramenta, Espaço golpeia ou lança a linha, E faz
//! carinho, W/A/S/D andam: toda ação passa pelo caminho normal
//! entrada → comando → simulação → animação; nada é posado à mão.
//!
//! O tempo avança exatamente 1/30 s por quadro (`TimeUpdateStrategy::ManualDuration`) e todo
//! quadro é salvo como `<dir>/<clip>/NNNN.png`, então os vídeos tocam em velocidade real por mais
//! que um quadro demore para renderizar e salvar. `tools/encode-clips.ps1` transforma as pastas
//! em MP4.
//!
//! **O que produz.** Cada clipe também grava `<dir>/<clip>/events.csv`: por quadro, as teclas que
//! o roteiro apertou, a posição do fazendeiro, a direção, energia e água, o clipe e o quadro de
//! animação na tela, se o mundo está segurado por um impacto e o estado da pesca.
//! `<dir>/summary.txt` resume cada clipe (energia gasta, golpes mostrados, itens ganhos), para
//! que quem revisa confira o vídeo contra os números. No navegador (wasm32) não há gravação de
//! arquivos: os PNG não são salvos.
//!
//! **Onde entra no schedule.** Dois sistemas na cadeia serial de `Update` (`main.rs`):
//! `drive_recorder` é o primeiro do grupo "Mundo", antes de `gameplay_input`, para que as teclas
//! que ele aperta sejam lidas no mesmo quadro; `capture_recorder` é o último sistema do quadro,
//! depois de toda a sincronização e apresentação, para registrar e fotografar o estado final.
//!
//! Ordem sugerida de leitura: `clips` (a lista de vídeos), os roteiros (`four_swings`,
//! `angler`, `in_and_out`...), `drive_recorder`, `stage`, `capture_recorder`, `finish_clip`.

use std::{fmt::Write as _, path::PathBuf, time::Duration};

use bevy::{platform::time::Instant, prelude::*};
use fazendinha_wasm::{
    types::{
        AnimalKind, CropKind, FarmPlot, FishingMode, InvSlot, MapId, Season, Weather, ITEM_MILKER,
        TILE,
    },
    world::{Game, FARM_H, FARM_W},
};

use crate::{
    actors::MainCamera,
    animator::{ImpactGate, PlayerAnim},
    pixelart::Clip as AnimClip,
    showcase::create_showcase_game,
    sim::{Screen, SimResource, UiState},
};

/// Quadros por segundo da gravação (e dos vídeos codificados).
///
/// Define o passo fixo de `time_step` (1/30 s de tempo do Bevy por quadro) e a conversão
/// quadros → segundos do `summary.txt`. Aumentar deixa o movimento mais suave e gera mais PNGs
/// por segundo de vídeo.
pub const FPS: f64 = 30.0;

/// Quadros entre montar um clipe e começar a gravar (câmera e cena assentam), 1,5 s a 30 FPS.
///
/// Nesse intervalo `capture_recorder` não salva nada; o roteiro também não roda.
const SETTLE_FRAMES: u32 = 45;

/// Bit de movimento para cima (W), igual ao de `Game::input_mask`.
const W: u8 = 1;
/// Bit de movimento para baixo (S).
const S: u8 = 2;
/// Bit de movimento para a esquerda (A).
const A: u8 = 4;
/// Bit de movimento para a direita (D).
const D: u8 = 8;
/// Bit extra (fora de `input_mask`) para segurar o Espaço, usado para recolher o peixe.
const SPACE: u8 = 16;
/// Teclas que o roteiro pode segurar, com o bit de `Keys::hold` de cada uma.
const HELD: [(u8, KeyCode); 5] = [
    (W, KeyCode::KeyW),
    (S, KeyCode::KeyS),
    (A, KeyCode::KeyA),
    (D, KeyCode::KeyD),
    (SPACE, KeyCode::Space),
];
/// Teclas numéricas na ordem dos espaços da hotbar: o índice 0 é a tecla 1 e o índice 9 é a 0.
const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Digit0,
];

/// O que o roteiro faz em um quadro.
#[derive(Clone, Copy, Default)]
struct Keys {
    /// Teclas seguradas neste quadro (bits de `HELD`); soltas assim que um quadro as omite.
    hold: u8,
    /// Uma tecla apertada neste quadro e solta no seguinte.
    tap: Option<KeyCode>,
    /// O clipe terminou: `drive_recorder` fecha este e monta o próximo.
    done: bool,
}

/// Estado do roteiro: uma fase e o quadro em que ela começou.
///
/// Os roteiros que reagem ao jogo (pesca, portas) avançam de fase quando o `Game` muda e medem
/// esperas a partir de `mark`.
#[derive(Clone, Copy, Default)]
struct Cue {
    /// Fase atual do roteiro (o significado de cada número é do roteiro).
    phase: u32,
    /// Quadro do clipe em que a fase começou.
    mark: u32,
}

/// Um roteiro: dado o quadro do clipe `f` (0 = primeiro quadro gravado), o jogo e o estado do
/// roteiro, diz que teclas apertar.
type Script = fn(f: u32, g: &Game, cue: &mut Cue) -> Keys;

/// Um vídeo a gravar: a cena, a câmera e o roteiro.
struct Clip {
    /// Nome da pasta (`<dir>/<name>/`) e do clipe nos logs; o prefixo numérico ordena os vídeos.
    name: &'static str,
    /// Altura visível da câmera, em unidades de mundo (tiles); menor = mais perto.
    zoom: f32,
    /// Mostra o HUD durante o clipe.
    hud: bool,
    /// Estação do jogo na cena.
    season: Season,
    /// Hora do jogo, em minutos desde a meia-noite (600 = 10:00); o relógio fica congelado.
    minutes: f32,
    /// Espaço da hotbar escolhido com a tecla numérica no quadro 6 (como um jogador faria).
    slot: Option<usize>,
    /// Ajusta o `Game` recém-criado (posição, canteiros, animais); `Err` vira uma linha
    /// "STAGING FAILED" no `summary.txt`, e o clipe é gravado assim mesmo.
    setup: fn(&mut Game) -> Result<(), String>,
    /// O roteiro de teclas.
    script: Script,
}

/// A lista de vídeos, na ordem em que são gravados.
///
/// Os clipes de ferramenta (`tool`) usam zoom 7,5, HUD, primavera às 10:00 e o roteiro de quatro
/// golpes; os de estação (`walk_in`) usam zoom 13,5, sem HUD, 12:00 e um passeio pela estrada.
/// Os espaços da hotbar seguem a barra da vitrine (`create_showcase_game`): 0 enxada,
/// 1 regador, 6 foice, 7 machado, 8 picareta, 9 vara. Obstáculos (`tiles::obstacle`): 1 erva,
/// 2 pedra, 3 galho, 4 rocha de minério, 6 capim alto.
fn clips() -> Vec<Clip> {
    type Setup = fn(&mut Game) -> Result<(), String>;
    let tool = |name: &'static str, slot: usize, setup: Setup| Clip {
        name,
        zoom: 7.5,
        hud: true,
        season: Season::Primavera,
        minutes: 600.0,
        slot: Some(slot),
        setup,
        script: four_swings,
    };
    let walk_in = |name: &'static str, season: Season, setup: Setup| Clip {
        name,
        zoom: 13.5,
        hud: false,
        season,
        minutes: 720.0,
        slot: None,
        setup,
        script: stroll,
    };
    vec![
        tool("01_enxada", 0, |g| open_ground(g, |_, _| {})),
        tool("02_regador", 1, |g| {
            // Os quatro tiles arados; leste e oeste (índices pares) com um nabo de 1 dia.
            open_ground(g, |p, i| {
                p.tilled = true;
                if i % 2 == 0 {
                    p.has_crop = true;
                    p.crop = CropKind::Turnip as u8;
                    p.days_grown = 1;
                }
            })
        }),
        tool("03_machado", 7, |g| open_ground(g, |p, _| p.obstacle = 3)),
        tool("04_picareta", 8, |g| {
            open_ground(g, |p, i| p.obstacle = if i % 2 == 0 { 2 } else { 4 })
        }),
        tool("05_foice", 6, |g| {
            open_ground(g, |p, i| p.obstacle = [6, 1, 6, 1][i])
        }),
        Clip {
            name: "06_pesca",
            zoom: 7.5,
            hud: true,
            season: Season::Primavera,
            minutes: 630.0,
            slot: Some(9),
            setup: by_the_pond,
            script: angler,
        },
        Clip {
            name: "07_colheita",
            zoom: 7.5,
            hud: true,
            season: Season::Primavera,
            minutes: 600.0,
            slot: Some(2),
            setup: at_the_beds,
            script: harvest_three,
        },
        Clip {
            name: "08_ordenha",
            zoom: 7.5,
            hud: true,
            season: Season::Primavera,
            minutes: 640.0,
            slot: Some(0),
            setup: beside_the_cow,
            script: twice_space,
        },
        Clip {
            name: "09_carinho",
            zoom: 7.5,
            hud: true,
            season: Season::Primavera,
            minutes: 640.0,
            slot: None,
            setup: beside_the_cow,
            script: twice_e,
        },
        Clip {
            name: "10_porta_galinheiro_com_galinhas",
            zoom: 9.0,
            hud: false,
            season: Season::Primavera,
            minutes: 640.0,
            slot: None,
            setup: coop_crowd,
            script: in_and_out,
        },
        Clip {
            name: "11_porta_celeiro_com_vaca_e_ovelha",
            zoom: 9.0,
            hud: false,
            season: Season::Primavera,
            minutes: 640.0,
            slot: None,
            setup: barn_crowd,
            script: in_and_out,
        },
        walk_in("12_estacao_primavera", Season::Primavera, by_the_road),
        walk_in("13_estacao_verao", Season::Verao, by_the_road),
        walk_in("14_estacao_outono", Season::Outono, by_the_road),
        walk_in("15_estacao_inverno", Season::Inverno, by_the_road),
    ]
}

// ---------------------------------------------------------------------------------------------
// Montagem das cenas
// ---------------------------------------------------------------------------------------------

/// Põe o fazendeiro na fazenda em `(tx, ty)` (tiles, fracionários) olhando para `dir`
/// (0 baixo, 1 cima, 2 esquerda, 3 direita).
///
/// Converte tiles em pixels da simulação (`× TILE`, 16).
fn place(g: &mut Game, tx: f32, ty: f32, dir: u8) {
    g.map = MapId::Farm;
    g.px = tx * TILE as f32;
    g.py = ty * TILE as f32;
    g.pdir = dir;
}

/// Se o tile `(x, y)` da fazenda é grama aberta: dentro da borda de 1 tile, sem tile especial,
/// sem colisão, sem arado, sem cultura e sem obstáculo.
fn open_tile(g: &Game, x: i32, y: i32) -> bool {
    if x < 1 || y < 1 || x >= FARM_W as i32 - 1 || y >= FARM_H as i32 - 1 {
        return false;
    }
    let i = y as usize * FARM_W + x as usize;
    let p = g.farm_plots[i];
    g.farm_tiles[i] == 0
        && !g.is_solid(MapId::Farm, x, y)
        && !p.tilled
        && !p.has_crop
        && p.obstacle == 0
}

/// Põe o fazendeiro em grama aberta cujos quatro vizinhos também são abertos (a mais perto da
/// área dos canteiros, longe dos animais), olhando para o leste, e deixa `prepare` arrumar os
/// vizinhos na ordem em que o roteiro os trabalha: leste, sul, oeste, norte.
///
/// Algoritmo: percorre o mapa inteiro (O(largura × altura)), filtra tiles abertos com os quatro
/// vizinhos abertos e fica com o de menor distância de Manhattan até o tile (8, 12). `prepare`
/// recebe o canteiro e o índice 0..4 da direção. Erro se nenhum tile servir.
fn open_ground(g: &mut Game, prepare: fn(&mut FarmPlot, usize)) -> Result<(), String> {
    let near = (8, 12);
    let spot = (0..FARM_H as i32)
        .flat_map(|y| (0..FARM_W as i32).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            open_tile(g, x, y)
                && [(1, 0), (0, 1), (-1, 0), (0, -1)]
                    .iter()
                    .all(|(dx, dy)| open_tile(g, x + dx, y + dy))
        })
        .min_by_key(|&(x, y)| (x - near.0).abs() + (y - near.1).abs())
        .ok_or("no open ground for the tool clip")?;
    for (i, (dx, dy)) in [(1, 0), (0, 1), (-1, 0), (0, -1)].into_iter().enumerate() {
        let idx = (spot.1 + dy) as usize * FARM_W + (spot.0 + dx) as usize;
        let mut plot = g.farm_plots[idx];
        prepare(&mut plot, i);
        g.farm_plots[idx] = plot;
    }
    place(g, spot.0 as f32 + 0.5, spot.1 as f32 + 0.5, 3);
    Ok(())
}

/// A margem do lago da cena de pesca do tour de capturas, de frente para a água (oeste).
fn by_the_pond(g: &mut Game) -> Result<(), String> {
    place(g, 10.4, 25.2, 2);
    Ok(())
}

/// Em pé nos canteiros, com morangos maduros à frente (norte), girassóis a oeste e tomates a
/// leste (os canteiros da vitrine).
///
/// Erro se algum dos três canteiros-alvo não estiver pronto para colher (a vitrine mudou).
fn at_the_beds(g: &mut Game) -> Result<(), String> {
    for (x, y) in [(12, 9), (11, 10), (13, 10)] {
        let p = &g.farm_plots[y * FARM_W + x];
        if !p.harvest_ready {
            return Err(format!("bed ({x}, {y}) is not ripe"));
        }
    }
    place(g, 12.5, 10.3, 1);
    Ok(())
}

/// A vaca estacionada no pasto com o fazendeiro um passo a oeste dela, de frente para ela; a
/// ordenhadeira no primeiro espaço da hotbar.
///
/// A vaca fica com o canto superior esquerdo no tile (31, 10,5), parada (`move_timer` de 10⁶ s:
/// nunca decide passear), com leite pronto e sem carinho hoje. O jogador fica 20 px a oeste do
/// centro dela, virado para o leste.
fn beside_the_cow(g: &mut Game) -> Result<(), String> {
    let cow = g
        .animals
        .iter()
        .position(|a| a.kind == AnimalKind::Cow && a.map == MapId::Farm)
        .ok_or("no cow on the farm")?;
    let a = &mut g.animals[cow];
    a.x = 31.0 * 16.0;
    a.y = 10.5 * 16.0;
    a.vx = 0.0;
    a.vy = 0.0;
    a.move_timer = 1.0e6;
    a.dir = 2;
    a.product_ready = true;
    a.petted_today = false;
    // Centro da vaca em pixels: `x`, `y` são o canto do sprite de 16 px.
    let (cx, cy) = (a.x + 8.0, a.y + 8.0);
    g.inv[0] = InvSlot {
        item: ITEM_MILKER,
        count: 1,
    };
    g.map = MapId::Farm;
    g.px = cx - 20.0;
    g.py = cy;
    g.pdir = 3;
    Ok(())
}

/// Estaciona um animal de `kind` com o centro em `(cx, cy)` (tiles) no mapa `map` (ele nunca sai
/// passeando sozinho; ainda dá um passo para o lado quando o fazendeiro esbarra nele).
///
/// É uma cópia (`clone`) do primeiro animal da espécie, acrescentada a `game.animals`: herda
/// nome, afeição e estados diários do original. Erro se não houver animal da espécie para copiar.
fn park(g: &mut Game, kind: AnimalKind, map: MapId, cx: f32, cy: f32) -> Result<(), String> {
    let mut a = g
        .animals
        .iter()
        .find(|a| a.kind == kind)
        .cloned()
        .ok_or(format!("no {kind:?} to copy"))?;
    a.map = map;
    a.x = cx * 16.0 - 8.0;
    a.y = cy * 16.0 - 8.0;
    a.vx = 0.0;
    a.vy = 0.0;
    a.move_timer = 1.0e6;
    g.animals.push(a);
    Ok(())
}

/// Galinhas na frente da porta do galinheiro (uma bem no caminho) e um grupo lá dentro, perto da
/// saída.
fn coop_crowd(g: &mut Game) -> Result<(), String> {
    park(g, AnimalKind::Chicken, MapId::Farm, 36.5, 8.7)?;
    park(g, AnimalKind::Chicken, MapId::Farm, 35.4, 9.6)?;
    park(g, AnimalKind::Chicken, MapId::Coop, 8.0, 8.2)?;
    park(g, AnimalKind::Chicken, MapId::Coop, 7.2, 7.4)?;
    park(g, AnimalKind::Chicken, MapId::Coop, 8.9, 7.4)?;
    place(g, 36.5, 10.8, 1);
    Ok(())
}

/// Uma vaca e uma ovelha na frente da porta do celeiro e uma vaca e uma ovelha lá dentro, perto
/// da saída.
fn barn_crowd(g: &mut Game) -> Result<(), String> {
    park(g, AnimalKind::Cow, MapId::Farm, 30.5, 8.9)?;
    park(g, AnimalKind::Sheep, MapId::Farm, 31.8, 8.9)?;
    park(g, AnimalKind::Cow, MapId::Barn, 8.0, 8.0)?;
    park(g, AnimalKind::Sheep, MapId::Barn, 6.8, 7.0)?;
    place(g, 30.5, 11.2, 1);
    Ok(())
}

/// Na estrada da fazenda, a oeste dos canteiros, olhando para o leste.
fn by_the_road(g: &mut Game) -> Result<(), String> {
    place(g, 6.5, 15.5, 3);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Roteiros
// ---------------------------------------------------------------------------------------------

/// Um quadro que só toca a tecla `k` (aperta agora, solta no próximo).
fn tap(k: KeyCode) -> Keys {
    Keys {
        tap: Some(k),
        ..Default::default()
    }
}

/// Quatro golpes: leste (como montado) e, antes de cada um dos outros três, um toque curto de S,
/// A e W vira o fazendeiro para o sul, o oeste e o norte.
///
/// Linha do tempo em quadros (30 FPS): Espaço em 20, 56, 92 e 128; S segurado em 50–51, A em
/// 86–87, W em 122–123 (dois quadros bastam para virar sem sair do tile); fim em 170 (≈ 5,7 s).
fn four_swings(f: u32, _: &Game, _: &mut Cue) -> Keys {
    let mut k = match f {
        20 | 56 | 92 | 128 => tap(KeyCode::Space),
        _ => Keys::default(),
    };
    for (at, mask) in [(50, S), (86, A), (122, W)] {
        if (at..at + 2).contains(&f) {
            k.hold = mask;
        }
    }
    k.done = f >= 170;
    k
}

/// Colhe ao norte e depois se vira para o oeste e para o leste para os dois canteiros seguintes.
///
/// Espaço em 20, 56 e 92; A segurado em 50–51 e D em 86–87; fim em 135 (4,5 s).
fn harvest_three(f: u32, _: &Game, _: &mut Cue) -> Keys {
    let mut k = match f {
        20 | 56 | 92 => tap(KeyCode::Space),
        _ => Keys::default(),
    };
    for (at, mask) in [(50, A), (86, D)] {
        if (at..at + 2).contains(&f) {
            k.hold = mask;
        }
    }
    k.done = f >= 135;
    k
}

/// Espaço duas vezes (quadros 20 e 80): o segundo toque mostra que não há mais nada a tirar hoje.
fn twice_space(f: u32, _: &Game, _: &mut Cue) -> Keys {
    let mut k = if f == 20 || f == 80 {
        tap(KeyCode::Space)
    } else {
        Keys::default()
    };
    k.done = f >= 130;
    k
}

/// E duas vezes (quadros 20 e 80): uma reação feliz a cada vez (a afeição é dada uma vez por dia).
fn twice_e(f: u32, _: &Game, _: &mut Cue) -> Keys {
    let mut k = if f == 20 || f == 80 {
        tap(KeyCode::KeyE)
    } else {
        Keys::default()
    };
    k.done = f >= 140;
    k
}

/// Lança com Espaço, espera o '!', fisga com Espaço depois de um tempo de reação de jogador e
/// segura Espaço sempre que a barra precisa subir para ficar sobre o peixe.
///
/// Máquina de fases (`cue.phase`):
///
/// ```text
/// 0: toca Espaço no quadro 20 (lança); mordida (BiteAlert) → fase 1; linha fora da água
///    depois do quadro 40 (Idle) → fase 3 (desiste);
/// 1: 9 quadros (0,3 s, tempo de reação) depois da mordida, toca Espaço (fisga) → fase 2;
/// 2: recolhendo (Reeling): segura Espaço se o peixe está acima do centro da barra, com uma
///    previsão de 0,25 s da velocidade da barra; pesca encerrada (Idle) → fase 3;
/// 3: espera 90 quadros (3 s) para o vídeo mostrar o resultado e termina.
/// ```
///
/// Posições da barra e do peixe vão de 0 a 1 ao longo da trilha do minijogo. Teto de 1200
/// quadros (40 s) para nunca travar a gravação.
fn angler(f: u32, g: &Game, cue: &mut Cue) -> Keys {
    let mut k = Keys::default();
    let fishing = &g.fishing;
    match cue.phase {
        0 => {
            if f == 20 {
                k.tap = Some(KeyCode::Space);
            } else if f > 20 && fishing.mode == FishingMode::BiteAlert {
                *cue = Cue { phase: 1, mark: f };
            } else if f > 40 && fishing.mode == FishingMode::Idle {
                *cue = Cue { phase: 3, mark: f };
            }
        }
        1 => {
            if f == cue.mark + 9 {
                k.tap = Some(KeyCode::Space);
                *cue = Cue { phase: 2, mark: f };
            }
        }
        2 => match fishing.mode {
            FishingMode::Reeling => {
                // Centro da barra na trilha (0..1).
                let centre = fishing.bar_pos + fishing.bar_size * 0.5;
                if fishing.fish_pos - centre - fishing.bar_vel * 0.25 > 0.0 {
                    k.hold = SPACE;
                }
            }
            FishingMode::Idle if f > cue.mark + 3 => *cue = Cue { phase: 3, mark: f },
            _ => {}
        },
        _ => k.done = f >= cue.mark + 90,
    }
    k.done |= f >= 1200;
    k
}

/// Sobe pela porta até entrar, dá uns passos para dentro, se vira e sai passando pelos animais
/// de dentro, e então se afasta alguns passos da porta.
///
/// Fases: 0 = a partir do quadro 15 segura W até o mapa deixar de ser a fazenda; 1 = mais 10
/// quadros de W lá dentro e uma pausa até 40 quadros após entrar; 2 = segura S até voltar à
/// fazenda; 3 = mais 22 quadros de S e termina 50 quadros após sair. Teto de 600 quadros (20 s).
fn in_and_out(f: u32, g: &Game, cue: &mut Cue) -> Keys {
    let mut k = Keys::default();
    match cue.phase {
        0 if f >= 15 => {
            k.hold = W;
            if g.map != MapId::Farm {
                *cue = Cue { phase: 1, mark: f };
            }
        }
        1 => {
            if f < cue.mark + 10 {
                k.hold = W;
            } else if f >= cue.mark + 40 {
                *cue = Cue { phase: 2, mark: f };
            }
        }
        2 => {
            k.hold = S;
            if g.map == MapId::Farm {
                *cue = Cue { phase: 3, mark: f };
            }
        }
        3 => {
            if f < cue.mark + 22 {
                k.hold = S;
            }
            k.done = f >= cue.mark + 50;
        }
        _ => {}
    }
    k.done |= f >= 600;
    k
}

/// Um passeio lento para o leste pela estrada da fazenda: D segurado dos quadros 15 a 109, fim
/// em 135.
fn stroll(f: u32, _: &Game, _: &mut Cue) -> Keys {
    Keys {
        hold: if (15..110).contains(&f) { D } else { 0 },
        tap: None,
        done: f >= 135,
    }
}

// ---------------------------------------------------------------------------------------------
// Condutor
// ---------------------------------------------------------------------------------------------

/// Fase do gravador.
///
/// ```text
/// Waiting --(pré-aquecimento acabou)--> Settle(0..45) --> Play(0..) --(roteiro: done)-->
///     Settle(0) do clipe seguinte ... --(último clipe)--> Drain --(2,5 s)--> AppExit
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// O pré-aquecimento de shaders ainda está rodando (painel de carregamento aberto).
    Waiting,
    /// Cena montada; quadros já esperados (até `SETTLE_FRAMES`), sem gravar.
    Settle(u32),
    /// Gravando: o número é o quadro do clipe, avançado por `capture_recorder` no fim de cada
    /// quadro.
    Play(u32),
    /// Todos os clipes feitos: espera os últimos quadros chegarem ao disco.
    Drain,
}

/// Estado do gravador de vídeos (recurso do Bevy, criado em `main.rs` com a pasta de
/// `--record`, ou `None`).
///
/// `drive_recorder` (início do quadro) e `capture_recorder` (fim do quadro) o recebem como
/// `ResMut<Recorder>`; o resto do app não o lê.
#[derive(Resource)]
pub struct Recorder {
    /// Pasta de saída; `None` desliga o gravador (sem `--record`, ou depois do fim).
    dir: Option<PathBuf>,
    /// Os vídeos a gravar (`clips()`).
    clips: Vec<Clip>,
    /// Índice do clipe atual em `clips`.
    index: usize,
    /// Fase do gravador.
    phase: Phase,
    /// Estado do roteiro do clipe atual.
    cue: Cue,
    /// Bits de `HELD` apertados agora no `ButtonInput` (para soltar só o que mudou).
    held: u8,
    /// Teclas que o roteiro apertou neste quadro (para o log).
    pressed: String,
    /// Conteúdo do `events.csv` do clipe atual (uma linha por quadro gravado).
    log: String,
    /// Conteúdo do `summary.txt` (uma linha por clipe).
    summary: String,
    /// Fotografia do jogo no primeiro quadro gravado do clipe, para o resumo.
    start: Option<Snapshot>,
    /// Clipes de animação de ação (não parado nem andando) que começaram durante o clipe.
    swings: u32,
    /// Último clipe de ação e quadro na tela, para detectar um clipe recomeçando.
    last_shown: Option<(AnimClip, u8)>,
    /// A tecla tocada no quadro anterior, solta neste quadro.
    tapped: Option<KeyCode>,
    /// Instante (relógio real) em que a fase `Drain` encerra o app.
    drain_until: Option<Instant>,
}

/// O que um clipe mudou, para o `summary.txt`.
#[derive(Clone)]
struct Snapshot {
    /// Energia do jogador.
    energy: i32,
    /// Cargas de água do regador.
    water: i32,
    /// Itens na mochila: `(id do item, quantidade total somando os espaços)`.
    items: Vec<(u16, u32)>,
}

/// Fotografa energia, água e o total de cada item da mochila (espaços vazios, id 0, ignorados).
///
/// O(espaços × itens distintos), com busca linear: a mochila é pequena.
fn snapshot(g: &Game) -> Snapshot {
    let mut items: Vec<(u16, u32)> = Vec::new();
    for s in g.inv.iter().filter(|s| s.item != 0) {
        match items.iter_mut().find(|(i, _)| *i == s.item) {
            Some(e) => e.1 += s.count as u32,
            None => items.push((s.item, s.count as u32)),
        }
    }
    Snapshot {
        energy: g.energy,
        water: g.water_charges,
        items,
    }
}

impl Recorder {
    /// Cria o gravador; `dir = None` deixa-o inativo (o caso normal, sem `--record`).
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            clips: clips(),
            index: 0,
            phase: Phase::Waiting,
            cue: Cue::default(),
            held: 0,
            pressed: String::new(),
            log: String::new(),
            summary: String::new(),
            start: None,
            swings: 0,
            last_shown: None,
            tapped: None,
            drain_until: None,
        }
    }

    /// Se há uma gravação em curso (há pasta de saída).
    pub fn active(&self) -> bool {
        self.dir.is_some()
    }

    /// Pasta do clipe atual (`<dir>/<nome>`), ou `None` se inativo ou depois do último clipe.
    fn clip_dir(&self) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(self.clips.get(self.index)?.name))
    }
}

/// O passo fixo de tempo de uma gravação: cada atualização do Bevy avança exatamente 1/`FPS` s.
///
/// `TimeUpdateStrategy::ManualDuration` faz o `Time` ignorar o relógio real; inserido por
/// `main.rs` só com `--record`.
pub fn time_step() -> bevy::time::TimeUpdateStrategy {
    bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / FPS))
}

/// Antes de `gameplay_input`: monta os clipes e aperta as teclas do roteiro.
///
/// Sistema de `Update` (primeiro do grupo "Mundo" em `main.rs`). Parâmetros: `ResMut` dos
/// recursos que ele altera (gravador, simulação, estado da UI, `ButtonInput<KeyCode>`), a
/// `Query<&mut MainCamera>` para mudar o zoom e um `MessageWriter<AppExit>` para encerrar o app.
///
/// Por fase:
///
/// ```text
/// Waiting:   espera o pré-aquecimento (`ui.loading` vazio) e monta o primeiro clipe;
/// Settle(n): conta quadros; em SETTLE_FRAMES passa a Play(0) e fotografa o início;
/// Play(f):   roda o roteiro (no quadro 6, toca a tecla do espaço da hotbar do clipe);
///            done → fecha o clipe, solta tudo, monta o próximo ou entra em Drain e grava
///            summary.txt; senão solta a tecla tocada no quadro anterior, aperta/solta as
///            seguradas e aperta a tecla tocada agora;
/// Drain:     2,5 s de relógio real e então AppExit::Success.
/// ```
///
/// Efeitos: escreve no `ButtonInput<KeyCode>` (como o teclado faria), troca o `Game` inteiro ao
/// montar um clipe e grava arquivos em `<dir>`.
#[allow(clippy::too_many_arguments)]
pub fn drive_recorder(
    mut rec: ResMut<Recorder>,
    mut sim: ResMut<SimResource>,
    mut ui: ResMut<UiState>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut cam_q: Query<&mut MainCamera>,
    mut exit: MessageWriter<AppExit>,
) {
    // Reempréstimo do `ResMut` como `&mut Recorder` comum, para passar a funções auxiliares e
    // acessar campos diferentes ao mesmo tempo.
    let rec = &mut *rec;
    if !rec.active() {
        return;
    }
    rec.pressed.clear();
    match rec.phase {
        Phase::Waiting => {
            if ui.loading.is_none() {
                stage(rec, &mut sim, &mut ui, &mut keys, &mut cam_q);
            }
        }
        Phase::Settle(n) => {
            rec.phase = if n + 1 >= SETTLE_FRAMES {
                Phase::Play(0)
            } else {
                Phase::Settle(n + 1)
            };
            if let Phase::Play(_) = rec.phase {
                rec.start = Some(snapshot(&sim.game));
            }
        }
        Phase::Play(f) => {
            let clip = &rec.clips[rec.index];
            let mut cue = rec.cue;
            let mut k = (clip.script)(f, &sim.game, &mut cue);
            if f == 6 {
                if let Some(slot) = clip.slot {
                    k.tap = Some(DIGITS[slot]);
                }
            }
            rec.cue = cue;
            if k.done {
                finish_clip(rec, &sim.game);
                release_all(rec, &mut keys);
                rec.index += 1;
                if rec.index < rec.clips.len() {
                    stage(rec, &mut sim, &mut ui, &mut keys, &mut cam_q);
                } else {
                    rec.phase = Phase::Drain;
                    if let Some(dir) = &rec.dir {
                        let _ = std::fs::write(dir.join("summary.txt"), &rec.summary);
                    }
                }
                return;
            }
            // A tecla tocada no quadro anterior sobe. Se o roteiro segura essa tecla daqui em
            // diante, o laço das seguradas abaixo a aperta de novo: um aperto novo, como o
            // recolhimento do peixe exige (continuar segurando desde a fisgada não recolhe,
            // nem para um jogador).
            if let Some(code) = rec.tapped.take() {
                keys.release(code);
                for (bit, c) in HELD {
                    if c == code {
                        rec.held &= !bit;
                    }
                }
            }
            // Teclas seguradas: aperta o que o roteiro segura (de novo depois que uma perda de
            // foco as soltou) e solta o que ele largou.
            for (bit, code) in HELD {
                if k.hold & bit != 0 {
                    keys.press(code);
                    if rec.held & bit == 0 {
                        let _ = write!(rec.pressed, "+{code:?} ");
                    }
                } else if rec.held & bit != 0 {
                    keys.release(code);
                    let _ = write!(rec.pressed, "-{code:?} ");
                }
            }
            rec.held = k.hold;
            if let Some(code) = k.tap {
                keys.press(code);
                rec.tapped = Some(code);
                let _ = write!(rec.pressed, "tap {code:?} ");
            }
        }
        Phase::Drain => {
            let until = *rec
                .drain_until
                .get_or_insert(Instant::now() + Duration::from_millis(2500));
            if Instant::now() >= until {
                exit.write(AppExit::Success);
                rec.dir = None;
            }
        }
    }
}

/// Solta toda tecla que o gravador pode ter apertado (seguradas, números e E) e zera o registro.
fn release_all(rec: &mut Recorder, keys: &mut ButtonInput<KeyCode>) {
    for (_, code) in HELD {
        keys.release(code);
    }
    for code in DIGITS {
        keys.release(code);
    }
    keys.release(KeyCode::KeyE);
    rec.held = 0;
    rec.tapped = None;
}

/// Monta o clipe `rec.index`: um `Game` de vitrine novo ajustado pelo clipe, a UI em jogo e a
/// câmera no zoom do clipe.
///
/// Passos: solta as teclas; cria a fazenda de vitrine com a estação, tempo ensolarado, a hora,
/// energia e água cheias e os animais onde a hora os põe; roda `setup` (falha vira linha no
/// resumo); troca `sim.game` e incrementa `sim.epoch` (o que faz `manage_scene` reconstruir a
/// cena); congela o relógio e limpa movimento injetado e pose congelada; fecha painéis; zera o
/// log (com o cabeçalho do CSV) e os contadores; entra em `Settle(0)` e cria a pasta do clipe.
fn stage(
    rec: &mut Recorder,
    sim: &mut SimResource,
    ui: &mut UiState,
    keys: &mut ButtonInput<KeyCode>,
    cam_q: &mut Query<&mut MainCamera>,
) {
    release_all(rec, keys);
    let clip = &rec.clips[rec.index];
    let mut g = create_showcase_game();
    g.season = clip.season;
    g.weather = Weather::Sunny;
    g.minutes = clip.minutes;
    g.energy = g.max_energy;
    g.water_charges = g.max_water;
    g.sync_animal_locations();
    if let Err(e) = (clip.setup)(&mut g) {
        let _ = writeln!(rec.summary, "{}: STAGING FAILED: {e}", clip.name);
        warn!("record {}: staging failed: {e}", clip.name);
    }
    sim.game = g;
    sim.epoch += 1;
    sim.clock_frozen = true;
    sim.scripted_mask = 0;
    sim.pose_override = None;
    ui.screen = Screen::Playing;
    ui.panel = None;
    ui.confirm = None;
    ui.hud_visible = clip.hud;
    if let Ok(mut cam) = cam_q.single_mut() {
        cam.viewport_height = clip.zoom;
    }
    rec.cue = Cue::default();
    rec.log = String::from(
        "frame,keys,map,x,y,dir,energy,water,anim_clip,anim_frame,world_held,fishing_mode\n",
    );
    rec.swings = 0;
    rec.last_shown = None;
    rec.phase = Phase::Settle(0);
    if let Some(dir) = rec.clip_dir() {
        let _ = std::fs::create_dir_all(&dir);
    }
    info!("record {}: staged", rec.clips[rec.index].name);
}

/// Fecha o clipe atual: grava `events.csv` e acrescenta a linha do clipe ao resumo.
///
/// A linha traz quadros gravados e duração (quadros / `FPS`), energia e água no início e no fim,
/// clipes de ação mostrados e, por item, a quantidade antes → depois (inclusive itens que
/// sumiram). Chamada por `drive_recorder` no quadro em que o roteiro diz `done`, antes de montar
/// o próximo clipe. Erros de escrita em disco são ignorados.
fn finish_clip(rec: &mut Recorder, g: &Game) {
    let Some(dir) = rec.clip_dir() else { return };
    let _ = std::fs::write(dir.join("events.csv"), &rec.log);
    let name = rec.clips[rec.index].name;
    let Some(start) = rec.start.take() else {
        return;
    };
    let end = snapshot(g);
    let mut changes: Vec<String> = Vec::new();
    for (item, n) in &end.items {
        let before = start
            .items
            .iter()
            .find(|(i, _)| i == item)
            .map_or(0, |e| e.1);
        if *n != before {
            changes.push(format!("item {item}: {before} -> {n}"));
        }
    }
    for (item, n) in &start.items {
        if !end.items.iter().any(|(i, _)| i == item) {
            changes.push(format!("item {item}: {n} -> 0"));
        }
    }
    let frames = match rec.phase {
        Phase::Play(f) => f,
        _ => 0,
    };
    let _ = writeln!(
        rec.summary,
        "{name}: {frames} frames ({:.1} s); energy {} -> {}; water {} -> {}; one-shot clips started {}; {}",
        frames as f64 / FPS,
        start.energy,
        end.energy,
        start.water,
        end.water,
        rec.swings,
        if changes.is_empty() { "no item changes".to_string() } else { changes.join(", ") }
    );
    info!("record {name}: {frames} frames");
}

/// Fim do quadro: registra o que está na tela e salva o quadro.
///
/// Último sistema da cadeia de `Update`, então vê o quadro já sincronizado e animado. Só age na
/// fase `Play(f)`: conta golpes, acrescenta a linha `f` ao `events.csv` (posição em tiles com uma
/// casa decimal; `world_held` = portão de impacto fechado agora; `fishing_mode` como número),
/// pede a captura da janela como `<dir>/<clip>/ffff.png` e avança para `Play(f + 1)`.
///
/// A captura usa a API de screenshot do Bevy: `commands.spawn(Screenshot::primary_window())`
/// cria uma entidade que pede a imagem do próximo quadro renderizado, e `.observe(save_to_disk)`
/// registra um observador que grava o PNG quando ela fica pronta (alguns quadros depois, daí a
/// fase `Drain`). `Commands` só aplica a criação no fim do sistema. No navegador não há disco:
/// nada é salvo.
pub fn capture_recorder(
    mut commands: Commands,
    mut rec: ResMut<Recorder>,
    sim: Res<SimResource>,
    anim: Res<PlayerAnim>,
    gate: Res<ImpactGate>,
    time: Res<Time>,
) {
    let rec = &mut *rec;
    let Phase::Play(f) = rec.phase else { return };
    let Some(dir) = rec.clip_dir() else { return };
    let g = &sim.game;
    let (clip, frame) = anim.key.map_or((String::from("-"), 0), |k| {
        (format!("{:?}", k.clip), k.frame)
    });
    // Um clipe de ação começando (não um laço: parado, andando, espera/mordida/recolhimento da
    // pesca): um clipe novo, ou o mesmo clipe de volta a um quadro anterior (dois golpes
    // seguidos da mesma ferramenta). Conta os golpes que o vídeo mostra.
    if let Some(k) = anim.key {
        let looping = k.clip.looping();
        if !looping
            && rec
                .last_shown
                .is_none_or(|(c, fr)| c != k.clip || k.frame < fr)
        {
            rec.swings += 1;
        }
        rec.last_shown = (!looping).then_some((k.clip, k.frame));
    }
    let held = gate.closed(time.elapsed_secs());
    let line = format!(
        "{f},{},{},{:.1},{:.1},{},{},{},{clip},{frame},{},{}\n",
        rec.pressed.trim(),
        g.map.name(),
        g.px / 16.0,
        g.py / 16.0,
        g.pdir,
        g.energy,
        g.water_charges,
        held,
        g.fishing.mode as u8
    );
    rec.log.push_str(&line);
    #[cfg(not(target_arch = "wasm32"))]
    commands
        .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
        .observe(bevy::render::view::screenshot::save_to_disk(
            dir.join(format!("{f:04}.png")),
        ));
    #[cfg(target_arch = "wasm32")]
    let _ = (&mut commands, dir);
    rec.phase = Phase::Play(f + 1);
}

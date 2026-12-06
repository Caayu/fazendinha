//! Cenas 3D estáticas dos sete interiores: casa da fazenda, Armazém Geral, Rancho, Ferraria,
//! Taverna, Celeiro e Galinheiro (`MapId::Farmhouse` a `MapId::Coop`, todos de 16 x 12 tiles).
//!
//! `scene::build_scene` manda para `build` todo mapa que não é fazenda, vila, montanha nem mina.
//! Um único `build` serve os sete: o que muda de um para outro é o tema de cores (`theme`), a
//! mobília lida dos tiles e a decoração de parede (`dress_room`). A `SceneKey` de um interior
//! tem estação 0 e variante 0: a mesma cena serve o ano todo, e o interior da casa não lê
//! `house_level` nem `house_style`.
//!
//! **Corte em maquete** (*cutaway*): a parede do fundo (norte) tem altura cheia e janelas; as
//! paredes laterais descem em curva até a altura do joelho perto da câmera, e a parede da frente
//! é só uma mureta com o vão da porta. Assim a sala inteira fica legível pela câmera inclinada
//! de 40° (`actors::PITCH_DEG`), que olha do sul para o norte.
//!
//! **Mobília a partir dos tiles**: cada id do catálogo `tiles` vira um prop do `kit`, na mesma
//! célula que o núcleo usa para colisão, então o que se vê bate com onde o jogador esbarra.
//! Um caso especial: nos interiores, `tiles::FLOWERBED` (9) faz o papel de vaso de planta e é
//! desenhado como vaso verde (`push_potted_plant` com `flowering = false`), não como canteiro;
//! `tiles::POTTED_PLANT` (25) é o vaso florido. O frontend 2D, ao contrário, mostra o
//! `FLOWERBED` como canteiro (ver o comentário em `src/world/maps.rs`).
//!
//! O que muda jogando (decorações do jogador, ovos no galinheiro) fica em `actors.rs`.
//!
//! Malhas: tudo vai para um só `Kit` despejado como `"Room"`, ou seja, no máximo 8 lotes (um
//! por família de material) por interior. Luzes: a luz geral da sala, duas arandelas e as luzes
//! próprias de cada cômodo (fogão, forja, lareira, lampiões), todas sempre acesas; quem marca a
//! hora do dia são as vidraças (`kit.sky`, material `window_indoor`).
//!
//! Ordem de leitura: `Theme`/`theme`, `build`, `push_room_shell`, `push_floor_tile`,
//! `dress_room` e os ajudantes de parede (`back_window`, `picture`, `wall_shelf`).

use bevy::prelude::*;
use fazendinha_wasm::tiles;
use fazendinha_wasm::{
    types::MapId,
    world::{Game, INDOOR_H, INDOOR_W},
};

use super::{kit::*, Batches, BuildCtx, LightingKind, SceneBuild, SceneKey, SceneLight};
use crate::meshes::hash2;

/// Paleta e tipo de piso de um interior.
///
/// Todas as cores são cores de vértice lineares (`kit::c`), que multiplicam o material
/// compartilhado (branco) do lote.
struct Theme {
    /// Cor base do piso (tábuas, palha ou pedra).
    floor: [f32; 4],
    /// Cor das paredes (papel de parede ou tábuas).
    wall: [f32; 4],
    /// Cor do lambri: a faixa de baixo da parede do fundo, até 1,05 de altura.
    wainscot: [f32; 4],
    /// Cor de acabamentos: rodapés, cimalhas, molduras de janela.
    trim: [f32; 4],
    /// Tampo dos balcões (`tiles::COUNTER`).
    counter_top: [f32; 4],
    /// Frente dos balcões.
    counter_front: [f32; 4],
    /// Piso de palha e paredes de tábuas (celeiro e galinheiro).
    straw: bool,
    /// Piso de lajes de pedra (ferraria).
    stone_floor: bool,
}

/// Devolve o tema de cores de `map`.
///
/// Qualquer mapa fora da lista cai no último braço (o do galinheiro). O fecho `t` monta um
/// `Theme` com piso de tábuas; os braços de celeiro, galinheiro e ferraria usam a sintaxe de
/// atualização de struct (`Theme { straw: true, ..t(...) }`), que copia os campos restantes do
/// valor de base. Celeiro e galinheiro recebem `WHITE` nas cores de balcão; esses mapas não têm
/// `tiles::COUNTER`.
fn theme(map: MapId) -> Theme {
    let t = |floor, wall, wainscot, trim, counter_top, counter_front| Theme {
        floor,
        wall,
        wainscot,
        trim,
        counter_top,
        counter_front,
        straw: false,
        stone_floor: false,
    };
    match map {
        MapId::Farmhouse => t(
            c(0.76, 0.54, 0.33),
            c(0.97, 0.90, 0.74),
            c(0.56, 0.68, 0.52),
            c(0.40, 0.26, 0.16),
            c(0.70, 0.48, 0.30),
            c(0.60, 0.40, 0.24),
        ),
        MapId::GeneralStore => t(
            c(0.82, 0.64, 0.42),
            c(0.80, 0.91, 0.84),
            c(0.26, 0.50, 0.48),
            c(0.30, 0.22, 0.15),
            c(0.97, 0.91, 0.76),
            c(0.28, 0.54, 0.50),
        ),
        MapId::RanchShop => t(
            c(0.64, 0.44, 0.27),
            c(0.70, 0.34, 0.27),
            c(0.42, 0.28, 0.18),
            c(0.95, 0.92, 0.84),
            c(0.72, 0.52, 0.32),
            c(0.56, 0.36, 0.22),
        ),
        MapId::Blacksmith => Theme {
            stone_floor: true,
            ..t(
                c(0.54, 0.52, 0.50),
                c(0.60, 0.58, 0.56),
                c(0.36, 0.30, 0.26),
                c(0.30, 0.22, 0.16),
                c(0.26, 0.27, 0.30),
                c(0.42, 0.30, 0.20),
            )
        },
        MapId::Tavern => t(
            c(0.68, 0.46, 0.28),
            c(0.97, 0.87, 0.72),
            c(0.42, 0.27, 0.17),
            c(0.36, 0.22, 0.14),
            c(0.52, 0.31, 0.19),
            c(0.44, 0.27, 0.16),
        ),
        MapId::Barn => Theme {
            straw: true,
            ..t(
                c(0.90, 0.76, 0.42),
                c(0.55, 0.38, 0.24),
                c(0.44, 0.30, 0.19),
                c(0.34, 0.22, 0.14),
                WHITE,
                WHITE,
            )
        },
        _ => Theme {
            straw: true,
            ..t(
                c(0.92, 0.80, 0.46),
                c(0.80, 0.64, 0.44),
                c(0.62, 0.46, 0.30),
                c(0.44, 0.30, 0.19),
                WHITE,
                WHITE,
            )
        },
    }
}

/// Altura das paredes do fundo, em unidades de mundo (as laterais começam nela e descem).
///
/// Mudá-la altera a parede do fundo, a cimalha e o ponto de partida das laterais; janelas,
/// quadros e prateleiras de `dress_room` estão em alturas fixas e não acompanham.
const WALL_H: f32 = 3.3;

/// Monta a cena estática do interior indicado por `key.map()`.
///
/// Efeitos: adiciona malhas a `ctx.meshes`; não cria material de terreno (sem splat) e não
/// altera o `Game`. Chamada por `scene::build_scene` para os sete interiores.
///
/// Passos:
///
/// ```text
/// 1. chão escuro enorme em y −0,05, para a cor de fundo nunca aparecer pelas frestas
/// 2. piso tile a tile (linhas 1..=11, colunas 1..=14), conforme o tema
/// 3. casca da sala (push_room_shell)
/// 4. mobília: um prop por tile reconhecido (tabela abaixo)
/// 5. decoração de parede do cômodo (dress_room)
/// 6. luz geral de 26.000 lm + 2 arandelas, todas sempre acesas; 8 partículas de poeira
/// 7. Kit "Room" -> Batches::finish
/// ```
///
/// Tile -> prop (`(x, z)` = canto do tile, `(cx, cz)` = centro):
///
/// ```text
/// BED           push_bed, só no tile de cima da cama de 2 tiles (o de baixo é pulado)
/// STOVE         push_stove, só no tile da esquerda; + luz da brasa e respiro de fumaça
/// FLOWERBED     push_potted_plant(flowering = false): nos interiores é um vaso verde
/// POTTED_PLANT  push_potted_plant(flowering = true): vaso florido
/// COUNTER       push_counter (cores do tema)
/// TROUGH, NESTING_BOX, BARREL, HAY_BALE, CRATE (altura 0,62)
/// TABLE         push_table (toalha vermelha na taverna, creme no resto) + 2 cadeiras
/// BOOKSHELF     push_bookshelf, encostada no norte do tile; semente 7·tx + ty
/// RUG           um tapete só, cobrindo o retângulo de todos os tiles RUG (rug_extent)
/// ```
///
/// As condições "o tile de cima/da esquerda é diferente" desenham móveis de 2 tiles uma vez só.
/// Custo: O(16 x 12) tiles.
pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let map = key.map();
    let th = theme(map);
    let mut out = SceneBuild::new(
        key,
        Vec2::new(INDOOR_W as f32, INDOOR_H as f32),
        LightingKind::Interior,
    );
    // Um só `Kit` para a sala inteira (lotes `Room_*`).
    let mut kit = Kit::default();
    let (w, h) = (INDOOR_W as i32, INDOOR_H as i32);

    // Chão escuro de 56 x 50 em volta de tudo, para a cor de fundo nunca aparecer pelas
    // frestas entre paredes e piso.
    kit.solid.push_quad_with_normal(
        Vec3::new(-20.0, -0.05, 30.0),
        Vec3::new(36.0, -0.05, 30.0),
        Vec3::new(36.0, -0.05, -20.0),
        Vec3::new(-20.0, -0.05, -20.0),
        Vec3::Y,
        c(0.10, 0.08, 0.07),
    );

    // Piso: linhas 1..=11 e colunas 1..=14 (a linha 0 e as colunas 0 e 15 ficam sob as
    // paredes). A linha 1 fica quase toda sob a parede do fundo, e a 11 é a soleira da porta.
    for ty in 1..h {
        for tx in 1..w - 1 {
            push_floor_tile(&mut kit, &th, tx, ty);
        }
    }
    push_room_shell(&mut kit, &th);

    // Mobília a partir dos tiles do núcleo (ver a tabela no `///` acima).
    // O tapete é desenhado uma vez, no primeiro tile `RUG` encontrado, cobrindo todos eles.
    let mut rug_done = false;
    for ty in 0..h {
        for tx in 0..w {
            let t = game.get_tile(map, tx, ty);
            // Canto noroeste e centro do tile, em unidades de mundo.
            let (x, z) = (tx as f32, ty as f32);
            let (cx, cz) = (x + 0.5, z + 0.5);
            match t {
                // Os guardas `if` dos braços abaixo pulam a segunda metade de móveis de 2
                // tiles: a cama (norte-sul) e o fogão (leste-oeste).
                tiles::BED if game.get_tile(map, tx, ty - 1) != tiles::BED => {
                    push_bed(&mut kit, x, z)
                }
                tiles::STOVE if game.get_tile(map, tx - 1, ty) != tiles::STOVE => {
                    let ember = push_stove(&mut kit, x, z);
                    // Brasa do fogão: luz alaranjada de 9.000 lm, alcance 4,5, sempre acesa.
                    out.lights.push(SceneLight {
                        pos: ember,
                        color: Color::srgb(1.0, 0.58, 0.26),
                        intensity: 9_000.0,
                        range: 4.5,
                        night_only: false,
                        shadows: false,
                    });
                    // Fumaça logo acima do cano da chaminé do fogão (topo em y ≈ 2,38).
                    out.smoke_vents.push(Vec3::new(x + 1.8, 2.5, z + 0.24));
                }
                // `tiles::FLOWERBED` (9) dentro de casa é o "vaso de planta" do núcleo: aqui vira
                // um vaso verde, sem flores, e não um canteiro.
                tiles::FLOWERBED => push_potted_plant(&mut kit, cx, cz, false),
                // `tiles::POTTED_PLANT` (25): o mesmo vaso, florido.
                tiles::POTTED_PLANT => push_potted_plant(&mut kit, cx, cz, true),
                tiles::COUNTER => push_counter(&mut kit, x, z, th.counter_top, th.counter_front),
                tiles::TROUGH => push_trough(&mut kit, x, z),
                tiles::NESTING_BOX => push_nest_box(&mut kit, x, z),
                tiles::BARREL => push_barrel(&mut kit, cx, cz),
                tiles::HAY_BALE => push_hay_bale(&mut kit, cx, cz),
                tiles::CRATE => push_crate(&mut kit, cx, cz, 0.62),
                tiles::TABLE => {
                    // Toalha vermelha na taverna, creme nos outros; duas cadeiras com o encosto
                    // ao norte (de frente para a câmera), uma de cada lado.
                    let cloth = if map == MapId::Tavern {
                        c(0.86, 0.30, 0.30)
                    } else {
                        c(0.96, 0.94, 0.86)
                    };
                    push_table(&mut kit, cx, cz, Some(cloth));
                    push_chair(&mut kit, cx - 0.38, cz + 0.05, false);
                    push_chair(&mut kit, cx + 0.38, cz + 0.05, false);
                }
                tiles::BOOKSHELF => push_bookshelf(&mut kit, cx, z + 0.55, (tx * 7 + ty) as u32),
                tiles::RUG if !rug_done => {
                    rug_done = true;
                    let (rx0, rz0, rw, rd) = rug_extent(game, map);
                    // Cores (fundo, barra) do tapete por cômodo; a casa usa o último braço.
                    let (base, trim) = match map {
                        MapId::GeneralStore => (c(0.30, 0.52, 0.56), c(0.94, 0.86, 0.62)),
                        MapId::Blacksmith => (c(0.42, 0.30, 0.24), c(0.80, 0.58, 0.34)),
                        MapId::Tavern => (c(0.56, 0.22, 0.20), c(0.94, 0.76, 0.40)),
                        _ => (c(0.66, 0.27, 0.31), c(0.90, 0.74, 0.48)),
                    };
                    push_rug(&mut kit, rx0, rz0, rw, rd, base, trim);
                }
                _ => {}
            }
        }
    }

    dress_room(&mut kit, &mut out, game, map, &th);

    // Luz quente da sala e arandelas, sempre acesas (`night_only: false`); quem mostra a hora
    // do dia são as vidraças. A luz geral fica no alto, no meio da sala (8; 3,4; 7), com
    // alcance de 12 tiles.
    out.lights.push(SceneLight {
        pos: Vec3::new(8.0, 3.4, 7.0),
        color: Color::srgb(1.0, 0.86, 0.66),
        intensity: 26_000.0,
        range: 12.0,
        night_only: false,
        shadows: false,
    });
    // Duas arandelas na parede do fundo (x 2,6 e 13,4): suporte, cúpula cônica brilhante e uma
    // luz de 5.500 lm 0,5 à frente da parede.
    for sx in [2.6f32, 13.4] {
        let p = Vec3::new(sx, 2.25, 1.95);
        kit.gloss.push_box(
            p - Vec3::new(0.06, 0.25, 0.04),
            p + Vec3::new(0.06, -0.12, 0.08),
            c(0.25, 0.22, 0.20),
        );
        kit.lantern.push_tapered_cylinder(
            p + Vec3::new(0.0, -0.12, 0.14),
            0.26,
            0.10,
            0.08,
            8,
            WHITE,
            WHITE,
        );
        out.lights.push(SceneLight {
            pos: p + Vec3::new(0.0, 0.0, 0.5),
            color: Color::srgb(1.0, 0.78, 0.48),
            intensity: 5_500.0,
            range: 5.0,
            night_only: false,
            shadows: false,
        });
    }
    // 8 partículas de poeira espalhadas pela sala sem RNG: o resto da divisão (`%`) por 11, 1,2
    // e 6 faz `f·1,7`, `f·0,37` e `f·2,3` darem a volta dentro de x 2,5..13,5, y 1,2..2,4 e
    // z 3,5..9,5.
    for i in 0..8 {
        let f = i as f32;
        out.drifters.push(Vec3::new(
            2.5 + (f * 1.7) % 11.0,
            1.2 + (f * 0.37) % 1.2,
            3.5 + (f * 2.3) % 6.0,
        ));
    }

    // Até 8 lotes `Room_*` (um por família de material) -> até 8 malhas na sala inteira.
    let mut b = Batches::default();
    kit.flush("Room", &mut b, ctx.shared, None);
    b.finish(ctx.meshes, &mut out);
    out
}

/// Retângulo que envolve todos os tiles `tiles::RUG` de `map`: `(x0, z0, largura, profundidade)`
/// em tiles/unidades de mundo.
///
/// Varre o grid inteiro (O(16 x 12)) guardando o mínimo e o máximo de `tx` e `ty`. Pressupõe que
/// existe pelo menos um `RUG` (só é chamada quando um foi encontrado); sem nenhum, os
/// `i32::MAX`/`MIN` iniciais dariam medidas absurdas.
fn rug_extent(game: &Game, map: MapId) -> (f32, f32, f32, f32) {
    let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for ty in 0..INDOOR_H as i32 {
        for tx in 0..INDOOR_W as i32 {
            if game.get_tile(map, tx, ty) == tiles::RUG {
                x0 = x0.min(tx);
                z0 = z0.min(ty);
                x1 = x1.max(tx);
                z1 = z1.max(ty);
            }
        }
    }
    (
        x0 as f32,
        z0 as f32,
        (x1 - x0 + 1) as f32,
        (z1 - z0 + 1) as f32,
    )
}

/// Desenha o piso do tile `(tx, ty)` conforme o tema: palha, lajes de pedra ou tábuas.
///
/// Todo o piso é feito de quads planos em `Y ≈ 0` com normal `+Y` explícita, para o chão andável
/// ficar no plano do picking. As variações de tom vêm de `hash2` (ruído determinístico em 0..1),
/// então o piso sai igual a cada reconstrução.
///
/// * **palha**: um quad de 1 x 1 com tom `0,92 + 0,12·hash` e 7 fiapos (tiras de 0,36 x 0,04
///   em y 0,01), cada um com posição e ângulo `a = s1·2π` tirados de dois hashes `s1`, `s2`;
///   `n`, perpendicular a `d` no plano do chão, dá a largura da tira;
/// * **pedra**: 4 lajes de 0,46 (meio tile menos a junta de 0,04) com tom
///   `0,86 + 0,22·hash`, sobre um fundo escuro (0,55) em y −0,01 que aparece nas juntas;
/// * **tábuas** (padrão): 4 tábuas de 0,24 no sentido leste-oeste por tile, cada uma com um
///   friso escuro de 0,01 por baixo (em y −0,002) e, em tábuas alternadas
///   (`(tx + p)` par), uma emenda de topo no meio do tile, o que desencontra as emendas entre
///   tiles vizinhos.
fn push_floor_tile(kit: &mut Kit, th: &Theme, tx: i32, ty: i32) {
    let (x, z) = (tx as f32, ty as f32);
    if th.straw {
        let k = 0.92 + hash2(x, z) * 0.12;
        kit.solid.push_quad_with_normal(
            Vec3::new(x, 0.0, z + 1.0),
            Vec3::new(x + 1.0, 0.0, z + 1.0),
            Vec3::new(x + 1.0, 0.0, z),
            Vec3::new(x, 0.0, z),
            Vec3::Y,
            shade(th.floor, k),
        );
        for i in 0..7 {
            // Dois valores pseudoaleatórios por fiapo (embaralhando `x`, `z` e `i`).
            let s1 = hash2(x * 3.1 + i as f32, z * 1.7);
            let s2 = hash2(z * 2.3 + i as f32 * 1.9, x);
            // Centro do fiapo, dentro do tile com 0,1 de margem.
            let p = Vec3::new(x + 0.1 + s1 * 0.8, 0.01, z + 0.1 + s2 * 0.8);
            let a = s1 * std::f32::consts::TAU;
            // Meio comprimento (0,18) na direção `a` e meia largura (0,02) na perpendicular.
            // Repare no giro: com os cantos p − d − n, p + d − n, p + d + n, p − d + n, a
            // normal geométrica é `d × n`, que aponta para −Y (a normal passada é `+Y`).
            let d = Vec3::new(a.cos() * 0.18, 0.0, a.sin() * 0.18);
            let n = Vec3::new(-d.z, 0.0, d.x).normalize_or_zero() * 0.02;
            kit.solid.push_quad_with_normal(
                p - d - n,
                p + d - n,
                p + d + n,
                p - d + n,
                Vec3::Y,
                shade(th.floor, 0.75 + s2 * 0.4),
            );
        }
        return;
    }
    if th.stone_floor {
        // As 4 lajes, uma por quarto de tile.
        for (ox, oz) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)] {
            let k = 0.86 + hash2(x + ox, z + oz) * 0.22;
            let (a, b) = (x + ox + 0.02, z + oz + 0.02);
            kit.solid.push_quad_with_normal(
                Vec3::new(a, 0.0, b + 0.46),
                Vec3::new(a + 0.46, 0.0, b + 0.46),
                Vec3::new(a + 0.46, 0.0, b),
                Vec3::new(a, 0.0, b),
                Vec3::Y,
                shade(th.floor, k),
            );
        }
        // Fundo escuro das juntas, 0,01 abaixo das lajes.
        kit.solid.push_quad_with_normal(
            Vec3::new(x, -0.01, z + 1.0),
            Vec3::new(x + 1.0, -0.01, z + 1.0),
            Vec3::new(x + 1.0, -0.01, z),
            Vec3::new(x, -0.01, z),
            Vec3::Y,
            shade(th.floor, 0.55),
        );
        return;
    }
    // Tábuas no sentido leste-oeste, quatro por tile, com emendas desencontradas.
    for p in 0..4 {
        // Borda norte da tábua `p`; a tábua ocupa 0,24 e o 0,01 restante é o friso escuro.
        let z0 = z + p as f32 * 0.25;
        let k = 0.86 + hash2(x * 1.3 + p as f32, z) * 0.22;
        let col = shade(th.floor, k);
        kit.solid.push_quad_with_normal(
            Vec3::new(x, 0.0, z0 + 0.24),
            Vec3::new(x + 1.0, 0.0, z0 + 0.24),
            Vec3::new(x + 1.0, 0.0, z0),
            Vec3::new(x, 0.0, z0),
            Vec3::Y,
            col,
        );
        kit.solid.push_quad_with_normal(
            Vec3::new(x, -0.002, z0 + 0.25),
            Vec3::new(x + 1.0, -0.002, z0 + 0.25),
            Vec3::new(x + 1.0, -0.002, z0 + 0.24),
            Vec3::new(x, -0.002, z0 + 0.24),
            Vec3::Y,
            shade(th.floor, 0.55),
        );
        if (tx + p) % 2 == 0 {
            let jx = x + 0.5;
            kit.solid.push_quad_with_normal(
                Vec3::new(jx - 0.01, 0.001, z0 + 0.24),
                Vec3::new(jx + 0.01, 0.001, z0 + 0.24),
                Vec3::new(jx + 0.01, 0.001, z0),
                Vec3::new(jx - 0.01, 0.001, z0),
                Vec3::Y,
                shade(th.floor, 0.6),
            );
        }
    }
}

/// Casca da sala em corte: parede do fundo com lambri, paredes laterais em rampa e a mureta da
/// frente com o vão da porta (x 7..9), mais o capacho.
///
/// Geometria (unidades de mundo; a sala tem 16 x 12):
///
/// * **fundo**: caixa de x 0,7 a 15,3 com a face em z = 2 (as linhas 0 e 1 do grid são parede),
///   lambri até 1,05, friso, cimalha no topo e, conforme o tema, listras de papel de parede (a
///   cada 0,6) ou tábuas verticais (a cada 0,42);
/// * **laterais**: faces internas em x = 1 e x = 15, de z = 2 até z = 11,4, com o topo
///   descendo da altura cheia até a do joelho:
///
///   ```text
///   t      = clamp((z − 2) / (h − 2,6), 0, 1)       0 no fundo, 1 em z = 11,4
///   top(z) = 0,55 + (WALL_H − 0,55) · (1 − t)^0,8    3,3 no fundo -> 0,55 na frente
///   ```
///
///   O expoente 0,8 (< 1) mantém a parede alta por mais tempo e a faz cair mais rápido perto
///   da frente do que uma rampa reta. A curva é aproximada por 12 trechos retos; cada trecho
///   tem a face interna (normal `±X` explícita, giro conferido para cada lado), uma faixa de
///   acabamento no topo (normal `+Y`), a face de corte em `za` (normal `−Z`) e um rodapé;
/// * **frente**: mureta de 0,55 (com capa de 0,1) em z 11,05..11,38, nos trechos x 0,7..7 e
///   9..15,3, deixando livre o vão da porta (os capachos do núcleo ficam em x 7..=8);
/// * **capacho**: quad em y 0,006, x 7,1..8,9, z 10,2..11,4.
///
/// Giro dos quads de acabamento: a faixa do topo usa os cantos `(xa, ya, za), (xb, ya, za),
/// (xb, yb, zb), (xa, yb, zb)` com `xa < xb`; a normal geométrica `(p1 − p0) × (p2 − p0)` aponta
/// para −Y, apesar da normal `+Y` passada. A face de corte, ao contrário, gira para +Z e recebe
/// a normal −Z.
fn push_room_shell(kit: &mut Kit, th: &Theme) {
    let (w, h) = (INDOOR_W as f32, INDOOR_H as f32);
    // Parede do fundo: face em z = 2.
    kit.solid.push_box(
        Vec3::new(0.7, 0.0, 1.65),
        Vec3::new(w - 0.7, WALL_H, 2.0),
        th.wall,
    );
    kit.solid.push_box(
        Vec3::new(0.7, 0.0, 1.98),
        Vec3::new(w - 0.7, 1.05, 2.04),
        th.wainscot,
    );
    kit.solid.push_box(
        Vec3::new(0.7, 1.05, 1.98),
        Vec3::new(w - 0.7, 1.13, 2.08),
        th.trim,
    );
    kit.solid.push_box(
        Vec3::new(0.6, WALL_H, 1.55),
        Vec3::new(w - 0.6, WALL_H + 0.14, 2.1),
        th.trim,
    );
    if !th.straw {
        // Listras de papel de parede, acima do lambri.
        let mut x = 1.2;
        while x < w - 1.0 {
            kit.solid.push_box(
                Vec3::new(x, 1.13, 1.995),
                Vec3::new(x + 0.12, WALL_H, 2.01),
                shade(th.wall, 0.93),
            );
            x += 0.6;
        }
    } else {
        // Juntas de tábuas verticais (celeiro e galinheiro), do chão ao topo.
        let mut x = 1.0;
        while x < w - 1.0 {
            kit.solid.push_box(
                Vec3::new(x, 0.0, 1.995),
                Vec3::new(x + 0.03, WALL_H, 2.02),
                shade(th.wall, 0.7),
            );
            x += 0.42;
        }
    }
    // Paredes laterais descendo da altura cheia no fundo até a do joelho na frente.
    // (x_in, x_out, nx): face interna, face externa e o sinal da normal interna. Oeste:
    // x 1,0 -> 0,7, normal +X; leste: x 15,0 -> 15,3, normal −X.
    for (x_in, x_out, nx) in [(1.0f32, 0.7f32, 1.0f32), (w - 1.0, w - 0.7, -1.0)] {
        // Altura do topo da parede em função de z (ver a fórmula no `///`).
        let top = |z: f32| {
            0.55 + (WALL_H - 0.55) * (1.0 - ((z - 2.0) / (h - 2.6)).clamp(0.0, 1.0)).powf(0.8)
        };
        let steps = 12;
        for i in 0..steps {
            // Trecho i: de za a zb, com 9,4 / 12 ≈ 0,78 de comprimento.
            let za = 2.0 + (h - 0.6 - 2.0) * i as f32 / steps as f32;
            let zb = 2.0 + (h - 0.6 - 2.0) * (i + 1) as f32 / steps as f32;
            let (ya, yb) = (top(za), top(zb));
            let n = Vec3::new(nx, 0.0, 0.0);
            let col = th.wall;
            // A ordem dos cantos muda com o lado para a face ficar anti-horária vista de dentro
            // da sala (normal geométrica igual a `n`).
            if nx > 0.0 {
                kit.solid.push_quad_with_normal(
                    Vec3::new(x_in, 0.0, zb),
                    Vec3::new(x_in, 0.0, za),
                    Vec3::new(x_in, ya, za),
                    Vec3::new(x_in, yb, zb),
                    n,
                    col,
                );
            } else {
                kit.solid.push_quad_with_normal(
                    Vec3::new(x_in, 0.0, za),
                    Vec3::new(x_in, 0.0, zb),
                    Vec3::new(x_in, yb, zb),
                    Vec3::new(x_in, ya, za),
                    n,
                    col,
                );
            }
            // `xa < xb` nos dois lados: a faixa vai da face externa à interna (ou o contrário).
            let (xa, xb) = if nx > 0.0 {
                (x_out, x_in)
            } else {
                (x_in, x_out)
            };
            // Acabamento do topo, normal `+Y` (giro geométrico para −Y; ver o `///`).
            kit.solid.push_quad_with_normal(
                Vec3::new(xa, ya, za),
                Vec3::new(xb, ya, za),
                Vec3::new(xb, yb, zb),
                Vec3::new(xa, yb, zb),
                Vec3::Y,
                th.trim,
            );
            // Face de corte do trecho em `za`, escurecida (giro para +Z, normal −Z).
            kit.solid.push_quad_with_normal(
                Vec3::new(xa, 0.0, za),
                Vec3::new(xb, 0.0, za),
                Vec3::new(xb, ya, za),
                Vec3::new(xa, ya, za),
                Vec3::NEG_Z,
                shade(th.trim, 0.8),
            );
            // Rodapé de 0,16 saindo 0,06 da face interna para dentro da sala; `min`/`max`
            // ordenam as duas coordenadas x qualquer que seja o lado.
            kit.solid.push_box(
                Vec3::new(x_in.min(x_in + nx * 0.06), 0.0, za),
                Vec3::new(x_in.max(x_in + nx * 0.06), 0.16, zb),
                th.trim,
            );
        }
    }
    // Mureta da frente (altura do joelho), deixando aberto o vão da porta (x 7..9).
    for (x0, x1) in [(0.7f32, 7.0f32), (9.0, w - 0.7)] {
        kit.solid.push_box(
            Vec3::new(x0, 0.0, h - 0.95),
            Vec3::new(x1, 0.55, h - 0.62),
            th.wall,
        );
        kit.solid.push_box(
            Vec3::new(x0 - 0.04, 0.55, h - 0.99),
            Vec3::new(x1 + 0.04, 0.65, h - 0.58),
            th.trim,
        );
    }
    // Capacho, 0,006 acima do piso (evita z-fighting).
    kit.solid.push_quad_with_normal(
        Vec3::new(7.1, 0.006, 11.4),
        Vec3::new(8.9, 0.006, 11.4),
        Vec3::new(8.9, 0.006, 10.2),
        Vec3::new(7.1, 0.006, 10.2),
        Vec3::Y,
        c(0.66, 0.50, 0.30),
    );
}

/// Janela na parede do fundo, olhando para fora.
///
/// Centro em `x`, peitoril em `y0`, vidro de `w x h` (unidades de mundo). Peças: moldura com as
/// cores de acabamento do tema, vidraça em `kit.sky` (material `window_indoor`: céu claro de
/// dia, azul profundo à noite; é o que mostra a hora do dia dentro de casa), cruzeta, peitoril
/// e, se `curtains` tiver cor, duas cortinas e um varão.
fn back_window(
    kit: &mut Kit,
    th: &Theme,
    x: f32,
    y0: f32,
    w: f32,
    h: f32,
    curtains: Option<[f32; 4]>,
) {
    // Meia largura do vidro.
    let hw = w * 0.5;
    kit.solid.push_box(
        Vec3::new(x - hw - 0.08, y0 - 0.08, 1.97),
        Vec3::new(x + hw + 0.08, y0 + h + 0.08, 2.06),
        th.trim,
    );
    kit.sky.push_quad(
        Vec3::new(x - hw, y0, 2.065),
        Vec3::new(x + hw, y0, 2.065),
        Vec3::new(x + hw, y0 + h, 2.065),
        Vec3::new(x - hw, y0 + h, 2.065),
        WHITE,
    );
    kit.solid.push_box(
        Vec3::new(x - 0.025, y0, 2.06),
        Vec3::new(x + 0.025, y0 + h, 2.09),
        th.trim,
    );
    kit.solid.push_box(
        Vec3::new(x - hw, y0 + h * 0.5 - 0.02, 2.06),
        Vec3::new(x + hw, y0 + h * 0.5 + 0.02, 2.09),
        th.trim,
    );
    kit.solid.push_box(
        Vec3::new(x - hw - 0.14, y0 - 0.16, 2.0),
        Vec3::new(x + hw + 0.14, y0 - 0.08, 2.2),
        shade(th.trim, 1.2),
    );
    if let Some(cur) = curtains {
        for side in [-1.0f32, 1.0] {
            let cx = x + side * (hw + 0.05);
            kit.solid.push_box(
                Vec3::new(cx - 0.14, y0 - 0.1, 2.08),
                Vec3::new(cx + 0.14, y0 + h + 0.12, 2.16),
                cur,
            );
        }
        kit.gloss.push_beam(
            Vec3::new(x - hw - 0.3, y0 + h + 0.2, 2.14),
            Vec3::new(x + hw + 0.3, y0 + h + 0.2, 2.14),
            0.04,
            c(0.30, 0.22, 0.14),
        );
    }
}

/// Quadro pequeno na parede do fundo: moldura `w x h` com a base em `y`, centrada em `x`.
///
/// A "pintura" são três caixas finíssimas empilhadas para a frente (cada uma 0,005 adiante da
/// anterior): `art[0]` é o céu (o fundo todo), `art[1]` o chão (a metade de baixo, até 45% da
/// altura) e `art[2]` uma figura pequena perto do centro.
fn picture(kit: &mut Kit, x: f32, y: f32, w: f32, h: f32, frame: [f32; 4], art: [[f32; 4]; 3]) {
    kit.solid.push_box(
        Vec3::new(x - w * 0.5, y, 1.99),
        Vec3::new(x + w * 0.5, y + h, 2.06),
        frame,
    );
    kit.solid.push_box(
        Vec3::new(x - w * 0.5 + 0.06, y + 0.06, 2.06),
        Vec3::new(x + w * 0.5 - 0.06, y + h - 0.06, 2.065),
        art[0],
    );
    kit.solid.push_box(
        Vec3::new(x - w * 0.5 + 0.06, y + 0.06, 2.065),
        Vec3::new(x + w * 0.5 - 0.06, y + h * 0.45, 2.07),
        art[1],
    );
    kit.solid.push_box(
        Vec3::new(x - 0.08, y + h * 0.45, 2.065),
        Vec3::new(x + 0.12, y + h * 0.75, 2.072),
        art[2],
    );
}

/// Prateleira de parede com mercadorias (potes, caixas ou garrafas), de `x0` a `x1`, com o
/// tampo na altura `y`.
///
/// Tábua de 0,32 de fundo presa à parede do fundo por duas mãos-francesas. Os itens são
/// preenchidos da esquerda para a direita até perto da ponta:
///
/// ```text
/// w = 0,14 + 0,12·hash2(x, y + seed)    largura 0,14..0,26
/// h = 0,16 + 0,18·hash2(y, 3x)          altura 0,16..0,34
/// cor = goods[i mod 6], com i começando em `seed`
/// ```
///
/// Com `bottles`, todo item é uma garrafa (cilindro de 8 lados que afina para cima, 0,08 mais
/// alto, gargalo escuro embaixo -> cor em cima). Sem `bottles`, a cada 3 itens um pote
/// (cilindro de 10 lados) e os outros são caixas. `seed` desloca as cores e o ruído, para
/// prateleiras vizinhas não saírem iguais.
fn wall_shelf(kit: &mut Kit, x0: f32, x1: f32, y: f32, wood: [f32; 4], seed: u32, bottles: bool) {
    kit.solid
        .push_box(Vec3::new(x0, y - 0.05, 2.0), Vec3::new(x1, y, 2.32), wood);
    for bx in [x0 + 0.1, x1 - 0.1] {
        kit.solid.push_box(
            Vec3::new(bx - 0.03, y - 0.25, 2.0),
            Vec3::new(bx + 0.03, y - 0.05, 2.25),
            shade(wood, 0.8),
        );
    }
    // 6 cores de mercadoria: vermelho, azul, amarelo, verde, rosa, creme.
    let goods = [
        c(0.86, 0.36, 0.32),
        c(0.40, 0.62, 0.86),
        c(0.98, 0.84, 0.40),
        c(0.52, 0.76, 0.46),
        c(0.90, 0.62, 0.78),
        c(0.96, 0.94, 0.86),
    ];
    // Borda esquerda do próximo item e o índice que escolhe a cor.
    let mut x = x0 + 0.12;
    let mut i = seed as usize;
    while x < x1 - 0.2 {
        let w = 0.14 + hash2(x, y + seed as f32) * 0.12;
        let h = 0.16 + hash2(y, x * 3.0) * 0.18;
        let col = goods[i % goods.len()];
        if bottles {
            kit.gloss.push_tapered_cylinder(
                Vec3::new(x + w * 0.5, y, 2.16),
                h + 0.08,
                0.06,
                0.035,
                8,
                shade(col, 0.6),
                col,
            );
        } else if i.is_multiple_of(3) {
            kit.gloss.push_tapered_cylinder(
                Vec3::new(x + w * 0.5, y, 2.16),
                h,
                w * 0.45,
                w * 0.42,
                10,
                col,
                shade(col, 1.15),
            );
        } else {
            kit.solid
                .push_box(Vec3::new(x, y, 2.06), Vec3::new(x + w, y + h, 2.28), col);
        }
        x += w + 0.06;
        i += 1;
    }
}

/// Decoração própria de cada cômodo, quase toda na parede do fundo (z ≈ 2).
///
/// * **casa**: 2 janelas com cortinas rosa, um quadro, relógio de parede, prateleira e uma
///   luminária de chão ao lado da cama (luz de 4.000 lm);
/// * **armazém**: 2 janelas, 3 prateleiras de mercadorias, letreiro e sacos de grãos (lobos)
///   perto das pontas do balcão;
/// * **rancho**: 2 janelas com cortinas, cavalete com sela, ferradura (7 cubinhos num arco),
///   rolos de corda e uma prateleira;
/// * **ferraria**: 1 janela, forja embutida no fundo (brasas `ember`, coifa inclinada, luz de
///   16.000 lm) e um porta-ferramentas com 5 cabos;
/// * **taverna**: 1 janela, 3 prateleiras de garrafas atrás do bar, lareira de pedra com brasas
///   (luz de 12.000 lm) e um varal de 18 lâmpadas;
/// * **celeiro**: 2 janelas altas, 5 pilares, uma viga e 2 lampiões (luz de 6.000 lm cada);
/// * **galinheiro** (braço `_`): 1 janela, 2 poleiros e um lampião sem luz pontual.
///
/// Todas as luzes são sempre acesas. `game` não é usado (a linha `let _ = game;` só silencia o
/// aviso); `th` fornece as cores de acabamento das janelas.
fn dress_room(kit: &mut Kit, out: &mut SceneBuild, game: &Game, map: MapId, th: &Theme) {
    let _ = game;
    match map {
        MapId::Farmhouse => {
            back_window(kit, th, 4.6, 1.35, 1.2, 1.1, Some(c(0.92, 0.62, 0.66)));
            back_window(kit, th, 9.6, 1.35, 1.2, 1.1, Some(c(0.92, 0.62, 0.66)));
            picture(
                kit,
                7.1,
                1.6,
                0.9,
                0.7,
                c(0.50, 0.32, 0.20),
                [
                    c(0.62, 0.82, 0.96),
                    c(0.36, 0.66, 0.34),
                    c(0.96, 0.92, 0.70),
                ],
            );
            // Relógio de parede: caixa, mostrador e um ponteiro (fixo).
            kit.solid.push_box(
                Vec3::new(10.75, 2.05, 1.99),
                Vec3::new(11.25, 2.55, 2.06),
                c(0.50, 0.32, 0.20),
            );
            kit.solid.push_box(
                Vec3::new(10.82, 2.12, 2.06),
                Vec3::new(11.18, 2.48, 2.07),
                c(0.98, 0.96, 0.90),
            );
            kit.solid.push_box(
                Vec3::new(10.99, 2.3, 2.07),
                Vec3::new(11.01, 2.45, 2.08),
                c(0.2, 0.2, 0.2),
            );
            wall_shelf(kit, 5.8, 8.4, 2.75, c(0.56, 0.38, 0.24), 3, false);
            // Luminária de chão ao lado da cama (a cama fica em x 2, y 3..=4), com uma luz de
            // 4.000 lm. O comentário antigo citava também um baú de colcha, que não existe.
            let lamp = push_floor_lamp(kit, 1.45, 5.6);
            out.lights.push(SceneLight {
                pos: lamp,
                color: Color::srgb(1.0, 0.80, 0.52),
                intensity: 4_000.0,
                range: 4.0,
                night_only: false,
                shadows: false,
            });
        }
        MapId::GeneralStore => {
            back_window(kit, th, 2.4, 1.4, 1.0, 1.1, None);
            back_window(kit, th, 13.6, 1.4, 1.0, 1.1, None);
            // 3 prateleiras empilhadas; a semente `i·5` muda cores e tamanhos de cada uma.
            for (i, y) in [1.35f32, 1.95, 2.55].into_iter().enumerate() {
                wall_shelf(kit, 3.6, 12.4, y, c(0.52, 0.36, 0.22), i as u32 * 5, false);
            }
            // Letreiro da loja acima das prateleiras.
            kit.solid.push_box(
                Vec3::new(6.2, 2.85, 1.98),
                Vec3::new(9.8, 3.22, 2.08),
                c(0.28, 0.52, 0.48),
            );
            kit.solid.push_box(
                Vec3::new(6.35, 2.92, 2.08),
                Vec3::new(9.65, 3.15, 2.09),
                c(0.98, 0.92, 0.70),
            );
            // Sacos de grãos perto das pontas do balcão (lobos de folhagem reaproveitados como
            // sacos, em tons de juta).
            for x in [3.4f32, 12.6] {
                kit.solid.push_foliage_lobe(
                    Vec3::new(x, 0.32, 4.5),
                    Vec3::new(0.28, 0.34, 0.24),
                    5,
                    8,
                    c(0.70, 0.58, 0.40),
                    c(0.86, 0.74, 0.54),
                    c(0.94, 0.86, 0.66),
                    x,
                );
            }
        }
        MapId::RanchShop => {
            back_window(kit, th, 3.0, 1.4, 1.1, 1.1, Some(c(0.94, 0.92, 0.84)));
            back_window(kit, th, 13.0, 1.4, 1.1, 1.1, Some(c(0.94, 0.92, 0.84)));
            // Cavalete com sela (um lobo achatado cor de couro), ferradura e rolos de corda.
            kit.solid.push_box(
                Vec3::new(5.0, 1.7, 2.0),
                Vec3::new(6.4, 1.78, 2.4),
                c(0.40, 0.26, 0.16),
            );
            kit.solid.push_foliage_lobe(
                Vec3::new(5.7, 1.92, 2.22),
                Vec3::new(0.55, 0.2, 0.22),
                4,
                8,
                c(0.42, 0.22, 0.12),
                c(0.62, 0.36, 0.20),
                c(0.74, 0.46, 0.26),
                2.0,
            );
            // Ferradura: 7 cubinhos num arco de raio 0,28 em volta de (8; 2,3). O ângulo vai de
            // 0,15π a 0,85π (27° a 153°), um "U" de cabeça para baixo aberto embaixo.
            for i in 0..7 {
                let a = std::f32::consts::PI * (0.15 + i as f32 / 6.0 * 0.7);
                let p = Vec3::new(8.0 + a.cos() * 0.28, 2.3 + a.sin() * 0.28, 2.03);
                kit.gloss.push_box(
                    p - Vec3::splat(0.04),
                    p + Vec3::splat(0.04),
                    c(0.60, 0.60, 0.64),
                );
            }
            // Dois rolos de corda pendurados: cilindros de 10 lados, 0,6 de altura.
            for x in [9.8f32, 10.6] {
                kit.solid.push_tapered_cylinder(
                    Vec3::new(x, 1.6, 2.1),
                    0.6,
                    0.22,
                    0.22,
                    10,
                    c(0.78, 0.66, 0.44),
                    c(0.86, 0.74, 0.52),
                );
            }
            wall_shelf(kit, 11.2, 12.4, 2.7, c(0.44, 0.30, 0.18), 1, false);
        }
        MapId::Blacksmith => {
            back_window(kit, th, 7.6, 1.8, 1.0, 0.9, None);
            // Forja embutida na parede do fundo: base de tijolo, brasas (`ember`), coifa
            // inclinada (um quad que sobe de z 2,4 a z 2,0, voltado para a câmera) e uma luz
            // alaranjada de 16.000 lm, alcance 6,5.
            kit.solid.push_box(
                Vec3::new(10.0, 0.0, 1.7),
                Vec3::new(13.4, 0.95, 2.3),
                c(0.48, 0.30, 0.22),
            );
            kit.ember.push_box(
                Vec3::new(10.35, 0.95, 1.8),
                Vec3::new(13.05, 1.02, 2.22),
                c(1.0, 0.42, 0.12),
            );
            kit.solid.push_quad(
                Vec3::new(10.0, 2.0, 2.4),
                Vec3::new(13.4, 2.0, 2.4),
                Vec3::new(13.0, 3.2, 2.0),
                Vec3::new(10.4, 3.2, 2.0),
                c(0.34, 0.34, 0.36),
            );
            out.lights.push(SceneLight {
                pos: Vec3::new(11.7, 1.4, 2.8),
                color: Color::srgb(1.0, 0.50, 0.18),
                intensity: 16_000.0,
                range: 6.5,
                night_only: false,
                shadows: false,
            });
            // Porta-ferramentas: uma ripa e 5 cabos pendurados; a cabeça de ferro alterna entre
            // horizontal (martelo, índices pares) e vertical (os outros).
            kit.solid.push_box(
                Vec3::new(2.4, 2.25, 2.0),
                Vec3::new(6.2, 2.33, 2.16),
                c(0.36, 0.26, 0.18),
            );
            for (i, x) in [2.8f32, 3.6, 4.4, 5.2, 5.9].into_iter().enumerate() {
                kit.solid.push_beam(
                    Vec3::new(x, 2.2, 2.1),
                    Vec3::new(x, 1.35, 2.1),
                    0.05,
                    c(0.52, 0.36, 0.22),
                );
                let head = if i % 2 == 0 {
                    Vec3::new(0.18, 0.08, 0.06)
                } else {
                    Vec3::new(0.06, 0.18, 0.06)
                };
                kit.gloss.push_box(
                    Vec3::new(x, 1.35, 2.1) - head,
                    Vec3::new(x, 1.35, 2.1) + head,
                    c(0.32, 0.33, 0.36),
                );
            }
        }
        MapId::Tavern => {
            back_window(kit, th, 2.4, 1.4, 1.0, 1.1, Some(c(0.70, 0.24, 0.22)));
            // Prateleiras de garrafas atrás do bar e uma lareira de pedra: corpo, boca escura,
            // brasas, consola de madeira e a chaminé até o topo da parede; luz de 12.000 lm.
            for (i, y) in [1.5f32, 2.1, 2.7].into_iter().enumerate() {
                wall_shelf(kit, 4.2, 10.6, y, c(0.40, 0.25, 0.15), i as u32 * 3, true);
            }
            kit.solid.push_box(
                Vec3::new(11.8, 0.0, 1.6),
                Vec3::new(14.6, 1.6, 2.25),
                c(0.66, 0.62, 0.58),
            );
            kit.solid.push_box(
                Vec3::new(12.3, 0.1, 2.2),
                Vec3::new(14.1, 1.05, 2.27),
                c(0.16, 0.12, 0.10),
            );
            kit.ember.push_box(
                Vec3::new(12.5, 0.1, 2.0),
                Vec3::new(13.9, 0.32, 2.24),
                c(1.0, 0.50, 0.16),
            );
            kit.solid.push_box(
                Vec3::new(11.7, 1.6, 1.55),
                Vec3::new(14.7, 1.74, 2.35),
                c(0.42, 0.27, 0.17),
            );
            kit.solid.push_box(
                Vec3::new(12.3, 1.74, 1.6),
                Vec3::new(14.1, WALL_H, 2.05),
                c(0.62, 0.58, 0.54),
            );
            out.lights.push(SceneLight {
                pos: Vec3::new(13.2, 0.6, 2.9),
                color: Color::srgb(1.0, 0.56, 0.24),
                intensity: 12_000.0,
                range: 6.0,
                night_only: false,
                shadows: false,
            });
            // Varal de 18 lâmpadas de ponta a ponta da parede do fundo.
            push_bulb_string(kit, Vec3::new(1.1, 3.1, 2.1), Vec3::new(14.9, 3.1, 2.1), 18);
        }
        MapId::Barn => {
            back_window(kit, th, 4.5, 2.2, 0.9, 0.7, None);
            back_window(kit, th, 11.5, 2.2, 0.9, 0.7, None);
            // 5 pilares de madeira e uma viga horizontal a 1,6 na parede do fundo.
            for x in [2.5f32, 5.5, 8.0, 10.5, 13.5] {
                kit.solid.push_box(
                    Vec3::new(x - 0.08, 0.0, 1.9),
                    Vec3::new(x + 0.08, WALL_H, 2.12),
                    c(0.40, 0.27, 0.17),
                );
            }
            kit.solid.push_box(
                Vec3::new(1.0, 1.6, 2.0),
                Vec3::new(15.0, 1.7, 2.14),
                c(0.40, 0.27, 0.17),
            );
            // Dois lampiões, cada um com uma luz de 6.000 lm 0,4 à frente.
            for x in [5.5f32, 10.5] {
                let p = Vec3::new(x, 2.0, 2.3);
                kit.lantern.push_box(
                    p - Vec3::new(0.1, 0.14, 0.1),
                    p + Vec3::new(0.1, 0.14, 0.1),
                    WHITE,
                );
                out.lights.push(SceneLight {
                    pos: p + Vec3::Z * 0.4,
                    color: Color::srgb(1.0, 0.76, 0.42),
                    intensity: 6_000.0,
                    range: 5.0,
                    night_only: false,
                    shadows: false,
                });
            }
        }
        _ => {
            back_window(kit, th, 8.0, 2.0, 0.8, 0.8, None);
            // Poleiros: (altura, x inicial, x final); cada um é uma viga com dois suportes que a
            // prendem à parede.
            for (y, x0, x1) in [(1.3f32, 9.0f32, 14.0f32), (2.1, 1.5, 6.5)] {
                kit.solid.push_beam(
                    Vec3::new(x0, y, 2.35),
                    Vec3::new(x1, y, 2.35),
                    0.07,
                    c(0.56, 0.40, 0.24),
                );
                for x in [x0 + 0.2, x1 - 0.2] {
                    kit.solid.push_box(
                        Vec3::new(x - 0.03, y - 0.03, 2.0),
                        Vec3::new(x + 0.03, y + 0.03, 2.38),
                        c(0.44, 0.30, 0.19),
                    );
                }
            }
            // Lampião sobre a janela; brilha pelo material, sem luz pontual própria.
            let p = Vec3::new(8.0, 2.9, 2.3);
            kit.lantern.push_box(
                p - Vec3::new(0.1, 0.14, 0.1),
                p + Vec3::new(0.1, 0.14, 0.1),
                WHITE,
            );
        }
    }
}

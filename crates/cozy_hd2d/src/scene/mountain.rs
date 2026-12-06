//! Cena 3D estática da Montanha da Mina (`MapId::Mountain`, 32 x 26 tiles): a trilha em
//! degraus, as falésias em terraços, a boca da mina com moldura de madeira, a nascente alpina
//! e uma cascata na encosta norte.
//!
//! Chamada só por `scene::build_scene`; lê o `Game` e devolve um `SceneBuild`.
//!
//! De onde vem cada parte:
//!
//! * **dos tiles** (`src/world/maps.rs`): o relevo e a nascente (`ground.rs`), as falésias (uma
//!   coluna de rocha por tile `tiles::CLIFF`, 52), as pedras em volta da nascente e o
//!   mobiliário comum via `kit::push_outdoor_tiles` (árvores, com pinheiros, canteiros, placa,
//!   toras, arbustos, cenário fora do mapa);
//! * **fixo no código**: o maciço além da borda leste, a boca da mina (tiles
//!   `tiles::CAVE_ENTRANCE` em x 28..=29, y 12..=13) e a cascata fora do mapa, ao norte.
//!
//! As falésias são sólidas para a simulação, então podem ter altura sem quebrar o invariante de
//! que tiles andáveis ficam em `Y = 0`. Elas descem em degraus em direção à câmera (ao sul):
//! altas ao norte da passagem da caverna, baixas ao sul dela (`cliff_height`), para que a
//! trilha até a caverna nunca fique escondida.
//!
//! Malhas: terreno, água da nascente, os lotes `Cliffs_*` e `MountainProps_*` (até 8 cada).
//! Luz: o lampião da mina, sempre aceso, mais as luzes dos postes que houver nos tiles.

use bevy::prelude::*;
use fazendinha_wasm::tiles;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::{Game, MOUNTAIN_H, MOUNTAIN_W},
};

use super::{
    ground::{build_terrain_mesh, build_water_mesh, HeightField},
    kit::*,
    Batches, BuildCtx, LightingKind, Occluder, SceneBuild, SceneKey, SceneLight, SceneMat,
};
use crate::{materials::create_terrain_material, meshes::hash2};

/// Altura, em unidades de mundo, da coluna de rocha do tile de falésia `(tx, ty)`.
///
/// Maciço alto ao norte da passagem da caverna, patamares baixos ao sul dela:
///
/// ```text
/// n    = hash2(1,7·tx; 2,3·ty)       ruído determinístico em 0..1 (mesmo tile, mesmo valor)
/// east = max(tx − 25, 0) · 0,12       sobe para o leste, a partir da coluna 25
///
/// ty <= 11  (norte):    min(3,1 + 0,22·min(11 − ty, 5) + 0,5·n + east, 5,2)
///                       mais alto quanto mais ao norte (até 5 linhas), teto de 5,2
/// ty 12..13 (passagem): 2,5 + 0,3·n
/// ty >= 14  (sul):      0,9 + 0,45·n + 0,06·min(ty − 14, 4)
///                       patamares de 0,9 a ~1,6, baixos o bastante para não tapar a trilha
/// ```
///
/// Os fatores 1,7 e 2,3 só embaralham as coordenadas antes do hash, para tiles vizinhos não
/// darem valores parecidos. Função pura; chamada por `build` uma vez por tile `tiles::CLIFF`.
pub fn cliff_height(tx: i32, ty: i32) -> f32 {
    let n = hash2(tx as f32 * 1.7, ty as f32 * 2.3);
    let east = (tx - 25).max(0) as f32 * 0.12;
    if ty <= 11 {
        (3.1 + (11 - ty).min(5) as f32 * 0.22 + n * 0.5 + east).min(5.2)
    } else if ty <= 13 {
        2.5 + n * 0.3
    } else {
        0.9 + n * 0.45 + (ty - 14).min(4) as f32 * 0.06
    }
}

/// Monta a cena estática da montanha para `key`.
///
/// Efeitos: adiciona malhas a `ctx.meshes` e cria o material de terreno com a textura de splat;
/// não altera o `Game`. Chamada por `scene::build_scene` quando a cena não está no cache.
///
/// Passos:
///
/// ```text
/// 1. terreno (margem de 16 tiles, maior que na fazenda e na vila) e água da nascente
/// 2. falésias: para cada tile CLIFF, faixas de rocha empilhadas + tampa sazonal, às vezes
///    uma rocha solta ou um pinheiro no topo                       (Kit "Cliffs")
/// 3. maciço de 6 colunas além da borda leste, atrás da caverna     (Kit "Cliffs")
/// 4. boca da mina + oclusor do maciço                              (Kit "MountainProps")
/// 5. pedras em volta da nascente, 3 vitórias-régias, cascata, tiles externos
/// 6. 5 partículas de ambiente (+1 da cascata); Batches::finish
/// ```
///
/// Custo: O(largura x altura) em tiles, mais a geometria das falésias (uma caixa por faixa).
pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let shared = ctx.shared;
    let season = game.season;
    let mut out = SceneBuild::new(
        key,
        Vec2::new(MOUNTAIN_W as f32, MOUNTAIN_H as f32),
        LightingKind::Outdoor,
    );
    let field = HeightField::new(game, MapId::Mountain);
    let (terrain, splat) =
        create_terrain_material(ctx.images, ctx.terrain_mats, game, MapId::Mountain);
    out.splat = Some(splat);
    out.push(
        "MountainTerrain",
        ctx.meshes.add(build_terrain_mesh(&field, 16.0)),
        SceneMat::Terrain(terrain),
        false,
    );
    if let Some(water) = build_water_mesh(&field, 0) {
        out.push(
            "AlpineSpring",
            ctx.meshes.add(water),
            SceneMat::Water(shared.water.clone()),
            false,
        );
    }
    // Dois `Kit` sem grupo de oclusão: props soltos e a rocha das falésias (lotes separados,
    // `MountainProps_*` e `Cliffs_*`).
    let mut kit = Kit::default();
    let mut cliffs = Kit::default();

    // Falésias em terraços.
    let snow = season == Season::Inverno;
    // 3 tons de rocha (cor de vértice linear), em rodízio por faixa e por coluna.
    let rock = [
        c(0.50, 0.48, 0.46),
        c(0.58, 0.55, 0.51),
        c(0.46, 0.44, 0.43),
    ];
    // Cor da tampa no alto de cada coluna: neve no inverno, capim seco no outono, grama no
    // resto do ano.
    let cap = if snow {
        c(0.92, 0.95, 1.0)
    } else if season == Season::Outono {
        c(0.62, 0.52, 0.26)
    } else {
        c(0.36, 0.58, 0.30)
    };
    for ty in 0..MOUNTAIN_H as i32 {
        for tx in 0..MOUNTAIN_W as i32 {
            if game.get_tile(MapId::Mountain, tx, ty) != tiles::CLIFF {
                continue;
            }
            // Canto noroeste do tile, em unidades de mundo.
            let (x, z) = (tx as f32, ty as f32);
            let h = cliff_height(tx, ty);
            // A coluna é uma pilha de faixas de 0,55 (estratos de rocha). Cada faixa:
            // * começa 0,1 abaixo do topo da anterior (sobreposição, sem frestas);
            // * termina no próximo múltiplo de 0,55 ou em `h`;
            // * é recolhida `inset` (0..0,06, por hash da faixa) em todos os lados, o que
            //   desalinha as bordas e desenha os estratos;
            // * passa 0,02 dos limites do tile, para colunas vizinhas se encostarem sem fresta.
            let bands = (h / 0.55).ceil() as i32;
            for i in 0..bands {
                let y0 = i as f32 * 0.55 - 0.1;
                let y1 = ((i + 1) as f32 * 0.55).min(h);
                let inset = hash2(x + i as f32, z) * 0.06;
                cliffs.solid.push_box(
                    Vec3::new(x - 0.02 + inset, y0, z - 0.02 + inset),
                    Vec3::new(x + 1.02 - inset, y1, z + 1.02 - inset),
                    rock[(i as usize + tx as usize) % 3],
                );
            }
            // Tampa de 0,12 com beiral de 0,04 sobre a coluna.
            cliffs.solid.push_box(
                Vec3::new(x - 0.04, h, z - 0.04),
                Vec3::new(x + 1.04, h + 0.12, z + 1.04),
                cap,
            );
            // Rocha solta no topo em cerca de 28% das colunas (`hash2 > 0,72`): um lobo achatado
            // (altura 0,7 do raio, raio 0,25..0,45) com gradiente rocha -> tampa, que pinta
            // musgo ou neve por cima.
            if hash2(z, x) > 0.72 {
                let s = 0.25 + hash2(x * 3.0, z) * 0.2;
                cliffs.solid.push_foliage_lobe(
                    Vec3::new(x + 0.5, h + 0.1, z + 0.5),
                    Vec3::new(s, s * 0.7, s),
                    4,
                    6,
                    rock[0],
                    rock[1],
                    cap,
                    x + z,
                );
            }
            // Pinheiro no alto de cerca de 20% das falésias do norte (linhas 0..=9).
            if ty <= 9 && hash2(x * 1.9, z * 0.7) > 0.8 {
                push_pine(&mut cliffs, x + 0.5, z + 0.5, h + 0.05, season);
            }
        }
    }
    // Maciço de rocha além da borda leste (preenche a vista atrás da caverna): 6 colunas
    // (x 32..=37) de z -6 a 29, uma caixa por tile mais a tampa. Altura:
    //   h = 3,0 + 0,6·(tx − 32) + 0,8·hash2(tx, ty) − (1,2 ao sul da linha 13)
    // ou seja, sobe para o leste e baixa no trecho à frente da câmera.
    for ty in -6..MOUNTAIN_H as i32 + 4 {
        for tx in MOUNTAIN_W as i32..MOUNTAIN_W as i32 + 6 {
            let h = 3.0 + (tx - MOUNTAIN_W as i32) as f32 * 0.6 + hash2(tx as f32, ty as f32) * 0.8
                - if ty > 13 { 1.2 } else { 0.0 };
            let (x, z) = (tx as f32, ty as f32);
            cliffs.solid.push_box(
                Vec3::new(x, -0.1, z),
                Vec3::new(x + 1.0, h, z + 1.0),
                rock[(tx + ty).rem_euclid(3) as usize],
            );
            cliffs.solid.push_box(
                Vec3::new(x - 0.03, h, z - 0.03),
                Vec3::new(x + 1.03, h + 0.1, z + 1.03),
                cap,
            );
        }
    }

    push_cave_mouth(&mut kit, &mut out);
    // Oclusor do maciço alto ao norte da passagem (x 25..32, z 6..12): sem grupo, só faz a
    // silhueta do jogador aparecer quando ele passa atrás das falésias.
    out.occluders.push(Occluder {
        min: Vec3::new(25.0, 0.0, 6.0),
        max: Vec3::new(32.0, 5.5, 12.0),
        group: None,
    });

    // Acabamento da nascente (água em x 2..=5, y 18..=21): pedras na margem e vitórias-régias.
    // Os juncos vêm de `push_shore`, chamado dentro de `push_outdoor_tiles`.
    for ty in 17..=22 {
        for tx in 1..=6 {
            if game.get_tile(MapId::Mountain, tx, ty) == tiles::WATER
                || game.is_solid(MapId::Mountain, tx, ty)
            {
                continue;
            }
            // Vizinho de água: olha a linha (tx−1..tx+1) e a coluna (ty−1..ty+1), isto é, os 4
            // vizinhos em cruz. Pedra (tamanho 0,42) em metade deles, onde `tx + ty` é par.
            let near = (-1..=1).any(|d| {
                game.get_tile(MapId::Mountain, tx + d, ty) == tiles::WATER
                    || game.get_tile(MapId::Mountain, tx, ty + d) == tiles::WATER
            });
            if near && (tx + ty) % 2 == 0 {
                push_boulder(&mut kit, tx as f32 + 0.5, ty as f32 + 0.5, 0.42, season);
            }
        }
    }
    // 3 vitórias-régias: discos de 8 lados apoiados logo acima do plano da água (y = -0,13).
    for (lx, lz) in [(2.8f32, 18.9f32), (4.6, 20.3), (3.4, 20.9)] {
        kit.meadow.push_tapered_cylinder(
            Vec3::new(lx, -0.11, lz),
            0.02,
            0.22,
            0.20,
            8,
            c(0.14, 0.48, 0.20),
            c(0.24, 0.62, 0.26),
        );
    }
    push_cascade(&mut kit, &field, 13.0, &mut out);
    // Tiles externos com pinheiros (`pines = true`), cenário fora do mapa, margem e grama.
    push_outdoor_tiles(&mut kit, &mut out, game, MapId::Mountain, &field, true);
    // Centros de 5 partículas de ambiente.
    for home in [
        Vec3::new(4.0, 0.7, 19.5),
        Vec3::new(13.0, 0.9, 1.0),
        Vec3::new(10.0, 0.8, 9.0),
        Vec3::new(18.0, 0.8, 17.0),
        Vec3::new(23.0, 0.9, 15.0),
    ] {
        out.drifters.push(home);
    }

    // Os dois `Kit` viram lotes (até 8 cada, um por família de material) e depois malhas.
    let mut b = Batches::default();
    cliffs.flush("Cliffs", &mut b, shared, None);
    kit.flush("MountainProps", &mut b, shared, None);
    b.finish(ctx.meshes, &mut out);
    out
}

/// Entrada da mina escavada na face sul do maciço: abertura escura, moldura de madeira,
/// trilhos de vagonete, um lampião e um caixote.
///
/// Fica sobre os tiles `tiles::CAVE_ENTRANCE` (x 28..=29, y 12..=13), um recorte no paredão que
/// se alcança pela trilha a oeste (x = 27). Escreve em `kit` e acrescenta a `out` a luz do
/// lampião (7.000 lm, alcance 6, **sempre acesa**: `night_only: false`).
///
/// Peças:
///
/// * a "boca": um quad quase preto na face sul da falésia (z = 12,02), voltado para +Z;
/// * o chão da entrada: um quad escuro em y 0,004 (um fio acima do terreno, para não brigar
///   com ele no depth buffer) com normal `+Y` passada explicitamente (`push_quad_with_normal`);
/// * moldura: dois esteios, uma verga e uma tábua de letreiro mais clara;
/// * trilhos: 2 trilhos de aço (`gloss`) e dormentes a cada 0,42, todos rentes ao chão;
/// * lampião pendurado num braço de ferro à direita da boca.
fn push_cave_mouth(kit: &mut Kit, out: &mut SceneBuild) {
    // Quase preto: a "profundidade" da caverna é só essa cor.
    let dark = c(0.05, 0.05, 0.07);
    // Abertura escura na face sul (z = 12) sobre os tiles da caverna (x 28..30).
    kit.solid.push_quad(
        Vec3::new(28.05, 0.0, 12.02),
        Vec3::new(29.95, 0.0, 12.02),
        Vec3::new(29.95, 2.0, 12.02),
        Vec3::new(28.05, 2.0, 12.02),
        dark,
    );
    kit.solid.push_quad_with_normal(
        Vec3::new(28.0, 0.004, 14.0),
        Vec3::new(30.0, 0.004, 14.0),
        Vec3::new(30.0, 0.004, 12.0),
        Vec3::new(28.0, 0.004, 12.0),
        Vec3::Y,
        c(0.20, 0.18, 0.17),
    );
    let timber = c(0.46, 0.31, 0.19);
    // Esteios nas duas bordas da boca, verga por cima e o letreiro.
    for x in [28.05f32, 29.95] {
        kit.solid.push_box(
            Vec3::new(x - 0.1, 0.0, 12.0),
            Vec3::new(x + 0.1, 2.15, 12.25),
            timber,
        );
    }
    kit.solid.push_box(
        Vec3::new(27.8, 2.0, 11.95),
        Vec3::new(30.2, 2.28, 12.3),
        timber,
    );
    kit.solid.push_box(
        Vec3::new(28.3, 2.32, 12.2),
        Vec3::new(29.7, 2.7, 12.28),
        c(0.66, 0.50, 0.30),
    );
    // Trilhos de vagonete vindo da trilha (x 26,4) até a boca (x 30,0), em z 12,62 e 13,38;
    // 0,05 de altura, rentes o bastante para os tiles seguirem andáveis em `Y ≈ 0`.
    for z in [12.62f32, 13.38] {
        kit.gloss.push_box(
            Vec3::new(26.4, 0.0, z - 0.03),
            Vec3::new(30.0, 0.05, z + 0.03),
            c(0.42, 0.40, 0.40),
        );
    }
    // Dormentes de 0,14 a cada 0,42.
    let mut x = 26.5;
    while x < 29.9 {
        kit.solid.push_box(
            Vec3::new(x, 0.0, 12.45),
            Vec3::new(x + 0.14, 0.03, 13.55),
            c(0.38, 0.26, 0.17),
        );
        x += 0.42;
    }
    // Centro do vidro do lampião, em unidades de mundo. Repare que (30,2; 12,35) cai dentro do
    // tile de falésia (30,12), cuja coluna tem 2,5 ou mais de altura.
    let lamp = Vec3::new(30.2, 1.8, 12.35);
    kit.gloss.push_beam(
        Vec3::new(29.95, 2.05, 12.3),
        lamp + Vec3::Y * 0.2,
        0.03,
        c(0.2, 0.2, 0.2),
    );
    kit.lantern.push_box(
        lamp - Vec3::new(0.1, 0.12, 0.1),
        lamp + Vec3::new(0.1, 0.12, 0.1),
        WHITE,
    );
    // Luz 0,4 à frente (+Z) do lampião, sem sombra, sempre acesa.
    out.lights.push(SceneLight {
        pos: lamp + Vec3::Z * 0.4,
        color: Color::srgb(1.0, 0.74, 0.40),
        intensity: 7_000.0,
        range: 6.0,
        night_only: false,
        shadows: false,
    });
    // Caixote de 0,5 de altura em (30,55; 14,6), que fica dentro do tile de falésia (30,14).
    push_crate(kit, 30.55, 14.6, 0.5);
}

/// Cascata descendo a encosta norte, fora da área jogável (só cenário), na coluna `x`.
///
/// A água é uma fita de 24 quads que acompanha o relevo de `field` de z = -9 a z = -0,9 (fora
/// do mapa, ao norte), 0,08 acima do chão:
///
/// ```text
/// za, zb = z_top + (z_bot − z_top)·i/24, ·(i+1)/24     trecho i da encosta
/// ya, yb = field.height(x, za|zb) + 0,08              segue o morro
/// w      = 0,55 + 0,015·i                            meia largura: alarga ao descer
/// k      = 0,85 + 0,05·((7i) mod 5)                  tom 0,85..1,05 em sequência embaralhada
/// ```
///
/// A cada 3 trechos, duas pedras (lobos) ladeiam a água; no pé, um lobo achatado branco faz a
/// espuma, e uma partícula de ambiente é posta 0,6 acima dele (em `out.drifters`). A água usa
/// `gloss` (o material `painted_gloss`, que descarta o verso), sem shader de água.
///
/// Winding: com `p0, p1` na borda de cima e `p2, p3` na de baixo, a normal
/// `(p1 − p0) × (p2 − p0)` aponta para baixo e para −Z (para longe da câmera) quando o morro
/// desce em direção ao mapa, então a face da frente fica virada para longe da câmera.
fn push_cascade(kit: &mut Kit, field: &HeightField, x: f32, out: &mut SceneBuild) {
    // Número de trechos da fita.
    let steps = 24;
    // Topo e pé da cascata, em z (unidades de mundo; negativos = ao norte do mapa).
    let (z_top, z_bot) = (-9.0f32, -0.9f32);
    for i in 0..steps {
        let za = z_top + (z_bot - z_top) * i as f32 / steps as f32;
        let zb = z_top + (z_bot - z_top) * (i + 1) as f32 / steps as f32;
        let ya = field.height(x, za) + 0.08;
        let yb = field.height(x, zb) + 0.08;
        let w = 0.55 + i as f32 * 0.015;
        let k = 0.85 + ((i * 7) % 5) as f32 * 0.05;
        kit.gloss.push_quad(
            Vec3::new(x - w, ya, za),
            Vec3::new(x + w, ya, za),
            Vec3::new(x + w, yb, zb),
            Vec3::new(x - w, yb, zb),
            shade(c(0.74, 0.90, 1.0), k),
        );
        // Pedras nas duas margens a cada 3 trechos; a semente `za` varia a forma de cada uma.
        if i % 3 == 0 {
            kit.solid.push_foliage_lobe(
                Vec3::new(x - w - 0.15, ya, za),
                Vec3::new(0.3, 0.22, 0.3),
                4,
                6,
                c(0.40, 0.40, 0.42),
                c(0.54, 0.54, 0.54),
                c(0.62, 0.62, 0.60),
                za,
            );
            kit.solid.push_foliage_lobe(
                Vec3::new(x + w + 0.15, ya, za),
                Vec3::new(0.3, 0.22, 0.3),
                4,
                6,
                c(0.40, 0.40, 0.42),
                c(0.54, 0.54, 0.54),
                c(0.62, 0.62, 0.60),
                za + 1.0,
            );
        }
    }
    // Espuma no pé da cascata.
    let base = Vec3::new(x, field.height(x, z_bot) + 0.12, z_bot);
    kit.gloss.push_foliage_lobe(
        base,
        Vec3::new(0.9, 0.18, 0.5),
        4,
        8,
        c(0.80, 0.92, 1.0),
        c(0.92, 0.97, 1.0),
        WHITE,
        x,
    );
    out.drifters.push(base + Vec3::Y * 0.6);
}

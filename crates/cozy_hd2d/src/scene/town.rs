//! Cena 3D estática da Vila Mineral (`MapId::Town`, 48 x 34 tiles): a Praça das Rosas com a
//! fonte, as quatro lojas, o Rio Cristal com a ponte de madeira, os jardins e a trilha para a
//! montanha.
//!
//! Chamada só por `scene::build_scene`. Como na fazenda, o `Game` é só lido e o resultado é um
//! `SceneBuild` (malhas em lote, luzes, oclusores, pontos de efeito) que `scene::spawn_scene`
//! transforma em entidades.
//!
//! O que vem de onde:
//!
//! * **dos tiles** (montados em `src/world/maps.rs`): relevo e rio (`ground.rs`) e todo o
//!   mobiliário urbano via `kit::push_outdoor_tiles` (árvores, postes, bancos, canteiros,
//!   mosaicos, placa da trilha), além dos juncos das margens;
//! * **fixo no código**: as quatro lojas, a fonte, a ponte e as bandeirinhas, em coordenadas de
//!   mundo que coincidem com as pegadas `tiles::WALL` de `place_town_building` no núcleo
//!   (armazém x 7..14, z 4..9; rancho 7..14, 21..26; ferraria 28..35, 4..9; taverna 27..35,
//!   21..26).
//!
//! Oclusão por prédio: cada loja é montada num `Kit` próprio e despejada com o seu grupo
//! (`GROUP_*`), então vira lotes de malha separados, marcados com `OccluderGroup`. Quando o
//! jogador passa atrás de uma loja, `actors::sync_player` troca só as malhas daquele grupo pelo
//! material translúcido `painted_ghost`; as outras lojas continuam opacas. O preço é ter até 8
//! lotes por loja em vez de lotes compartilhados.
//!
//! Malhas: terreno, água do rio, até 8 lotes por loja (4 lojas) e até 8 de `TownProps`. Luzes:
//! uma por poste (de `push_outdoor_tiles`), a da fonte e as das lojas (a forja fica sempre
//! acesa).
//!
//! Ordem de leitura: `build`, depois as quatro funções de loja, `push_bridge` e `push_reeds`.

use bevy::prelude::*;
use fazendinha_wasm::tiles;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::{Game, TOWN_H, TOWN_W},
};

use super::{
    ground::{build_terrain_mesh, build_water_mesh, HeightField},
    kit::*,
    Batches, BuildCtx, LightingKind, Occluder, SceneBuild, SceneKey, SceneMat,
};
use crate::materials::create_terrain_material;

/// Grupo de oclusão do Armazém Geral (`OccluderGroup`, malhas e `Occluder` com o mesmo id).
///
/// Os ids só precisam ser distintos entre si dentro da cena; `None` significa "sem grupo".
pub const GROUP_GENERAL: u16 = 1;
/// Grupo de oclusão do Rancho Yodel.
pub const GROUP_RANCH: u16 = 2;
/// Grupo de oclusão da Ferraria.
pub const GROUP_SMITH: u16 = 3;
/// Grupo de oclusão da Pousada & Taverna.
pub const GROUP_TAVERN: u16 = 4;

/// Monta a cena estática da vila para `key`.
///
/// Efeitos: adiciona malhas a `ctx.meshes` e cria o material de terreno com a textura de splat;
/// não altera o `Game`. Chamada por `scene::build_scene` quando a cena não está no cache.
///
/// Passos:
///
/// ```text
/// 1. terreno (margem de 14 tiles) e água do rio, estendida 8 linhas além das bordas norte e
///    sul para o rio continuar fora do mapa
/// 2. as 4 lojas, cada uma no seu Kit com o seu grupo de oclusão
/// 3. Kit "TownProps": fonte (+ oclusor + luz), ponte, tiles externos, bandeirinhas, juncos e
///    pedras nas margens
/// 4. 4 oclusores com grupo (pegada da loja + 0,4 de folga, até a altura do telhado)
/// 5. 9 partículas de ambiente; Batches::finish
/// ```
pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let shared = ctx.shared;
    let season = game.season;
    let mut out = SceneBuild::new(
        key,
        Vec2::new(TOWN_W as f32, TOWN_H as f32),
        LightingKind::Outdoor,
    );
    let field = HeightField::new(game, MapId::Town);
    let (terrain, splat) = create_terrain_material(ctx.images, ctx.terrain_mats, game, MapId::Town);
    out.splat = Some(splat);
    out.push(
        "TownTerrain",
        ctx.meshes.add(build_terrain_mesh(&field, 14.0)),
        SceneMat::Terrain(terrain),
        false,
    );
    if let Some(water) = build_water_mesh(&field, 8) {
        out.push(
            "CrystalRiver",
            ctx.meshes.add(water),
            SceneMat::Water(shared.water.clone()),
            false,
        );
    }
    let mut b = Batches::default();

    // --- Lojas ----------------------------------------------------------------------------
    // Um `Kit` por loja, despejado com o grupo dela: assim cada loja pode ficar translúcida
    // sozinha. Cada `flush` gera até 8 lotes (um por família de material).
    let mut general = Kit::default();
    push_general_store(&mut general, &mut out, season);
    general.flush("GeneralStore", &mut b, shared, Some(GROUP_GENERAL));

    let mut ranch = Kit::default();
    push_ranch(&mut ranch, &mut out, season);
    ranch.flush("RanchShop", &mut b, shared, Some(GROUP_RANCH));

    let mut smith = Kit::default();
    push_blacksmith(&mut smith, &mut out);
    smith.flush("Blacksmith", &mut b, shared, Some(GROUP_SMITH));

    let mut tavern = Kit::default();
    push_tavern(&mut tavern, &mut out, season);
    tavern.flush("Tavern", &mut b, shared, Some(GROUP_TAVERN));

    // --- Praça, rio e jardins -------------------------------------------------------------
    // Tudo o que não é loja vai para um `Kit` sem grupo (lotes `TownProps_*`).
    let mut kit = Kit::default();
    // Fonte na pegada 2 x 2 dos tiles `tiles::FOUNTAIN` (x 24..=25, y 16..=17); o centro no chão
    // devolvido vira `SceneBuild::fountain` (10 gotas animadas por `animate_scene_fx`).
    out.fountain = Some(push_fountain(&mut kit, 24.0, 16.0));
    out.occluders.push(Occluder {
        min: Vec3::new(24.0, 0.0, 16.0),
        max: Vec3::new(26.0, 2.4, 18.0),
        group: None,
    });
    // Luz azulada na frente da fonte: 4.000 lm, alcance 4, só à noite.
    out.light(
        Vec3::new(25.0, 0.9, 18.4),
        Color::srgb(0.70, 0.86, 1.0),
        4_000.0,
        4.0,
        true,
    );
    push_bridge(&mut kit);
    // Mobiliário a partir dos tiles (sem pinheiros: `pines = false`), com oclusores das árvores
    // e luzes dos postes.
    push_outdoor_tiles(&mut kit, &mut out, game, MapId::Town, &field, false);
    // Bandeirinhas atravessando a Praça das Rosas de poste a poste: os postes ficam nos tiles
    // (15,13)/(33,13) e (15,19)/(33,19), e o lampião de cada um fica 0,35 ao sul do centro do
    // tile (z = 13,85 e 19,85). 34 bandeirinhas por varal.
    push_bunting(
        &mut kit,
        Vec3::new(15.5, 2.15, 13.85),
        Vec3::new(33.5, 2.15, 13.85),
        34,
    );
    push_bunting(
        &mut kit,
        Vec3::new(15.5, 2.15, 19.85),
        Vec3::new(33.5, 2.15, 19.85),
        34,
    );
    // Juncos e pedras ao longo das margens: as colunas 38 e 42 ladeiam o rio (x 39..=41).
    // Pula a rua (linhas 14..=17, onde fica a ponte) e qualquer tile que não seja grama.
    for z in 0..TOWN_H as i32 {
        for x in [38, 42] {
            if (14..=17).contains(&z) || game.get_tile(MapId::Town, x, z) != tiles::GRASS {
                continue;
            }
            // Encosta o prop no lado do tile voltado para a água (leste na coluna 38, oeste na
            // 42).
            let cx = x as f32 + if x == 38 { 0.82 } else { 0.18 };
            let cz = z as f32 + 0.5;
            // Escolha determinística por aritmética do tile: juncos quando `5x + 3z` é múltiplo
            // de 4 (cerca de 1 em 4); senão uma pedra pequena (tamanho 0,45) quando `x + z` é
            // múltiplo de 5; senão nada.
            if (x * 5 + z * 3) % 4 == 0 {
                push_reeds(&mut kit, cx, cz, season);
            } else if (x + z) % 5 == 0 {
                push_boulder(&mut kit, cx, cz, 0.45, season);
            }
        }
    }
    kit.flush("TownProps", &mut b, shared, None);

    // Oclusores das lojas: (x0, z0, x1, z1) é a pegada em tiles, `h` a altura até acima da
    // cumeeira (unidades de mundo) e `g` o grupo. A caixa ganha 0,4 de folga em X e Z para
    // cobrir o beiral e o embasamento.
    for (x0, z0, x1, z1, h, g) in [
        (7.0, 4.0, 14.0, 9.0, 5.2, GROUP_GENERAL),
        (7.0, 21.0, 14.0, 26.0, 5.4, GROUP_RANCH),
        (28.0, 4.0, 35.0, 9.0, 5.6, GROUP_SMITH),
        (27.0, 21.0, 35.0, 26.0, 6.6, GROUP_TAVERN),
    ] {
        out.occluders.push(Occluder {
            min: Vec3::new(x0 - 0.4, 0.0, z0 - 0.4),
            max: Vec3::new(x1 + 0.4, h, z1 + 0.4),
            group: Some(g),
        });
    }
    // Centros das 9 partículas de ambiente (pólen de dia, vaga-lumes à noite).
    for home in [
        Vec3::new(20.0, 0.8, 13.0),
        Vec3::new(28.5, 0.9, 19.5),
        Vec3::new(44.0, 0.8, 11.5),
        Vec3::new(44.5, 0.7, 20.5),
        Vec3::new(17.5, 0.8, 21.5),
        Vec3::new(5.0, 0.9, 16.0),
        Vec3::new(37.0, 0.8, 9.0),
        Vec3::new(37.0, 0.7, 27.0),
        Vec3::new(22.0, 0.8, 28.5),
    ] {
        out.drifters.push(home);
    }
    // Fecha todos os lotes (4 lojas + `TownProps`): cada lote não vazio vira uma `SceneMesh`
    // com o grupo de oclusão do seu `Kit`.
    b.finish(ctx.meshes, &mut out);
    out
}

/// Armazém Geral do Jeff (pegada x 7..14, z 4..9; porta em x = 10,5).
///
/// Reboco creme, acabamentos verde-petróleo, dois toldos listrados sobre as vitrines, floreiras,
/// placa no frontão com um saco de trigo, placa pendurada junto à porta e uma chaminé com
/// fumaça. Escreve a geometria em `kit` e acrescenta a `out` o respiro da chaminé e uma luz de
/// porta (9.000 lm, alcance 6, só à noite). As floreiras seguem `season`.
fn push_general_store(kit: &mut Kit, out: &mut SceneBuild, season: Season) {
    // Casca do prédio: dimensões em unidades de mundo e cores de vértice (ver `kit::Shell`).
    let s = Shell {
        x0: 7.0,
        x1: 14.0,
        z0: 4.0,
        z1: 9.0,
        wall_h: 2.7,
        ridge_h: 4.9,
        wall: c(0.97, 0.90, 0.70),
        trim: c(0.20, 0.44, 0.44),
        roof: c(0.30, 0.58, 0.54),
        plinth: c(0.70, 0.66, 0.60),
        door_x: 10.5,
        door: c(0.30, 0.56, 0.52),
        windows: vec![8.3, 12.7],
        half_timber: false,
    };
    push_shell(kit, &s);
    // Toldos de 2,0 de largura sobre as duas vitrines (centros 8,3 e 12,7), presos a 2,45 de
    // altura e avançando 0,7 para a rua; listras verdes e creme.
    push_awning(
        kit,
        7.4,
        9.4,
        9.0,
        2.45,
        0.7,
        c(0.30, 0.62, 0.50),
        c(0.98, 0.96, 0.90),
    );
    push_awning(
        kit,
        11.6,
        13.6,
        9.0,
        2.45,
        0.7,
        c(0.30, 0.62, 0.50),
        c(0.98, 0.96, 0.90),
    );
    push_window_box(kit, 8.3, 9.0, 1.08, 1.0, season);
    push_window_box(kit, 12.7, 9.0, 1.08, 1.0, season);
    // Letreiro sobre a porta, na altura do beiral: moldura escura, painel creme e um emblema de
    // saco de trigo, cada camada um pouco à frente da anterior.
    kit.solid.push_box(
        Vec3::new(9.4, 2.78, 8.9),
        Vec3::new(11.6, 3.38, 9.06),
        c(0.36, 0.24, 0.15),
    );
    kit.solid.push_box(
        Vec3::new(9.5, 2.86, 9.06),
        Vec3::new(11.5, 3.30, 9.08),
        c(0.98, 0.92, 0.72),
    );
    kit.solid.push_box(
        Vec3::new(10.25, 2.92, 9.08),
        Vec3::new(10.75, 3.24, 9.10),
        c(0.86, 0.66, 0.30),
    );
    push_hanging_sign(
        kit,
        11.3,
        9.0,
        1.7,
        c(0.36, 0.24, 0.15),
        c(0.98, 0.84, 0.36),
    );
    // Chaminé nos fundos do telhado (x 12,8, z 5,6, topo 5,3); o respiro devolvido solta fumaça.
    out.smoke_vents
        .push(push_chimney(kit, 12.8, 5.6, 5.3, c(0.66, 0.40, 0.32)));
    // Luz da porta, 0,8 à frente da fachada.
    out.light(
        Vec3::new(10.5, 1.6, 9.8),
        Color::srgb(1.0, 0.82, 0.52),
        9_000.0,
        6.0,
        true,
    );
}

/// Rancho Yodel (pegada x 7..14, z 21..26; porta em x = 10,5).
///
/// Celeiro-loja de tábuas vermelhas com acabamento branco: mata-juntas verticais, um X branco
/// na porta, uma cúpula iluminada na cumeeira com cata-vento, floreiras e placa pendurada.
/// Escreve em `kit` e acrescenta a `out` uma luz de porta (9.000 lm, alcance 6, só à noite).
/// Como fica ao sul da rua, a fachada (z = 26) é o lado de baixo da pegada, voltado para a
/// câmera, igual às lojas do norte.
fn push_ranch(kit: &mut Kit, out: &mut SceneBuild, season: Season) {
    let s = Shell {
        x0: 7.0,
        x1: 14.0,
        z0: 21.0,
        z1: 26.0,
        wall_h: 2.8,
        ridge_h: 5.0,
        wall: c(0.72, 0.26, 0.20),
        trim: c(0.96, 0.94, 0.88),
        roof: c(0.40, 0.31, 0.25),
        plinth: c(0.58, 0.54, 0.50),
        door_x: 10.5,
        door: c(0.62, 0.22, 0.18),
        windows: vec![8.3, 12.7],
        half_timber: false,
    };
    push_shell(kit, &s);
    // Mata-juntas verticais a cada 0,25 na fachada (salientes 0,03 da parede, que termina em
    // z 25,96), pulando a porta (±0,6) e as janelas (±0,55); depois um X branco de duas vigas
    // sobre a folha da porta.
    let mut x: f32 = 7.25;
    while x < 13.9 {
        if (x - 10.5).abs() > 0.6 && (x - 8.3).abs() > 0.55 && (x - 12.7).abs() > 0.55 {
            kit.solid.push_box(
                Vec3::new(x - 0.02, 0.46, 25.95),
                Vec3::new(x + 0.02, 2.68, 25.99),
                c(0.56, 0.18, 0.14),
            );
        }
        x += 0.25;
    }
    for (a, b) in [
        (Vec3::new(9.98, 0.4, 26.06), Vec3::new(11.02, 2.0, 26.06)),
        (Vec3::new(11.02, 0.4, 26.06), Vec3::new(9.98, 2.0, 26.06)),
    ] {
        kit.solid.push_beam(a, b, 0.07, c(0.96, 0.94, 0.88));
    }
    // Cúpula na cumeeira (centro x 10,5, z 23,5): caixa branca de 1 x 0,9 x 1, uma janela acesa
    // voltada para +Z, telhadinho de 2 fiadas e um cata-vento (haste e uma plaquinha).
    kit.solid.push_box(
        Vec3::new(10.0, 4.7, 23.0),
        Vec3::new(11.0, 5.6, 24.0),
        c(0.96, 0.94, 0.88),
    );
    kit.window.push_quad(
        Vec3::new(10.2, 4.95, 24.01),
        Vec3::new(10.8, 4.95, 24.01),
        Vec3::new(10.8, 5.4, 24.01),
        Vec3::new(10.2, 5.4, 24.01),
        WHITE,
    );
    kit.solid
        .push_shingled_gable_roof(9.8, 11.2, 22.8, 24.2, 5.55, 6.05, 2, c(0.40, 0.31, 0.25));
    kit.gloss.push_beam(
        Vec3::new(10.5, 6.05, 23.5),
        Vec3::new(10.5, 6.7, 23.5),
        0.03,
        c(0.20, 0.20, 0.22),
    );
    kit.gloss.push_box(
        Vec3::new(10.25, 6.55, 23.47),
        Vec3::new(10.75, 6.75, 23.53),
        c(0.20, 0.20, 0.22),
    );
    push_window_box(kit, 8.3, 26.0, 1.08, 1.0, season);
    push_window_box(kit, 12.7, 26.0, 1.08, 1.0, season);
    push_hanging_sign(
        kit,
        11.3,
        26.0,
        1.7,
        c(0.96, 0.94, 0.88),
        c(0.20, 0.18, 0.18),
    );
    out.light(
        Vec3::new(10.5, 1.6, 26.8),
        Color::srgb(1.0, 0.82, 0.52),
        9_000.0,
        6.0,
        true,
    );
}

/// Ferraria do Saibara (pegada x 28..35, z 4..9; porta em x = 31,5).
///
/// Paredes de pedra aparelhada, telhado cor de ardósia, a boca da forja acesa e uma chaminé
/// alta com fumaça. Escreve em `kit` e acrescenta a `out`: a luz alaranjada da forja (14.000 lm,
/// alcance 5,5, **sempre acesa**, `night_only: false`), o respiro da chaminé e uma luz de porta
/// (8.000 lm, alcance 6, só à noite). Não usa a estação.
fn push_blacksmith(kit: &mut Kit, out: &mut SceneBuild) {
    let s = Shell {
        x0: 28.0,
        x1: 35.0,
        z0: 4.0,
        z1: 9.0,
        wall_h: 2.7,
        ridge_h: 4.8,
        wall: c(0.62, 0.60, 0.58),
        trim: c(0.32, 0.22, 0.15),
        roof: c(0.28, 0.33, 0.40),
        plinth: c(0.44, 0.43, 0.42),
        door_x: 31.5,
        door: c(0.36, 0.25, 0.17),
        windows: vec![29.4],
        half_timber: false,
    };
    push_shell(kit, &s);
    // Fiadas de pedra na fachada: 6 fiadas de 0,30 de altura, a cada 0,36, a partir de
    // y = 0,5. As fiadas ímpares começam 0,24 adiante, desencontrando as juntas como num
    // muro de verdade. Ruído determinístico (`hash2`, valor em 0..1 a partir da posição):
    //
    //   largura w = 0,34 + 0,22·hash2(x, y)   -> pedras de 0,34 a 0,56, junta de 0,04
    //   tom     k = 0,86 + 0,24·hash2(y, x)   -> 0,86 a 1,10 do cinza de base
    //
    // Trocar a ordem dos argumentos (`(x, y)` e `(y, x)`) dá dois valores independentes para a
    // mesma pedra. Pedras que começam na porta, na janela (x 29,4) ou na boca da forja
    // (x 33,0..34,4) são puladas; a última é cortada em x = 34,9. Ficam em z 8,95..8,99,
    // salientes 0,03 da parede (que termina em z 8,96).
    for row in 0..6 {
        let y = 0.5 + row as f32 * 0.36;
        let mut x = 28.1 + if row % 2 == 0 { 0.0 } else { 0.24 };
        while x < 34.8 {
            let w = 0.34 + crate::meshes::hash2(x, y) * 0.22;
            if !((x - 31.5).abs() < 0.62 || (x - 29.4).abs() < 0.6 || (33.0..=34.4).contains(&x)) {
                let k = 0.86 + crate::meshes::hash2(y, x) * 0.24;
                kit.solid.push_box(
                    Vec3::new(x, y, 8.95),
                    Vec3::new((x + w).min(34.9), y + 0.3, 8.99),
                    shade(c(0.62, 0.60, 0.58), k),
                );
            }
            x += w + 0.04;
        }
    }
    // Boca da forja aberta: moldura de tijolo, brasas num quad emissivo (`ember`, colorido pela
    // cor do vértice e voltado para +Z), um peitoril de ferro e uma luz pontual sempre acesa.
    // A luz é escrita como literal `SceneLight`; o efeito é o mesmo de `out.light(.., false)`.
    kit.solid.push_box(
        Vec3::new(32.9, 0.3, 8.9),
        Vec3::new(34.5, 2.1, 9.05),
        c(0.52, 0.28, 0.20),
    );
    kit.ember.push_quad(
        Vec3::new(33.1, 0.6, 9.06),
        Vec3::new(34.3, 0.6, 9.06),
        Vec3::new(34.3, 1.7, 9.06),
        Vec3::new(33.1, 1.7, 9.06),
        c(1.0, 0.46, 0.14),
    );
    kit.gloss.push_box(
        Vec3::new(33.0, 0.55, 9.05),
        Vec3::new(34.4, 0.62, 9.3),
        c(0.22, 0.22, 0.24),
    );
    out.lights.push(super::SceneLight {
        pos: Vec3::new(33.7, 1.1, 9.8),
        color: Color::srgb(1.0, 0.55, 0.22),
        intensity: 14_000.0,
        range: 5.5,
        night_only: false,
        shadows: false,
    });
    // Placa pendurada com emblema de bigorna e a chaminé alta da forja (topo 6,1) com fumaça.
    push_hanging_sign(
        kit,
        30.3,
        9.0,
        1.7,
        c(0.30, 0.30, 0.32),
        c(0.70, 0.72, 0.76),
    );
    out.smoke_vents
        .push(push_chimney(kit, 33.7, 6.0, 6.1, c(0.46, 0.44, 0.42)));
    out.light(
        Vec3::new(31.5, 1.6, 9.8),
        Color::srgb(1.0, 0.82, 0.52),
        8_000.0,
        6.0,
        true,
    );
}

/// Pousada & Taverna do Doug (pegada x 27..35, z 21..26; porta em x = 30,5).
///
/// Sobrado em enxaimel (`half_timber: true`, paredes de 3,9): 3 janelas no térreo e 3 no
/// andar de cima, floreiras, um varal de 16 lâmpadas na fachada, placa pendurada e chaminé.
/// Acrescenta a `out` o respiro da chaminé e duas luzes noturnas: a da porta (16.000 lm,
/// alcance 8) e uma no varal de lâmpadas (7.000 lm, alcance 6). As lâmpadas do varal em si
/// só brilham pelo material (`lantern`), sem uma luz pontual cada.
fn push_tavern(kit: &mut Kit, out: &mut SceneBuild, season: Season) {
    let s = Shell {
        x0: 27.0,
        x1: 35.0,
        z0: 21.0,
        z1: 26.0,
        wall_h: 3.9,
        ridge_h: 6.3,
        wall: c(0.97, 0.91, 0.80),
        trim: c(0.36, 0.22, 0.14),
        roof: c(0.68, 0.32, 0.24),
        plinth: c(0.62, 0.58, 0.52),
        door_x: 30.5,
        door: c(0.50, 0.30, 0.18),
        windows: vec![28.4, 32.6, 34.0],
        half_timber: true,
    };
    push_shell(kit, &s);
    // Janelas do andar de cima (base a 2,65), com floreira logo abaixo.
    for wx in [28.4, 30.5, 32.6] {
        push_window(kit, wx, 26.0, 2.65, 0.8, 0.82, s.trim);
        push_window_box(kit, wx, 26.0, 2.58, 0.96, season);
    }
    // Varal de lâmpadas de ponta a ponta da fachada, logo abaixo do beiral, cedendo no meio.
    push_bulb_string(
        kit,
        Vec3::new(27.1, 3.75, 26.1),
        Vec3::new(34.9, 3.75, 26.1),
        16,
    );
    push_hanging_sign(
        kit,
        31.6,
        26.0,
        1.75,
        c(0.36, 0.22, 0.14),
        c(0.96, 0.70, 0.24),
    );
    out.smoke_vents
        .push(push_chimney(kit, 28.2, 22.6, 6.8, c(0.62, 0.36, 0.28)));
    out.light(
        Vec3::new(30.5, 2.2, 27.0),
        Color::srgb(1.0, 0.76, 0.42),
        16_000.0,
        8.0,
        true,
    );
    out.light(
        Vec3::new(33.5, 3.4, 26.7),
        Color::srgb(1.0, 0.84, 0.56),
        7_000.0,
        6.0,
        true,
    );
}

/// Ponte de madeira sobre o Rio Cristal (tiles `tiles::WOOD_FLOOR` em x 39..=41, linhas
/// 14..=17), com o tabuleiro rente à rua.
///
/// Os tiles da ponte são andáveis, então o tabuleiro fica em `Y ≈ 0` (topo em 0,02), como pede o
/// invariante de picking no plano `Y = 0`; `ground::is_water` trata esses tiles como água, e o
/// rio corre por baixo. Peças, todas em `kit.solid`:
///
/// * tábuas de 0,2 em z 13,9..18,1 (passo 0,21), de x 38,6 a 42,4 (um pouco além das margens),
///   com o tom em rodízio de 3 (0,90; 0,96; 1,02);
/// * duas travessas de apoio nas margens (x 38,6 e 42,4), descendo até y -0,7;
/// * guarda-corpos nos lados norte e sul: 4 postes de 0,92 e duas barras (topo e meio);
/// * 4 pilares cilíndricos de 8 lados sob o tabuleiro, de y -0,9 até 0.
fn push_bridge(kit: &mut Kit) {
    let plank = c(0.62, 0.44, 0.28);
    let mut z = 13.9;
    // Índice da tábua, só para o rodízio de tons.
    let mut i = 0;
    while z < 18.1 {
        let k = 0.9 + (i % 3) as f32 * 0.06;
        kit.solid.push_box(
            Vec3::new(38.6, -0.06, z),
            Vec3::new(42.4, 0.02, z + 0.2),
            shade(plank, k),
        );
        z += 0.21;
        i += 1;
    }
    for x in [38.6f32, 42.4] {
        kit.solid.push_box(
            Vec3::new(x - 0.12, -0.7, 13.7),
            Vec3::new(x + 0.12, 0.04, 18.3),
            c(0.44, 0.30, 0.19),
        );
    }
    for z in [13.82f32, 18.18] {
        for x in [38.6f32, 39.9, 41.1, 42.4] {
            kit.solid.push_box(
                Vec3::new(x - 0.07, 0.0, z - 0.07),
                Vec3::new(x + 0.07, 0.92, z + 0.07),
                c(0.48, 0.32, 0.20),
            );
        }
        kit.solid.push_box(
            Vec3::new(38.5, 0.82, z - 0.05),
            Vec3::new(42.5, 0.92, z + 0.05),
            c(0.58, 0.40, 0.25),
        );
        kit.solid.push_box(
            Vec3::new(38.5, 0.44, z - 0.04),
            Vec3::new(42.5, 0.52, z + 0.04),
            c(0.52, 0.36, 0.22),
        );
    }
    // Pilares sob o tabuleiro.
    for z in [14.6f32, 17.4] {
        for x in [39.6f32, 41.4] {
            kit.solid.push_tapered_cylinder(
                Vec3::new(x, -0.9, z),
                0.9,
                0.16,
                0.14,
                8,
                c(0.36, 0.26, 0.18),
                c(0.44, 0.30, 0.20),
            );
        }
    }
}

/// Touceira de taboas na margem do rio, centrada em `(x, z)` (unidades de mundo).
///
/// Cinco hastes finas (vigas de 0,025) em `kit.meadow`, o material de vento sem descarte do
/// verso, então balançam como a grama. A cor da haste segue `season`: dourada no outono,
/// acinzentada no inverno, verde no resto do ano.
///
/// ```text
/// a    = 1,3·i + x                                ângulo (rad) da haste i, deslocado por x
/// base = (x + 0,18·cos a; -0,1; z + 0,25·sin a)   numa elipse de 0,18 x 0,25 em volta do centro
/// topo = base + (0,04; 0,9 ou 1,15; 0)            alturas alternadas, leve inclinação para leste
/// ```
///
/// Somar `x` ao ângulo gira o arranjo de touceira para touceira sem RNG. As hastes pares ganham
/// a espiga marrom (uma caixa de 0,18 de altura logo abaixo da ponta).
fn push_reeds(kit: &mut Kit, x: f32, z: f32, season: Season) {
    let stem = if season == Season::Outono {
        c(0.62, 0.52, 0.22)
    } else if season == Season::Inverno {
        c(0.60, 0.62, 0.56)
    } else {
        c(0.30, 0.52, 0.20)
    };
    for i in 0..5 {
        let a = i as f32 * 1.3 + x;
        let p = Vec3::new(x + a.cos() * 0.18, -0.1, z + a.sin() * 0.25);
        let top = p + Vec3::new(0.04, 0.9 + (i % 2) as f32 * 0.25, 0.0);
        kit.meadow.push_beam(p, top, 0.025, stem);
        if i % 2 == 0 {
            kit.meadow.push_box(
                top - Vec3::new(0.035, 0.22, 0.035),
                top + Vec3::new(0.035, -0.04, 0.035),
                c(0.40, 0.24, 0.14),
            );
        }
    }
}

//! Cena 3D estática da fazenda (`MapId::Farm`, 44 x 32 tiles): o sítio original do experimento
//! Cozy HD-2D, hoje uma das 11 cenas (uma por `MapId`).
//!
//! Chamada só por `scene::build_scene` quando `SceneKey::map()` é `MapId::Farm`. Lê o `Game`
//! (fonte da verdade, nunca alterado aqui) e devolve um `SceneBuild` com malhas em lote, luzes,
//! oclusores e pontos de efeito; quem cria as entidades é `scene::spawn_scene`.
//!
//! O que vem dos tiles e o que é fixo:
//!
//! * **dos tiles** (`game.get_tile(MapId::Farm, ..)`): relevo, lagoa e margem (`ground.rs`),
//!   cercas (`tiles::FENCE`), postes (`tiles::STREETLAMP`), marcos (`BENCH`, `HAY_BALE`,
//!   `BERRY_BUSH`, `LOG_PILE`), árvores (`tiles::TREE`) e a grama fora dos limites;
//! * **fixo no código**: casa, caixa de envio, poço, celeiro, galinheiro e cochos, desenhados
//!   em coordenadas de mundo escritas à mão que coincidem com as pegadas de `tiles::WALL` que o
//!   núcleo grava em `src/world/maps.rs` (casa em x 5..11, z 3..7; celeiro 27..33 e galinheiro
//!   34..39, z 2..6);
//! * **do estado do jogo**: o telhado da casa segue `game.house_style` (por isso a variante da
//!   casa entra na `SceneKey`), as reformas seguem `game.house_level` (`push_house_upgrades`) e
//!   árvores, arbustos, grama e floreiras seguem `game.season`.
//!
//! O que muda durante o jogo (canteiros, decorações, ovos, a grama dentro do mapa) não está
//! aqui: fica em `actors.rs`, que reconstrói só o pedaço afetado.
//!
//! Batching: em vez de uma entidade por tábua, a geometria vai para 15 `MeshBuilder` locais,
//! em geral um por material compartilhado (reboco, nogueira, carvalho, pedra, ferro, vidraças,
//! troncos, copas, grama...). Cada um vira **uma** entidade com **uma** malha, por maior que
//! seja (uma chamada de desenho). Somam-se o terreno, a água e os `Kit` despejados em `Batches`
//! (`HouseUpgrades`, `FarmBushes`, `FarmDressing`, até 8 lotes cada). Construtores vazios não
//! geram entidade. No total são algumas dezenas de malhas estáticas, mais uma luz por poste e
//! por lampião.
//!
//! Ordem de leitura: `build` de cima para baixo (as seções numeradas 2 a 7 seguem o mapa), depois
//! `push_house_upgrades`.

use bevy::prelude::*;
use fazendinha_wasm::tiles;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::{Game, FARM_H, FARM_W},
};

use super::{
    ground::{build_terrain_mesh, build_water_mesh, HeightField},
    kit::{
        c, grow_pine, grow_tree, push_boulder, push_bush, push_meadow_tile, push_shore,
        push_window_box, Kit, WHITE,
    },
    Batches, BuildCtx, LightingKind, Occluder, SceneBuild, SceneKey, SceneMat,
};
use crate::{
    materials::{create_terrain_material, SharedMaterials},
    meshes::{srgb_lin, MeshBuilder},
};

/// Monta a cena estática da fazenda para `key`.
///
/// Efeitos: adiciona malhas a `ctx.meshes` e cria o material de terreno e a textura de splat
/// (`create_terrain_material`); não toca no `Game` nem cria entidades. Chamada por
/// `scene::build_scene` quando a chave muda e a cena não está no cache.
///
/// Passos:
///
/// ```text
/// 1. terreno (margem de 14 tiles além do mapa) e água da lagoa, a partir dos tiles
/// 2. pontos de efeito: 1 respiro de fumaça (chaminé) e 12 partículas flutuantes
/// 3. oclusores: 3 caixas fixas (casa, celeiro, galinheiro) + 1 por tile TREE
/// 4. casa e reformas (`build_house`), caixa de envio e poço (`build_bin_and_well`), celeiro,
///    galinheiro e cochos (`build_barn_and_coop`), em coordenadas fixas
/// 5. varredura dos tiles: cercas ligadas, postes com luz, marcos; trapiche e vitórias-régias
///    (`build_fences_lamps_and_pond`)
/// 6. árvores (borda raleada + 12 de fundo), margem da lagoa (`build_trees`)
/// 7. grama fora dos limites (anel de 4 tiles)
/// 8. cada construtor não vazio vira uma `SceneMesh`; os `Kit` saem por `Batches::finish`
/// ```
///
/// Luzes: a da janela da casa, uma por `tiles::STREETLAMP` (2 no mapa atual) e as dos lampiões
/// da varanda a partir de `house_level` 1; todas `night_only`. Custo: O(largura x altura) em
/// tiles, mais a geometria de cada prop.
pub fn build(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    let shared = ctx.shared;
    // O perfil gráfico não é usado na fazenda (a densidade de grama dentro do mapa é aplicada em
    // `actors::sync_meadow`); a linha abaixo só silencia o aviso de variável sem uso.
    let profile = ctx.profile;
    let _ = profile;
    let mut out = SceneBuild::new(
        key,
        Vec2::new(FARM_W as f32, FARM_H as f32),
        LightingKind::Outdoor,
    );
    // Relevo e máscara de água derivados dos tiles; também usado para assentar as árvores de
    // fundo e a grama sobre os morros.
    let field = HeightField::new(game, MapId::Farm);
    let (terrain, splat) = create_terrain_material(ctx.images, ctx.terrain_mats, game, MapId::Farm);
    out.splat = Some(splat);
    // O terreno não projeta sombra (`false`): ele só recebe.
    out.push(
        "FarmTerrain",
        ctx.meshes.add(build_terrain_mesh(&field, 14.0)),
        SceneMat::Terrain(terrain),
        false,
    );
    if let Some(water) = build_water_mesh(&field, 0) {
        out.push(
            "SpringPondWater",
            ctx.meshes.add(water),
            SceneMat::Water(shared.water.clone()),
            false,
        );
    }
    // Saída da chaminé de tijolo (topo do capitel, ver a seção da casa).
    out.smoke_vents.push(Vec3::new(4.84, 5.48, 4.65));
    // Centros das 12 partículas de ambiente (pólen de dia, vaga-lumes à noite), em unidades de
    // mundo: perto da lagoa, da varanda, do pasto e das bordas.
    for home in [
        Vec3::new(6.5, 0.6, 24.5),
        Vec3::new(8.8, 0.7, 26.2),
        Vec3::new(10.4, 0.8, 14.5),
        Vec3::new(12.5, 0.7, 9.8),
        Vec3::new(15.2, 0.9, 10.4),
        Vec3::new(18.5, 0.8, 7.2),
        Vec3::new(22.0, 0.9, 8.5),
        Vec3::new(7.5, 0.7, 8.8),
        Vec3::new(29.5, 0.8, 9.5),
        Vec3::new(35.0, 0.7, 10.0),
        Vec3::new(40.2, 0.8, 14.8),
        Vec3::new(5.2, 0.8, 19.5),
    ] {
        out.drifters.push(home);
    }
    // Formas altas que podem esconder o jogador: caixas alinhadas aos eixos (AABB), em unidades
    // de mundo, que `actors::sync_player` testa contra o raio jogador -> câmera. Sem grupo
    // (`group: None`), elas não ficam translúcidas: só fazem a silhueta do jogador aparecer
    // através delas. Casa (com chaminé e telhado), celeiro, galinheiro.
    for (min, max) in [
        (Vec3::new(4.5, 0.0, 2.6), Vec3::new(11.4, 5.1, 7.4)),
        (Vec3::new(26.7, 0.0, 1.7), Vec3::new(33.3, 4.8, 6.2)),
        (Vec3::new(33.8, 0.0, 2.0), Vec3::new(39.2, 3.6, 6.1)),
    ] {
        out.occluders.push(Occluder {
            min,
            max,
            group: None,
        });
    }
    for ty in 0..FARM_H as i32 {
        for tx in 0..FARM_W as i32 {
            if game.get_tile(MapId::Farm, tx, ty) == tiles::TREE {
                // Uma caixa de 2 x 4 x 1,8 por árvore, centrada no tile. Vale também para as
                // árvores da borda que a seção 6 deixa de desenhar.
                let c = Vec3::new(tx as f32 + 0.5, 0.0, ty as f32 + 0.5);
                out.occluders.push(Occluder {
                    min: c - Vec3::new(1.0, 0.0, 0.9),
                    max: c + Vec3::new(1.0, 4.0, 0.9),
                    group: None,
                });
            }
        }
    }

    // Um acumulador por material compartilhado, para o sítio inteiro (ver `FarmMeshes`).
    let mut m = FarmMeshes::default();
    // Lotes nomeados que recebem os `Kit` (ver `Kit::flush`); viram malhas em `b.finish`.
    let mut b = Batches::default();

    // Seções 2 a 6: cada uma acrescenta a sua geometria aos acumuladores de `m`.
    build_house(&mut m, &mut out, &mut b, shared, game);
    build_bin_and_well(&mut m);
    build_barn_and_coop(&mut m, game);
    build_fences_lamps_and_pond(&mut m, &mut out, &mut b, shared, game);
    build_trees(&mut m, game, &field);

    let FarmMeshes {
        plaster,
        walnut,
        oak,
        roof,
        barn_red,
        coop_sage,
        stone,
        brick,
        iron,
        win_glow,
        lantern_glass,
        tree_trunks,
        tree_canopies,
        farm_kit,
        mut meadow_foliage,
        house_roof,
    } = m;

    // =========================================================================
    // 7. GRAMA FORA DOS LIMITES: um anel de 4 tiles em volta do mapa, 1 tufo por tile. A grama
    //    de dentro do mapa é reconstruída por bloco em `actors::sync_meadow`, para que solo arado
    //    e decorações nunca mostrem folhas atravessando.
    // =========================================================================
    for ty in -4..(FARM_H as i32 + 4) {
        for tx in -4..(FARM_W as i32 + 4) {
            let in_bounds = tx >= 0 && ty >= 0 && tx < FARM_W as i32 && ty < FARM_H as i32;
            if !in_bounds {
                push_meadow_tile(
                    &mut meadow_foliage,
                    game,
                    MapId::Farm,
                    &field,
                    tx,
                    ty,
                    1,
                    game.season,
                );
            }
        }
    }

    // Cada lote vira uma `SceneMesh` (uma entidade com uma malha). O telhado da casa escolhe o
    // material por `house_style`: 1 = azul, 2 = rosa, qualquer outro = terracota.
    let house_roof_mat = match game.house_style {
        1 => shared.roof_blue.clone(),
        2 => shared.roof_rose.clone(),
        _ => shared.roof_terracotta.clone(),
    };
    // (nome da entidade, construtor, material). Dois pares dividem material (`HomesteadWalnut` e
    // `TreeTrunks`; `HomesteadRoof` e `FarmhouseRoof` quando o estilo é terracota), mas seguem
    // como malhas separadas.
    let batches = [
        ("HomesteadPlaster", plaster, shared.plaster_cream.clone()),
        ("HomesteadWalnut", walnut, shared.timber_walnut.clone()),
        ("HomesteadOak", oak, shared.timber_oak.clone()),
        ("HomesteadRoof", roof, shared.roof_terracotta.clone()),
        ("FarmhouseRoof", house_roof, house_roof_mat),
        ("BarnRedWalls", barn_red, shared.barn_red.clone()),
        ("CoopSageWalls", coop_sage, shared.coop_sage.clone()),
        ("HomesteadStone", stone, shared.stone_warm.clone()),
        ("ChimneyBrick", brick, shared.brick_chimney.clone()),
        ("HomesteadIron", iron, shared.iron_dark.clone()),
        ("WindowGlowPanes", win_glow, shared.window_glow.clone()),
        ("LanternGlass", lantern_glass, shared.lantern_glow.clone()),
        ("TreeTrunks", tree_trunks, shared.timber_walnut.clone()),
    ];
    // `into_mesh` converte as listas de vértices e índices numa `Mesh` do Bevy; `ctx.meshes.add`
    // a guarda em `Assets<Mesh>` e devolve o `Handle` que a entidade vai usar.
    for (name, builder, mat) in batches {
        if !builder.is_empty() {
            // Vidros acesos não projetam sombra (o último argumento de `push` é `cast_shadows`).
            let glow = name == "WindowGlowPanes" || name == "LanternGlass";
            out.push(
                name,
                ctx.meshes.add(builder.into_mesh()),
                SceneMat::Std(mat),
                !glow,
            );
        }
    }
    // Copas e grama usam materiais de vento (`SceneMat::Wind`), que deslocam os vértices no
    // shader; as copas projetam sombra, a grama não.
    if !tree_canopies.is_empty() {
        out.push(
            "TreeCanopiesWind",
            ctx.meshes.add(tree_canopies.into_mesh()),
            SceneMat::Wind(shared.tree_canopy_wind.clone()),
            true,
        );
    }
    if !meadow_foliage.is_empty() {
        out.push(
            "MeadowFoliageWind",
            ctx.meshes.add(meadow_foliage.into_mesh()),
            SceneMat::Wind(shared.meadow_foliage_wind.clone()),
            false,
        );
    }
    farm_kit.flush("FarmDressing", &mut b, shared, None);
    // Fecha os lotes dos `Kit` (`HouseUpgrades_*`, `FarmBushes_*`, `FarmDressing_*`): cada lote
    // não vazio vira mais uma `SceneMesh`.
    b.finish(ctx.meshes, &mut out);
    out
}

/// Os acumuladores de geometria da cena da fazenda, um por material, compartilhados pelas
/// seções de `build` (casa, caixa de envio e poço, celeiro e galinheiro, cercas e lagoa,
/// árvores).
///
/// Um acumulador por material compartilhado, para o sítio inteiro: tudo o que é reboco, de
/// qualquer prédio, cai em `plaster`, e assim por diante. No fim cada um vira uma única malha
/// e uma única entidade (uma chamada de desenho por material). As cores dos vértices, em
/// espaço linear, multiplicam a cor do material: `WHITE` mantém o tom do material, outras
/// cores o tingem.
///
/// Existe para cada seção ser uma função própria sem receber 16 parâmetros: cada uma recebe
/// `&mut FarmMeshes` e desestrutura só os campos que usa. Nada muda no resultado: os mesmos
/// construtores recebem a mesma geometria, na mesma ordem (o teste dourado
/// `farm_scene_output_is_unchanged` confere).
#[derive(Default)]
struct FarmMeshes {
    /// Reboco creme (paredes da casa, mansarda e galinheiro).
    plaster: MeshBuilder,
    /// Nogueira escura (enxaimel, batentes, caixilhos).
    walnut: MeshBuilder,
    /// Carvalho (portas, varanda, cercas, trapiche).
    oak: MeshBuilder,
    /// Telhas terracota dos prédios que não são a casa.
    roof: MeshBuilder,
    /// Tábuas vermelhas do celeiro.
    barn_red: MeshBuilder,
    /// Tábuas verde-sálvia do galinheiro.
    coop_sage: MeshBuilder,
    /// Pedra (embasamentos, poço, marcos).
    stone: MeshBuilder,
    /// Tijolo da chaminé.
    brick: MeshBuilder,
    /// Ferro (ferragens, aros, postes).
    iron: MeshBuilder,
    /// Vidraças que acendem à noite.
    win_glow: MeshBuilder,
    /// Vidro dos lampiões.
    lantern_glass: MeshBuilder,
    /// Troncos das árvores.
    tree_trunks: MeshBuilder,
    /// Copas das árvores (material de vento).
    tree_canopies: MeshBuilder,
    /// Pedras, juncos da margem, frutas e floreiras do galinheiro, despejados com os materiais
    /// compartilhados do kit (lotes `FarmDressing_*`).
    farm_kit: Kit,
    /// Vitórias-régias e grama de fora do mapa: material de vento sem sombra.
    meadow_foliage: MeshBuilder,
    /// Telhados da casa (principal, mansarda e varanda): separados de `roof` porque o material
    /// muda com `house_style`.
    house_roof: MeshBuilder,
}

/// Seção 2 de `build`: a casa do jogador (embasamento, paredes, enxaimel, telhado, mansarda,
/// chaminé, varanda, porta, janelas, lenha), sua luz de janela e as reformas de
/// `game.house_level`.
///
/// Corpo movido sem alteração de `build` (o teste dourado `farm_scene_output_is_unchanged`
/// prova que nenhum vértice mudou).
fn build_house(
    m: &mut FarmMeshes,
    out: &mut SceneBuild,
    b: &mut Batches,
    shared: &SharedMaterials,
    game: &Game,
) {
    let FarmMeshes {
        plaster,
        walnut,
        oak,
        coop_sage,
        stone,
        brick,
        iron,
        win_glow,
        tree_canopies,
        house_roof,
        ..
    } = m;
    let white = WHITE;

    // =========================================================================
    // 2. CASA DO JOGADOR (pegada x 5,0..11,0, z 3,0..7,0; porta em x = 8,5, z = 7,0)
    // =========================================================================
    // A fachada é a face +Z (z ≈ 7), voltada para a câmera; por isso os detalhes (janelas,
    // porta, varanda) se concentram ali.
    // Embasamento de pedra elevado + cunhais (pedras de canto) em 3 fiadas de 0,72 de altura.
    stone.push_box(
        Vec3::new(4.92, -0.15, 2.92),
        Vec3::new(11.08, 0.42, 7.02),
        white,
    );
    for &(qx, qz) in &[(4.88, 2.88), (10.82, 2.88), (4.88, 6.76), (10.82, 6.76)] {
        for step_i in 0..3 {
            let y0 = 0.42 + step_i as f32 * 0.72;
            stone.push_box(
                Vec3::new(qx, y0, qz),
                Vec3::new(qx + 0.30, y0 + 0.48, qz + 0.30),
                srgb_lin(0.92, 0.90, 0.86),
            );
        }
    }

    // Paredes de reboco creme + os dois oitões (triângulos sob as águas do telhado), virados
    // para -X (oeste) e +X (leste).
    plaster.push_box(
        Vec3::new(5.02, 0.42, 3.02),
        Vec3::new(10.98, 2.68, 6.94),
        white,
    );
    plaster.push_gable_wall_triangle(5.02, 3.02, 6.94, 2.68, 4.48, false, white);
    plaster.push_gable_wall_triangle(10.98, 3.02, 6.94, 2.68, 4.48, true, white);

    // Enxaimel de nogueira escura: 5 vigas horizontais (soleira, meio e beiral na fachada z ≈ 7;
    // soleira e beiral nos fundos z ≈ 3), 5 montantes verticais na fachada e 2 mãos-francesas
    // diagonais.
    for &(x0, x1, y, z) in &[
        (4.98, 11.02, 0.46, 6.96),
        (4.98, 11.02, 1.52, 6.96),
        (4.98, 11.02, 2.64, 6.96),
        (4.98, 11.02, 0.46, 3.00),
        (4.98, 11.02, 2.64, 3.00),
    ] {
        walnut.push_box(
            Vec3::new(x0, y - 0.07, z - 0.05),
            Vec3::new(x1, y + 0.07, z + 0.05),
            white,
        );
    }
    for &vx in &[5.02, 6.95, 7.92, 9.08, 10.96] {
        walnut.push_box(
            Vec3::new(vx - 0.07, 0.42, 6.91),
            Vec3::new(vx + 0.07, 2.68, 7.00),
            white,
        );
    }
    // Mãos-francesas: `push_beam` faz uma viga de seção quadrada entre dois pontos quaisquer,
    // então a diagonal sai sem calcular ângulo.
    walnut.push_beam(
        Vec3::new(5.08, 1.55, 6.96),
        Vec3::new(5.85, 2.62, 6.96),
        0.09,
        white,
    );
    walnut.push_beam(
        Vec3::new(10.92, 1.55, 6.96),
        Vec3::new(10.15, 2.62, 6.96),
        0.09,
        white,
    );

    // Telhado principal de duas águas com 7 fiadas de telhas (beiral 2,52, cumeeira 4,62; o
    // telhado avança cerca de 0,4 além das paredes), viga de cumeeira e 4 testeiras inclinadas
    // nas pontas.
    house_roof.push_shingled_gable_roof(4.65, 11.35, 2.65, 7.35, 2.52, 4.62, 7, white);
    walnut.push_beam(
        Vec3::new(4.60, 4.64, 5.00),
        Vec3::new(11.40, 4.64, 5.00),
        0.14,
        white,
    );
    walnut.push_beam(
        Vec3::new(4.66, 2.50, 7.36),
        Vec3::new(4.66, 4.64, 5.00),
        0.12,
        white,
    );
    walnut.push_beam(
        Vec3::new(4.66, 2.50, 2.64),
        Vec3::new(4.66, 4.64, 5.00),
        0.12,
        white,
    );
    walnut.push_beam(
        Vec3::new(11.34, 2.50, 7.36),
        Vec3::new(11.34, 4.64, 5.00),
        0.12,
        white,
    );
    walnut.push_beam(
        Vec3::new(11.34, 2.50, 2.64),
        Vec3::new(11.34, 4.64, 5.00),
        0.12,
        white,
    );

    // Mansarda (água-furtada) da frente, centrada sobre a varanda (x 7,82..9,18): caixa de
    // reboco, telhadinho de 3 fiadas e uma vidraça acesa, voltada para +Z.
    plaster.push_box(
        Vec3::new(7.82, 3.05, 5.30),
        Vec3::new(9.18, 4.02, 6.72),
        white,
    );
    house_roof.push_shingled_gable_roof(7.68, 9.32, 5.20, 6.86, 3.92, 4.52, 3, white);
    win_glow.push_quad(
        Vec3::new(8.12, 3.22, 6.74),
        Vec3::new(8.88, 3.22, 6.74),
        Vec3::new(8.88, 3.84, 6.74),
        Vec3::new(8.12, 3.84, 6.74),
        white,
    );
    walnut.push_box(
        Vec3::new(8.06, 3.16, 6.72),
        Vec3::new(8.94, 3.90, 6.77),
        srgb_lin(0.95, 0.95, 0.95),
    );
    // O caixilho logo acima (z 6,72..6,77) cobre a primeira vidraça (z 6,74); esta segunda, em
    // z 6,78, fica à frente dele e é a que aparece. O pino vertical em seguida divide o vidro.
    win_glow.push_quad(
        Vec3::new(8.14, 3.24, 6.78),
        Vec3::new(8.86, 3.24, 6.78),
        Vec3::new(8.86, 3.82, 6.78),
        Vec3::new(8.14, 3.82, 6.78),
        white,
    );
    walnut.push_box(
        Vec3::new(8.48, 3.22, 6.77),
        Vec3::new(8.52, 3.84, 6.81),
        white,
    );

    // Chaminé de tijolo no oitão oeste (x 4,52..5,16, z 4,25..5,05, do chão até 4,95), capitel de
    // pedra e um pote cônico de 8 lados (raio 0,16 -> 0,19) cujo topo, em y ≈ 5,46, fica logo
    // abaixo do respiro de fumaça registrado no começo (y 5,48).
    brick.push_box(
        Vec3::new(4.52, 0.0, 4.25),
        Vec3::new(5.16, 4.95, 5.05),
        white,
    );
    stone.push_box(
        Vec3::new(4.44, 4.88, 4.18),
        Vec3::new(5.24, 5.08, 5.12),
        white,
    );
    brick.push_tapered_cylinder(
        Vec3::new(4.84, 5.08, 4.65),
        0.38,
        0.16,
        0.19,
        8,
        srgb_lin(0.75, 0.42, 0.30),
        srgb_lin(0.85, 0.50, 0.36),
    );

    // Varanda: deck de carvalho (0,10 de altura), degrau de pedra rente ao chão, dois pilares e a
    // cobertura, centrados na porta (x = 8,5, z = 7,0).
    oak.push_box(
        Vec3::new(7.25, 0.0, 6.92),
        Vec3::new(9.75, 0.10, 7.62),
        white,
    );
    stone.push_box(
        Vec3::new(7.92, -0.02, 7.58),
        Vec3::new(9.08, 0.05, 7.92),
        white,
    );
    for &px in &[7.36, 9.64] {
        walnut.push_box(
            Vec3::new(px - 0.07, 0.10, 7.46),
            Vec3::new(px + 0.07, 2.18, 7.60),
            white,
        );
    }
    // Corrimãos laterais; o trecho x 7,92..9,08, em frente à porta, fica livre.
    oak.push_box(
        Vec3::new(7.32, 0.88, 7.48),
        Vec3::new(7.92, 0.96, 7.58),
        white,
    );
    oak.push_box(
        Vec3::new(9.08, 0.88, 7.48),
        Vec3::new(9.68, 0.96, 7.58),
        white,
    );
    // Cobertura inclinada da varanda: um quad só, de 2,52 (junto à parede) a 2,12 (borda da
    // frente). Com p0, p1 na borda baixa e p2, p3 na alta, a normal (p1 - p0) x (p2 - p0) aponta
    // para cima e para a câmera: é a face da frente (anti-horária) e não é descartada.
    house_roof.push_quad(
        Vec3::new(7.15, 2.12, 7.72),
        Vec3::new(9.85, 2.12, 7.72),
        Vec3::new(9.85, 2.52, 6.90),
        Vec3::new(7.15, 2.52, 6.90),
        white,
    );

    // Porta de carvalho (x 8,08..8,92, y 0,40..2,08) num batente de nogueira, com maçaneta no
    // material de ferro tingida de latão pela cor do vértice.
    walnut.push_box(
        Vec3::new(7.98, 0.38, 6.92),
        Vec3::new(9.02, 2.16, 7.01),
        white,
    );
    oak.push_box(
        Vec3::new(8.08, 0.40, 6.95),
        Vec3::new(8.92, 2.08, 7.04),
        white,
    );
    iron.push_box(
        Vec3::new(8.74, 1.12, 7.04),
        Vec3::new(8.83, 1.24, 7.10),
        srgb_lin(0.95, 0.82, 0.35),
    );

    // As duas janelas da fachada, uma de cada lado da porta (centros x = 6,02 e 9,98): caixilho,
    // vidraça acesa, cruzeta, venezianas e floreira.
    for &wx in &[6.02f32, 9.98f32] {
        walnut.push_box(
            Vec3::new(wx - 0.50, 1.08, 6.92),
            Vec3::new(wx + 0.50, 2.02, 6.99),
            white,
        );
        win_glow.push_quad(
            Vec3::new(wx - 0.42, 1.16, 7.01),
            Vec3::new(wx + 0.42, 1.16, 7.01),
            Vec3::new(wx + 0.42, 1.94, 7.01),
            Vec3::new(wx - 0.42, 1.94, 7.01),
            white,
        );
        // Cruzeta (um montante e uma travessa) na frente do vidro.
        walnut.push_box(
            Vec3::new(wx - 0.03, 1.14, 7.00),
            Vec3::new(wx + 0.03, 1.96, 7.04),
            white,
        );
        walnut.push_box(
            Vec3::new(wx - 0.44, 1.53, 7.00),
            Vec3::new(wx + 0.44, 1.58, 7.04),
            white,
        );
        // Venezianas verde-sálvia (mesmo material das paredes do galinheiro).
        coop_sage.push_box(
            Vec3::new(wx - 0.74, 1.10, 6.94),
            Vec3::new(wx - 0.52, 2.00, 7.02),
            white,
        );
        coop_sage.push_box(
            Vec3::new(wx + 0.52, 1.10, 6.94),
            Vec3::new(wx + 0.74, 2.00, 7.02),
            white,
        );
        // Floreira e 5 tufos floridos (lobos de 4 anéis x 6 setores = 35 vértices cada), com o
        // topo alternando rosa e amarelo; a semente `fx * 3,1` varia a ondulação de cada tufo.
        oak.push_box(
            Vec3::new(wx - 0.52, 0.88, 6.95),
            Vec3::new(wx + 0.52, 1.08, 7.22),
            white,
        );
        for fi in 0..5 {
            let fx = wx - 0.38 + fi as f32 * 0.19;
            tree_canopies.push_foliage_lobe(
                Vec3::new(fx, 1.14, 7.10),
                Vec3::new(0.13, 0.11, 0.12),
                4,
                6,
                srgb_lin(0.14, 0.42, 0.16),
                srgb_lin(0.26, 0.62, 0.22),
                if fi % 2 == 0 {
                    srgb_lin(0.98, 0.52, 0.68)
                } else {
                    srgb_lin(1.0, 0.86, 0.34)
                },
                fx * 3.1,
            );
        }
    }

    // Janela no oitão leste (em x = 11,01, voltada para +X) e um feixe de lenha: 12 cilindros
    // verticais de 6 lados (4 colunas em x 11,16..11,58, 3 alturas que se sobrepõem), em z 3,65,
    // junto ao canto dos fundos.
    win_glow.push_quad(
        Vec3::new(11.01, 1.24, 5.42),
        Vec3::new(11.01, 1.24, 4.58),
        Vec3::new(11.01, 1.96, 4.58),
        Vec3::new(11.01, 1.96, 5.42),
        white,
    );
    walnut.push_box(
        Vec3::new(10.97, 1.18, 4.52),
        Vec3::new(11.03, 2.02, 5.48),
        white,
    );
    for row in 0..3 {
        for col_i in 0..4 {
            oak.push_tapered_cylinder(
                Vec3::new(11.16 + col_i as f32 * 0.14, 0.10 + row as f32 * 0.14, 3.65),
                0.55,
                0.065,
                0.065,
                6,
                srgb_lin(0.56, 0.38, 0.22),
                srgb_lin(0.76, 0.58, 0.38),
            );
        }
    }

    // Luz pontual quente na frente da casa: 24.000 lm, alcance 9,5 tiles, `night_only` (a
    // intensidade acompanha o fator de lâmpada de `lighting.rs`, que sobe ao anoitecer).
    out.light(
        Vec3::new(8.5, 2.0, 8.1),
        Color::srgb(1.0, 0.78, 0.44),
        24_000.0,
        9.5,
        true,
    );

    // =========================================================================
    // Reformas da casa conforme `game.house_level` (0 = nenhuma); vão para os lotes
    // `HouseUpgrades_*`, e as luzes dos lampiões entram direto em `out`.
    let mut upgrades = Kit::default();
    push_house_upgrades(&mut upgrades, out, game.house_level, game.season);
    upgrades.flush("HouseUpgrades", b, shared, None);
}

/// Seção 3 de `build`: a caixa de envio e o poço de pedra.
///
/// Corpo movido sem alteração de `build` (o teste dourado `farm_scene_output_is_unchanged`
/// prova que nenhum vértice mudou).
fn build_bin_and_well(m: &mut FarmMeshes) {
    let FarmMeshes {
        walnut,
        oak,
        roof,
        stone,
        iron,
        ..
    } = m;
    let white = WHITE;

    // =========================================================================
    // 3. CAIXA DE ENVIO (tiles (12,6) e (13,6)) E POÇO DE PEDRA (tile (15,6), centro 15,5; 6,5)
    // =========================================================================
    stone.push_box(
        Vec3::new(12.05, 0.0, 6.08),
        Vec3::new(13.95, 0.16, 6.95),
        white,
    );
    oak.push_box(
        Vec3::new(12.12, 0.16, 6.14),
        Vec3::new(13.88, 0.92, 6.90),
        white,
    );
    // Tampa inclinada (sobe para os fundos) e 3 cintas de ferro.
    walnut.push_quad(
        Vec3::new(12.08, 0.92, 6.94),
        Vec3::new(13.92, 0.92, 6.94),
        Vec3::new(13.92, 1.14, 6.10),
        Vec3::new(12.08, 1.14, 6.10),
        white,
    );
    for &sx in &[12.32, 13.00, 13.68] {
        iron.push_box(
            Vec3::new(sx - 0.04, 0.16, 6.12),
            Vec3::new(sx + 0.04, 0.95, 6.92),
            white,
        );
    }

    // Poço: cilindro de pedra de 12 lados (raio 0,52 -> 0,48), dois esteios, sarilho de ferro,
    // balde (cilindro de 8 lados) e um telhadinho de 3 fiadas.
    stone.push_tapered_cylinder(
        Vec3::new(15.5, 0.0, 6.5),
        0.82,
        0.52,
        0.48,
        12,
        srgb_lin(0.55, 0.56, 0.58),
        srgb_lin(0.78, 0.77, 0.74),
    );
    walnut.push_box(
        Vec3::new(15.04, 0.78, 6.44),
        Vec3::new(15.14, 1.92, 6.56),
        white,
    );
    walnut.push_box(
        Vec3::new(15.86, 0.78, 6.44),
        Vec3::new(15.96, 1.92, 6.56),
        white,
    );
    iron.push_beam(
        Vec3::new(15.04, 1.48, 6.50),
        Vec3::new(16.06, 1.48, 6.50),
        0.05,
        white,
    );
    oak.push_tapered_cylinder(
        Vec3::new(15.50, 1.05, 6.50),
        0.24,
        0.11,
        0.13,
        8,
        srgb_lin(0.52, 0.34, 0.18),
        srgb_lin(0.68, 0.46, 0.26),
    );
    roof.push_shingled_gable_roof(14.86, 16.14, 5.95, 7.05, 1.82, 2.38, 3, white);
}

/// Seção 4 de `build`: o celeiro vermelho, o galinheiro e os cochos.
///
/// Corpo movido sem alteração de `build` (o teste dourado `farm_scene_output_is_unchanged`
/// prova que nenhum vértice mudou).
fn build_barn_and_coop(m: &mut FarmMeshes, game: &Game) {
    let FarmMeshes {
        plaster,
        walnut,
        oak,
        roof,
        barn_red,
        coop_sage,
        stone,
        iron,
        win_glow,
        lantern_glass,
        farm_kit,
        ..
    } = m;
    let white = WHITE;

    // =========================================================================
    // 4. CELEIRO VERMELHO (x 27..33, z 2..6; porta em 30,5; 6,0) E GALINHEIRO (x 34..39, z 2..6)
    // =========================================================================
    stone.push_box(
        Vec3::new(26.95, 0.0, 1.95),
        Vec3::new(33.05, 0.34, 5.96),
        white,
    );
    barn_red.push_box(
        Vec3::new(27.04, 0.34, 2.04),
        Vec3::new(32.96, 2.75, 5.92),
        white,
    );
    barn_red.push_gable_wall_triangle(27.04, 2.04, 5.92, 2.75, 4.65, false, white);
    barn_red.push_gable_wall_triangle(32.96, 2.04, 5.92, 2.75, 4.65, true, white);
    roof.push_shingled_gable_roof(
        26.72,
        33.28,
        1.78,
        6.20,
        2.65,
        4.72,
        6,
        srgb_lin(0.58, 0.30, 0.24),
    );
    // Porta dupla do celeiro com moldura branca (x 29,55..31,45) e um X de travessas em cada
    // folha: 4 vigas diagonais.
    plaster.push_box(
        Vec3::new(29.55, 0.34, 5.88),
        Vec3::new(31.45, 2.24, 5.97),
        white,
    );
    oak.push_box(
        Vec3::new(29.66, 0.36, 5.92),
        Vec3::new(31.34, 2.14, 6.00),
        white,
    );
    plaster.push_beam(
        Vec3::new(29.68, 0.40, 6.02),
        Vec3::new(30.46, 2.10, 6.02),
        0.07,
        white,
    );
    plaster.push_beam(
        Vec3::new(30.46, 0.40, 6.02),
        Vec3::new(29.68, 2.10, 6.02),
        0.07,
        white,
    );
    plaster.push_beam(
        Vec3::new(30.54, 0.40, 6.02),
        Vec3::new(31.32, 2.10, 6.02),
        0.07,
        white,
    );
    plaster.push_beam(
        Vec3::new(31.32, 0.40, 6.02),
        Vec3::new(30.54, 2.10, 6.02),
        0.07,
        white,
    );
    // Janela do palheiro, acima da porta.
    win_glow.push_quad(
        Vec3::new(30.10, 2.42, 5.98),
        Vec3::new(30.90, 2.42, 5.98),
        Vec3::new(30.90, 3.05, 5.98),
        Vec3::new(30.10, 3.05, 5.98),
        white,
    );

    // Acabamento do celeiro: frisos verticais entre as tábuas, cantoneiras e beiral brancos,
    // duas janelas laterais com X, um lampião de parede junto à porta e um cata-vento de galo
    // na cumeeira.
    {
        let seam = [0.62, 0.62, 0.66, 1.0];
        let mut x = 27.24;
        while x < 32.9 {
            if !(29.45..=31.55).contains(&x) {
                barn_red.push_box(
                    Vec3::new(x - 0.018, 0.36, 5.92),
                    Vec3::new(x + 0.018, 2.72, 5.945),
                    seam,
                );
            }
            x += 0.34;
        }
        let mut z = 2.3;
        while z < 5.8 {
            barn_red.push_box(
                Vec3::new(32.96, 0.36, z - 0.018),
                Vec3::new(32.985, 2.72, z + 0.018),
                seam,
            );
            z += 0.34;
        }
        for &cx in &[27.04f32, 32.96] {
            plaster.push_box(
                Vec3::new(cx - 0.08, 0.34, 5.84),
                Vec3::new(cx + 0.08, 2.78, 6.0),
                white,
            );
        }
        plaster.push_box(
            Vec3::new(26.98, 2.66, 5.9),
            Vec3::new(33.02, 2.78, 6.0),
            white,
        );
        plaster.push_box(
            Vec3::new(26.98, 0.34, 5.9),
            Vec3::new(33.02, 0.44, 5.99),
            white,
        );
        for &(x0, x1) in &[(27.85f32, 28.85f32), (31.95, 32.75)] {
            win_glow.push_quad(
                Vec3::new(x0, 1.25, 5.95),
                Vec3::new(x1, 1.25, 5.95),
                Vec3::new(x1, 1.95, 5.95),
                Vec3::new(x0, 1.95, 5.95),
                white,
            );
            plaster.push_box(
                Vec3::new(x0 - 0.07, 1.18, 5.92),
                Vec3::new(x1 + 0.07, 1.25, 6.03),
                white,
            );
            plaster.push_box(
                Vec3::new(x0 - 0.07, 1.95, 5.92),
                Vec3::new(x1 + 0.07, 2.02, 6.03),
                white,
            );
            plaster.push_box(
                Vec3::new(x0 - 0.07, 1.25, 5.92),
                Vec3::new(x0, 1.95, 6.03),
                white,
            );
            plaster.push_box(
                Vec3::new(x1, 1.25, 5.92),
                Vec3::new(x1 + 0.07, 1.95, 6.03),
                white,
            );
            plaster.push_beam(
                Vec3::new(x0, 1.27, 6.0),
                Vec3::new(x1, 1.93, 6.0),
                0.045,
                white,
            );
            plaster.push_beam(
                Vec3::new(x1, 1.27, 6.0),
                Vec3::new(x0, 1.93, 6.0),
                0.045,
                white,
            );
            // Jardineira de carvalho sob o peitoril.
            oak.push_box(
                Vec3::new(x0 - 0.05, 1.06, 5.95),
                Vec3::new(x1 + 0.05, 1.18, 6.16),
                white,
            );
        }
        // Lampião num suporte de ferro, à direita da porta (sem luz pontual própria; o vidro
        // usa `lantern_glow`, que brilha sozinho).
        iron.push_beam(
            Vec3::new(31.62, 2.18, 5.95),
            Vec3::new(31.62, 2.18, 6.16),
            0.04,
            white,
        );
        iron.push_box(
            Vec3::new(31.55, 2.18, 6.10),
            Vec3::new(31.69, 2.24, 6.24),
            white,
        );
        lantern_glass.push_box(
            Vec3::new(31.57, 1.98, 6.12),
            Vec3::new(31.67, 2.17, 6.22),
            white,
        );
        iron.push_box(
            Vec3::new(31.55, 1.94, 6.10),
            Vec3::new(31.69, 1.98, 6.24),
            white,
        );
        // Cata-vento: haste de 0,78, cruz dos pontos cardeais a 0,48 de altura e o galo feito de
        // 3 caixas (corpo, cabeça, rabo).
        let ridge = Vec3::new(31.8, 4.72, 3.99);
        iron.push_beam(ridge, ridge + Vec3::Y * 0.78, 0.045, white);
        iron.push_beam(
            ridge + Vec3::new(-0.28, 0.48, 0.0),
            ridge + Vec3::new(0.28, 0.48, 0.0),
            0.03,
            white,
        );
        iron.push_beam(
            ridge + Vec3::new(0.0, 0.48, -0.22),
            ridge + Vec3::new(0.0, 0.48, 0.22),
            0.03,
            white,
        );
        iron.push_box(
            ridge + Vec3::new(-0.14, 0.64, -0.025),
            ridge + Vec3::new(0.16, 0.80, 0.025),
            white,
        );
        iron.push_box(
            ridge + Vec3::new(0.08, 0.78, -0.025),
            ridge + Vec3::new(0.18, 0.9, 0.025),
            white,
        );
        iron.push_box(
            ridge + Vec3::new(-0.22, 0.70, -0.02),
            ridge + Vec3::new(-0.12, 0.86, 0.02),
            white,
        );
    }

    // Galinheiro verde-sálvia e creme (x 34..39, z 2..6; porta em 36,5; 6,0): embasamento,
    // paredes, oitões, telhado de 5 fiadas e a portinha.
    stone.push_box(
        Vec3::new(33.96, 0.0, 2.15),
        Vec3::new(39.04, 0.30, 5.92),
        white,
    );
    coop_sage.push_box(
        Vec3::new(34.04, 0.30, 2.22),
        Vec3::new(38.96, 2.15, 5.88),
        white,
    );
    coop_sage.push_gable_wall_triangle(34.04, 2.22, 5.88, 2.15, 3.45, false, white);
    coop_sage.push_gable_wall_triangle(38.96, 2.22, 5.88, 2.15, 3.45, true, white);
    roof.push_shingled_gable_roof(33.80, 39.20, 2.00, 6.12, 2.06, 3.52, 5, white);
    oak.push_box(
        Vec3::new(36.12, 0.30, 5.86),
        Vec3::new(36.88, 1.58, 5.96),
        white,
    );
    // Rampa das galinhas (quad inclinado de z 6,38 no chão até z 5,90 na soleira) e as duas
    // janelas acesas.
    oak.push_quad(
        Vec3::new(36.22, 0.02, 6.38),
        Vec3::new(36.78, 0.02, 6.38),
        Vec3::new(36.78, 0.32, 5.90),
        Vec3::new(36.22, 0.32, 5.90),
        white,
    );
    win_glow.push_quad(
        Vec3::new(34.72, 1.05, 5.92),
        Vec3::new(35.48, 1.05, 5.92),
        Vec3::new(35.48, 1.68, 5.92),
        Vec3::new(34.72, 1.68, 5.92),
        white,
    );
    win_glow.push_quad(
        Vec3::new(37.52, 1.05, 5.92),
        Vec3::new(38.28, 1.05, 5.92),
        Vec3::new(38.28, 1.68, 5.92),
        Vec3::new(37.52, 1.68, 5.92),
        white,
    );

    // Acabamento do galinheiro: frisos horizontais do tabuado, molduras creme na porta e nas
    // janelas, caixa de ninhos saliente na parede leste, ripas na rampa e uma plaquinha com um
    // ovo acima da porta.
    {
        let seam = [0.70, 0.74, 0.70, 1.0];
        let mut y = 0.62;
        while y < 2.1 {
            coop_sage.push_box(
                Vec3::new(34.04, y - 0.016, 5.88),
                Vec3::new(38.96, y + 0.016, 5.905),
                seam,
            );
            y += 0.28;
        }
        for &cx in &[34.04f32, 38.96] {
            plaster.push_box(
                Vec3::new(cx - 0.07, 0.30, 5.82),
                Vec3::new(cx + 0.07, 2.18, 5.96),
                white,
            );
        }
        plaster.push_box(
            Vec3::new(36.04, 0.30, 5.86),
            Vec3::new(36.12, 1.66, 5.99),
            white,
        );
        plaster.push_box(
            Vec3::new(36.88, 0.30, 5.86),
            Vec3::new(36.96, 1.66, 5.99),
            white,
        );
        plaster.push_box(
            Vec3::new(36.04, 1.58, 5.86),
            Vec3::new(36.96, 1.66, 5.99),
            white,
        );
        for &(x0, x1) in &[(34.72f32, 35.48f32), (37.52, 38.28)] {
            plaster.push_box(
                Vec3::new(x0 - 0.06, 0.98, 5.86),
                Vec3::new(x1 + 0.06, 1.05, 6.0),
                white,
            );
            plaster.push_box(
                Vec3::new(x0 - 0.06, 1.68, 5.86),
                Vec3::new(x1 + 0.06, 1.75, 6.0),
                white,
            );
            plaster.push_box(
                Vec3::new(x0 - 0.06, 1.05, 5.86),
                Vec3::new(x0, 1.68, 6.0),
                white,
            );
            plaster.push_box(
                Vec3::new(x1, 1.05, 5.86),
                Vec3::new(x1 + 0.06, 1.68, 6.0),
                white,
            );
            plaster.push_box(
                Vec3::new((x0 + x1) * 0.5 - 0.025, 1.05, 5.9),
                Vec3::new((x0 + x1) * 0.5 + 0.025, 1.68, 5.97),
                white,
            );
        }
        push_window_box(farm_kit, 35.1, 5.9, 0.98, 0.9, game.season);
        push_window_box(farm_kit, 37.9, 5.9, 0.98, 0.9, game.season);
        // Caixa de ninhos com tampa inclinada para +X, na parede leste.
        coop_sage.push_box(
            Vec3::new(38.96, 0.62, 3.2),
            Vec3::new(39.32, 1.22, 4.9),
            white,
        );
        roof.push_quad(
            Vec3::new(38.96, 1.40, 3.12),
            Vec3::new(38.96, 1.40, 4.98),
            Vec3::new(39.42, 1.18, 4.98),
            Vec3::new(39.42, 1.18, 3.12),
            white,
        );
        // 4 ripas na rampa: `t` = (k + 0,5) / 4 é a fração do comprimento, e o ponto anda
        // (0; 0,30; -0,48) vezes `t` a partir do pé da rampa (mesma inclinação do quad), 0,02
        // acima dela.
        for k in 0..4 {
            let t = (k as f32 + 0.5) / 4.0;
            let p = Vec3::new(36.22, 0.02 + 0.30 * t, 6.38 - 0.48 * t) + Vec3::Y * 0.02;
            walnut.push_box(
                p + Vec3::new(0.0, 0.0, -0.025),
                p + Vec3::new(0.56, 0.035, 0.025),
                white,
            );
        }
        // Placa com um ovo: um lobo de folhagem achatado em Z (raios 0,07 x 0,09 x 0,02) em tons
        // creme, reaproveitado como forma oval.
        oak.push_box(
            Vec3::new(36.08, 1.74, 5.9),
            Vec3::new(36.92, 2.02, 5.98),
            white,
        );
        farm_kit.solid.push_foliage_lobe(
            Vec3::new(36.5, 1.88, 5.99),
            Vec3::new(0.07, 0.09, 0.02),
            3,
            8,
            c(0.86, 0.80, 0.68),
            c(0.98, 0.95, 0.86),
            c(1.0, 1.0, 0.96),
            1.0,
        );
    }

    // Cochos dentro do pasto nordeste (tiles `tiles::TROUGH` em (28,6), (32,6), (38,6); posições
    // fixas aqui, iguais às que o núcleo grava).
    for &tx in &[28.0f32, 32.0, 38.0] {
        oak.push_box(
            Vec3::new(tx + 0.10, 0.0, 6.22),
            Vec3::new(tx + 0.90, 0.44, 6.78),
            white,
        );
        // Feno dourado (cor do vértice tinge o carvalho).
        oak.push_box(
            Vec3::new(tx + 0.16, 0.36, 6.22 + 0.06),
            Vec3::new(tx + 0.84, 0.49, 6.72),
            srgb_lin(1.0, 0.86, 0.38),
        );
    }
}

/// Seção 5 de `build`: varredura dos tiles (cercas ligadas, postes com luz, marcos) e o
/// trapiche da lagoa com as vitórias-régias.
///
/// Corpo movido sem alteração de `build` (o teste dourado `farm_scene_output_is_unchanged`
/// prova que nenhum vértice mudou).
fn build_fences_lamps_and_pond(
    m: &mut FarmMeshes,
    out: &mut SceneBuild,
    b: &mut Batches,
    shared: &SharedMaterials,
    game: &Game,
) {
    let FarmMeshes {
        walnut,
        oak,
        stone,
        iron,
        lantern_glass,
        farm_kit,
        meadow_foliage,
        ..
    } = m;
    let white = WHITE;

    // =========================================================================
    // 5. CERCAS LIGADAS, POSTES DE LUZ, MARCOS, TRAPICHE DA LAGOA
    // Varredura de todos os tiles: O(44 x 32). `(cx, cz)` é o centro do tile em unidades de mundo.
    // =========================================================================
    for ty in 0..FARM_H as i32 {
        for tx in 0..FARM_W as i32 {
            let t = game.get_tile(MapId::Farm, tx, ty);
            let cx = tx as f32 + 0.5;
            let cz = ty as f32 + 0.5;

            if t == tiles::FENCE {
                // Mourão de carvalho (0,18 x 0,88) com chapéu de nogueira.
                oak.push_box(
                    Vec3::new(cx - 0.09, 0.0, cz - 0.09),
                    Vec3::new(cx + 0.09, 0.88, cz + 0.09),
                    white,
                );
                walnut.push_box(
                    Vec3::new(cx - 0.11, 0.86, cz - 0.11),
                    Vec3::new(cx + 0.11, 0.93, cz + 0.11),
                    white,
                );
                // Duas travessas (y 0,32 e 0,66) até o vizinho a leste (+X) e ao sul (+Z), se
                // ele for cerca ou parede. Olhar só dois lados faz cada ligação ser desenhada
                // uma vez (pelo tile a oeste ou ao norte); `tiles::WALL` conta para a cerca
                // encostar nos prédios.
                let east = game.get_tile(MapId::Farm, tx + 1, ty);
                if east == tiles::FENCE || east == tiles::WALL {
                    for &ry in &[0.32f32, 0.66f32] {
                        oak.push_box(
                            Vec3::new(cx, ry - 0.045, cz - 0.035),
                            Vec3::new(cx + 1.0, ry + 0.045, cz + 0.035),
                            srgb_lin(0.95, 0.92, 0.88),
                        );
                    }
                }
                let south = game.get_tile(MapId::Farm, tx, ty + 1);
                if south == tiles::FENCE || south == tiles::WALL {
                    for &ry in &[0.32f32, 0.66f32] {
                        oak.push_box(
                            Vec3::new(cx - 0.035, ry - 0.045, cz),
                            Vec3::new(cx + 0.035, ry + 0.045, cz + 1.0),
                            srgb_lin(0.95, 0.92, 0.88),
                        );
                    }
                }
            } else if t == tiles::STREETLAMP {
                // Poste de luz (tiles (10,14) e (41,14)): base de pedra, haste de ferro de 1,85,
                // braço em direção a +Z, caixa de vidro do lampião e chapéu cônico. Mesmas
                // medidas de `kit::push_streetlamp`, mas em construtores da fazenda. Cada poste
                // ganha uma luz pontual de 18.500 lm, alcance 8,5, só à noite.
                stone.push_tapered_cylinder(
                    Vec3::new(cx, 0.0, cz),
                    0.32,
                    0.18,
                    0.13,
                    8,
                    srgb_lin(0.55, 0.55, 0.58),
                    srgb_lin(0.72, 0.72, 0.74),
                );
                iron.push_tapered_cylinder(
                    Vec3::new(cx, 0.30, cz),
                    1.85,
                    0.06,
                    0.045,
                    8,
                    white,
                    white,
                );
                iron.push_beam(
                    Vec3::new(cx, 2.08, cz),
                    Vec3::new(cx, 2.08, cz + 0.34),
                    0.05,
                    white,
                );
                lantern_glass.push_box(
                    Vec3::new(cx - 0.11, 1.76, cz + 0.23),
                    Vec3::new(cx + 0.11, 2.02, cz + 0.45),
                    white,
                );
                iron.push_tapered_cylinder(
                    Vec3::new(cx, 2.02, cz + 0.34),
                    0.14,
                    0.16,
                    0.02,
                    6,
                    white,
                    white,
                );
                out.light(
                    Vec3::new(cx, 1.85, cz + 0.35),
                    Color::srgb(1.0, 0.80, 0.46),
                    18_500.0,
                    8.5,
                    true,
                );
            } else if t == tiles::BENCH {
                // `tiles::BENCH` (o único do mapa fica em (13,7)) é desenhado aqui como uma
                // placa de madeira num poste, não como banco.
                walnut.push_box(
                    Vec3::new(cx - 0.06, 0.0, cz - 0.06),
                    Vec3::new(cx + 0.06, 1.25, cz + 0.06),
                    white,
                );
                oak.push_box(
                    Vec3::new(cx - 0.36, 0.82, cz - 0.09),
                    Vec3::new(cx + 0.42, 1.14, cz + 0.09),
                    white,
                );
            } else if t == tiles::HAY_BALE {
                // `tiles::HAY_BALE` ((27,7) e (37,8)): fardo redondo em pé, um cilindro de 10
                // lados com gradiente dourado.
                oak.push_tapered_cylinder(
                    Vec3::new(cx, 0.0, cz),
                    0.68,
                    0.32,
                    0.30,
                    10,
                    srgb_lin(0.76, 0.56, 0.28),
                    srgb_lin(0.95, 0.78, 0.36),
                );
            } else if t == tiles::BERRY_BUSH {
                // Um `Kit` temporário por arbusto; `flush` com o mesmo nome acrescenta aos
                // mesmos lotes `FarmBushes_*`, então o número de malhas não cresce com os
                // arbustos.
                let mut bush = Kit::default();
                push_bush(&mut bush, cx, cz, game.season);
                bush.flush("FarmBushes", b, shared, None);
            } else if t == tiles::LOG_PILE {
                // `tiles::LOG_PILE` é desenhado como pedregulho com musgo, não como lenha.
                push_boulder(farm_kit, cx, cz, 1.0, game.season);
            }
        }
    }

    // Trapiche de madeira na borda leste da lagoa (a lagoa ocupa x 4..=9, z 23..=27): deck a
    // y 0,02..0,14 e 4 estacas que descem a -0,45, abaixo do plano da água (y = -0,13).
    oak.push_box(
        Vec3::new(9.65, 0.02, 24.95),
        Vec3::new(10.85, 0.14, 26.05),
        white,
    );
    for &(px, pz) in &[(9.75, 25.05), (9.75, 25.95), (10.72, 25.05), (10.72, 25.95)] {
        walnut.push_box(
            Vec3::new(px - 0.06, -0.45, pz - 0.06),
            Vec3::new(px + 0.06, 0.38, pz + 0.06),
            white,
        );
    }
    // 5 vitórias-régias (discos de 8 lados com 0,02 de altura, apoiados em y -0,11, logo acima
    // da água); 2 delas têm uma flor de lótus.
    for &(lx, lz, has_flower) in &[
        (5.4f32, 24.4f32, true),
        (5.9, 24.8, false),
        (8.3, 26.6, true),
        (7.7, 26.9, false),
        (6.2, 26.5, false),
    ] {
        meadow_foliage.push_tapered_cylinder(
            Vec3::new(lx, -0.11, lz),
            0.02,
            0.24,
            0.22,
            8,
            srgb_lin(0.14, 0.48, 0.20),
            srgb_lin(0.24, 0.62, 0.26),
        );
        if has_flower {
            meadow_foliage.push_foliage_lobe(
                Vec3::new(lx, -0.04, lz),
                Vec3::new(0.10, 0.09, 0.10),
                4,
                6,
                srgb_lin(0.92, 0.46, 0.64),
                srgb_lin(0.98, 0.72, 0.84),
                srgb_lin(1.0, 0.94, 0.76),
                lx * 5.0,
            );
        }
    }
}

/// Seção 6 de `build`: árvores da borda (raleadas), marcos internos e morros de fundo.
///
/// Corpo movido sem alteração de `build` (o teste dourado `farm_scene_output_is_unchanged`
/// prova que nenhum vértice mudou).
fn build_trees(m: &mut FarmMeshes, game: &Game, field: &HeightField) {
    let FarmMeshes {
        tree_trunks,
        tree_canopies,
        farm_kit,
        ..
    } = m;

    // =========================================================================
    // 6. ÁRVORES (borda do mapa, marcos internos e morros de fundo)
    // =========================================================================
    // (x, z, florida, pinheiro), em unidades de mundo. Cerca de uma em cada três árvores da
    // borda vira pinheiro perene, para a mata em volta da fazenda manter algum verde sob a neve
    // do inverno enquanto as folhosas ficam peladas.
    let mut tree_coords: Vec<(f32, f32, bool, bool)> = Vec::new();
    for ty in 0..FARM_H as i32 {
        for tx in 0..FARM_W as i32 {
            if game.get_tile(MapId::Farm, tx, ty) == tiles::TREE {
                // Raleia a borda: pula o tile quando `(tx + 3·ty)` é ímpar. Na linha de cima
                // (ty = 0) isso mantém os `tx` pares; na coluna da esquerda (tx = 0), os `ty`
                // pares: uma árvore sim, outra não. As árvores internas ficam todas. As regras
                // usam só aritmética sobre (tx, ty), sem RNG, então a mata sai igual em toda
                // reconstrução.
                let is_border =
                    tx == 0 || ty == 0 || tx == FARM_W as i32 - 1 || ty == FARM_H as i32 - 1;
                if is_border && ((tx + ty * 3) % 2 != 0) {
                    continue;
                }
                // Pinheiro: só na borda, quando `5·tx + 7·ty` é múltiplo de 3 (cerca de 1 em 3).
                let is_pine = is_border && (tx * 5 + ty * 7) % 3 == 0;
                // Florida (rosa na primavera): folhosas com `7·tx + 13·ty` múltiplo de 9
                // (cerca de 1 em 9).
                let is_blossom = !is_pine && (tx * 7 + ty * 13) % 9 == 0;
                tree_coords.push((tx as f32 + 0.5, ty as f32 + 0.5, is_blossom, is_pine));
            }
        }
    }
    // 12 árvores de fundo, fora do mapa, nos morros ao norte (z < 0), a oeste (x < 0) e a
    // leste (x > 44).
    for &(hx, hz, blossom) in &[
        (-3.5, 2.0, false),
        (-6.0, 8.5, false),
        (-4.2, 16.0, true),
        (-5.5, 24.0, false),
        (3.5, -3.5, true),
        (10.0, -4.5, false),
        (17.5, -3.2, false),
        (25.0, -4.8, true),
        (33.5, -3.6, false),
        (41.0, -4.0, false),
        (47.0, 6.0, false),
        (47.5, 22.0, true),
    ] {
        tree_coords.push((hx, hz, blossom, false));
    }

    // Dentro do mapa `field.height` é 0; fora, assenta a árvore no morro. A semente
    // `tx·3,7 + tz·1,9` (posição em unidades de mundo) varia escala, copa e frutos de forma
    // determinística. Troncos e copas vão para os construtores próprios da fazenda; frutos,
    // para `farm_kit.gloss`.
    for (tx, tz, is_blossom, is_pine) in tree_coords {
        let base_y = field.height(tx, tz);
        if is_pine {
            grow_pine(tree_trunks, tree_canopies, tx, tz, base_y, game.season);
            continue;
        }
        grow_tree(
            tree_trunks,
            tree_canopies,
            &mut farm_kit.gloss,
            tx,
            tz,
            base_y,
            game.season,
            tx * 3.7 + tz * 1.9,
            is_blossom,
        );
    }
    // Juncos, taboas e seixos em volta da lagoa (e de qualquer outra água do mapa).
    push_shore(farm_kit, field, game, MapId::Farm, game.season);
}

/// Acrescenta as reformas da casa conforme o nível `level` (`game.house_level`, 0 a 2).
///
/// Os níveis se acumulam (o nível 2 inclui o 1):
///
/// * **nível 1**: dois lampiões nos pilares da varanda, cada um com uma luz pontual de 6.500 lm,
///   alcance 5, só à noite; duas cestas suspensas sob o beiral; dois vasos de terracota com
///   flores nos cantos da frente;
/// * **nível 2**: duas mansardas laterais acesas com friso dourado, um cata-vento na cumeeira e
///   uma soleira de 3 lajes de pedra diante da porta (rente ao chão, y -0,02..0,03).
///
/// No nível 0 não faz nada. Escreve em `kit` (geometria) e em `out` (só as luzes). Flores e
/// floreiras seguem `season` (neve no inverno, via `push_window_box`). O telhadinho das
/// mansardas usa o material fosco do kit com um tom dourado, não o material do telhado
/// principal, então não muda com `house_style`. Chamada uma vez por `build`.
fn push_house_upgrades(kit: &mut Kit, out: &mut SceneBuild, level: u8, season: Season) {
    if level >= 1 {
        // Lampiões pendurados nos pilares da varanda (x 7,36 e 9,64), por um braço de ferro.
        for px in [7.36f32, 9.64] {
            let p = Vec3::new(px, 1.72, 7.74);
            kit.gloss.push_beam(
                Vec3::new(px, 1.98, 7.6),
                Vec3::new(px, 1.98, 7.76),
                0.03,
                c(0.18, 0.18, 0.2),
            );
            kit.lantern.push_box(
                p - Vec3::new(0.09, 0.13, 0.09),
                p + Vec3::new(0.09, 0.13, 0.09),
                WHITE,
            );
            kit.gloss.push_box(
                p + Vec3::new(-0.11, 0.13, -0.11),
                p + Vec3::new(0.11, 0.17, 0.11),
                c(0.18, 0.18, 0.2),
            );
            out.light(
                p + Vec3::Z * 0.25,
                Color::srgb(1.0, 0.80, 0.46),
                6_500.0,
                5.0,
                true,
            );
        }
        for px in [6.1f32, 10.9] {
            // Cesta suspensa sob o beiral: uma corrente fina de 0,4 e uma floreira estreita.
            let p = Vec3::new(px, 2.05, 7.45);
            kit.gloss
                .push_beam(p + Vec3::Y * 0.4, p, 0.012, c(0.3, 0.3, 0.3));
            push_window_box(kit, px, 7.32, 2.02, 0.34, season);
        }
        for px in [5.55f32, 11.45] {
            // Vasos de terracota nos cantos da frente: tronco de cone de 10 lados que abre para
            // cima (raio 0,22 -> 0,28), com flores no topo.
            kit.solid.push_tapered_cylinder(
                Vec3::new(px, 0.0, 7.35),
                0.42,
                0.22,
                0.28,
                10,
                c(0.70, 0.36, 0.22),
                c(0.82, 0.48, 0.30),
            );
            push_window_box(kit, px, 7.24, 0.5, 0.42, season);
        }
    }
    if level >= 2 {
        // Duas mansardas, uma de cada lado da mansarda central (x 5,55..6,85 e 9,55..10,85):
        // caixa creme, telhadinho de 3 fiadas, caixilho, vidraça acesa voltada para +Z, pinázio
        // central e friso dourado (`gloss`) na base do telhadinho.
        for (x0, x1) in [(5.55f32, 6.85f32), (9.55, 10.85)] {
            // Centro da mansarda em X, onde fica o pinázio.
            let xm = (x0 + x1) * 0.5;
            kit.solid.push_box(
                Vec3::new(x0, 2.9, 5.6),
                Vec3::new(x1, 3.86, 6.66),
                c(0.98, 0.94, 0.86),
            );
            kit.solid.push_shingled_gable_roof(
                x0 - 0.12,
                x1 + 0.12,
                5.5,
                6.82,
                3.78,
                4.32,
                3,
                c(0.82, 0.70, 0.40),
            );
            kit.solid.push_box(
                Vec3::new(x0 + 0.12, 3.06, 6.64),
                Vec3::new(x1 - 0.12, 3.7, 6.7),
                c(0.40, 0.26, 0.16),
            );
            kit.window.push_quad(
                Vec3::new(x0 + 0.2, 3.12, 6.71),
                Vec3::new(x1 - 0.2, 3.12, 6.71),
                Vec3::new(x1 - 0.2, 3.64, 6.71),
                Vec3::new(x0 + 0.2, 3.64, 6.71),
                WHITE,
            );
            kit.solid.push_box(
                Vec3::new(xm - 0.02, 3.12, 6.7),
                Vec3::new(xm + 0.02, 3.64, 6.73),
                c(0.40, 0.26, 0.16),
            );
            kit.gloss.push_box(
                Vec3::new(x0 - 0.06, 3.82, 6.62),
                Vec3::new(x1 + 0.06, 3.9, 6.86),
                c(0.94, 0.78, 0.36),
            );
        }
        // Cata-vento na cumeeira (x = 10,4): haste de y 4,66 a 5,5, seta e aleta douradas.
        kit.gloss.push_beam(
            Vec3::new(10.4, 4.66, 5.0),
            Vec3::new(10.4, 5.5, 5.0),
            0.03,
            c(0.2, 0.2, 0.22),
        );
        kit.gloss.push_box(
            Vec3::new(10.1, 5.36, 4.97),
            Vec3::new(10.7, 5.44, 5.03),
            c(0.94, 0.78, 0.36),
        );
        kit.gloss.push_box(
            Vec3::new(10.55, 5.3, 4.95),
            Vec3::new(10.75, 5.5, 5.05),
            c(0.94, 0.78, 0.36),
        );
        // Soleira larga de lajes (rente ao caminho): 3 lajes de 0,56 com junta de 0,04, em
        // z 7,94..8,5, cada uma num tom de `shade3`.
        for (i, x) in [7.6f32, 8.2, 8.8].into_iter().enumerate() {
            kit.solid.push_box(
                Vec3::new(x, -0.02, 7.94),
                Vec3::new(x + 0.56, 0.03, 8.5),
                shade3(i),
            );
        }
    }
}

/// Um de 3 tons de pedra (cor de vértice linear), escolhido por `i % 3`.
///
/// Usado para alternar o tom das lajes da soleira, para não parecerem uma peça só.
fn shade3(i: usize) -> [f32; 4] {
    [
        c(0.80, 0.76, 0.70),
        c(0.74, 0.71, 0.66),
        c(0.84, 0.80, 0.74),
    ][i % 3]
}

//! Relevo do terreno e superfícies de água derivados do grid de tiles da simulação.
//!
//! # A invariante: tudo o que é andável fica em `Y = 0`
//!
//! O clique do mouse vira tile intersectando o raio da câmera com o plano `Y = 0`
//! (`sim::update_hover`; ver `docs/adr/0005-picking-raio-plano-y0.md`), os sprites são apoiados
//! em `Y = 0` e a colisão do núcleo é 2D. Para os três concordarem, o relevo só existe:
//!
//! * sob a água (e numa faixa de 0,35 tile da margem, onde o barranco começa a descer);
//! * fora do retângulo jogável (os morros em volta do mapa), exceto nas saídas de estrada.
//!
//! O teste `walkable_tiles_stay_flat_on_every_outdoor_map` fixa essa regra.
//!
//! # Fluxo
//!
//! ```text
//! Game (tiles) --HeightField::new--> máscara de água (1 bool por tile)
//!      height(x, z)  = barranco (perto da água) | morro (fora do mapa) | 0
//!      build_terrain_mesh: grade regular de 0,5 tile, y = height, normais por diferenças
//!      build_water_mesh:   quadradinhos de 0,25 tile em Y = -0,13 sobre a água e a margem
//! ```
//!
//! Quem chama: os construtores externos (`farm.rs`, `town.rs`, `mountain.rs`); `kit.rs` e
//! `actors::sync_meadow` usam `HeightField::height` para apoiar árvores e grama no relevo.
//!
//! # Construção de malhas (resumo)
//!
//! Uma malha é uma lista de vértices (posição, normal, UV, cor) e uma lista de índices que
//! agrupa os vértices de três em três em triângulos (`PrimitiveTopology::TriangleList`).
//! A ordem dos três índices (*winding*) define a face da frente: o Bevy considera frente o
//! triângulo que aparece em sentido anti-horário para quem olha, e descarta o verso nos
//! materiais com `cull_mode` padrão. Aqui os triângulos são anti-horários vistos de cima, então
//! a face da frente aponta para `+Y`.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use fazendinha_wasm::tiles;
use fazendinha_wasm::{types::MapId, world::Game};

/// Diz se o tile `(tx, ty)` de `map` é desenhado como água.
///
/// Além de `tiles::WATER`, conta como água o assoalho da ponte da vila (`tiles::WOOD_FLOOR` nas
/// colunas 38..=42; o núcleo põe a ponte em 39..=41): o rio continua correndo por baixo do
/// tabuleiro, que `town::push_bridge` desenha rente a `Y = 0` (então o picking continua certo).
/// Para a simulação esses tiles são chão andável; só o relevo 3D os trata como rio.
fn is_water(game: &Game, map: MapId, tx: i32, ty: i32) -> bool {
    let t = game.get_tile(map, tx, ty);
    t == tiles::WATER || (map == MapId::Town && t == tiles::WOOD_FLOOR && (38..=42).contains(&tx))
}

/// Campo de alturas de um mapa externo: sabe onde há água e calcula a altura do chão em qualquer
/// ponto (inclusive fora do mapa, nos morros em volta).
///
/// Guarda só uma máscara de água (um `bool` por tile); as alturas são calculadas sob demanda por
/// `HeightField::height`, que é uma função contínua de `(x, z)` em unidades de mundo.
pub struct HeightField {
    /// O mapa ao qual o campo pertence (decide saídas e a inclinação dos morros).
    pub map: MapId,
    /// Largura do mapa, em tiles.
    pub w: i32,
    /// Altura (profundidade em Z) do mapa, em tiles.
    pub h: i32,
    /// Máscara de água, indexada por `ty * w + tx` (mesmo layout dos grids do núcleo).
    water: Vec<bool>,
}

impl HeightField {
    /// Lê o grid de tiles de `map` e monta a máscara de água. O(largura x altura).
    pub fn new(game: &Game, map: MapId) -> Self {
        let (w, h) = game.map_dims(map);
        let mut water = vec![false; w * h];
        for ty in 0..h as i32 {
            for tx in 0..w as i32 {
                water[(ty * w as i32 + tx) as usize] = is_water(game, map, tx, ty);
            }
        }
        Self {
            map,
            w: w as i32,
            h: h as i32,
            water,
        }
    }

    /// Diz se o tile `(tx, ty)` é água; aceita coordenadas fora do mapa.
    ///
    /// Fora dos limites só o rio da vila (colunas 39..=41) continua, para além das bordas norte
    /// e sul; todo o resto fora do mapa é terra (onde crescem os morros).
    pub fn water_at(&self, tx: i32, ty: i32) -> bool {
        if tx < 0 || ty < 0 || tx >= self.w || ty >= self.h {
            // O rio da vila continua correndo além das bordas norte e sul do mapa.
            return self.map == MapId::Town && (39..=41).contains(&tx);
        }
        self.water[(ty * self.w + tx) as usize]
    }

    /// Distância com sinal até a margem, em tiles: positiva dentro da água, negativa em terra,
    /// limitada a ±3.
    ///
    /// A "margem" é a borda entre um tile de água e um de terra (os tiles são quadrados de lado
    /// 1). Algoritmo:
    ///
    /// ```text
    /// dentro = water_at(tile do ponto)
    /// para cada tile (nx, nz) na janela 7x7 em volta:
    ///     se for do tipo oposto (terra quando dentro, água quando fora):
    ///         ponto mais próximo do quadrado [nx, nx+1] x [nz, nz+1] = clamp(x), clamp(z)
    ///         best = min(best, distância euclidiana até esse ponto)
    /// devolve +best se dentro, -best se fora           (best começa em 3)
    /// ```
    ///
    /// Custo: 49 consultas de `water_at` por chamada. É chamada várias vezes por vértice de
    /// terreno e de água, mas só na construção da cena.
    pub fn shore_distance(&self, x: f32, z: f32) -> f32 {
        let tx = x.floor() as i32;
        let tz = z.floor() as i32;
        let inside = self.water_at(tx, tz);
        let mut best = 3.0f32;
        for dz in -3..=3 {
            for dx in -3..=3 {
                let nx = tx + dx;
                let nz = tz + dz;
                if self.water_at(nx, nz) == inside {
                    continue;
                }
                // Distância de (x, z) ao quadrado do tile [nx, nx+1] x [nz, nz+1]: o clamp dá o
                // ponto do quadrado mais próximo (o próprio ponto, se estiver dentro).
                let cx = x.clamp(nx as f32, nx as f32 + 1.0);
                let cz = z.clamp(nz as f32, nz as f32 + 1.0);
                best = best.min(((x - cx).powi(2) + (z - cz).powi(2)).sqrt());
            }
        }
        if inside {
            best
        } else {
            -best
        }
    }

    /// Diz se o ponto `(x, z)` (unidades de mundo, fora do mapa) está numa saída que deve ficar
    /// plana, para a estrada deixar o mapa sem subir um morro.
    ///
    /// Saídas: a faixa de estrada `z` em 13..=18,5 a leste da fazenda, nos dois lados da vila e
    /// a oeste da montanha; e, na vila, o corredor do rio (`x` em 38,6..=42,4) ao norte e ao sul,
    /// onde o rio segue para fora do mapa.
    fn exit_open(&self, x: f32, z: f32) -> bool {
        let road = (13.0..=18.5).contains(&z);
        match self.map {
            MapId::Farm => x > self.w as f32 && road,
            MapId::Town => road && (x < 0.0 || x > self.w as f32) || ((38.6..=42.4).contains(&x)),
            MapId::Mountain => x < 0.0 && road,
            _ => false,
        }
    }

    /// Altura do chão no ponto `(x, z)`, em unidades de mundo (`Y`); vale dentro e fora do mapa.
    ///
    /// Três casos, nesta ordem de prioridade:
    ///
    /// ```text
    /// d = shore_distance(x, z)                       (+ na água, − em terra)
    /// 1. barranco/leito, se d > −0,35:
    ///        t = clamp((d + 0,35) / 1,5, 0, 1)
    ///        y = −0,55 · smoothstep(t),  smoothstep(t) = t²(3 − 2t)
    ///    começa 0,35 tile antes da margem, já está em ≈ −0,08 na margem e chega ao fundo
    ///    (−0,55) 1,15 tile dentro da água; o smoothstep tem derivada zero nas duas pontas,
    ///    então o barranco não tem "quina" nem no topo nem no fundo
    /// 2. morro, se a distância euclidiana ao retângulo [0, w] x [0, h] passa de 0,35 e o
    ///    ponto não está numa saída:
    ///        subida = min((dist − 0,35) · inclinação, teto)
    ///        ondulação = (sin(0,22x) · cos(0,19z) + 1) · 0,38        ∈ [0; 0,76]
    ///        y = subida · (0,72 + 0,45 · ondulação)                   ∈ subida · [0,72; 1,06]
    ///    inclinação/teto: 0,28/3,8 (fazenda e vila), 0,62/7,5 (montanha, mais íngreme)
    ///    períodos da ondulação: 2π/0,22 ≈ 29 tiles em X e 2π/0,19 ≈ 33 tiles em Z
    /// 3. senão, 0 (todo o interior jogável longe da água)
    /// ```
    ///
    /// A água tem prioridade sobre o morro: o rio da vila, fora do mapa, vira leito e não colina.
    /// Dentro do retângulo jogável a distância à borda é 0, então nenhum tile jogável sobe; os
    /// 0,35 de folga afastam o pé do morro da borda. Em `d = −0,35` o caso 1 vale 0, emendando
    /// sem degrau com o chão plano.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let d = self.shore_distance(x, z);
        if d > -0.35 {
            let t = ((d + 0.35) / 1.5).clamp(0.0, 1.0);
            return -0.55 * t * t * (3.0 - 2.0 * t);
        }
        // Quanto o ponto está além de cada borda (0 se está do lado de dentro dela).
        let out_w = (-x).max(0.0);
        let out_e = (x - self.w as f32).max(0.0);
        let out_n = (-z).max(0.0);
        let out_s = (z - self.h as f32).max(0.0);
        // Distância euclidiana ao retângulo jogável (nos cantos, à quina mais próxima).
        let border_d = (out_w * out_w + out_e * out_e + out_n * out_n + out_s * out_s).sqrt();
        if border_d > 0.35 && !self.exit_open(x, z) {
            let steep = if self.map == MapId::Mountain {
                0.62
            } else {
                0.28
            };
            let cap = if self.map == MapId::Mountain {
                7.5
            } else {
                3.8
            };
            let rise = ((border_d - 0.35) * steep).min(cap);
            let undulation = ((x * 0.22).sin() * (z * 0.19).cos() + 1.0) * 0.38;
            return rise * (0.72 + undulation * 0.45);
        }
        0.0
    }
}

/// Malha do chão cobrindo o mapa mais uma margem de cenário; `margin` em tiles.
///
/// É uma grade regular (*height field*) com espaçamento de 0,5 tile, de `-margin` a
/// `w + margin` em X e de `-margin` a `h + 0,85·margin` em Z (a margem sul é 85% das outras).
/// Por vértice:
///
/// * posição `(x, height(x, z), z)`;
/// * normal por diferenças centrais com passo e = 0,35:
///   `n = normalize(h(x−e) − h(x+e), 0,70, h(z−e) − h(z+e))`. A normal exata de `y = h(x, z)`
///   é `(−∂h/∂x, 1, −∂h/∂z)`; multiplicando por 2e = 0,70 e trocando as derivadas pelas
///   diferenças centrais, chega-se exatamente a essa fórmula;
/// * UV `(x / w, z / h)`: 0..1 cobre o retângulo jogável. O shader atual do terreno
///   (`assets/shaders/terrain.wesl`) não lê esse UV: ele calcula a coordenada do splat a partir
///   da posição no mundo (`wp / map_size`), que dá o mesmo valor;
/// * cor branca (o terreno pinta tudo no shader).
///
/// Índices: cada célula da grade vira dois triângulos.
///
/// ```text
///  i0 ------ i0+1        triângulos (i0, i2, i0+1) e (i0+1, i2, i2+1)
///   |      /   |         i2 = i0 + stride (próxima linha, +Z)
///   |    /     |         anti-horários vistos de cima: frente para +Y
///  i2 ------ i2+1
/// ```
///
/// Os vértices são compartilhados entre células vizinhas (por isso a superfície fica suave).
/// Tamanho: `(nx+1)·(nz+1)` vértices e `2·nx·nz` triângulos; na fazenda (44 x 32, margem 14)
/// são 145 x 117 = 16.965 vértices. Cada vértice chama `height` 5 vezes (posição + 4 para a
/// normal).
pub fn build_terrain_mesh(field: &HeightField, margin: f32) -> Mesh {
    let w = field.w as f32;
    let h = field.h as f32;
    let (min_x, max_x, min_z, max_z) = (-margin, w + margin, -margin, h + margin * 0.85);
    // Espaçamento da grade, em tiles: 2 x 2 células por tile.
    let step = 0.5f32;
    // Número de células em cada eixo (há uma coluna/linha de vértices a mais).
    let nx = ((max_x - min_x) / step).round() as usize;
    let nz = ((max_z - min_z) / step).round() as usize;
    // Vértices por linha: pular `stride` índices avança uma linha em +Z.
    let stride = nx + 1;
    let cap = (nx + 1) * (nz + 1);
    let mut positions = Vec::with_capacity(cap);
    let mut normals = Vec::with_capacity(cap);
    let mut uvs = Vec::with_capacity(cap);
    let mut colors = Vec::with_capacity(cap);
    for iz in 0..=nz {
        let z = min_z + iz as f32 * step;
        for ix in 0..=nx {
            let x = min_x + ix as f32 * step;
            let y = field.height(x, z);
            let n = Vec3::new(
                field.height(x - 0.35, z) - field.height(x + 0.35, z),
                0.70,
                field.height(x, z - 0.35) - field.height(x, z + 0.35),
            )
            .normalize_or_zero();
            positions.push([x, y, z]);
            normals.push(n.to_array());
            uvs.push([x / w, z / h]);
            colors.push([1.0, 1.0, 1.0, 1.0]);
        }
    }
    let mut indices = Vec::with_capacity(nx * nz * 6);
    for iz in 0..nz {
        for ix in 0..nx {
            let i0 = (iz * stride + ix) as u32;
            let i2 = i0 + stride as u32;
            indices.extend_from_slice(&[i0, i2, i0 + 1, i0 + 1, i2, i2 + 1]);
        }
    }
    // `TriangleList`: cada 3 índices formam um triângulo independente. `MAIN_WORLD |
    // RENDER_WORLD` mantém uma cópia dos dados na CPU além da enviada à GPU, o que permite ler
    // as posições de volta (os testes fazem isso).
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Superfície da água sobre todas as regiões de água do mapa; `None` se o mapa não tem água.
///
/// `extra_rows` (em tiles) estende a varredura além das bordas norte e sul, para o rio da vila
/// sair do mapa (`water_at` diz que ele continua lá fora).
///
/// Algoritmo:
///
/// ```text
/// para cada tile (tx, tz) da área varrida que tem água num vizinho 3x3:
///     divide o tile em 4 x 4 quadradinhos de 0,25
///     descarta o quadradinho cujo centro está a mais de 0,12 da margem, em terra
///     emite um quad plano em Y = −0,13 (4 vértices próprios, 2 triângulos)
/// ```
///
/// A borda serrilhada (degraus de 0,25) fica escondida: os quadradinhos que sobram em terra
/// estão abaixo do chão, porque o barranco de `HeightField::height` só cruza `Y = −0,13` cerca
/// de 0,1 tile dentro da água. Quem desenha a linha d'água visível é a interseção do chão com
/// esse plano, que não tem degraus.
///
/// Atributos para o shader da água (`assets/shaders/water.wesl`): `uv.x` = fator de
/// profundidade (`shore_distance / 1,6`, limitado a 0..1: 0 na margem, 1 no fundo), que mistura
/// a cor rasa com a funda; `uv.y = z / h` (o shader atual não o usa); normal fixa `+Y`.
pub fn build_water_mesh(field: &HeightField, extra_rows: i32) -> Option<Mesh> {
    // Lado do quadradinho de água, em tiles (4 por tile).
    let step = 0.25f32;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for tz in -extra_rows..field.h + extra_rows {
        for tx in -1..=field.w {
            // Só tiles com água num vizinho 3x3 precisam de superfície.
            let near = (-1..=1).any(|dz| (-1..=1).any(|dx| field.water_at(tx + dx, tz + dz)));
            if !near {
                continue;
            }
            for sz in 0..4 {
                for sx in 0..4 {
                    let x0 = tx as f32 + sx as f32 * step;
                    let z0 = tz as f32 + sz as f32 * step;
                    let cx = x0 + step * 0.5;
                    let cz = z0 + step * 0.5;
                    if field.shore_distance(cx, cz) < -0.12 {
                        continue;
                    }
                    // Índice do primeiro dos 4 vértices deste quad.
                    let base = positions.len() as u32;
                    for (x, z) in [
                        (x0, z0),
                        (x0 + step, z0),
                        (x0 + step, z0 + step),
                        (x0, z0 + step),
                    ] {
                        let depth = (field.shore_distance(x, z) / 1.6).clamp(0.0, 1.0);
                        positions.push([x, -0.13, z]);
                        normals.push([0.0, 1.0, 0.0]);
                        uvs.push([depth, z / field.h.max(1) as f32]);
                        colors.push([1.0, 1.0, 1.0, 1.0]);
                    }
                    // Cantos 0 = (x0, z0), 1 = (x0+s, z0), 2 = (x0+s, z0+s), 3 = (x0, z0+s):
                    // (0, 3, 1) e (1, 3, 2) são anti-horários vistos de cima (frente para +Y).
                    indices.extend_from_slice(&[
                        base,
                        base + 3,
                        base + 1,
                        base + 1,
                        base + 3,
                        base + 2,
                    ]);
                }
            }
        }
    }
    if indices.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    Some(mesh)
}

/// Testes da invariante de relevo e da presença de água.
#[cfg(test)]
mod tests {
    use super::*;

    /// Todo tile andável que não encosta na água tem o centro em `Y = 0` nos três mapas externos
    /// (a premissa do picking por raio contra o plano `Y = 0`, ADR 0005).
    #[test]
    fn walkable_tiles_stay_flat_on_every_outdoor_map() {
        let game = Game::new();
        for map in [MapId::Farm, MapId::Town, MapId::Mountain] {
            let field = HeightField::new(&game, map);
            let (w, h) = game.map_dims(map);
            for ty in 0..h as i32 {
                for tx in 0..w as i32 {
                    if game.is_solid(map, tx, ty) || field.water_at(tx, ty) {
                        continue;
                    }
                    let near_water =
                        (-1..=1).any(|d| field.water_at(tx + d, ty) || field.water_at(tx, ty + d));
                    if near_water {
                        continue;
                    }
                    let y = field.height(tx as f32 + 0.5, ty as f32 + 0.5);
                    assert_eq!(y, 0.0, "{map:?} tile ({tx},{ty}) must be flat");
                }
            }
        }
    }

    /// O lago da fazenda e o rio da vila geram superfície de água, e o fundo do lago desce abaixo
    /// de −0,4.
    #[test]
    fn farm_pond_and_town_river_have_water_surfaces() {
        let game = Game::new();
        assert!(build_water_mesh(&HeightField::new(&game, MapId::Farm), 0).is_some());
        assert!(build_water_mesh(&HeightField::new(&game, MapId::Town), 3).is_some());
        assert!(HeightField::new(&game, MapId::Farm).height(7.0, 25.5) < -0.4);
    }
}

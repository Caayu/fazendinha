//! Consultas ao grid de tiles de cada mapa: dimensões, leitura, vizinhança e solidez.
//!
//! É a base de colisão, picking e renderização; a vizinhança alimenta o auto-tiling.
//!
//! # Onde fica na arquitetura
//!
//! Cada mapa é um array plano de `u8` dentro de `Game` (`farm_tiles`, `town_tiles`,
//! `mountain_tiles`, `indoor_tiles[i]`, `mine_tiles`), em ordem de linhas: o tile `(tx, ty)`
//! fica no índice `ty * largura + tx`. Os valores são os ids de `src/tiles.rs`. Fora dos limites
//! o mapa "é" uma fileira de árvores (`tiles::TREE`), o que deixa as bordas sólidas sem casos
//! especiais — exceto nas saídas de borda, liberadas em `is_solid`.
//!
//! Quem usa: a colisão (`movement.rs`), as ações (`actions.rs`, `farming.rs`), o renderizador 2D
//! (`src/render/frame.rs`, que também usa as máscaras de vizinhança) e o HD-2D
//! (`crates/cozy_hd2d`, que lê `get_tile`/`map_dims` para montar a cena 3D e usa `is_solid` no
//! pathfinding das jornadas automáticas).

use super::*;
use crate::tiles::{self, obstacle};

impl Game {
    /// Largura e altura do mapa, em tiles.
    ///
    /// Os sete interiores compartilham o mesmo tamanho (`INDOOR_W × INDOOR_H`).
    pub fn map_dims(&self, map: MapId) -> (usize, usize) {
        match map {
            MapId::Farm => (FARM_W, FARM_H),
            MapId::Town => (TOWN_W, TOWN_H),
            MapId::Mountain => (MOUNTAIN_W, MOUNTAIN_H),
            MapId::Mine => (MINE_W, MINE_H),
            _ => (INDOOR_W, INDOOR_H),
        }
    }

    /// O id do tile `(tx, ty)` do mapa (ver `src/tiles.rs`); fora dos limites, `tiles::TREE`.
    ///
    /// Aceita coordenadas negativas ou além da borda sem pânico, o que simplifica quem consulta
    /// vizinhos. Os interiores ficam em `indoor_tiles[0..7]`, na ordem casa, armazém, rancho,
    /// ferraria, taverna, celeiro, galinheiro. O(1).
    pub fn get_tile(&self, map: MapId, tx: i32, ty: i32) -> u8 {
        let (w, h) = self.map_dims(map);
        if tx < 0 || ty < 0 || tx >= w as i32 || ty >= h as i32 {
            return tiles::TREE;
        }
        // Ordem de linhas: cada linha tem `w` tiles.
        let idx = (ty as usize) * w + (tx as usize);
        match map {
            MapId::Farm => self.farm_tiles[idx],
            MapId::Town => self.town_tiles[idx],
            MapId::Mountain => self.mountain_tiles[idx],
            MapId::Farmhouse => self.indoor_tiles[0][idx],
            MapId::GeneralStore => self.indoor_tiles[1][idx],
            MapId::RanchShop => self.indoor_tiles[2][idx],
            MapId::Blacksmith => self.indoor_tiles[3][idx],
            MapId::Tavern => self.indoor_tiles[4][idx],
            MapId::Barn => self.indoor_tiles[5][idx],
            MapId::Coop => self.indoor_tiles[6][idx],
            MapId::Mine => self.mine_tiles[idx],
        }
    }

    /// Máscara de 4 bits dizendo quais vizinhos ortogonais "combinam" com `tile` (auto-tiling).
    ///
    /// Cada bit é um lado do tile `(tx, ty)`:
    ///
    /// ```text
    ///             N = 1
    ///   O = 8   (tx, ty)   L = 2
    ///             S = 4
    /// ```
    ///
    /// Os bits são somados com `|=`, então a máscara vai de 0 (isolado) a 15 (cercado dos quatro
    /// lados) — 16 casos, que o renderizador usa para escolher bordas e emendas sem precisar de
    /// um sprite por combinação. Exemplos: `5 = N + S` (trecho vertical de cerca ou caminho),
    /// `6 = L + S` (uma curva), `15` (o miolo de um lago).
    ///
    /// "Combinar" nem sempre é ser igual: terra batida emenda com calçamento e capacho;
    /// calçamento emenda com terra, assoalho, capacho e a fonte; água emenda com o assoalho (a
    /// ponte de madeira da vila); cerca emenda com parede. Vizinhos fora do mapa valem `TREE`.
    /// Chamada para cada tile visível pelo renderizador 2D (`render/frame.rs`); O(1) (quatro
    /// leituras de tile).
    pub fn tile_neighbors(&self, map: MapId, tx: i32, ty: i32, tile: u8) -> u8 {
        let same = |nt: u8| -> bool {
            match tile {
                tiles::DIRT_PATH => {
                    matches!(nt, tiles::DIRT_PATH | tiles::COBBLESTONE | tiles::DOOR_MAT)
                }
                tiles::COBBLESTONE => matches!(
                    nt,
                    tiles::DIRT_PATH
                        | tiles::COBBLESTONE
                        | tiles::WOOD_FLOOR
                        | tiles::DOOR_MAT
                        | tiles::FOUNTAIN
                ),
                tiles::WATER => matches!(nt, tiles::WATER | tiles::WOOD_FLOOR),
                tiles::FENCE => matches!(nt, tiles::FENCE | tiles::WALL),
                _ => nt == tile,
            }
        };
        let mut m = 0u8;
        if same(self.get_tile(map, tx, ty - 1)) {
            m |= 1;
        } // Norte.
        if same(self.get_tile(map, tx + 1, ty)) {
            m |= 2;
        } // Leste.
        if same(self.get_tile(map, tx, ty + 1)) {
            m |= 4;
        } // Sul.
        if same(self.get_tile(map, tx - 1, ty)) {
            m |= 8;
        } // Oeste.
        m
    }

    /// A mesma máscara de 4 bits de `tile_neighbors` (N=1, L=2, S=4, O=8), para a terra arada.
    ///
    /// Só faz sentido na fazenda: um vizinho conta se o canteiro dele estiver arado
    /// (`FarmPlot::tilled`); fora da fazenda não conta. O renderizador 2D (`draw_farm_plot`)
    /// desenha uma borda em cada lado cujo bit é 0, de modo que canteiros vizinhos se fundem
    /// numa só área arada. O(1).
    pub fn soil_neighbors(&self, tx: i32, ty: i32) -> u8 {
        let is_t = |x: i32, y: i32| -> bool {
            if x < 0 || y < 0 || x >= FARM_W as i32 || y >= FARM_H as i32 {
                return false;
            }
            self.farm_plots[(y as usize) * FARM_W + (x as usize)].tilled
        };
        let mut m = 0u8;
        if is_t(tx, ty - 1) {
            m |= 1;
        }
        if is_t(tx + 1, ty) {
            m |= 2;
        }
        if is_t(tx, ty + 1) {
            m |= 4;
        }
        if is_t(tx - 1, ty) {
            m |= 8;
        }
        m
    }

    /// Se o tile `(tx, ty)` bloqueia a passagem de personagens.
    ///
    /// * **fora do mapa**: sólido, exceto nas faixas de saída de borda (linhas 14..=17) à
    ///   direita da fazenda e à esquerda da vila e da montanha, onde a caixa de colisão pode
    ///   passar da borda;
    /// * **tiles sólidos** (a lista do `matches!` abaixo): água, cerca, paredes, balcão, caixa
    ///   de envio, poço, cocho, cama, poste, árvore, fonte, ninho, a faixa de arbusto a vaso
    ///   (barril, feno, caixote, mesa, estante), banco, toras, estruturas da fazenda, cerca e
    ///   móveis decorativos, paredes e rochas da mina, baú, paredão, placa e fogão. Os demais
    ///   (grama, caminhos, pisos, tapetes, capachos, canteiro de flores, elevador, escadas,
    ///   cogumelo) são caminháveis;
    /// * **na fazenda**, também os obstáculos `STONE`, `BRANCH` e `ORE_ROCK` sobre o canteiro
    ///   (mato, flores, capim e ovo no chão não bloqueiam).
    ///
    /// As faixas `A..=B` do `matches!` aproveitam a numeração contígua do catálogo de tiles. O(1).
    /// É a base de `actor_blocker` (colisão de todos os personagens).
    pub fn is_solid(&self, map: MapId, tx: i32, ty: i32) -> bool {
        let (w, h) = self.map_dims(map);
        if tx < 0 || ty < 0 || tx >= w as i32 || ty >= h as i32 {
            // Saídas de borda: fazenda pelo leste; vila e montanha pelo oeste.
            if map == MapId::Farm && tx >= w as i32 && (14..=17).contains(&ty) {
                return false;
            }
            if map == MapId::Town && tx < 0 && (14..=17).contains(&ty) {
                return false;
            }
            if map == MapId::Mountain && tx < 0 && (14..=17).contains(&ty) {
                return false;
            }
            return true;
        }
        let t = self.get_tile(map, tx, ty);
        if matches!(
            t,
            tiles::WATER
                | tiles::FENCE
                | tiles::WALL
                | tiles::COUNTER
                | tiles::SHIPPING_BIN
                | tiles::WELL
                | tiles::TROUGH
                | tiles::BED
                | tiles::STREETLAMP
                | tiles::TREE
                | tiles::FOUNTAIN
                | tiles::NESTING_BOX
                | tiles::BERRY_BUSH..=tiles::POTTED_PLANT
                | tiles::BENCH
                | tiles::LOG_PILE
                | tiles::RAISED_PLANTER..=tiles::SPRINKLER_PLUS
                | tiles::DECOR_FENCE
                | tiles::DECOR_TABLE..=tiles::DECOR_LAMP
                | tiles::CAVE_WALL..=tiles::CRYSTAL_VEIN
                | tiles::CHEST
                | tiles::CLIFF
                | tiles::SIGN
                | tiles::STOVE
        ) {
            return true;
        }
        if map == MapId::Farm {
            let obs = self.farm_plots[(ty as usize) * FARM_W + (tx as usize)].obstacle;
            if matches!(obs, obstacle::STONE | obstacle::BRANCH | obstacle::ORE_ROCK) {
                return true; // Pedras, galhos e rochas com minério bloqueiam até serem removidos.
            }
        }
        false
    }
}

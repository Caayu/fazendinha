//! Autoria dos mapas e do estado inicial de um jogo novo: o traçado de tiles da Fazenda, da
//! Vila, da Montanha e dos sete interiores, os obstáculos espalhados no campo, as ferramentas e os
//! animais iniciais e as borboletas/pardais do cenário.
//!
//! Tudo aqui roda uma vez, em `Game::new` (`world/mod.rs`), nesta ordem: `build_maps` →
//! `generate_mine_floor` (em `mine.rs`) → `setup_starter_state` → `init_critters`. Os mapas são
//! vetores planos de `u8` (`farm_tiles`, `town_tiles`, `mountain_tiles`, `indoor_tiles[0..7]`)
//! indexados por `y * LARGURA + x`, com valores do catálogo `crate::tiles`. Dimensões em tiles:
//! fazenda 44×32, vila 48×34, montanha 32×26, interiores 16×12.
//!
//! Quase nada é procedural: o traçado é feito à mão, com laços que preenchem retângulos e listas
//! de coordenadas. O único sorteio é o dos obstáculos da fazenda, com o gerador do jogo
//! (`Game::rand_u32`, xorshift32) a partir da semente fixa de `Game::new` — por isso todo jogo
//! novo começa com o mesmo campo.
//!
//! Acoplamentos a conhecer antes de mexer num mapa:
//!
//! * as pegadas `WALL` + `DOOR_MAT` dos prédios precisam bater com a arte de `draw_building`
//!   (`render/frame.rs`) e com as portas de `world/warps.rs`;
//! * as aberturas nas bordas (linhas 14..=17) são as saídas entre mapas: precisam bater com os
//!   gatilhos de `world/warps.rs` e com as exceções de `Game::is_solid`;
//! * o renderizador 2D usa posições fixas daqui (janelas dos interiores, a brasa do fogão em
//!   x = 12, a fachada da caverna em (27, 9)).

use super::*;
use crate::tiles::{self, obstacle};

// Construção dos mapas e do estado inicial: chamados só por `Game::new`.
impl Game {
    /// Monta o traçado de tiles da superfície e dos interiores (a mina é gerada à parte).
    ///
    /// Escreve `farm_tiles`, `town_tiles`, `mountain_tiles` e `indoor_tiles`, além dos obstáculos e
    /// do canteiro inicial em `farm_plots`; consome números de `rand_u32` (avança `self.rng`).
    /// Chamada só por `Game::new`, antes de qualquer outro sorteio. A mina é gerada andar a andar
    /// por `generate_mine_floor` (`mine.rs`).
    ///
    /// Etapas:
    ///
    /// 1. Fazenda: grama, moldura de árvores com a saída leste aberta, estradas de terra, pegadas
    ///    da casa, do celeiro e do galinheiro, caixa de envio, poço, lago, pasto cercado, enfeites
    ///    e o sorteio de obstáculos;
    /// 2. Vila: moldura com saídas leste e oeste, rua principal, praça com fonte, avenidas, rio
    ///    com ponte, as quatro lojas (`place_town_building`), postes, árvores e enfeites;
    /// 3. Montanha: trilha em degraus até a boca da caverna, paredão (`CLIFF`), árvores, nascente;
    /// 4. Interiores: piso, paredes, capacho de saída e a mobília de cada um dos 7.
    ///
    /// Cada passo sobrescreve o anterior, então a ordem importa: o rio, por exemplo, é traçado por
    /// cima da rua principal e troca as células dela por ponte (`WOOD_FLOOR`). Custo O(área total
    /// dos mapas).
    pub(super) fn build_maps(&mut self) {
        // A ordem é a de antes da divisão: só a fazenda sorteia, mas manter a sequência garante
        // que o `rng` avance exatamente igual e que nenhum mapa dependa de outro sem querer.
        self.build_farm_map();
        self.build_town_map();
        self.build_mountain_map();
        self.build_interior_maps();
    }

    /// Etapa 1 de `build_maps`: a fazenda (`farm_tiles` e os obstáculos e o canteiro inicial de
    /// `farm_plots`). É a única etapa que sorteia (`rand_u32`), e por isso roda primeiro.
    ///
    /// Corpo movido sem alteração de `build_maps` (o teste dourado `built_maps_are_unchanged`
    /// prova que nenhum tile mudou).
    fn build_farm_map(&mut self) {
        // 1. Fazenda (44×32 tiles): começa toda grama, com uma moldura de árvores.
        self.farm_tiles.fill(tiles::GRASS);
        for x in 0..FARM_W {
            self.farm_tiles[x] = tiles::TREE; // Borda de cima
            self.farm_tiles[(FARM_H - 1) * FARM_W + x] = tiles::TREE; // Borda de baixo
        }
        for y in 0..FARM_H {
            self.farm_tiles[y * FARM_W] = tiles::TREE; // Borda esquerda
                                                       // Borda direita, menos as linhas 14..=17: a saída leste para a vila (`world/warps.rs`).
            if !(14..=17).contains(&y) {
                self.farm_tiles[y * FARM_W + (FARM_W - 1)] = tiles::TREE; // Borda direita
            }
        }

        // Estradas de terra (2 tiles de largura): a principal (y = 15..=16) vai de x = 8 até a
        // saída leste; a da casa desce da porta (x = 8..=9, y = 7..=16); a do pasto liga a porteira
        // à principal (x = 27..=28, y = 13..=15).
        for x in 8..FARM_W {
            self.farm_tiles[15 * FARM_W + x] = tiles::DIRT_PATH;
            self.farm_tiles[16 * FARM_W + x] = tiles::DIRT_PATH;
        }
        for y in 7..=16 {
            self.farm_tiles[y * FARM_W + 8] = tiles::DIRT_PATH;
            self.farm_tiles[y * FARM_W + 9] = tiles::DIRT_PATH;
        }
        for y in 13..=15 {
            self.farm_tiles[y * FARM_W + 27] = tiles::DIRT_PATH;
            self.farm_tiles[y * FARM_W + 28] = tiles::DIRT_PATH;
        }

        // Pegada da casa: bx=5, by=3, 6×4 tiles de `WALL` (a colisão), com a porta em
        // (8, 6). A fachada é pintada por cima por `draw_building` (`render/frame.rs`),
        // com as mesmas medidas.
        for y in 3..7 {
            for x in 5..11 {
                self.farm_tiles[y * FARM_W + x] = tiles::WALL;
            }
        }
        self.farm_tiles[6 * FARM_W + 8] = tiles::DOOR_MAT; // Porta da casa

        // Caixa de envio (2 tiles), poço e postes
        self.farm_tiles[6 * FARM_W + 12] = tiles::SHIPPING_BIN;
        self.farm_tiles[6 * FARM_W + 13] = tiles::SHIPPING_BIN;
        self.farm_tiles[6 * FARM_W + 15] = tiles::WELL; // Poço (reabastece o regador)
        self.farm_tiles[14 * FARM_W + 10] = tiles::STREETLAMP; // Poste perto da varanda
        self.farm_tiles[14 * FARM_W + 41] = tiles::STREETLAMP; // Poste na saída leste

        // Lago no sudoeste (6×5 tiles)
        for y in 23..=27 {
            for x in 4..=9 {
                self.farm_tiles[y * FARM_W + x] = tiles::WATER;
            }
        }

        // Pasto cercado no nordeste: x 26..=40, y 3..=13. A fileira de baixo tem uma porteira
        // aberta (x 27..=29), que vira caminho de terra.
        for x in 26..=40 {
            self.farm_tiles[3 * FARM_W + x] = tiles::FENCE;
            if !(27..=29).contains(&x) {
                self.farm_tiles[13 * FARM_W + x] = tiles::FENCE;
            } else {
                self.farm_tiles[13 * FARM_W + x] = tiles::DIRT_PATH; // Porteira aberta
            }
        }
        for y in 3..=13 {
            self.farm_tiles[y * FARM_W + 26] = tiles::FENCE;
            self.farm_tiles[y * FARM_W + 40] = tiles::FENCE;
        }
        // Celeiro (bx=27, by=2, 6×4, porta em 30,5) e galinheiro (bx=34, by=2, 5×4, porta em 36,5).
        // Eles cobrem parte da cerca de cima do pasto; a cerca que encosta neles se liga à parede
        // porque `Game::tile_neighbors` conta `WALL` como vizinho de cerca.
        for y in 2..6 {
            for x in 27..33 {
                self.farm_tiles[y * FARM_W + x] = tiles::WALL;
            }
            for x in 34..39 {
                self.farm_tiles[y * FARM_W + x] = tiles::WALL;
            }
        }
        self.farm_tiles[5 * FARM_W + 30] = tiles::DOOR_MAT; // Porta do celeiro
        self.farm_tiles[5 * FARM_W + 36] = tiles::DOOR_MAT; // Porta do galinheiro
                                                            // Cochos dentro do pasto, deixando livres as entradas (30, 6) e (36, 6)
        for tx in [28, 32, 38] {
            self.farm_tiles[6 * FARM_W + tx] = tiles::TROUGH;
        }

        // Pequenos marcos quebram o campo aberto sem fechar os caminhos: só entram onde ainda há
        // grama, então nunca sobrescrevem estrada, cerca ou prédio.
        for (x, y, tile) in [
            (18, 5, tiles::TREE),
            (22, 7, tiles::TREE),
            (4, 19, tiles::TREE),
            (16, 25, tiles::TREE),
            (20, 5, tiles::BERRY_BUSH),
            (23, 9, tiles::BERRY_BUSH),
            (18, 11, tiles::BERRY_BUSH),
            (21, 21, tiles::BERRY_BUSH),
            (35, 18, tiles::BERRY_BUSH),
            (38, 20, tiles::BERRY_BUSH),
            (17, 8, tiles::LOG_PILE),
            (20, 12, tiles::LOG_PILE),
            (27, 7, tiles::HAY_BALE),
            (37, 8, tiles::HAY_BALE),
            (13, 7, tiles::BENCH),
        ] {
            let idx = y * FARM_W + x;
            if self.farm_tiles[idx] == tiles::GRASS {
                self.farm_tiles[idx] = tile;
            }
        }

        // Obstáculos naturais sorteados sobre a grama de x 3..=38, y 8..=28. O obstáculo fica em
        // `farm_plots` (grid paralelo), não no grid de tiles. Probabilidade por tile de grama fora
        // do pasto, com r = rand % 100:
        //   r < 7 erva (7%), < 12 pedra (5%), < 16 galho (4%), < 19 rocha com minério (3%),
        //   < 22 flor (3%), < 29 capim alto (7%); o resto (71%) fica livre.
        // A semente é fixa (`Game::new`), então o resultado é o mesmo em todo jogo novo — e depende
        // da ordem dos laços e de quantas vezes `rand_u32` é chamado.
        for y in 8..29 {
            for x in 3..39 {
                let idx = y * FARM_W + x;
                if self.farm_tiles[idx] != tiles::GRASS {
                    continue;
                }
                // Frente da casa sempre limpa (x 6..=15, y 8..=11); no pasto, só capim alto
                // (1 em 9).
                if (6..=15).contains(&x) && (7..=11).contains(&y) {
                    continue;
                }
                if (26..=40).contains(&x) && (3..=13).contains(&y) {
                    // `y >= 8` é sempre verdade aqui (o laço começa em 8); como o sorteio
                    // vem antes do `&&`, ele consome um número do gerador em todo tile de
                    // grama do pasto.
                    if self.rand_u32().is_multiple_of(9) && y >= 8 {
                        self.farm_plots[idx].obstacle = obstacle::TALL_GRASS; // Capim alto (a foice o vira ração)
                    }
                    continue;
                }
                let r = self.rand_u32() % 100;
                if r < 7 {
                    self.farm_plots[idx].obstacle = obstacle::WEED; // Erva daninha
                } else if r < 12 {
                    self.farm_plots[idx].obstacle = obstacle::STONE; // Pedra
                } else if r < 16 {
                    self.farm_plots[idx].obstacle = obstacle::BRANCH; // Galho
                } else if r < 19 {
                    self.farm_plots[idx].obstacle = obstacle::ORE_ROCK; // Rocha com minério
                } else if r < 22 {
                    self.farm_plots[idx].obstacle = obstacle::WILDFLOWER; // Flor silvestre
                } else if r < 29 {
                    self.farm_plots[idx].obstacle = obstacle::TALL_GRASS; // Capim alto (foice → ração)
                }
            }
        }

        // Canteiro inicial de demonstração perto da casa: 4 tiles arados em y = 9
        // (x 11..=14), os dois primeiros já com nabo de 2 dias, regado. O jogador começa
        // logo acima, no tile (11, 8).
        for x in 11..=14 {
            let idx = 9 * FARM_W + x;
            self.farm_plots[idx].obstacle = obstacle::NONE;
            self.farm_plots[idx].tilled = true;
            if x <= 12 {
                self.farm_plots[idx].has_crop = true;
                self.farm_plots[idx].crop = CropKind::Turnip as u8;
                self.farm_plots[idx].days_grown = 2;
                self.farm_plots[idx].watered = true;
            }
        }
    }

    /// Etapa 2 de `build_maps`: a Vila Mineral (`town_tiles`), com as lojas posicionadas por
    /// `place_town_building`.
    ///
    /// Corpo movido sem alteração de `build_maps` (o teste dourado `built_maps_are_unchanged`
    /// prova que nenhum tile mudou).
    fn build_town_map(&mut self) {
        // 2. Vila Mineral (48×34 tiles): grama com moldura de árvores.
        self.town_tiles.fill(tiles::GRASS);
        for x in 0..TOWN_W {
            self.town_tiles[x] = tiles::TREE;
            self.town_tiles[(TOWN_H - 1) * TOWN_W + x] = tiles::TREE;
        }
        // As laterais ficam abertas nas linhas 14..=17: oeste para a fazenda, leste para
        // a montanha.
        for y in 0..TOWN_H {
            if !(14..=17).contains(&y) {
                self.town_tiles[y * TOWN_W] = tiles::TREE;
            }
            if !(14..=17).contains(&y) {
                self.town_tiles[y * TOWN_W + (TOWN_W - 1)] = tiles::TREE;
            }
        }

        // Rua principal (y 14..=17) da borda oeste até x = 44: fazenda → praça → ponte → jardim.
        for x in 0..45 {
            for y in 14..=17 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }
        // Praça das Rosas: calçamento no centro (x 16..=32, y 11..=21)
        for y in 11..=21 {
            for x in 16..=32 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }
        // Canteiros de flores emoldurando a praça
        for x in [17, 18, 29, 30] {
            self.town_tiles[11 * TOWN_W + x] = tiles::FLOWERBED;
            self.town_tiles[21 * TOWN_W + x] = tiles::FLOWERBED;
        }
        // Fonte no centro da praça: pegada 2×2 (x 24..=25, y 16..=17); a arte vem de
        // `draw_fountain`.
        self.town_tiles[16 * TOWN_W + 24] = tiles::FOUNTAIN;
        self.town_tiles[16 * TOWN_W + 25] = tiles::FOUNTAIN;
        self.town_tiles[17 * TOWN_W + 24] = tiles::FOUNTAIN;
        self.town_tiles[17 * TOWN_W + 25] = tiles::FOUNTAIN;

        // Avenidas norte-sul das lojas (x 9..=11 e 29..=31, y 9..=26)
        for y in 9..=26 {
            for x in 9..=11 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
            for x in 29..=31 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }

        // Rio Cristal (x 39..=41), com ponte de madeira onde cruza a rua (y 14..=17)
        for y in 1..(TOWN_H - 1) {
            for x in 39..=41 {
                self.town_tiles[y * TOWN_W + x] = if (14..=17).contains(&y) {
                    tiles::WOOD_FLOOR
                } else {
                    tiles::WATER
                };
            }
        }
        // Jardim a leste do rio: canteiros de flores em y = 11 e y = 20
        for y in [11, 20] {
            for x in 43..=45 {
                self.town_tiles[y * TOWN_W + x] = tiles::FLOWERBED;
            }
        }

        // As 4 lojas: pegada de `WALL` com capacho na porta (ver `place_town_building`).
        // (1) Armazém Geral do Jeff: bx=7, by=4, 7×5, porta em (10, 8)
        self.place_town_building(7, 4, 7, 5, 10, 8);
        // (2) Rancho Yodel do Barley: bx=7, by=21, 7×5, porta em (10, 25). As lojas do sul têm a
        // porta na fileira de baixo; o calçamento logo abaixo delas (x 8..=33, y 26..=30) dá espaço
        // para chegar à porta e contornar os prédios.
        for y in 26..=30 {
            for x in 8..=33 {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }
        self.place_town_building(7, 21, 7, 5, 10, 25);
        // (3) Ferraria do Saibara: bx=28, by=4, 7×5, porta em (31, 8)
        self.place_town_building(28, 4, 7, 5, 31, 8);
        // (4) Pousada & Taverna do Doug: bx=27, by=21, 8×5, porta em (30, 25)
        self.place_town_building(27, 21, 8, 5, 30, 25);

        // Postes da vila: sobrescrevem o que houver (o de (43, 15) fica no meio da rua leste)
        for (lx, ly) in [
            (15, 13),
            (15, 19),
            (33, 13),
            (33, 19),
            (12, 9),
            (33, 9),
            (12, 26),
            (33, 26),
            (43, 15),
        ] {
            self.town_tiles[ly * TOWN_W + lx] = tiles::STREETLAMP;
        }

        // Árvores decorativas nos cantos da vila
        for (tx, ty) in [
            (4, 5),
            (4, 10),
            (19, 5),
            (24, 5),
            (4, 24),
            (19, 24),
            (44, 8),
            (44, 23),
        ] {
            self.town_tiles[ty * TOWN_W + tx] = tiles::TREE;
        }

        // Bancos à sombra e cantinhos plantados em volta da praça e do rio (só sobre grama).
        for (x, y, tile) in [
            (5, 12, tiles::TREE),
            (6, 20, tiles::TREE),
            (14, 11, tiles::TREE),
            (14, 22, tiles::TREE),
            (35, 11, tiles::TREE),
            (36, 21, tiles::TREE),
            (43, 19, tiles::TREE),
            (45, 27, tiles::TREE),
            (13, 18, tiles::BENCH),
            (35, 19, tiles::BENCH),
            (36, 25, tiles::BENCH),
            (13, 13, tiles::BERRY_BUSH),
            (34, 12, tiles::BERRY_BUSH),
            (35, 23, tiles::BERRY_BUSH),
            (42, 12, tiles::BERRY_BUSH),
            (5, 18, tiles::BERRY_BUSH),
            (15, 28, tiles::BERRY_BUSH),
        ] {
            let idx = y * TOWN_W + x;
            if self.town_tiles[idx] == tiles::GRASS {
                self.town_tiles[idx] = tile;
            }
        }
        for (x, y) in [(21, 14), (28, 14), (21, 19), (28, 19)] {
            self.town_tiles[y * TOWN_W + x] = tiles::ROSE_INLAY; // Mosaicos de rosa na praça
        }
        for (x, y) in [(19, 13), (30, 13), (19, 20), (30, 20)] {
            self.town_tiles[y * TOWN_W + x] = tiles::RAISED_PLANTER; // Canteiros elevados da praça
        }
        // O calçamento continua depois da ponte até a saída leste (trilha da montanha).
        for y in 14..=17 {
            for x in 43..TOWN_W {
                self.town_tiles[y * TOWN_W + x] = tiles::COBBLESTONE;
            }
        }
        self.town_tiles[13 * TOWN_W + 44] = tiles::SIGN; // Placa da trilha da mina
    }

    /// Etapa 3 de `build_maps`: a trilha da montanha (`mountain_tiles`).
    ///
    /// Corpo movido sem alteração de `build_maps` (o teste dourado `built_maps_are_unchanged`
    /// prova que nenhum tile mudou).
    fn build_mountain_map(&mut self) {
        // 3. Montanha (32×26 tiles): mapa ao ar livre separado, com uma trilha que sobe em degraus
        // do oeste até a caverna da mina, no leste.
        self.mountain_tiles.fill(tiles::GRASS);
        for x in 0..MOUNTAIN_W {
            self.mountain_tiles[x] = tiles::TREE;
            self.mountain_tiles[(MOUNTAIN_H - 1) * MOUNTAIN_W + x] = tiles::TREE;
        }
        // Oeste: árvores, menos a entrada vinda da vila (14..=17). Leste: paredão inteiro.
        for y in 0..MOUNTAIN_H {
            if !(14..=17).contains(&y) {
                self.mountain_tiles[y * MOUNTAIN_W] = tiles::TREE;
            }
            self.mountain_tiles[y * MOUNTAIN_W + MOUNTAIN_W - 1] = tiles::CLIFF;
        }
        // Trilha de terra em três trechos, cada um mais ao norte: (x 0..=11, y 14..=16),
        // (10..=21, 12..=15) e (20..=27, 11..=13).
        for x in 0..=11 {
            for y in 14..=16 {
                self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::DIRT_PATH;
            }
        }
        for x in 10..=21 {
            for y in 12..=15 {
                self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::DIRT_PATH;
            }
        }
        for x in 20..=27 {
            for y in 11..=13 {
                self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::DIRT_PATH;
            }
        }
        // Maciço de paredão a leste (x ≥ 27, y 6..=20) e uma faixa de transição em x 25..=26 (só
        // onde ainda é grama, preservando a trilha).
        for y in 6..=20 {
            for x in 27..MOUNTAIN_W {
                self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::CLIFF;
            }
        }
        for y in 8..=14 {
            for x in 25..=26 {
                if self.mountain_tiles[y * MOUNTAIN_W + x] == tiles::GRASS {
                    self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::CLIFF;
                }
            }
        }
        // Reabre a trilha em x = 27 e abre a boca da caverna (x 28..=29, y 12..=13) no paredão;
        // `draw_mountain_cave` pinta a fachada por cima (5×5 tiles a partir de (27, 9)).
        for y in 11..=13 {
            self.mountain_tiles[y * MOUNTAIN_W + 27] = tiles::DIRT_PATH;
        }
        for y in 12..=13 {
            for x in 28..=29 {
                self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::CAVE_ENTRANCE;
            }
        }
        // Placa da mina na beira da trilha.
        self.mountain_tiles[13 * MOUNTAIN_W + 22] = tiles::SIGN;
        // Árvores, canteiros de flores, arbustos, toras e uma nascente emolduram a trilha.
        for (x, y) in [
            (3, 5),
            (6, 7),
            (9, 5),
            (14, 6),
            (18, 8),
            (22, 5),
            (4, 19),
            (8, 21),
            (13, 20),
            (18, 22),
            (22, 18),
            (24, 21),
        ] {
            self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::TREE;
        }
        // Nascente (água 4×4) no sudoeste.
        for y in 18..=21 {
            for x in 2..=5 {
                self.mountain_tiles[y * MOUNTAIN_W + x] = tiles::WATER;
            }
        }
        for (x, y, tile) in [
            (5, 12, tiles::FLOWERBED),
            (7, 11, tiles::FLOWERBED),
            (15, 17, tiles::FLOWERBED),
            (20, 17, tiles::FLOWERBED),
            (11, 8, tiles::BERRY_BUSH),
            (17, 19, tiles::BERRY_BUSH),
            (23, 9, tiles::BERRY_BUSH),
            (12, 18, tiles::LOG_PILE),
            (21, 8, tiles::LOG_PILE),
        ] {
            self.mountain_tiles[y * MOUNTAIN_W + x] = tile;
        }
    }

    /// Etapa 4 de `build_maps`: piso, paredes, capacho e mobília dos 7 interiores (`indoor_tiles`).
    ///
    /// Corpo movido sem alteração de `build_maps` (o teste dourado `built_maps_are_unchanged`
    /// prova que nenhum tile mudou).
    fn build_interior_maps(&mut self) {
        // 4. Os 7 interiores (16×12 tiles). Índice `m` → mapa, na mesma ordem de `Game::get_tile`:
        // 0 casa, 1 armazém, 2 rancho, 3 ferraria, 4 taverna, 5 celeiro, 6 galinheiro.
        for m in 0..7 {
            // `tiles` (variável local: o grid deste interior) e `tiles::` (o módulo do catálogo)
            // convivem porque Rust separa os nomes em namespaces: o primeiro segmento de um caminho
            // `a::B` é procurado entre módulos e tipos, e `tiles[x]`/`tiles.fill` entre valores
            // (variáveis). Ainda assim, um nome diferente evitaria a confusão para quem lê.
            let tiles = &mut self.indoor_tiles[m];
            // Piso: palha no celeiro e no galinheiro (m ≥ 5), tábuas na casa e nas lojas.
            tiles.fill(if m >= 5 {
                tiles::STRAW_FLOOR
            } else {
                tiles::WOOD_FLOOR
            });
            // Paredes: as duas fileiras de cima (parede alta, onde `draw_tile` põe janelas e
            // quadros), a de baixo e as duas laterais.
            for x in 0..INDOOR_W {
                tiles[x] = tiles::WALL;
                tiles[INDOOR_W + x] = tiles::WALL;
                tiles[(INDOOR_H - 1) * INDOOR_W + x] = tiles::WALL;
            }
            for y in 0..INDOOR_H {
                tiles[y * INDOOR_W] = tiles::WALL;
                tiles[y * INDOOR_W + (INDOOR_W - 1)] = tiles::WALL;
            }
            // Capachos de saída em (7..=8, 10) e soleira aberta na fileira 11, no lugar da parede.
            tiles[10 * INDOOR_W + 7] = tiles::DOOR_MAT;
            tiles[10 * INDOOR_W + 8] = tiles::DOOR_MAT;
            tiles[11 * INDOOR_W + 7] = tiles::DOOR_MAT;
            tiles[11 * INDOOR_W + 8] = tiles::DOOR_MAT;

            if m == 0 {
                // Casa da fazenda: cama de dois tiles em (2, 3..=4) e fogão em (12..=13, 4).
                tiles[3 * INDOOR_W + 2] = tiles::BED;
                tiles[4 * INDOOR_W + 2] = tiles::BED;
                tiles[4 * INDOOR_W + 12] = tiles::STOVE; // Fogão da cozinha
                tiles[4 * INDOOR_W + 13] = tiles::STOVE;
                // `FLOWERBED` nos interiores faz o papel de vaso de planta: o HD-2D
                // (`scene/interior.rs`) o desenha como vaso; o 2D (`draw_tile`) não distingue
                // interior e mostra o canteiro de flores sobre um quadrado de grama. O vaso
                // "de verdade" do catálogo é `POTTED_PLANT`.
                tiles[2 * INDOOR_W + 13] = tiles::FLOWERBED; // "vaso de planta"
            } else if m <= 4 {
                // Lojas (1..=4): balcão em x 4..=11 na fileira 4 e "vasos" (`FLOWERBED`) nos
                // cantos de cima.
                for x in 4..=11 {
                    tiles[4 * INDOOR_W + x] = tiles::COUNTER;
                }
                tiles[2 * INDOOR_W + 2] = tiles::FLOWERBED;
                tiles[2 * INDOOR_W + 13] = tiles::FLOWERBED;
            } else if m == 5 {
                // Celeiro: cochos compridos junto à parede norte (x 3..=12, y 2).
                for x in 3..=12 {
                    tiles[2 * INDOOR_W + x] = tiles::TROUGH;
                }
            } else {
                // Galinheiro: ninhos à esquerda (x 3..=7) e cochos à direita (x 9..=12), na
                // fileira 2.
                for x in 3..=7 {
                    tiles[2 * INDOOR_W + x] = tiles::NESTING_BOX;
                }
                for x in 9..=12 {
                    tiles[2 * INDOOR_W + x] = tiles::TROUGH;
                }
            }

            // Mobília fixa de cada interior: (x, y, tile).
            let furnishings: &[(usize, usize, u8)] = match m {
                0 => &[
                    (10, 4, tiles::TABLE),
                    (12, 2, tiles::BOOKSHELF),
                    (13, 7, tiles::POTTED_PLANT),
                    (4, 7, tiles::CRATE),
                ],
                1 => &[
                    (2, 5, tiles::BOOKSHELF),
                    (13, 5, tiles::BOOKSHELF),
                    (3, 8, tiles::CRATE),
                    (12, 8, tiles::BARREL),
                ],
                2 => &[
                    (2, 5, tiles::HAY_BALE),
                    (13, 5, tiles::BARREL),
                    (3, 8, tiles::CRATE),
                    (12, 8, tiles::HAY_BALE),
                ],
                3 => &[
                    (2, 5, tiles::BARREL),
                    (13, 5, tiles::CRATE),
                    (3, 8, tiles::CRATE),
                    (12, 8, tiles::BARREL),
                ],
                4 => &[
                    (3, 6, tiles::TABLE),
                    (12, 6, tiles::TABLE),
                    (3, 8, tiles::BARREL),
                    (12, 8, tiles::BARREL),
                ],
                5 => &[
                    (2, 5, tiles::HAY_BALE),
                    (13, 5, tiles::HAY_BALE),
                    (3, 8, tiles::HAY_BALE),
                    (12, 8, tiles::BARREL),
                ],
                _ => &[
                    (2, 5, tiles::HAY_BALE),
                    (13, 5, tiles::HAY_BALE),
                    (3, 8, tiles::BARREL),
                    (12, 8, tiles::CRATE),
                ],
            };
            for &(x, y, tile) in furnishings {
                tiles[y * INDOOR_W + x] = tile;
            }
            // Tapete 4×2 no centro (x 6..=9, y 6..=7) da casa e das lojas: `RUG` é
            // caminhável, então a rota a partir da porta continua livre.
            if m <= 4 {
                for y in 6..=7 {
                    for x in 6..=9 {
                        tiles[y * INDOOR_W + x] = tiles::RUG;
                    }
                }
            }
        }
    }

    /// Marca a pegada de um prédio da vila como parede, com um capacho na porta.
    ///
    /// Coordenadas em tiles: `bw`×`bh` tiles de `WALL` a partir de (`bx`, `by`), e `DOOR_MAT` em
    /// (`dx`, `dy`), que deve ficar dentro da pegada (na última fileira, nas lojas). A parede dá
    /// a colisão; a fachada é pintada por `draw_building` (`render/frame.rs`) com as mesmas
    /// medidas, e o capacho é o gatilho da porta em `world/warps.rs`. Só escreve em `town_tiles`;
    /// chamada por `build_maps`.
    fn place_town_building(
        &mut self,
        bx: usize,
        by: usize,
        bw: usize,
        bh: usize,
        dx: usize,
        dy: usize,
    ) {
        for y in by..(by + bh) {
            for x in bx..(bx + bw) {
                self.town_tiles[y * TOWN_W + x] = tiles::WALL;
            }
        }
        self.town_tiles[dy * TOWN_W + dx] = tiles::DOOR_MAT;
    }

    /// Prepara o começo de um jogo novo: inventário inicial, três animais e dois ovos.
    ///
    /// * Inventário: slots 0..=7 com as 8 ferramentas (ids 1..=8), 8..=10 com sementes de nabo,
    ///   morango e batata, 11 com ração;
    /// * animais no pasto: a vaca Mimosa, a galinha Cocó e a ovelha Nuvem, já alimentados, com
    ///   afeição 140 (100 pontos = 1 coração); vaca e ovelha já têm produto pronto;
    /// * um ovo no chão do pasto, ao lado da Cocó, e outro no ninho do galinheiro.
    ///
    /// Posições em pixels da simulação (tile × 16). Chamada só por `Game::new`, depois de
    /// `build_maps` (o ovo do pasto vai para `farm_plots`, que precisa já existir).
    pub(super) fn setup_starter_state(&mut self) {
        // Barra de itens: 5 ferramentas básicas, 2 de animais e a vara de pesca (ids 1..=8).
        self.inv[0] = InvSlot {
            item: ITEM_HOE,
            count: 1,
        };
        self.inv[1] = InvSlot {
            item: ITEM_WATERING_CAN,
            count: 1,
        };
        self.inv[2] = InvSlot {
            item: ITEM_AXE,
            count: 1,
        };
        self.inv[3] = InvSlot {
            item: ITEM_PICKAXE,
            count: 1,
        };
        self.inv[4] = InvSlot {
            item: ITEM_SCYTHE,
            count: 1,
        };
        self.inv[5] = InvSlot {
            item: ITEM_MILKER,
            count: 1,
        };
        self.inv[6] = InvSlot {
            item: ITEM_SHEARS,
            count: 1,
        };
        self.inv[7] = InvSlot {
            item: ITEM_FISHING_ROD,
            count: 1,
        };
        // Sementes iniciais, para plantar já no primeiro dia (id = ITEM_SEED_BASE + cultura).
        self.inv[8] = InvSlot {
            item: ITEM_SEED_BASE + CropKind::Turnip as u16,
            count: 8,
        };
        self.inv[9] = InvSlot {
            item: ITEM_SEED_BASE + CropKind::Strawberry as u16,
            count: 4,
        };
        self.inv[10] = InvSlot {
            item: ITEM_SEED_BASE + CropKind::Potato as u16,
            count: 4,
        };
        self.inv[11] = InvSlot {
            item: ITEM_FODDER,
            count: 10,
        };

        // Vaca, galinha e ovelha iniciais no pasto (x, y em pixels: tile × 16).
        self.animals.push(Animal {
            kind: AnimalKind::Cow,
            name: "Mimosa",
            map: MapId::Farm,
            x: 30.5 * 16.0,
            y: 9.0 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 0,
            move_timer: 2.0,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: true,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
        self.animals.push(Animal {
            kind: AnimalKind::Chicken,
            name: "Cocó",
            map: MapId::Farm,
            x: 34.5 * 16.0,
            y: 10.0 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 3,
            move_timer: 1.4,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: false,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
        // Um ovo no pasto, ao lado da Cocó (tile 35, 10), e outro no galinheiro, no tile (4, 3),
        // logo abaixo dos ninhos (1 = ovo comum).
        self.farm_plots[10 * FARM_W + 35].obstacle = obstacle::EGG;
        self.coop_eggs[3 * INDOOR_W + 4] = 1;

        self.animals.push(Animal {
            kind: AnimalKind::Sheep,
            name: "Nuvem",
            map: MapId::Farm,
            x: 37.0 * 16.0,
            y: 9.5 * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 2,
            move_timer: 2.5,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: true,
            wool_days: 0,
            affection: 140,
            emote_timer: 0.0,
            emote_kind: 0,
        });
    }

    /// Espalha os 14 bichinhos de cenário: 7 na fazenda (índices 0..=6) e 7 na vila (7..=13).
    ///
    /// Não há sorteio: as posições saem de aritmética modular sobre o índice `i`, que espalha os
    /// bichinhos sem usar o gerador (e sem alterar a sequência de `rand_u32`):
    ///
    /// ```text
    /// fazenda: x = 6 + (5i mod 30),   y = 8 + (4i mod 18)    (em tiles; × 16 = pixels)
    /// vila:    x = 14 + (5i mod 24),  y = 11 + (3i mod 14)
    /// ```
    ///
    /// Um em cada três (`i % 3 == 2`) é pardal (`kind` 1, no chão: `z = 0`); os demais são
    /// borboletas (`kind` 0, voando a 6 px). `phase = 1,7·i` dessincroniza o bater de asas, e a
    /// cor sai de uma paleta de 4 tons (o byte alto `FF` é ignorado por `draw_critter`). Chamada
    /// só por `Game::new`.
    pub(super) fn init_critters(&mut self) {
        let colors = [0xFFFF75A0, 0xFFFFD447, 0xFF70C8FF, 0xFFC58CFF];
        for i in 0..self.critters.len() {
            let on_town = i >= 7;
            let kind = if i % 3 == 2 { 1 } else { 0 }; // 0 = borboleta, 1 = pardal
            let rx = if on_town {
                (14 + (i * 5) % 24) as f32 * 16.0
            } else {
                (6 + (i * 5) % 30) as f32 * 16.0
            };
            let ry = if on_town {
                (11 + (i * 3) % 14) as f32 * 16.0
            } else {
                (8 + (i * 4) % 18) as f32 * 16.0
            };
            self.critters[i] = Critter {
                kind,
                map: if on_town { MapId::Town } else { MapId::Farm },
                x: rx,
                y: ry,
                z: if kind == 0 { 6.0 } else { 0.0 },
                vx: 8.0,
                vy: 0.0,
                phase: (i as f32) * 1.7,
                color: colors[i % colors.len()],
                scared: false,
            };
        }
    }
}

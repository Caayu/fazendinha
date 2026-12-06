//! A mina: 100 andares gerados proceduralmente, quebra de rochas, escada, elevador e baús.
//!
//! Cada andar é um grid de `MINE_W × MINE_H` tiles (`Game::mine_tiles`) com um contador de
//! golpes por tile (`Game::mine_damage`). Os valores de tile são os da faixa da mina em
//! `tiles.rs`: 41 chão, 42 parede, 43 rocha, 44 minério, 45 gema, 46 cristal, 47 elevador,
//! 48 escada, 49 baú, 50 escada lacrada, 51 cogumelo.
//!
//! O ciclo de jogo:
//!
//! 1. caminhar pela entrada da caverna na montanha (ou usar o elevador) chama
//!    `Game::enter_mine_floor`, que sorteia uma semente nova e gera o andar;
//! 2. a picareta quebra rochas e veios (`Game::mine_hit`), que rendem itens e XP;
//! 3. depois de `mine_stairs_needed()` blocos quebrados (7, ou 4 com Eco da Montanha), a escada
//!    lacrada vira escada aberta; pisar nela desce um andar;
//! 4. o elevador (`LIFT`) devolve à montanha; o andar 1 e os múltiplos de 5 já alcançados viram
//!    destinos do elevador (`Game::travel_mine`);
//! 5. a cada 10 andares há um baú de marco, que só pode ser aberto uma vez por jogo
//!    (`Game::mine_chests`).
//!
//! A geração é **determinística**: o layout é uma função pura de `(mine_seed, mine_floor)`
//! (mais `mine_broken` e `mine_chests`, que decidem escada e baú). O save grava a semente e os
//! tiles; como a semente é sorteada de novo a cada entrada, voltar a um andar dá um layout novo.
//!
//! Quem chama: `world/warps.rs` (entrada, escada e elevador ao pisar), `world/actions.rs`
//! (interagir e usar a picareta), `save.rs`, a tela do elevador dos dois frontends e a cena da
//! mina do HD-2D (`crates/cozy_hd2d/src/scene/mine.rs`), que monta a versão 3D a partir do
//! mesmo grid.
//!
//! Ordem sugerida de leitura: `mix` → `generate_mine_floor` → `enter_mine_floor` → `mine_hit`
//! → `mine_interact_tile`.

use crate::cooking::BUFF_MINING;
use crate::progression::{NODE_LAPIDARY, NODE_MOUNTAIN_ECHO, NODE_PROSPECTOR_EYE, SKILL_MINING};
use crate::render::hex;
use crate::tiles;
use crate::types::*;
use crate::world::{Game, SFX_COIN, SFX_DOOR, SFX_ERROR, SFX_PICK, SFX_UPGRADE};

/// Largura de um andar, em tiles (inclui a moldura de parede).
pub const MINE_W: usize = 36;
/// Altura de um andar, em tiles (inclui a moldura de parede).
pub const MINE_H: usize = 26;
/// Número de andares. O último não tem escada, e o save prende o andar lido a 1..=100.
pub const MINE_FLOORS: u16 = 100;
/// Tile `(x, y)` do elevador de saída, no canto noroeste. O jogador chega logo abaixo dele.
pub const MINE_ENTRY: (usize, usize) = (3, 3);
/// Tile `(x, y)` da escada para o andar seguinte, no canto sudeste.
pub const MINE_STAIRS: (usize, usize) = (32, 22);

/// Hash de 32 bits para 32 bits usado na geração dos andares (o finalizador `lowbias32`).
///
/// ```text
/// v ^= v >> 16;  v = v · 0x7feb352d
/// v ^= v >> 15;  v = v · 0x846ca68b
/// v ^= v >> 16
/// ```
///
/// São as mesmas rodadas de `traffic::mix` (que só acrescenta na frente a combinação de duas
/// entradas). Os `xor` com deslocamento trazem bits altos para baixo e as multiplicações por
/// ímpares levam bits baixos para cima, até cada bit de entrada influenciar cerca de metade dos
/// bits de saída. Cada passo é inversível, então o hash é uma bijeção em `u32`; e como só usa
/// aritmética inteira com estouro definido (`wrapping_mul`), o mesmo `mine_seed` gera o mesmo
/// andar no navegador (WASM) e no app nativo.
fn mix(mut v: u32) -> u32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846ca68b);
    v ^ (v >> 16)
}

/// Nome do bioma do andar `floor`: quatro faixas de 25 andares.
///
/// Andares fora de 1..=100 caem no braço `_` (o último bioma). Usado em toasts, no HUD e pelo
/// HD-2D.
pub fn mine_biome(floor: u16) -> &'static str {
    match floor {
        1..=25 => "Galerias de Musgo",
        26..=50 => "Veios de Âmbar",
        51..=75 => "Abismo Azul",
        _ => "Coração da Montanha",
    }
}

/// Métodos da mina do `Game`: geração, entrada e saída, elevador, mineração e interação.
impl Game {
    /// Quantos blocos é preciso quebrar no andar para abrir a escada: 7, ou 4 com o nó Eco da
    /// Montanha. Qualquer bloco minerável conta (rocha, minério, gema, cristal).
    pub fn mine_stairs_needed(&self) -> u8 {
        if self.has_node(NODE_MOUNTAIN_ECHO) {
            4
        } else {
            7
        }
    }

    /// Gera o andar `mine_floor` a partir de `mine_seed`, reescrevendo `mine_tiles` e zerando
    /// `mine_damage`.
    ///
    /// Algoritmo, para cada tile `(x, y)`:
    ///
    /// 1. **moldura**: a borda do mapa vira `CAVE_WALL`;
    /// 2. **áreas protegidas** viram `CAVE_FLOOR`, sem rocha nem parede:
    ///    * o canto da entrada (x <= 6 e y <= 6) e o canto da escada (x >= 30 e y >= 20);
    ///    * a **rota garantida**, uma linha em zigue-zague de entrada a escada:
    ///      `(3,4) → (18,4) → (18,17) → (32,17) → (32,22)`. Como ela é sempre chão, sempre
    ///      existe um caminho andável até a escada, por mais paredes que o sorteio crie;
    ///    * nos andares múltiplos de 10, o quadrado 5×5 em volta do baú em (18, 13);
    /// 3. **clusters de parede**: blocos 3×2 numa grade de células 10×8, deslocada a cada andar;
    ///    um hash por célula liga 3 de cada 4 blocos;
    /// 4. **rolagem por tile**: `roll = hash(semente, andar, x, y) % 100` escolhe o conteúdo
    ///    pela tabela abaixo (o primeiro intervalo que casar vence).
    ///
    /// ```text
    /// roll    0..=12   ROCK           13%
    ///        13..=19   ORE_VEIN        7%
    ///        20..=22   GEM_VEIN        3%   só do andar 12 em diante (antes vira chão)
    ///        23..=24   CRYSTAL_VEIN    2%   só do andar 45 em diante (antes vira chão)
    ///             99   MUSHROOM        1%
    ///          resto   CAVE_FLOOR
    /// ```
    ///
    /// Depois do laço: o elevador em `MINE_ENTRY`; a escada em `MINE_STAIRS` (aberta se
    /// `mine_broken` já basta, senão lacrada; o andar 100 não tem escada); e o baú, se o andar
    /// for múltiplo de 10 e o bit dele em `mine_chests` ainda estiver apagado.
    ///
    /// Matemática do hash por tile:
    ///
    /// ```text
    /// h = mix(seed ^ andar·0x9e3779b9 ^ x·0x85ebca6b ^ y·0xc2b2ae35)
    /// ```
    ///
    /// Cada coordenada é multiplicada por uma constante ímpar grande diferente antes do `xor`,
    /// para que entradas parecidas não se cancelem: com `seed ^ x ^ y`, os tiles (1, 2) e (2, 1)
    /// teriam o mesmo valor. `% 100` tem um viés desprezível (2³² não é múltiplo de 100; a
    /// diferença entre resultados é da ordem de 1 em 43 milhões).
    ///
    /// Matemática dos clusters:
    ///
    /// ```text
    /// cx = (x + andar % 5) % 10    posição dentro da célula, deslocada de 0 a 4 por andar
    /// cy = (y + andar % 3) % 8     idem na vertical, deslocada de 0 a 2
    /// candidato = cx < 3 && cy < 2                              bloco 3×2 em cada célula
    /// ligado    = mix(seed ^ (x/10) ^ (y/8)·7919) % 4 != 0      75% dos blocos
    /// ```
    ///
    /// O deslocamento por andar muda os blocos de lugar de um andar para outro. A decisão usa a
    /// célula **sem** deslocamento (`x / 10`, `y / 8`), então um bloco que atravessa a fronteira
    /// de duas células recebe duas decisões e pode sair cortado, o que deixa as paredes mais
    /// irregulares. 7919 (o milésimo número primo) separa linha de coluna na chave.
    ///
    /// Custo: O(`MINE_W × MINE_H`) = 936 tiles, com até dois hashes por tile. Roda ao criar o
    /// jogo, ao entrar num andar e ao carregar um save (que depois sobrescreve os tiles com os
    /// gravados).
    pub fn generate_mine_floor(&mut self) {
        for y in 0..MINE_H {
            for x in 0..MINE_W {
                let idx = y * MINE_W + x;
                self.mine_damage[idx] = 0;
                if x == 0 || y == 0 || x == MINE_W - 1 || y == MINE_H - 1 {
                    self.mine_tiles[idx] = tiles::CAVE_WALL;
                    continue;
                }
                // Áreas que ficam sempre livres: cantos da entrada e da escada, área do baú.
                let near_entry = x <= 6 && y <= 6;
                let near_stairs = x >= MINE_STAIRS.0 - 2 && y >= MINE_STAIRS.1 - 2;
                let near_chest = (x as i32 - 18).abs() <= 2 && (y as i32 - 13).abs() <= 2;
                // A rota garantida: quatro segmentos retos de (3, 4) até a escada em (32, 22).
                let route = (y == 4 && (3..=18).contains(&x))
                    || (x == 18 && (4..=17).contains(&y))
                    || (y == 17 && (18..=32).contains(&x))
                    || (x == 32 && (17..=22).contains(&y));
                let h = mix(self.mine_seed
                    ^ (self.mine_floor as u32).wrapping_mul(0x9e3779b9)
                    ^ (x as u32).wrapping_mul(0x85ebca6b)
                    ^ (y as u32).wrapping_mul(0xc2b2ae35));
                // Número de 0 a 99 que escolhe o conteúdo do tile.
                let roll = h % 100;
                let cluster_x = (x + self.mine_floor as usize % 5) % 10;
                let cluster_y = (y + self.mine_floor as usize % 3) % 8;
                let wall_cluster = cluster_x < 3
                    && cluster_y < 2
                    && !mix(self.mine_seed
                        ^ ((x / 10) as u32)
                        ^ ((y / 8) as u32).wrapping_mul(7919))
                    .is_multiple_of(4);
                // Prioridade: área protegida > parede de cluster > tabela da rolagem.
                self.mine_tiles[idx] = if near_entry
                    || near_stairs
                    || route
                    || (self.mine_floor.is_multiple_of(10) && near_chest)
                {
                    tiles::CAVE_FLOOR
                } else if wall_cluster {
                    tiles::CAVE_WALL
                } else if roll < 13 {
                    tiles::ROCK
                } else if roll < 20 {
                    tiles::ORE_VEIN
                } else if roll < 23 && self.mine_floor >= 12 {
                    tiles::GEM_VEIN
                } else if roll < 25 && self.mine_floor >= 45 {
                    tiles::CRYSTAL_VEIN
                } else if roll == 99 {
                    tiles::MUSHROOM
                } else {
                    tiles::CAVE_FLOOR
                };
            }
        }
        self.mine_tiles[MINE_ENTRY.1 * MINE_W + MINE_ENTRY.0] = tiles::LIFT;
        if self.mine_floor < MINE_FLOORS {
            self.mine_tiles[MINE_STAIRS.1 * MINE_W + MINE_STAIRS.0] =
                if self.mine_broken >= self.mine_stairs_needed() {
                    tiles::STAIRS_OPEN
                } else {
                    tiles::STAIRS_SEALED
                };
        }
        if self.mine_floor.is_multiple_of(10) {
            // Bit do baú deste andar em `mine_chests`: andar 10 → bit 0, …, andar 100 → bit 9.
            let bit = 1 << (self.mine_floor / 10 - 1);
            if self.mine_chests & bit == 0 {
                self.mine_tiles[13 * MINE_W + 18] = tiles::CHEST;
            }
        }
    }

    /// Desce (ou viaja) para o andar `floor` e gera um layout novo.
    ///
    /// Prende `floor` em 1..=100, atualiza o andar mais fundo alcançado (`mine_deepest`, que
    /// libera destinos do elevador), sorteia `mine_seed` com o RNG do jogo (`rand_u32`), zera
    /// os blocos quebrados e gera o andar. Põe o jogador logo abaixo do elevador, virado para
    /// baixo, com som de porta e um toast (na primeira chegada a um múltiplo de 5, o toast
    /// anuncia o elevador).
    /// Chamada ao entrar pela caverna (andar 1), ao pisar na escada (andar + 1), pelo elevador
    /// (`travel_mine`) e por código do HD-2D (`persistence.rs`, `showcase.rs`).
    pub fn enter_mine_floor(&mut self, floor: u16) {
        self.mine_floor = floor.clamp(1, MINE_FLOORS);
        // O aviso "elevador liberado" só vale na primeira chegada ao andar (antes repetia a
        // cada visita; AUD-14).
        let first_visit = self.mine_floor > self.mine_deepest;
        self.mine_deepest = self.mine_deepest.max(self.mine_floor);
        self.mine_seed = self.rand_u32();
        self.mine_broken = 0;
        self.generate_mine_floor();
        self.map = MapId::Mine;
        self.px = 3.5 * 16.0;
        self.py = 4.4 * 16.0;
        self.pdir = 0;
        self.push_sfx(SFX_DOOR);
        if self.mine_floor.is_multiple_of(5) && first_visit {
            self.show_toast(&format!(
                "Andar {} descoberto! Elevador liberado.",
                self.mine_floor
            ));
        } else {
            self.show_toast(&format!(
                "Andar {} · {}. Quebre rochas para abrir a escada!",
                self.mine_floor,
                mine_biome(self.mine_floor)
            ));
        }
    }

    /// Sai da mina para a montanha, no tile (24.5, 12.5), virado para a esquerda. Não muda
    /// andar, semente nem `mine_deepest`. Chamada ao pisar no elevador e por `travel_mine(0)`.
    pub fn leave_mine(&mut self) {
        self.map = MapId::Mountain;
        self.px = 24.5 * 16.0;
        self.py = 12.5 * 16.0;
        self.pdir = 2;
        self.push_sfx(SFX_DOOR);
        self.show_toast("De volta à Montanha da Mina.");
    }

    /// Usa o elevador: vai para o andar `floor`, ou sai da mina com `floor == 0`.
    ///
    /// Só funciona na mina ou na montanha. Destinos válidos: o andar 1 e os múltiplos de 5,
    /// desde que já alcançados (`<= mine_deepest`) e `<= MINE_FLOORS`; fora disso toca o som de
    /// erro e devolve `false`. `floor == 0` só vale dentro da mina. Chamada pela tela do
    /// elevador dos dois frontends (no 2D, pela exportação `mine_travel`).
    pub fn travel_mine(&mut self, floor: u16) -> bool {
        if self.map != MapId::Mine && self.map != MapId::Mountain {
            return false;
        }
        if floor == 0 {
            if self.map == MapId::Mine {
                self.leave_mine();
                return true;
            }
            return false;
        }
        if floor > self.mine_deepest
            || floor > MINE_FLOORS
            || (floor != 1 && !floor.is_multiple_of(5))
        {
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.enter_mine_floor(floor);
        true
    }

    /// Golpe de picareta no tile `(tx, ty)` da mina.
    ///
    /// Devolve `false` se não está na mina ou se o tile não é minerável (rocha, minério, gema ou
    /// cristal), e o chamador pode tentar outra ação. Devolve `true` quando o golpe "consumiu" a
    /// ação, mesmo sem quebrar nada (mochila cheia, sem energia, rocha só rachou).
    ///
    /// Algoritmo:
    ///
    /// 1. decide o item: rocha → pedra; minério → ferro do andar 26 em diante, senão minério;
    ///    gema → gema; cristal → cristal;
    /// 2. recusa se não há lugar para o item (nem pilha dele nem espaço vazio) ou se falta
    ///    energia (custo 2, ou 1 com o bônus de vigor);
    /// 3. aplica dano: `força = 1 + (picareta >= nível 3) + (picareta >= nível 5)`, de 1 a 3,
    ///    contra a resistência 1 (rocha), 2 (minério) ou 3 (gema e cristal). O dano acumula em
    ///    `mine_damage` entre golpes;
    /// 4. ao quebrar: o tile vira chão, conta para a escada (`mine_broken`) e rende `1 + extras`
    ///    (Olho de Garimpeiro: 25% de +1 em minério; Lapidação: 1/3 de +1 em gema e cristal;
    ///    bônus de mineração do ensopado: +1 em minério) e XP de Mineração (6 por rocha, 12 por
    ///    veio);
    /// 5. se a contagem chegou a `mine_stairs_needed()`, troca a escada lacrada pela aberta.
    ///
    /// Efeitos colaterais: energia, partículas, sons, toasts e `swing_timer` (a animação do
    /// golpe). Os sorteios dos nós só consomem o RNG quando o nó está desbloqueado (o `&&` para
    /// na primeira condição falsa). Chamada por `Game::interact`, `Game::use_active_item` e pela
    /// cena da mina do HD-2D.
    pub fn mine_hit(&mut self, tx: i32, ty: i32) -> bool {
        if self.map != MapId::Mine
            || tx < 1
            || ty < 1
            || tx >= MINE_W as i32 - 1
            || ty >= MINE_H as i32 - 1
        {
            return false;
        }
        let idx = ty as usize * MINE_W + tx as usize;
        let tile = self.mine_tiles[idx];
        if !(tiles::ROCK..=tiles::CRYSTAL_VEIN).contains(&tile) {
            return false;
        }
        // A guarda `if` no braço do minério escolhe ferro nos andares fundos.
        let item = match tile {
            tiles::ROCK => ITEM_STONE,
            tiles::ORE_VEIN if self.mine_floor >= 26 => ITEM_IRON,
            tiles::ORE_VEIN => ITEM_ORE,
            tiles::GEM_VEIN => ITEM_GEM,
            _ => ITEM_CRYSTAL,
        };
        // Validar antes de efetivar: sem espaço para o maior rendimento possível (3 peças), o
        // golpe nem acontece, e nenhuma energia é gasta.
        if !self.can_add(item, 3) {
            self.show_toast("Mochila cheia! Guarde ou venda itens antes de minerar.");
            self.push_sfx(SFX_ERROR);
            return true;
        }
        let cost = if self.buff_active(crate::cooking::BUFF_VIGOR) {
            1
        } else {
            2
        };
        if self.energy < cost {
            self.show_toast("Sem energia para minerar! Coma algo ou descanse.");
            self.push_sfx(SFX_ERROR);
            return true;
        }
        // Dano por golpe: `u8::from(bool)` vale 1 ou 0, então cada limiar de nível da picareta
        // (`tool_levels[3]`) soma 1, sem `if`.
        let strength = 1 + u8::from(self.tool_levels[3] >= 3) + u8::from(self.tool_levels[3] >= 5);
        // Dano total necessário para quebrar o bloco.
        let toughness = match tile {
            tiles::ROCK => 1,
            tiles::ORE_VEIN => 2,
            _ => 3,
        };
        self.mine_damage[idx] = self.mine_damage[idx].saturating_add(strength);
        self.energy -= cost;
        self.swing_timer = 0.32;
        self.push_sfx(SFX_PICK);
        // Centro do tile, em pixels, para as partículas de poeira.
        let wx = (tx * 16 + 8) as f32;
        let wy = (ty * 16 + 8) as f32;
        self.spawn_particles(wx, wy, 7, hex(0xB9A4D4), 0);
        if self.mine_damage[idx] < toughness {
            self.show_toast("A rocha rachou! Mais um golpe de picareta.");
            return true;
        }
        self.mine_tiles[idx] = tiles::CAVE_FLOOR;
        self.mine_damage[idx] = 0;
        self.mine_broken = self.mine_broken.saturating_add(1);
        // Peça extra dos nós de Mineração (`tile >= GEM_VEIN` cobre gema e cristal).
        let extra = if (tile == tiles::ORE_VEIN
            && self.has_node(NODE_PROSPECTOR_EYE)
            && self.rand_u32().is_multiple_of(4))
            || (tile >= tiles::GEM_VEIN
                && self.has_node(NODE_LAPIDARY)
                && self.rand_u32().is_multiple_of(3))
        {
            1
        } else {
            0
        };
        let amount =
            1 + extra + u16::from(tile == tiles::ORE_VEIN && self.buff_active(BUFF_MINING));
        self.add_item(item, amount);
        self.gain_skill_xp(SKILL_MINING, if tile == tiles::ROCK { 6 } else { 12 });
        if tile >= tiles::GEM_VEIN {
            self.push_sfx(SFX_COIN);
        }
        if self.mine_floor < MINE_FLOORS
            && self.mine_broken >= self.mine_stairs_needed()
            && self.mine_tiles[MINE_STAIRS.1 * MINE_W + MINE_STAIRS.0] == tiles::STAIRS_SEALED
        {
            self.mine_tiles[MINE_STAIRS.1 * MINE_W + MINE_STAIRS.0] = tiles::STAIRS_OPEN;
            self.push_sfx(SFX_UPGRADE);
            self.show_toast(&format!(
                "Escada revelada! Vá até o sudeste do andar {}.",
                self.mine_floor
            ));
        } else {
            self.show_toast(&format!(
                "+{} {} · {}/{} rochas para a escada",
                amount,
                item_name(item),
                self.mine_broken.min(self.mine_stairs_needed()),
                self.mine_stairs_needed()
            ));
        }
        true
    }

    /// Interação (tecla E / clique) com o tile `(tx, ty)` da mina; devolve `true` se havia algo
    /// com que interagir.
    ///
    /// * **baú**: se houver espaço, marca o bit do andar em `mine_chests`, vira chão e dá 2 gemas
    ///   (2 cristais do andar 50 em diante), `100 + 20 × andar` de ouro, +30 de energia (até o
    ///   máximo) e 40 XP de Mineração;
    /// * **cogumelo**: vai para a mochila, se couber, e o tile vira chão;
    /// * **escada lacrada**: só informa quantos blocos faltam (`faltam/necessários`);
    /// * qualquer outro tile: `false`.
    ///
    /// Um `CHEST` só existe em andares múltiplos de 10: a geração garante e a leitura do save
    /// recusa outros (AUD-02). Mesmo assim o bit é calculado com `checked_sub`, porque num andar
    /// abaixo de 10 `mine_floor / 10 - 1` estouraria (pânico em debug, deslocamento inválido em
    /// release): um baú fora de lugar vira chão e não dá recompensa.
    pub fn mine_interact_tile(&mut self, tx: i32, ty: i32) -> bool {
        if self.map != MapId::Mine || tx < 0 || ty < 0 || tx >= MINE_W as i32 || ty >= MINE_H as i32
        {
            return false;
        }
        let idx = ty as usize * MINE_W + tx as usize;
        match self.mine_tiles[idx] {
            tiles::CHEST => {
                // O mesmo bit de `generate_mine_floor`: aceso, o baú não volta a aparecer.
                let milestone = self.mine_floor.is_multiple_of(10);
                let Some(shift) = (self.mine_floor / 10).checked_sub(1).filter(|_| milestone)
                else {
                    self.mine_tiles[idx] = tiles::CAVE_FLOOR;
                    return false;
                };
                let bit = 1 << shift;
                let item = if self.mine_floor >= 50 {
                    ITEM_CRYSTAL
                } else {
                    ITEM_GEM
                };
                // As gemas entram primeiro: sem espaço, o baú continua fechado.
                if !self.add_item(item, 2) {
                    self.show_toast("Mochila cheia! Volte ao baú depois de liberar espaço.");
                    return true;
                }
                self.mine_chests |= bit;
                self.mine_tiles[idx] = tiles::CAVE_FLOOR;
                // Ouro do baú: 100 mais 20 por andar (300 no andar 10, 2100 no andar 100).
                let bonus = 100 + self.mine_floor as u32 * 20;
                self.gold = self.gold.saturating_add(bonus);
                self.energy = (self.energy + 30).min(self.max_energy);
                self.gain_skill_xp(SKILL_MINING, 40);
                self.push_sfx(SFX_UPGRADE);
                self.show_toast(&format!(
                    "Baú do andar {}: 2 {} + {}g + 30 energia!",
                    self.mine_floor,
                    item_name(item),
                    bonus
                ));
                true
            }
            tiles::MUSHROOM => {
                if self.add_item(ITEM_CAVE_MUSHROOM, 1) {
                    self.mine_tiles[idx] = tiles::CAVE_FLOOR;
                    self.push_sfx(SFX_COIN);
                    self.show_toast("Cogumelo Luminoso coletado! Recupera energia.");
                } else {
                    self.show_toast("Mochila cheia!");
                }
                true
            }
            tiles::STAIRS_SEALED => {
                self.show_toast(&format!(
                    "Faltam {} de {} rochas para revelar a escada.",
                    self.mine_stairs_needed() - self.mine_broken.min(self.mine_stairs_needed()),
                    self.mine_stairs_needed()
                ));
                true
            }
            _ => false,
        }
    }
}

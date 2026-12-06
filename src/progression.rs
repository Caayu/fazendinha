//! Progressão do jogador: XP e níveis por habilidade, árvore de habilidades, estruturas
//! fabricadas (espantalho e irrigadores), decorações e reforma da casa.
//!
//! Peças principais:
//!
//! * **Habilidades** (`SKILL_*`): quatro trilhas de XP em `Game::skill_xp`. Cada nível ganho dá
//!   1 ponto (`Game::skill_points`), gasto em nós da árvore. O nível nunca é guardado: é sempre
//!   recalculado do XP (`level_for_xp`).
//! * **Árvore** (`NODES`): 11 nós; cada um exige um nível mínimo na sua habilidade e, às vezes,
//!   um nó anterior. Os desbloqueios ficam num bitmask `u16` (`Game::skill_unlocks`), e cada
//!   regra que depende de um nó pergunta `Game::has_node`.
//! * **Fabricação** (`RECIPES`): três estruturas liberadas por nós de Cultivo, feitas com
//!   materiais e instaladas na fazenda (`PlacedStructure`).
//! * **Decorações** (`decor_offer`, `PlacedDecoration`): compradas com ouro e colocadas na
//!   fazenda (caminho, cerca) ou dentro da casa (tapete, mesa, vaso, luminária).
//!
//! Estruturas e decorações vivem em dois lugares sincronizados: a lista no `Game`
//! (`structures`, `decorations`, que vai para o save) e o tile correspondente no grid
//! (`tiles::SCARECROW + kind`, `tiles::DECOR_PATH + kind`), que é o que a colisão e os
//! renderizadores enxergam. Toda função de colocar ou recolher atualiza os dois.
//!
//! Quem chama: a UI dos dois frontends (`wasm_api.rs`, `crates/cozy_hd2d/src/ui/screens.rs`)
//! para comprar, desbloquear e fabricar; `Game::use_active_item` para colocar; a picareta
//! (`Game::apply_tool_on_tile`) para recolher; `Game::advance_day` para os irrigadores. As
//! fontes de XP estão na lavoura, na pesca, na cozinha e na mina.
//!
//! Ordem sugerida de leitura: constantes e tabelas, `xp_for_level`/`level_for_xp`,
//! `gain_skill_xp` e `unlock_node`, depois `craft_recipe` → `place_structure` →
//! `water_with_sprinklers`, e por fim as decorações.

use crate::tiles::{self, obstacle};
use crate::types::*;
use crate::world::{Game, FARM_H, FARM_W, INDOOR_H, INDOOR_W, SFX_ERROR, SFX_UPGRADE};

/// Número de habilidades: tamanho de `Game::skill_xp` e de `SKILL_NAMES`.
pub const SKILL_COUNT: usize = 4;
/// Nomes de exibição das habilidades, na ordem dos índices `SKILL_*`.
pub const SKILL_NAMES: [&str; SKILL_COUNT] = ["Cultivo", "Pesca", "Culinária", "Mineração"];

/// Índices das habilidades em `Game::skill_xp` e `SKILL_NAMES` (a ordem também é a do save).
///
/// Cultivo: XP ao colher (14 + 4 por unidade colhida).
pub const SKILL_FARMING: usize = 0;
/// Pesca: XP ao pegar um peixe (20 + 30 × dificuldade).
pub const SKILL_FISHING: usize = 1;
/// Culinária: 20 XP por prato preparado.
pub const SKILL_COOKING: usize = 2;
/// Mineração: 6 XP por rocha, 12 por veio e 40 por baú de marco.
pub const SKILL_MINING: usize = 3;

/// Índices dos nós em `NODES`; o nó `i` desbloqueado acende o bit `1 << i` de
/// `Game::skill_unlocks`.
///
/// Guardião da Horta (Cultivo 2): libera a receita do espantalho.
pub const NODE_SCARECROW: usize = 0;
/// Irrigação Simples (Cultivo 3, requer o espantalho): libera o irrigador.
pub const NODE_SPRINKLER: usize = 1;
/// Mãos de Colheita (Cultivo 4, requer o espantalho): +1 unidade em toda colheita.
pub const NODE_HARVEST_HANDS: usize = 2;
/// Irrigação Avançada (Cultivo 5, requer o irrigador): libera o irrigador avançado.
pub const NODE_SPRINKLER_PLUS: usize = 3;
/// Mão Firme (Pesca 2): barra de captura de 0,30 para 0,39 da coluna.
pub const NODE_STEADY_HAND: usize = 4;
/// Caçador de Tesouros (Pesca 3, requer Mão Firme): baú em 60% dos lances, em vez de 35%.
pub const NODE_TREASURE_HUNTER: usize = 5;
/// Pescador Generoso (Pesca 5, requer Caçador de Tesouros): 20% de chance de um segundo peixe.
pub const NODE_GENEROUS_ANGLER: usize = 6;
/// Tempero de Mestre (Culinária 2): +60 minutos de jogo em cada bônus de prato.
pub const NODE_MASTER_SEASONING: usize = 7;
/// Olho de Garimpeiro (Mineração 2): 25% de chance de +1 item nos veios de minério.
pub const NODE_PROSPECTOR_EYE: usize = 8;
/// Eco da Montanha (Mineração 3, requer Olho de Garimpeiro): a escada abre com 4 rochas, não 7.
pub const NODE_MOUNTAIN_ECHO: usize = 9;
/// Lapidação (Mineração 5, requer Eco da Montanha): 1/3 de chance de +1 em gemas e cristais.
pub const NODE_LAPIDARY: usize = 10;

/// Um nó da árvore de habilidades: requisitos e textos.
pub struct SkillNode {
    /// Habilidade a que o nó pertence (`SKILL_*`).
    pub skill: usize,
    /// Nível mínimo nessa habilidade para desbloquear.
    pub level: u8,
    /// Nó (índice em `NODES`) que precisa estar desbloqueado antes, se houver.
    pub prerequisite: Option<usize>,
    /// Nome de exibição.
    pub name: &'static str,
    /// Texto de interface. O efeito real fica onde o nó é consultado (`Game::has_node`).
    pub description: &'static str,
}

/// A árvore inteira, indexada pelos `NODE_*`. Como `skill_unlocks` é `u16`, cabem no máximo
/// 16 nós.
///
/// ```text
/// Cultivo:    Guardião da Horta (2) ─┬─ Irrigação Simples (3) ── Irrigação Avançada (5)
///                                    └─ Mãos de Colheita (4)
/// Pesca:      Mão Firme (2) ── Caçador de Tesouros (3) ── Pescador Generoso (5)
/// Culinária:  Tempero de Mestre (2)
/// Mineração:  Olho de Garimpeiro (2) ── Eco da Montanha (3) ── Lapidação (5)
/// ```
pub const NODES: [SkillNode; 11] = [
    SkillNode {
        skill: SKILL_FARMING,
        level: 2,
        prerequisite: None,
        name: "Guardião da Horta",
        description: "Libera o espantalho: colheitas próximas rendem +1 unidade.",
    },
    SkillNode {
        skill: SKILL_FARMING,
        level: 3,
        prerequisite: Some(NODE_SCARECROW),
        name: "Irrigação Simples",
        description: "Libera o irrigador que rega os 8 espaços ao redor toda manhã.",
    },
    SkillNode {
        skill: SKILL_FARMING,
        level: 4,
        prerequisite: Some(NODE_SCARECROW),
        name: "Mãos de Colheita",
        description: "Toda colheita rende +1 unidade adicional.",
    },
    SkillNode {
        skill: SKILL_FARMING,
        level: 5,
        prerequisite: Some(NODE_SPRINKLER),
        name: "Irrigação Avançada",
        description: "Libera o irrigador avançado que rega uma área de 5×5.",
    },
    SkillNode {
        skill: SKILL_FISHING,
        level: 2,
        prerequisite: None,
        name: "Mão Firme",
        description: "Aumenta a barra de captura no minijogo de pesca.",
    },
    SkillNode {
        skill: SKILL_FISHING,
        level: 3,
        prerequisite: Some(NODE_STEADY_HAND),
        name: "Caçador de Tesouros",
        description: "Aumenta a chance de encontrar baús ao pescar.",
    },
    SkillNode {
        skill: SKILL_FISHING,
        level: 5,
        prerequisite: Some(NODE_TREASURE_HUNTER),
        name: "Pescador Generoso",
        description: "Uma captura pode render um segundo peixe.",
    },
    SkillNode {
        skill: SKILL_COOKING,
        level: 2,
        prerequisite: None,
        name: "Tempero de Mestre",
        description: "Bônus dos pratos duram mais 60 minutos.",
    },
    SkillNode {
        skill: SKILL_MINING,
        level: 2,
        prerequisite: None,
        name: "Olho de Garimpeiro",
        description: "Veios de minério podem render uma peça extra.",
    },
    SkillNode {
        skill: SKILL_MINING,
        level: 3,
        prerequisite: Some(NODE_PROSPECTOR_EYE),
        name: "Eco da Montanha",
        description: "Encontre a escada após quebrar menos rochas.",
    },
    SkillNode {
        skill: SKILL_MINING,
        level: 5,
        prerequisite: Some(NODE_MOUNTAIN_ECHO),
        name: "Lapidação",
        description: "Gemas e cristais podem render uma segunda peça.",
    },
];

/// Receita de fabricação de uma estrutura.
pub struct Recipe {
    /// Item produzido (`ITEM_SCARECROW`, `ITEM_SPRINKLER` ou `ITEM_SPRINKLER_PLUS`).
    pub item: u16,
    /// Nó da árvore que libera a receita (`NODE_*`).
    pub node: usize,
    /// Até 3 materiais `(item, quantidade)`; `(0, 0)` marca uma posição sem uso.
    pub costs: [(u16, u16); 3],
    /// Nome usado no toast de sucesso.
    pub name: &'static str,
}

/// As três estruturas fabricáveis, na mesma ordem de `PlacedStructure::kind`. O irrigador
/// avançado consome um irrigador simples como material.
pub const RECIPES: [Recipe; 3] = [
    Recipe {
        item: ITEM_SCARECROW,
        node: NODE_SCARECROW,
        costs: [(ITEM_WOOD, 12), (ITEM_FODDER, 5), (0, 0)],
        name: "Espantalho",
    },
    Recipe {
        item: ITEM_SPRINKLER,
        node: NODE_SPRINKLER,
        costs: [(ITEM_STONE, 8), (ITEM_ORE, 3), (0, 0)],
        name: "Irrigador",
    },
    Recipe {
        item: ITEM_SPRINKLER_PLUS,
        node: NODE_SPRINKLER_PLUS,
        costs: [(ITEM_SPRINKLER, 1), (ITEM_STONE, 10), (ITEM_ORE, 5)],
        name: "Irrigador Avançado",
    },
];

/// Uma estrutura instalada na fazenda (`Game::structures`, no máximo 64).
///
/// Só existem na fazenda, por isso não há campo de mapa. Vai para o save (linha `STRUCTS`).
#[derive(Clone, Copy)]
pub struct PlacedStructure {
    /// Coluna do tile (0..`FARM_W`).
    pub x: u8,
    /// Linha do tile (0..`FARM_H`).
    pub y: u8,
    /// 0 espantalho, 1 irrigador, 2 irrigador avançado: o mesmo que `item - ITEM_SCARECROW` e
    /// `tile - tiles::SCARECROW`.
    pub kind: u8,
}

/// Uma decoração colocada (`Game::decorations`, no máximo 160). Vai para o save (`DECOR`).
#[derive(Clone, Copy)]
pub struct PlacedDecoration {
    /// `Farm` para caminho e cerca (kinds 0 e 1); `Farmhouse` para os demais.
    pub map: MapId,
    /// Coluna do tile no mapa da decoração.
    pub x: u8,
    /// Linha do tile no mapa da decoração.
    pub y: u8,
    /// 0 caminho, 1 cerca, 2 tapete, 3 mesa, 4 vaso de flores, 5 luminária: o mesmo que
    /// `item - ITEM_STONE_PATH` e `tile - tiles::DECOR_PATH`.
    pub kind: u8,
}

/// Oferta da loja para uma decoração: `(preço em ouro, peças entregues)`, ou `None` se o item
/// não é decoração. Caminho e cerca vêm em pacotes (5 e 3 peças pelo preço indicado).
pub fn decor_offer(item: u16) -> Option<(u32, u16)> {
    match item {
        ITEM_STONE_PATH => Some((35, 5)),
        ITEM_GARDEN_FENCE => Some((45, 3)),
        ITEM_RUG => Some((120, 1)),
        ITEM_TABLE => Some((180, 1)),
        ITEM_POTTED_FLOWER => Some((95, 1)),
        ITEM_LAMP => Some((150, 1)),
        _ => None,
    }
}

/// XP total acumulado necessário para estar no nível `level` (nível 1 = 0 XP).
///
/// Fórmula, com `n = level - 1`:
///
/// ```text
/// xp(level) = 25 · n · (n + 1)  =  50 · (1 + 2 + … + n)
///
/// nível:  1   2    3    4    5    6     7     8     9     10
/// XP:     0  50  150  300  500  750  1050  1400  1800  2250
/// ```
///
/// O degrau do nível `L` para `L + 1` custa `xp(L+1) - xp(L) = 50 · L`: cada nível pede 50 XP
/// a mais que o anterior (o total cresce de forma quadrática, o degrau de forma linear). Trocar
/// o 25 encarece ou barateia todos os níveis na mesma proporção. `saturating_sub` faz
/// `level = 0` valer como nível 1 em vez de estourar. O save limita o XP lido a
/// `xp_for_level(10)`, e a UI usa esta função para desenhar a barra de progresso.
pub fn xp_for_level(level: u8) -> u32 {
    let n = level.saturating_sub(1) as u32;
    25 * n * (n + 1)
}

/// Nível (1..=10) correspondente a um total de XP: o inverso de `xp_for_level`.
///
/// Começa no nível 1 e sobe enquanto o XP alcança o limiar do nível seguinte, parando no teto
/// 10: no máximo 9 iterações, então custo constante na prática. A alternativa seria inverter a
/// fórmula, `nível = 1 + ⌊(√(1 + 4·xp/25) - 1) / 2⌋`, mas o laço é exato com inteiros e
/// dispensa ponto flutuante.
pub fn level_for_xp(xp: u32) -> u8 {
    let mut level = 1;
    while level < 10 && xp >= xp_for_level(level + 1) {
        level += 1;
    }
    level
}

/// Métodos de progressão do `Game`: loja de decorações, casa, habilidades, fabricação e
/// estruturas.
/// Preço em ouro da próxima reforma da casa a partir do nível `level`: 300 (0 → 1), 800 (1 → 2);
/// `None` no nível máximo. Fonte única para `Game::upgrade_house` e para as telas dos dois
/// frontends (AUD-15).
pub fn house_upgrade_price(level: u8) -> Option<u32> {
    match level {
        0 => Some(300),
        1 => Some(800),
        _ => None,
    }
}

impl Game {
    /// Compra uma decoração: debita o ouro e põe as peças na mochila.
    ///
    /// `item` é um id de decoração (`ITEM_STONE_PATH..=ITEM_LAMP`). A ordem nunca deixa o
    /// jogador perder nada: confere o ouro, tenta guardar as peças e só então cobra. Sem ouro ou
    /// sem espaço: toast, som de erro e `false`, sem efeito; item que não é decoração: `false`
    /// silencioso. Chamada pela loja dos dois frontends.
    pub fn buy_decoration(&mut self, item: u16) -> bool {
        let Some((price, count)) = decor_offer(item) else {
            return false;
        };
        if self.gold < price {
            self.show_toast("Ouro insuficiente para essa decoração.");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        if !self.add_item(item, count) {
            self.show_toast("Mochila cheia para receber a decoração.");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.gold -= price;
        self.push_sfx(SFX_UPGRADE);
        self.show_toast(&format!(
            "{} comprado! Equipe pela mochila e coloque no lugar desejado.",
            item_name(item)
        ));
        true
    }

    /// Reforma a fachada da casa pelo preço de `house_upgrade_price` (300 e depois 800 de ouro).
    /// No nível 2 (o máximo) devolve `false`. Só muda a aparência: os renderizadores leem
    /// `Game::house_level`.
    pub fn upgrade_house(&mut self) -> bool {
        let Some(price) = house_upgrade_price(self.house_level) else {
            return false;
        };
        if self.gold < price {
            self.show_toast("Ouro insuficiente para reformar a casa.");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.gold -= price;
        self.house_level += 1;
        self.push_sfx(SFX_UPGRADE);
        self.show_toast("Casa reformada! A fachada ganhou novos detalhes.");
        true
    }

    /// Minutos de bônus que uma refeição com `base` minutos dá a este jogador: `base`, mais 60
    /// com o nó "Tempero de Mestre" (`NODE_MASTER_SEASONING`). Fonte única para a regra
    /// (`eat`) e para o cartão da cozinha do HD-2D, que antes repetia a soma (AUD-15).
    pub fn meal_buff_minutes(&self, base: f32) -> f32 {
        base + if self.has_node(NODE_MASTER_SEASONING) {
            60.0
        } else {
            0.0
        }
    }

    /// Escolhe a cor do telhado (`style` de 0 a 2), de graça. Estilos fora da faixa devolvem
    /// `false` sem mudar nada.
    pub fn set_house_style(&mut self, style: u8) -> bool {
        if style > 2 {
            return false;
        }
        self.house_style = style;
        self.push_sfx(SFX_UPGRADE);
        self.show_toast("Nova cor aplicada ao telhado da casa!");
        true
    }

    /// Coloca a decoração que está na mão no tile `(tx, ty)` do mapa atual.
    ///
    /// Regras, na ordem em que são checadas (qualquer falha: toast, som de erro e `false`):
    ///
    /// 1. o item selecionado precisa ser decoração; `kind = item - ITEM_STONE_PATH`;
    /// 2. caminho e cerca (`kind <= 1`) só na fazenda; os demais só dentro da casa;
    /// 3. longe da borda (uma coluna de cada lado, uma linha em cima e duas embaixo, onde fica a
    ///    porta nos interiores);
    /// 4. a até 2 tiles do jogador em cada eixo (um quadrado 5×5, distância de Chebyshev) e fora
    ///    do tile dele; no máximo 160 decorações no total;
    /// 5. nenhum morador (caixa de ±13 px) nem animal (±15 px) em cima do tile;
    /// 6. chão livre: na fazenda, grama sem arado, planta ou obstáculo; na casa, assoalho.
    ///
    /// Efeito: consome 1 peça, registra em `decorations` e troca o tile por
    /// `tiles::DECOR_PATH + kind` (em `farm_tiles` ou em `indoor_tiles[0]`, a casa). Chamada por
    /// `Game::use_active_item`.
    pub fn place_decoration(&mut self, tx: i32, ty: i32) -> bool {
        let item = self.inv[self.selected_slot].item;
        if !(ITEM_STONE_PATH..=ITEM_LAMP).contains(&item) {
            return false;
        }
        let kind = (item - ITEM_STONE_PATH) as u8;
        let valid_map = if kind <= 1 {
            self.map == MapId::Farm
        } else {
            self.map == MapId::Farmhouse
        };
        let (w, h) = if kind <= 1 {
            (FARM_W as i32, FARM_H as i32)
        } else {
            (INDOOR_W as i32, INDOOR_H as i32)
        };
        // Tile do jogador (`>> 4` divide por 16).
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        if !valid_map
            || tx < 1
            || ty < 1
            || tx >= w - 1
            || ty >= h - 2
            || (tx - ptx).abs() > 2
            || (ty - pty).abs() > 2
            || (tx == ptx && ty == pty)
            || self.decorations.len() >= 160
        {
            self.show_toast(if kind <= 1 {
                "Coloque na grama livre, perto de você."
            } else {
                "Coloque no chão livre da casa, perto de você."
            });
            self.push_sfx(SFX_ERROR);
            return false;
        }
        // Centro do tile alvo, em pixels. Animais guardam o canto do sprite, daí o `+ 8.0`.
        let (cx, cy) = (tx as f32 * 16.0 + 8.0, ty as f32 * 16.0 + 8.0);
        if self
            .npcs
            .iter()
            .any(|n| n.map == self.map && (n.x - cx).abs() < 13.0 && (n.y - cy).abs() < 13.0)
            || self.animals.iter().any(|a| {
                a.map == self.map && (a.x + 8.0 - cx).abs() < 15.0 && (a.y + 8.0 - cy).abs() < 15.0
            })
        {
            self.show_toast("Há um personagem ou animal nesse espaço.");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        let base = self.get_tile(self.map, tx, ty);
        let free = if kind <= 1 {
            let plot = self.farm_plots[ty as usize * FARM_W + tx as usize];
            base == tiles::GRASS
                && !plot.tilled
                && !plot.has_crop
                && plot.obstacle == obstacle::NONE
        } else {
            base == tiles::WOOD_FLOOR
        };
        if !free {
            self.show_toast("Espaço ocupado. Escolha um chão livre.");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.consume_slot(self.selected_slot, 1);
        self.decorations.push(PlacedDecoration {
            map: self.map,
            x: tx as u8,
            y: ty as u8,
            kind,
        });
        if kind <= 1 {
            self.farm_tiles[ty as usize * FARM_W + tx as usize] = tiles::DECOR_PATH + kind;
        } else {
            self.indoor_tiles[0][ty as usize * INDOOR_W + tx as usize] = tiles::DECOR_PATH + kind;
        }
        self.push_sfx(SFX_UPGRADE);
        self.show_toast("Decoração colocada! Use a picareta para recolher.");
        true
    }

    /// Recolhe para a mochila a decoração do tile `(tx, ty)` do mapa atual (golpe de picareta).
    ///
    /// Devolve `false` se não há decoração ali, e a picareta segue com o efeito normal. Com a
    /// mochila cheia, avisa e devolve `true` sem mudar nada: aqui `true` quer dizer "a ação foi
    /// consumida", não "deu certo". Ao recolher, o tile volta a grama (fazenda) ou assoalho
    /// (casa). Chamada por `Game::apply_tool_on_tile`.
    pub fn retrieve_decoration(&mut self, tx: i32, ty: i32) -> bool {
        let Some(pos) = self
            .decorations
            .iter()
            .position(|d| d.map == self.map && d.x as i32 == tx && d.y as i32 == ty)
        else {
            return false;
        };
        let decor = self.decorations[pos];
        if !self.add_item(ITEM_STONE_PATH + decor.kind as u16, 1) {
            self.show_toast("Mochila cheia para recolher a decoração.");
            return true;
        }
        self.decorations.remove(pos);
        if decor.map == MapId::Farm {
            self.farm_tiles[ty as usize * FARM_W + tx as usize] = tiles::GRASS;
        } else {
            self.indoor_tiles[0][ty as usize * INDOOR_W + tx as usize] = tiles::WOOD_FLOOR;
        }
        self.show_toast("Decoração recolhida com a picareta.");
        true
    }

    /// Nível atual (1..=10) da habilidade `skill`, calculado do XP a cada chamada. Índices
    /// inválidos valem nível 1 (`get` devolve `None` em vez de entrar em pânico).
    pub fn skill_level(&self, skill: usize) -> u8 {
        self.skill_xp
            .get(skill)
            .copied()
            .map(level_for_xp)
            .unwrap_or(1)
    }

    /// Se o nó `node` está desbloqueado (bit `1 << node` de `skill_unlocks`).
    ///
    /// Checa `node < NODES.len()` antes do deslocamento: num `u16`, `1 << 16` ou mais estoura
    /// (pânico em build de debug). O `&&` só avalia o deslocamento se o índice for válido.
    pub fn has_node(&self, node: usize) -> bool {
        node < NODES.len() && self.skill_unlocks & (1 << node) != 0
    }

    /// Soma `amount` de XP à habilidade `skill` e concede pontos pelos níveis ganhos.
    ///
    /// Pode subir vários níveis de uma vez (150 XP de uma vez levam do nível 1 ao 3 e dão 2
    /// pontos). Ao subir, toca `SFX_UPGRADE` e mostra um toast. O XP soma com saturação (nunca
    /// estoura o `u32`); passando de 2250 o nível fica em 10 e não rende mais pontos. Chamada pela
    /// colheita, pela pesca, por `cook_recipe` e pela mina (`mine_hit` e baús).
    pub fn gain_skill_xp(&mut self, skill: usize, amount: u32) {
        // Índice inválido (indexar `skill_xp` daria pânico) ou nada a somar: não faz nada. Toda
        // fonte de XP passa por aqui, inclusive cozinhar no fogão (XP de Culinária).
        if skill >= SKILL_COUNT || amount == 0 {
            return;
        }
        let before = self.skill_level(skill);
        self.skill_xp[skill] = self.skill_xp[skill].saturating_add(amount);
        let after = self.skill_level(skill);
        if after > before {
            self.skill_points = self.skill_points.saturating_add((after - before) as u16);
            self.push_sfx(SFX_UPGRADE);
            self.show_toast(&format!(
                "{} nível {}! +{} ponto(s) de habilidade",
                SKILL_NAMES[skill],
                after,
                after - before
            ));
        }
    }

    /// Gasta 1 ponto de habilidade para desbloquear o nó `node`.
    ///
    /// Exige: o nó existe, ainda não foi desbloqueado, há ponto disponível, o nível da
    /// habilidade alcança `level` e o pré-requisito (se houver) já está desbloqueado.
    /// `Option::is_some_and` lê como "há pré-requisito *e* ele falta". Sucesso: acende o bit,
    /// som e toast, `true`. Falha: som de erro e `false`. Chamada pela tela de habilidades dos
    /// dois frontends.
    pub fn unlock_node(&mut self, node: usize) -> bool {
        let Some(def) = NODES.get(node) else {
            return false;
        };
        if self.has_node(node)
            || self.skill_points == 0
            || self.skill_level(def.skill) < def.level
            || def
                .prerequisite
                .is_some_and(|prereq| !self.has_node(prereq))
        {
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.skill_points -= 1;
        self.skill_unlocks |= 1 << node;
        self.push_sfx(SFX_UPGRADE);
        self.show_toast(&format!("Habilidade desbloqueada: {}!", def.name));
        true
    }

    /// Quantidade total de `item` na mochila, somando todos os espaços (O(`INV_SIZE`)). Usada
    /// para conferir ingredientes e materiais e pela UI. Soma em `u32` para não estourar.
    pub fn item_count(&self, item: u16) -> u32 {
        self.inv
            .iter()
            .filter(|slot| slot.item == item)
            .map(|slot| slot.count as u32)
            .sum()
    }

    /// Remove `count` unidades de `item`, varrendo os espaços em ordem e esvaziando os que
    /// zeram.
    ///
    /// Pressupõe que o chamador já conferiu que há o bastante (`item_count`); se não houver,
    /// remove o que existir sem avisar. Privada: só `craft_recipe` a usa.
    fn take_item(&mut self, item: u16, mut count: u16) {
        for slot in &mut self.inv {
            if slot.item != item {
                continue;
            }
            let taken = slot.count.min(count);
            slot.count -= taken;
            count -= taken;
            if slot.count == 0 {
                slot.item = ITEM_NONE;
            }
            if count == 0 {
                break;
            }
        }
    }

    /// Fabrica a estrutura `RECIPES[recipe]`: consome os materiais e entrega 1 item na mochila.
    ///
    /// Exige o nó da receita e todos os materiais. Usa o padrão *snapshot e rollback*: copia a
    /// mochila (`let before = self.inv;`, barato porque `[InvSlot; 24]` é `Copy`), consome, e se
    /// o produto não couber restaura a cópia, de modo que uma falha nunca perde material. Não dá
    /// XP. Chamada pela tela de fabricação dos dois frontends.
    pub fn craft_recipe(&mut self, recipe: usize) -> bool {
        let Some(def) = RECIPES.get(recipe) else {
            return false;
        };
        if !self.has_node(def.node)
            || def
                .costs
                .iter()
                .any(|&(item, qty)| item != 0 && self.item_count(item) < qty as u32)
        {
            self.push_sfx(SFX_ERROR);
            self.show_toast("Falta habilidade ou material para fabricar.");
            return false;
        }
        // Cópia da mochila para desfazer tudo se o produto não couber.
        let before = self.inv;
        for &(item, qty) in &def.costs {
            if item != 0 {
                self.take_item(item, qty);
            }
        }
        if !self.add_item(def.item, 1) {
            self.inv = before;
            self.push_sfx(SFX_ERROR);
            self.show_toast("Mochila cheia para receber a criação.");
            return false;
        }
        self.push_sfx(SFX_UPGRADE);
        self.show_toast(&format!("{} fabricado! Coloque na fazenda.", def.name));
        true
    }

    /// Instala a estrutura que está na mão (espantalho, irrigador ou irrigador avançado) no
    /// tile `(tx, ty)` da fazenda.
    ///
    /// Regras (qualquer falha: som de erro, toast e `false`): só na fazenda e longe da borda; a
    /// até 2 tiles do jogador em cada eixo e fora do tile dele; fora do pasto cercado (x 26..=40,
    /// y 3..=13, a mesma área onde a enxada não ara); no máximo 64 estruturas; nenhum morador ou
    /// animal em cima; e grama livre (sem arado, planta ou obstáculo).
    ///
    /// Ao instalar: consome o item, registra em `structures`, troca o tile por
    /// `tiles::SCARECROW + kind` (um tile sólido) e, se for irrigador, já rega os canteiros ao
    /// alcance (`water_with_sprinklers`) além da rega de toda manhã. Chamada por
    /// `Game::use_active_item`.
    pub fn place_structure(&mut self, tx: i32, ty: i32) -> bool {
        let held = self.inv[self.selected_slot].item;
        let kind = match held {
            ITEM_SCARECROW => 0,
            ITEM_SPRINKLER => 1,
            ITEM_SPRINKLER_PLUS => 2,
            _ => return false,
        };
        if self.map != MapId::Farm
            || tx < 1
            || ty < 1
            || tx >= FARM_W as i32 - 1
            || ty >= FARM_H as i32 - 1
            || (tx - ((self.px as i32) >> 4)).abs() > 2
            || (ty - ((self.py as i32) >> 4)).abs() > 2
            || (tx == ((self.px as i32) >> 4) && ty == ((self.py as i32) >> 4))
            || ((26..=40).contains(&tx) && (3..=13).contains(&ty))
            || self.structures.len() >= 64
        {
            self.push_sfx(SFX_ERROR);
            self.show_toast("Escolha um espaço livre perto de você, fora do pasto.");
            return false;
        }
        let (cx, cy) = (tx as f32 * 16.0 + 8.0, ty as f32 * 16.0 + 8.0);
        if self.npcs.iter().any(|npc| {
            npc.map == MapId::Farm && (npc.x - cx).abs() < 13.0 && (npc.y - cy).abs() < 13.0
        }) || self.animals.iter().any(|animal| {
            animal.map == MapId::Farm
                && (animal.x + 8.0 - cx).abs() < 15.0
                && (animal.y + 8.0 - cy).abs() < 15.0
        }) {
            self.push_sfx(SFX_ERROR);
            self.show_toast("Há um personagem ou animal nesse espaço.");
            return false;
        }
        let idx = ty as usize * FARM_W + tx as usize;
        let plot = self.farm_plots[idx];
        if self.farm_tiles[idx] != tiles::GRASS
            || plot.tilled
            || plot.has_crop
            || plot.obstacle != obstacle::NONE
        {
            self.push_sfx(SFX_ERROR);
            self.show_toast("Espaço ocupado. Coloque em grama livre.");
            return false;
        }
        self.consume_slot(self.selected_slot, 1);
        self.structures.push(PlacedStructure {
            x: tx as u8,
            y: ty as u8,
            kind,
        });
        self.farm_tiles[idx] = tiles::SCARECROW + kind;
        if kind > 0 {
            self.water_with_sprinklers();
        }
        self.push_sfx(SFX_UPGRADE);
        self.show_toast("Estrutura instalada na fazenda!");
        true
    }

    /// Recolhe para a mochila a estrutura do tile `(tx, ty)` da fazenda (golpe de picareta).
    ///
    /// Mesmo contrato de `retrieve_decoration`: `false` se não há estrutura ali; `true` com a
    /// mochila cheia (só avisa) ou ao recolher, quando o tile volta a ser grama. Chamada por
    /// `Game::apply_tool_on_tile`.
    pub fn retrieve_structure(&mut self, tx: i32, ty: i32) -> bool {
        let Some(pos) = self
            .structures
            .iter()
            .position(|s| s.x as i32 == tx && s.y as i32 == ty)
        else {
            return false;
        };
        let structure = self.structures[pos];
        let item = ITEM_SCARECROW + structure.kind as u16;
        if !self.add_item(item, 1) {
            self.show_toast("Mochila cheia para recolher a estrutura.");
            return true;
        }
        self.structures.remove(pos);
        self.farm_tiles[ty as usize * FARM_W + tx as usize] = tiles::GRASS;
        self.show_toast("Estrutura recolhida com a picareta.");
        true
    }

    /// Rega os canteiros arados ao alcance de cada irrigador.
    ///
    /// Para cada estrutura (espantalhos são pulados), percorre o quadrado de raio `r` em volta
    /// dela, com `r = 1` no irrigador simples (3×3: os 8 vizinhos) e `r = 2` no avançado (5×5),
    /// e marca `watered` nos canteiros arados; tiles fora do mapa são ignorados. Custo
    /// O(estruturas × (2r + 1)²), no máximo 64 × 25 visitas.
    ///
    /// Chamada por `Game::advance_day`, logo depois de a chuva (ou a falta dela) redefinir
    /// `watered`, e por `place_structure`.
    pub fn water_with_sprinklers(&mut self) {
        for structure in &self.structures {
            if structure.kind == 0 {
                continue;
            }
            // Raio do quadrado regado, em tiles.
            let radius = if structure.kind == 2 { 2 } else { 1 };
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let x = structure.x as i32 + dx;
                    let y = structure.y as i32 + dy;
                    if x < 0 || y < 0 || x >= FARM_W as i32 || y >= FARM_H as i32 {
                        continue;
                    }
                    let plot = &mut self.farm_plots[y as usize * FARM_W + x as usize];
                    if plot.tilled {
                        plot.watered = true;
                    }
                }
            }
        }
    }

    /// Se há um espantalho a até 3 tiles de `(tx, ty)` em cada eixo (um quadrado 7×7, distância
    /// de Chebyshev <= 3). Consultada na colheita para somar +1 unidade.
    pub fn scarecrow_near(&self, tx: i32, ty: i32) -> bool {
        self.structures
            .iter()
            .any(|s| s.kind == 0 && (s.x as i32 - tx).abs() <= 3 && (s.y as i32 - ty).abs() <= 3)
    }
}

/// Testes da progressão: níveis e pontos, fabricação/instalação/irrigação e decorações/reforma.
#[cfg(test)]
mod tests {
    use super::*;

    /// Fixa a curva de XP, os pontos ganhos por nível e que pré-requisitos e falta de pontos
    /// bloqueiam desbloqueios.
    #[test]
    fn levels_award_points_and_prerequisites_guard_unlocks() {
        let mut game = Game::new();
        // O nível 2 começa em 50 XP.
        assert_eq!(level_for_xp(49), 1);
        // 150 XP = nível 3 de Cultivo, 2 pontos; o nó 1 pede o nó 0 antes.
        game.gain_skill_xp(0, 150);
        assert_eq!(game.skill_level(0), 3);
        assert_eq!(game.skill_points, 2);
        assert!(!game.unlock_node(1));
        assert!(game.unlock_node(0));
        assert!(!game.unlock_node(0));
        assert!(game.unlock_node(1));
        assert_eq!(game.skill_points, 0);
        // Sem pontos (e sem nível de Pesca), Mão Firme fica bloqueado.
        assert!(!game.unlock_node(4));
    }

    /// Fixa que fabricar consome os materiais exatos, que o irrigador rega ao ser instalado e a
    /// cada manhã, e que recolhê-lo devolve o item e a grama.
    #[test]
    fn crafting_placement_watering_and_retrieval_preserve_resources() {
        let mut game = Game::new();
        // Nós 0 (espantalho) e 1 (irrigador) desbloqueados.
        game.skill_unlocks = 0b11;
        game.inv.fill(InvSlot::default());
        assert!(!game.craft_recipe(1));
        game.add_item(ITEM_STONE, 8);
        game.add_item(ITEM_ORE, 3);
        assert!(game.craft_recipe(1));
        assert_eq!(game.item_count(ITEM_STONE), 0);
        assert_eq!(game.item_count(ITEM_ORE), 0);
        assert_eq!(game.item_count(ITEM_SPRINKLER), 1);

        let (tx, ty) = (10, 10);
        game.px = 9.5 * 16.0;
        game.py = 9.5 * 16.0;
        let idx = ty as usize * FARM_W + tx as usize;
        game.farm_tiles[idx] = 0;
        game.farm_plots[idx] = FarmPlot::default();
        let crop_idx = (ty as usize + 1) * FARM_W + tx as usize;
        game.farm_plots[crop_idx].tilled = true;
        game.farm_plots[crop_idx].watered = false;
        game.selected_slot = game
            .inv
            .iter()
            .position(|s| s.item == ITEM_SPRINKLER)
            .unwrap();
        assert!(game.place_structure(tx, ty));
        // 32 = `tiles::SPRINKLER`.
        assert_eq!(game.farm_tiles[idx], 32);
        assert!(game.farm_plots[crop_idx].watered);
        assert_eq!(game.item_count(ITEM_SPRINKLER), 0);
        game.farm_plots[crop_idx].watered = false;
        game.advance_day(false);
        assert!(
            game.farm_plots[crop_idx].watered,
            "sprinkler must water soil after dawn"
        );
        assert!(game.retrieve_structure(tx, ty));
        assert_eq!(game.farm_tiles[idx], 0);
        assert_eq!(game.item_count(ITEM_SPRINKLER), 1);
        assert!(game.structures.is_empty());
    }

    /// Fixa que decorações trocam o tile (caminho caminhável; cerca e mesa sólidas), voltam
    /// inteiras para a mochila e que a casa sobe até o nível 2 e aceita o estilo 2.
    #[test]
    fn decorations_and_house_renovations_change_tiles_without_losing_items() {
        let mut game = Game::new();
        game.inv.fill(InvSlot::default());
        game.gold = 2_000;
        game.px = 11.0 * 16.0;
        game.py = 10.0 * 16.0;
        assert!(game.buy_decoration(ITEM_STONE_PATH));
        assert_eq!(game.item_count(ITEM_STONE_PATH), 5);
        game.farm_tiles[10 * FARM_W + 12] = 0;
        game.farm_plots[10 * FARM_W + 12] = FarmPlot::default();
        assert!(game.place_decoration(12, 10));
        // 34 = `tiles::DECOR_PATH`.
        assert_eq!(game.get_tile(MapId::Farm, 12, 10), 34);
        assert!(!game.is_solid(MapId::Farm, 12, 10));
        assert!(game.retrieve_decoration(12, 10));
        assert_eq!(game.item_count(ITEM_STONE_PATH), 5);

        assert!(game.buy_decoration(ITEM_GARDEN_FENCE));
        game.selected_slot = game
            .inv
            .iter()
            .position(|s| s.item == ITEM_GARDEN_FENCE)
            .unwrap();
        assert!(game.place_decoration(12, 10));
        assert!(game.is_solid(MapId::Farm, 12, 10));
        assert!(game.retrieve_decoration(12, 10));

        game.map = MapId::Farmhouse;
        game.px = 8.0 * 16.0;
        game.py = 9.0 * 16.0;
        assert!(game.buy_decoration(ITEM_TABLE));
        game.selected_slot = game.inv.iter().position(|s| s.item == ITEM_TABLE).unwrap();
        assert!(game.place_decoration(6, 8));
        // 37 = `tiles::DECOR_TABLE`; ao recolher volta a 5 = `tiles::WOOD_FLOOR`.
        assert_eq!(game.get_tile(MapId::Farmhouse, 6, 8), 37);
        assert!(game.is_solid(MapId::Farmhouse, 6, 8));
        assert!(game.retrieve_decoration(6, 8));
        assert_eq!(game.get_tile(MapId::Farmhouse, 6, 8), 5);
        assert!(game.upgrade_house());
        assert!(game.upgrade_house());
        assert!(!game.upgrade_house());
        assert!(game.set_house_style(2));
        assert_eq!((game.house_level, game.house_style), (2, 2));
    }
}

use crate::tiles::{self, obstacle};
use crate::types::*;
use crate::world::{Game, FARM_H, FARM_W, INDOOR_H, INDOOR_W, SFX_ERROR, SFX_UPGRADE};

pub const SKILL_COUNT: usize = 4;
pub const SKILL_NAMES: [&str; SKILL_COUNT] = ["Cultivo", "Pesca", "Culinária", "Mineração"];

/// Índices das habilidades em `Game::skill_xp` e `SKILL_NAMES` (a ordem também é a do save).
pub const SKILL_FARMING: usize = 0;
pub const SKILL_FISHING: usize = 1;
pub const SKILL_COOKING: usize = 2;
pub const SKILL_MINING: usize = 3;

/// Índices dos nós em `NODES`; o nó `i` desbloqueado acende o bit `1 << i` de `Game::skill_unlocks`.
pub const NODE_SCARECROW: usize = 0;
pub const NODE_SPRINKLER: usize = 1;
pub const NODE_HARVEST_HANDS: usize = 2;
pub const NODE_SPRINKLER_PLUS: usize = 3;
pub const NODE_STEADY_HAND: usize = 4;
pub const NODE_TREASURE_HUNTER: usize = 5;
pub const NODE_GENEROUS_ANGLER: usize = 6;
pub const NODE_MASTER_SEASONING: usize = 7;
pub const NODE_PROSPECTOR_EYE: usize = 8;
pub const NODE_MOUNTAIN_ECHO: usize = 9;
pub const NODE_LAPIDARY: usize = 10;

pub struct SkillNode {
    pub skill: usize,
    pub level: u8,
    pub prerequisite: Option<usize>,
    pub name: &'static str,
    pub description: &'static str,
}

pub const NODES: [SkillNode; 11] = [
    SkillNode { skill: SKILL_FARMING, level: 2, prerequisite: None, name: "Guardião da Horta", description: "Libera o espantalho: colheitas próximas rendem +1 unidade." },
    SkillNode { skill: SKILL_FARMING, level: 3, prerequisite: Some(NODE_SCARECROW), name: "Irrigação Simples", description: "Libera o irrigador que rega os 8 espaços ao redor toda manhã." },
    SkillNode { skill: SKILL_FARMING, level: 4, prerequisite: Some(NODE_SCARECROW), name: "Mãos de Colheita", description: "Toda colheita rende +1 unidade adicional." },
    SkillNode { skill: SKILL_FARMING, level: 5, prerequisite: Some(NODE_SPRINKLER), name: "Irrigação Avançada", description: "Libera o irrigador avançado que rega uma área de 5×5." },
    SkillNode { skill: SKILL_FISHING, level: 2, prerequisite: None, name: "Mão Firme", description: "Aumenta a barra de captura no minijogo de pesca." },
    SkillNode { skill: SKILL_FISHING, level: 3, prerequisite: Some(NODE_STEADY_HAND), name: "Caçador de Tesouros", description: "Aumenta a chance de encontrar baús ao pescar." },
    SkillNode { skill: SKILL_FISHING, level: 5, prerequisite: Some(NODE_TREASURE_HUNTER), name: "Pescador Generoso", description: "Uma captura pode render um segundo peixe." },
    SkillNode { skill: SKILL_COOKING, level: 2, prerequisite: None, name: "Tempero de Mestre", description: "Bônus dos pratos duram mais 60 minutos." },
    SkillNode { skill: SKILL_MINING, level: 2, prerequisite: None, name: "Olho de Garimpeiro", description: "Veios de minério podem render uma peça extra." },
    SkillNode { skill: SKILL_MINING, level: 3, prerequisite: Some(NODE_PROSPECTOR_EYE), name: "Eco da Montanha", description: "Encontre a escada após quebrar menos rochas." },
    SkillNode { skill: SKILL_MINING, level: 5, prerequisite: Some(NODE_MOUNTAIN_ECHO), name: "Lapidação", description: "Gemas e cristais podem render uma segunda peça." },
];

pub struct Recipe {
    pub item: u16,
    pub node: usize,
    pub costs: [(u16, u16); 3],
    pub name: &'static str,
}

pub const RECIPES: [Recipe; 3] = [
    Recipe { item: ITEM_SCARECROW, node: NODE_SCARECROW, costs: [(ITEM_WOOD, 12), (ITEM_FODDER, 5), (0, 0)], name: "Espantalho" },
    Recipe { item: ITEM_SPRINKLER, node: NODE_SPRINKLER, costs: [(ITEM_STONE, 8), (ITEM_ORE, 3), (0, 0)], name: "Irrigador" },
    Recipe { item: ITEM_SPRINKLER_PLUS, node: NODE_SPRINKLER_PLUS, costs: [(ITEM_SPRINKLER, 1), (ITEM_STONE, 10), (ITEM_ORE, 5)], name: "Irrigador Avançado" },
];

#[derive(Clone, Copy)]
pub struct PlacedStructure {
    pub x: u8,
    pub y: u8,
    pub kind: u8, // 0 scarecrow, 1 sprinkler, 2 advanced sprinkler
}

#[derive(Clone, Copy)]
pub struct PlacedDecoration {
    pub map: MapId,
    pub x: u8,
    pub y: u8,
    pub kind: u8, // 0 path, 1 fence, 2 rug, 3 table, 4 flowerpot, 5 lamp
}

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

pub fn xp_for_level(level: u8) -> u32 {
    let n = level.saturating_sub(1) as u32;
    25 * n * (n + 1)
}

pub fn level_for_xp(xp: u32) -> u8 {
    let mut level = 1;
    while level < 10 && xp >= xp_for_level(level + 1) {
        level += 1;
    }
    level
}

impl Game {
    pub fn buy_decoration(&mut self, item: u16) -> bool {
        let Some((price, count)) = decor_offer(item) else { return false; };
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
        self.show_toast(&format!("{} comprado! Equipe pela mochila e coloque no lugar desejado.", item_name(item)));
        true
    }

    pub fn upgrade_house(&mut self) -> bool {
        let price = match self.house_level { 0 => 300, 1 => 800, _ => return false };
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

    pub fn set_house_style(&mut self, style: u8) -> bool {
        if style > 2 { return false; }
        self.house_style = style;
        self.push_sfx(SFX_UPGRADE);
        self.show_toast("Nova cor aplicada ao telhado da casa!");
        true
    }

    pub fn place_decoration(&mut self, tx: i32, ty: i32) -> bool {
        let item = self.inv[self.selected_slot].item;
        if !(ITEM_STONE_PATH..=ITEM_LAMP).contains(&item) { return false; }
        let kind = (item - ITEM_STONE_PATH) as u8;
        let valid_map = if kind <= 1 { self.map == MapId::Farm } else { self.map == MapId::Farmhouse };
        let (w, h) = if kind <= 1 { (FARM_W as i32, FARM_H as i32) } else { (INDOOR_W as i32, INDOOR_H as i32) };
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        if !valid_map || tx < 1 || ty < 1 || tx >= w - 1 || ty >= h - 2
            || (tx - ptx).abs() > 2 || (ty - pty).abs() > 2
            || (tx == ptx && ty == pty) || self.decorations.len() >= 160 {
            self.show_toast(if kind <= 1 { "Coloque na grama livre, perto de você." } else { "Coloque no chão livre da casa, perto de você." });
            self.push_sfx(SFX_ERROR);
            return false;
        }
        let (cx, cy) = (tx as f32 * 16.0 + 8.0, ty as f32 * 16.0 + 8.0);
        if self.npcs.iter().any(|n| n.map == self.map && (n.x - cx).abs() < 13.0 && (n.y - cy).abs() < 13.0)
            || self.animals.iter().any(|a| a.map == self.map && (a.x + 8.0 - cx).abs() < 15.0 && (a.y + 8.0 - cy).abs() < 15.0) {
            self.show_toast("Há um personagem ou animal nesse espaço.");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        let base = self.get_tile(self.map, tx, ty);
        let free = if kind <= 1 {
            let plot = self.farm_plots[ty as usize * FARM_W + tx as usize];
            base == tiles::GRASS && !plot.tilled && !plot.has_crop && plot.obstacle == obstacle::NONE
        } else { base == tiles::WOOD_FLOOR };
        if !free {
            self.show_toast("Espaço ocupado. Escolha um chão livre.");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.consume_slot(self.selected_slot, 1);
        self.decorations.push(PlacedDecoration { map: self.map, x: tx as u8, y: ty as u8, kind });
        if kind <= 1 { self.farm_tiles[ty as usize * FARM_W + tx as usize] = tiles::DECOR_PATH + kind; }
        else { self.indoor_tiles[0][ty as usize * INDOOR_W + tx as usize] = tiles::DECOR_PATH + kind; }
        self.push_sfx(SFX_UPGRADE);
        self.show_toast("Decoração colocada! Use a picareta para recolher.");
        true
    }

    pub fn retrieve_decoration(&mut self, tx: i32, ty: i32) -> bool {
        let Some(pos) = self.decorations.iter().position(|d| d.map == self.map && d.x as i32 == tx && d.y as i32 == ty) else { return false; };
        let decor = self.decorations[pos];
        if !self.add_item(ITEM_STONE_PATH + decor.kind as u16, 1) {
            self.show_toast("Mochila cheia para recolher a decoração.");
            return true;
        }
        self.decorations.remove(pos);
        if decor.map == MapId::Farm { self.farm_tiles[ty as usize * FARM_W + tx as usize] = tiles::GRASS; }
        else { self.indoor_tiles[0][ty as usize * INDOOR_W + tx as usize] = tiles::WOOD_FLOOR; }
        self.show_toast("Decoração recolhida com a picareta.");
        true
    }

    pub fn skill_level(&self, skill: usize) -> u8 {
        self.skill_xp.get(skill).copied().map(level_for_xp).unwrap_or(1)
    }

    pub fn has_node(&self, node: usize) -> bool {
        node < NODES.len() && self.skill_unlocks & (1 << node) != 0
    }

    pub fn gain_skill_xp(&mut self, skill: usize, amount: u32) {
        // Cozinhar no fogão concede XP de Culinária.
        if skill >= SKILL_COUNT || amount == 0 { return; }
        let before = self.skill_level(skill);
        self.skill_xp[skill] = self.skill_xp[skill].saturating_add(amount);
        let after = self.skill_level(skill);
        if after > before {
            self.skill_points = self.skill_points.saturating_add((after - before) as u16);
            self.push_sfx(SFX_UPGRADE);
            self.show_toast(&format!("{} nível {}! +{} ponto(s) de habilidade", SKILL_NAMES[skill], after, after - before));
        }
    }

    pub fn unlock_node(&mut self, node: usize) -> bool {
        let Some(def) = NODES.get(node) else { return false; };
        if self.has_node(node) || self.skill_points == 0 || self.skill_level(def.skill) < def.level
            || def.prerequisite.is_some_and(|prereq| !self.has_node(prereq)) {
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.skill_points -= 1;
        self.skill_unlocks |= 1 << node;
        self.push_sfx(SFX_UPGRADE);
        self.show_toast(&format!("Habilidade desbloqueada: {}!", def.name));
        true
    }

    pub fn item_count(&self, item: u16) -> u32 {
        self.inv.iter().filter(|slot| slot.item == item).map(|slot| slot.count as u32).sum()
    }

    fn take_item(&mut self, item: u16, mut count: u16) {
        for slot in &mut self.inv {
            if slot.item != item { continue; }
            let taken = slot.count.min(count);
            slot.count -= taken;
            count -= taken;
            if slot.count == 0 { slot.item = ITEM_NONE; }
            if count == 0 { break; }
        }
    }

    pub fn craft_recipe(&mut self, recipe: usize) -> bool {
        let Some(def) = RECIPES.get(recipe) else { return false; };
        if !self.has_node(def.node) || def.costs.iter().any(|&(item, qty)| item != 0 && self.item_count(item) < qty as u32) {
            self.push_sfx(SFX_ERROR);
            self.show_toast("Falta habilidade ou material para fabricar.");
            return false;
        }
        let before = self.inv;
        for &(item, qty) in &def.costs {
            if item != 0 { self.take_item(item, qty); }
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

    pub fn place_structure(&mut self, tx: i32, ty: i32) -> bool {
        let held = self.inv[self.selected_slot].item;
        let kind = match held {
            ITEM_SCARECROW => 0,
            ITEM_SPRINKLER => 1,
            ITEM_SPRINKLER_PLUS => 2,
            _ => return false,
        };
        if self.map != MapId::Farm || tx < 1 || ty < 1 || tx >= FARM_W as i32 - 1 || ty >= FARM_H as i32 - 1
            || (tx - ((self.px as i32) >> 4)).abs() > 2 || (ty - ((self.py as i32) >> 4)).abs() > 2
            || (tx == ((self.px as i32) >> 4) && ty == ((self.py as i32) >> 4))
            || ((26..=40).contains(&tx) && (3..=13).contains(&ty)) || self.structures.len() >= 64 {
            self.push_sfx(SFX_ERROR);
            self.show_toast("Escolha um espaço livre perto de você, fora do pasto.");
            return false;
        }
        let (cx, cy) = (tx as f32 * 16.0 + 8.0, ty as f32 * 16.0 + 8.0);
        if self.npcs.iter().any(|npc| npc.map == MapId::Farm && (npc.x - cx).abs() < 13.0 && (npc.y - cy).abs() < 13.0)
            || self.animals.iter().any(|animal| animal.map == MapId::Farm && (animal.x + 8.0 - cx).abs() < 15.0 && (animal.y + 8.0 - cy).abs() < 15.0) {
            self.push_sfx(SFX_ERROR);
            self.show_toast("Há um personagem ou animal nesse espaço.");
            return false;
        }
        let idx = ty as usize * FARM_W + tx as usize;
        let plot = self.farm_plots[idx];
        if self.farm_tiles[idx] != tiles::GRASS || plot.tilled || plot.has_crop || plot.obstacle != obstacle::NONE {
            self.push_sfx(SFX_ERROR);
            self.show_toast("Espaço ocupado. Coloque em grama livre.");
            return false;
        }
        self.consume_slot(self.selected_slot, 1);
        self.structures.push(PlacedStructure { x: tx as u8, y: ty as u8, kind });
        self.farm_tiles[idx] = tiles::SCARECROW + kind;
        if kind > 0 { self.water_with_sprinklers(); }
        self.push_sfx(SFX_UPGRADE);
        self.show_toast("Estrutura instalada na fazenda!");
        true
    }

    pub fn retrieve_structure(&mut self, tx: i32, ty: i32) -> bool {
        let Some(pos) = self.structures.iter().position(|s| s.x as i32 == tx && s.y as i32 == ty) else { return false; };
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

    pub fn water_with_sprinklers(&mut self) {
        for structure in &self.structures {
            if structure.kind == 0 { continue; }
            let radius = if structure.kind == 2 { 2 } else { 1 };
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let x = structure.x as i32 + dx;
                    let y = structure.y as i32 + dy;
                    if x < 0 || y < 0 || x >= FARM_W as i32 || y >= FARM_H as i32 { continue; }
                    let plot = &mut self.farm_plots[y as usize * FARM_W + x as usize];
                    if plot.tilled { plot.watered = true; }
                }
            }
        }
    }

    pub fn scarecrow_near(&self, tx: i32, ty: i32) -> bool {
        self.structures.iter().any(|s| s.kind == 0 && (s.x as i32 - tx).abs() <= 3 && (s.y as i32 - ty).abs() <= 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_award_points_and_prerequisites_guard_unlocks() {
        let mut game = Game::new();
        assert_eq!(level_for_xp(49), 1);
        game.gain_skill_xp(0, 150);
        assert_eq!(game.skill_level(0), 3);
        assert_eq!(game.skill_points, 2);
        assert!(!game.unlock_node(1));
        assert!(game.unlock_node(0));
        assert!(!game.unlock_node(0));
        assert!(game.unlock_node(1));
        assert_eq!(game.skill_points, 0);
        assert!(!game.unlock_node(4));
    }

    #[test]
    fn crafting_placement_watering_and_retrieval_preserve_resources() {
        let mut game = Game::new();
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
        game.selected_slot = game.inv.iter().position(|s| s.item == ITEM_SPRINKLER).unwrap();
        assert!(game.place_structure(tx, ty));
        assert_eq!(game.farm_tiles[idx], 32);
        assert!(game.farm_plots[crop_idx].watered);
        assert_eq!(game.item_count(ITEM_SPRINKLER), 0);
        game.farm_plots[crop_idx].watered = false;
        game.advance_day(false);
        assert!(game.farm_plots[crop_idx].watered, "sprinkler must water soil after dawn");
        assert!(game.retrieve_structure(tx, ty));
        assert_eq!(game.farm_tiles[idx], 0);
        assert_eq!(game.item_count(ITEM_SPRINKLER), 1);
        assert!(game.structures.is_empty());
    }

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
        assert_eq!(game.get_tile(MapId::Farm, 12, 10), 34);
        assert!(!game.is_solid(MapId::Farm, 12, 10));
        assert!(game.retrieve_decoration(12, 10));
        assert_eq!(game.item_count(ITEM_STONE_PATH), 5);

        assert!(game.buy_decoration(ITEM_GARDEN_FENCE));
        game.selected_slot = game.inv.iter().position(|s| s.item == ITEM_GARDEN_FENCE).unwrap();
        assert!(game.place_decoration(12, 10));
        assert!(game.is_solid(MapId::Farm, 12, 10));
        assert!(game.retrieve_decoration(12, 10));

        game.map = MapId::Farmhouse;
        game.px = 8.0 * 16.0;
        game.py = 9.0 * 16.0;
        assert!(game.buy_decoration(ITEM_TABLE));
        game.selected_slot = game.inv.iter().position(|s| s.item == ITEM_TABLE).unwrap();
        assert!(game.place_decoration(6, 8));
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

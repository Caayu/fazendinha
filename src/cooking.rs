use crate::npcs::{NPC_ANN, NPC_CLIFF, NPC_GRAY, NPC_KAREN, NPC_POPURI};
use crate::progression::SKILL_COOKING;
use crate::types::*;
use crate::world::Game;

pub const BUFF_NONE: u8 = 0;
pub const BUFF_VIGOR: u8 = 1;
pub const BUFF_HARVEST: u8 = 2;
pub const BUFF_FISHING: u8 = 3;
pub const BUFF_SPEED: u8 = 4;
pub const BUFF_MINING: u8 = 5;

pub struct CookingRecipe {
    pub item: u16,
    pub teacher: usize,
    pub hearts: u16,
    pub ingredients: [(u16, u16); 4],
    pub buff: u8,
    pub minutes: u16,
    pub note: &'static str,
}

pub const COOKING_RECIPES: [CookingRecipe; 6] = [
    CookingRecipe { item: ITEM_OMELET, teacher: NPC_ANN, hearts: 0, ingredients: [(ITEM_EGG, 2), (ITEM_MILK, 1), (0, 0), (0, 0)], buff: BUFF_VIGOR, minutes: 180, note: "Ferramentas gastam 1 energia a menos" },
    CookingRecipe { item: ITEM_SOUP, teacher: NPC_KAREN, hearts: 0, ingredients: [(ITEM_CROP_BASE + CropKind::Turnip as u16, 1), (ITEM_CROP_BASE + CropKind::Potato as u16, 1), (0, 0), (0, 0)], buff: BUFF_NONE, minutes: 0, note: "Refeição simples e reconfortante" },
    CookingRecipe { item: ITEM_BREAD, teacher: NPC_CLIFF, hearts: 1, ingredients: [(ITEM_CROP_BASE + CropKind::Corn as u16, 1), (ITEM_EGG, 1), (0, 0), (0, 0)], buff: BUFF_SPEED, minutes: 180, note: "Caminhe 15% mais rápido" },
    CookingRecipe { item: ITEM_JUICE, teacher: NPC_POPURI, hearts: 1, ingredients: [(ITEM_CROP_BASE + CropKind::Strawberry as u16, 1), (ITEM_CROP_BASE + CropKind::Blueberry as u16, 1), (0, 0), (0, 0)], buff: BUFF_FISHING, minutes: 180, note: "Barra de pesca maior" },
    CookingRecipe { item: ITEM_CAKE, teacher: NPC_ANN, hearts: 2, ingredients: [(ITEM_CROP_BASE + CropKind::Strawberry as u16, 2), (ITEM_EGG, 1), (ITEM_MILK, 1), (0, 0)], buff: BUFF_HARVEST, minutes: 180, note: "+1 produto por colheita" },
    CookingRecipe { item: ITEM_MINER_STEW, teacher: NPC_GRAY, hearts: 2, ingredients: [(ITEM_CAVE_MUSHROOM, 1), (ITEM_CROP_BASE + CropKind::Potato as u16, 1), (ITEM_MILK, 1), (0, 0)], buff: BUFF_MINING, minutes: 180, note: "+1 minério por rocha" },
];

pub fn food_buff(item: u16) -> (u8, f32) {
    COOKING_RECIPES.iter().find(|r| r.item == item)
        .map(|r| (r.buff, r.minutes as f32)).unwrap_or((BUFF_NONE, 0.0))
}

impl Game {
    pub fn teach_recipe_from_npc(&mut self, npc: usize) -> Option<usize> {
        let hearts = self.npcs[npc].points / 100;
        let idx = COOKING_RECIPES.iter().enumerate().find(|(i, r)|
            r.teacher == npc && hearts >= r.hearts && self.recipe_unlocks & (1 << i) == 0
        ).map(|(i, _)| i)?;
        self.recipe_unlocks |= 1 << idx;
        Some(idx)
    }

    pub fn cook_recipe(&mut self, idx: usize) -> bool {
        if self.map != MapId::Farmhouse || idx >= COOKING_RECIPES.len() || self.recipe_unlocks & (1 << idx) == 0 {
            self.show_toast("Aprenda a receita e cozinhe na casa da fazenda.");
            return false;
        }
        let recipe = &COOKING_RECIPES[idx];
        for &(item, qty) in &recipe.ingredients {
            if item != 0 && self.item_count(item) < qty as u32 {
                self.show_toast("Faltam ingredientes na mochila.");
                return false;
            }
        }
        let original = self.inv;
        for &(item, mut qty) in &recipe.ingredients {
            if item == 0 { continue; }
            for slot in 0..self.inv.len() {
                if self.inv[slot].item == item && qty > 0 {
                    let used = qty.min(self.inv[slot].count);
                    self.consume_slot(slot, used);
                    qty -= used;
                }
            }
        }
        if !self.add_item(recipe.item, 1) {
            self.inv = original;
            self.show_toast("Mochila cheia! Abra espaço para o prato.");
            return false;
        }
        self.gain_skill_xp(SKILL_COOKING, 20);
        self.push_sfx(crate::world::SFX_EAT);
        self.show_toast(&format!("Preparou {}! +20 XP Culinária", item_name(recipe.item)));
        true
    }

    pub fn buff_active(&self, kind: u8) -> bool {
        self.buff_kind == kind && self.buff_minutes > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn villagers_teach_recipes_at_the_required_friendship() {
        let mut game = Game::new();
        game.talk_to_npc(NPC_ANN);
        assert_eq!(game.recipe_unlocks & 1, 1);
        assert!(game.dialogue_sub.contains("Omelete Dourado"));
        game.talk_to_npc(NPC_ANN);
        assert_eq!(game.recipe_unlocks & (1 << 4), 0);
        game.npcs[NPC_ANN].points = 200;
        game.talk_to_npc(NPC_ANN);
        assert_ne!(game.recipe_unlocks & (1 << 4), 0);
        game.talk_to_npc(NPC_CLIFF);
        assert_eq!(game.recipe_unlocks & (1 << 2), 0);
        game.npcs[NPC_CLIFF].points = 100;
        game.talk_to_npc(NPC_CLIFF);
        assert_ne!(game.recipe_unlocks & (1 << 2), 0);
    }

    #[test]
    fn cooking_requires_a_home_recipe_and_ingredients_and_awards_xp() {
        let mut game = Game::new();
        game.add_item(ITEM_EGG, 2);
        game.add_item(ITEM_MILK, 1);
        assert!(!game.cook_recipe(0));
        game.recipe_unlocks |= 1;
        assert!(!game.cook_recipe(0));
        game.map = MapId::Farmhouse;
        assert!(game.cook_recipe(0));
        assert_eq!(game.item_count(ITEM_EGG), 0);
        assert_eq!(game.item_count(ITEM_MILK), 0);
        assert_eq!(game.item_count(ITEM_OMELET), 1);
        assert_eq!(game.skill_xp[2], 20);
        assert!(!game.cook_recipe(0));
    }

    #[test]
    fn a_full_bag_does_not_lose_ingredients() {
        let mut game = Game::new();
        game.map = MapId::Farmhouse;
        game.recipe_unlocks = 1;
        for (i, slot) in game.inv.iter_mut().enumerate() {
            slot.item = 200 + i as u16;
            slot.count = 1;
        }
        game.inv[0] = InvSlot { item: ITEM_EGG, count: 3 };
        game.inv[1] = InvSlot { item: ITEM_MILK, count: 2 };
        assert!(!game.cook_recipe(0));
        assert_eq!(game.item_count(ITEM_EGG), 3);
        assert_eq!(game.item_count(ITEM_MILK), 2);
        assert_eq!(game.skill_xp[2], 0);
    }

    #[test]
    fn eating_at_full_energy_starts_and_expires_a_buff() {
        let mut game = Game::new();
        game.inv[0] = InvSlot { item: ITEM_OMELET, count: 1 };
        game.use_active_item(-1, -1);
        assert_eq!(game.item_count(ITEM_OMELET), 0);
        assert!(game.buff_active(BUFF_VIGOR));
        game.buff_minutes = 0.1;
        game.tick(0.05);
        assert!(!game.buff_active(BUFF_VIGOR));
    }
}

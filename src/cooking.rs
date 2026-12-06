//! Culinária: receitas ensinadas pelos moradores, o fogão da casa e os bônus temporários de
//! comida ("buffs").
//!
//! Fluxo:
//!
//! 1. **Aprender**: ao conversar (`Game::talk_to_npc`), o morador ensina a primeira receita dele
//!    cuja amizade mínima já foi atingida (`Game::teach_recipe_from_npc`). As receitas
//!    aprendidas ficam no bitmask `Game::recipe_unlocks` (bit `i` = `COOKING_RECIPES[i]`).
//! 2. **Cozinhar**: na casa da fazenda (o fogão abre `Game::kitchen_open`), `Game::cook_recipe`
//!    troca ingredientes da mochila pelo prato e dá XP de Culinária.
//! 3. **Comer**: `Game::use_active_item` restaura energia e, se o prato tem bônus (`food_buff`),
//!    grava `Game::buff_kind` e `Game::buff_minutes`.
//! 4. **Expirar**: `Game::tick` desconta `buff_minutes` no ritmo do relógio do jogo (7 minutos
//!    de jogo por segundo real) e volta a `BUFF_NONE` ao zerar; dormir também apaga o bônus.
//!
//! Só existe um bônus ativo por vez: comer outro prato com bônus substitui o anterior. As regras
//! que *usam* cada bônus ficam no domínio de cada uma e perguntam `Game::buff_active(BUFF_X)`.

use crate::npcs::{NPC_ANN, NPC_CLIFF, NPC_GRAY, NPC_KAREN, NPC_POPURI};
use crate::progression::SKILL_COOKING;
use crate::types::*;
use crate::world::Game;

// Ids dos bônus de comida. Vão para o save (linha `COOK`), que limita o valor lido a
// `BUFF_MINING`: novos bônus precisam entrar depois dele e ajustar esse limite.

/// Nenhum bônus ativo.
pub const BUFF_NONE: u8 = 0;
/// Vigor (omelete): ferramentas de lavoura e picareta gastam 1 de energia em vez de 2, e
/// arremessar a vara gasta 3 em vez de 4.
pub const BUFF_VIGOR: u8 = 1;
/// Colheita farta (bolo): +1 unidade em cada colheita.
pub const BUFF_HARVEST: u8 = 2;
/// Pesca (suco): barra de captura 0,10 mais alta no minijogo.
pub const BUFF_FISHING: u8 = 3;
/// Velocidade (pão): o jogador anda a 110,4 px/s em vez de 96 (+15%).
pub const BUFF_SPEED: u8 = 4;
/// Mineração (ensopado): +1 item ao quebrar veios de minério.
pub const BUFF_MINING: u8 = 5;

/// Uma receita da cozinha: quem ensina, o que pede e o bônus que o prato dá.
pub struct CookingRecipe {
    /// Prato produzido (id de item).
    pub item: u16,
    /// Índice do morador que ensina (`NPC_*`).
    pub teacher: usize,
    /// Corações mínimos com o professor (`pontos / 100`) para ele ensinar.
    pub hearts: u16,
    /// Até 4 pares `(item, quantidade)`; `(0, 0)` marca uma posição sem uso. Array de tamanho
    /// fixo em vez de `Vec` para que a tabela possa ser `const` (um `Vec` aloca no heap, e isso
    /// não é permitido em constantes).
    pub ingredients: [(u16, u16); 4],
    /// Bônus ao comer o prato (`BUFF_*`).
    pub buff: u8,
    /// Duração do bônus em minutos de jogo: 180 = 3 horas de jogo, cerca de 26 s reais. O nó
    /// Tempero de Mestre soma 60.
    pub minutes: u16,
    /// Descrição curta do efeito, mostrada no livro de receitas.
    pub note: &'static str,
}

/// Todas as receitas. O índice é o bit em `Game::recipe_unlocks`, gravado no save, por isso a
/// ordem não pode mudar.
///
/// ```text
/// idx  prato                  professor  cor.  ingredientes               bônus
/// 0    Omelete                Ann        0     2 ovos + leite             vigor
/// 1    Sopa da Horta          Karen      0     nabo + batata              (nenhum)
/// 2    Pão Caseiro            Cliff      1     milho + ovo                velocidade
/// 3    Suco da Vinha          Popuri     1     morango + mirtilo          pesca
/// 4    Bolo de Morango        Ann        2     2 morangos + ovo + leite   colheita
/// 5    Ensopado do Garimpeiro Gray       2     cogumelo + batata + leite  mineração
/// ```
pub const COOKING_RECIPES: [CookingRecipe; 6] = [
    CookingRecipe {
        item: ITEM_OMELET,
        teacher: NPC_ANN,
        hearts: 0,
        ingredients: [(ITEM_EGG, 2), (ITEM_MILK, 1), (0, 0), (0, 0)],
        buff: BUFF_VIGOR,
        minutes: 180,
        note: "Ferramentas gastam 1 energia a menos",
    },
    CookingRecipe {
        item: ITEM_SOUP,
        teacher: NPC_KAREN,
        hearts: 0,
        ingredients: [
            (ITEM_CROP_BASE + CropKind::Turnip as u16, 1),
            (ITEM_CROP_BASE + CropKind::Potato as u16, 1),
            (0, 0),
            (0, 0),
        ],
        buff: BUFF_NONE,
        minutes: 0,
        note: "Refeição simples e reconfortante",
    },
    CookingRecipe {
        item: ITEM_BREAD,
        teacher: NPC_CLIFF,
        hearts: 1,
        ingredients: [
            (ITEM_CROP_BASE + CropKind::Corn as u16, 1),
            (ITEM_EGG, 1),
            (0, 0),
            (0, 0),
        ],
        buff: BUFF_SPEED,
        minutes: 180,
        note: "Caminhe 15% mais rápido",
    },
    CookingRecipe {
        item: ITEM_JUICE,
        teacher: NPC_POPURI,
        hearts: 1,
        ingredients: [
            (ITEM_CROP_BASE + CropKind::Strawberry as u16, 1),
            (ITEM_CROP_BASE + CropKind::Blueberry as u16, 1),
            (0, 0),
            (0, 0),
        ],
        buff: BUFF_FISHING,
        minutes: 180,
        note: "Barra de pesca maior",
    },
    CookingRecipe {
        item: ITEM_CAKE,
        teacher: NPC_ANN,
        hearts: 2,
        ingredients: [
            (ITEM_CROP_BASE + CropKind::Strawberry as u16, 2),
            (ITEM_EGG, 1),
            (ITEM_MILK, 1),
            (0, 0),
        ],
        buff: BUFF_HARVEST,
        minutes: 180,
        note: "+1 produto por colheita",
    },
    CookingRecipe {
        item: ITEM_MINER_STEW,
        teacher: NPC_GRAY,
        hearts: 2,
        ingredients: [
            (ITEM_CAVE_MUSHROOM, 1),
            (ITEM_CROP_BASE + CropKind::Potato as u16, 1),
            (ITEM_MILK, 1),
            (0, 0),
        ],
        buff: BUFF_MINING,
        minutes: 180,
        note: "+1 minério por rocha",
    },
];

/// Bônus que um item dá ao ser comido: `(BUFF_*, minutos de jogo)`.
///
/// Itens que não são pratos de receita (e a sopa, que não tem bônus) devolvem
/// `(BUFF_NONE, 0.0)`. Busca linear nas 6 receitas. Chamada por `Game::use_active_item`, que
/// ainda soma os 60 minutos do Tempero de Mestre.
pub fn food_buff(item: u16) -> (u8, f32) {
    COOKING_RECIPES
        .iter()
        .find(|r| r.item == item)
        .map(|r| (r.buff, r.minutes as f32))
        .unwrap_or((BUFF_NONE, 0.0))
}

/// Métodos de culinária do `Game`. Os outros métodos dele estão espalhados por domínio em
/// `world/` e nos demais módulos do núcleo.
impl Game {
    /// Ensina ao jogador a próxima receita que o morador `npc` tem para ensinar, se houver.
    ///
    /// Procura, na ordem da tabela, a primeira receita com `teacher == npc`, corações
    /// suficientes e bit ainda apagado em `recipe_unlocks`; acende o bit e devolve o índice. No
    /// máximo uma receita por chamada. O `?` no fim da cadeia de iteradores devolve `None` cedo
    /// quando nenhuma receita casa. Chamada por `Game::talk_to_npc` a cada conversa, que anuncia
    /// a receita aprendida no subtítulo do diálogo.
    pub fn teach_recipe_from_npc(&mut self, npc: usize) -> Option<usize> {
        let hearts = self.npcs[npc].points / 100;
        let idx = COOKING_RECIPES
            .iter()
            .enumerate()
            .find(|(i, r)| {
                r.teacher == npc && hearts >= r.hearts && self.recipe_unlocks & (1 << i) == 0
            })
            .map(|(i, _)| i)?;
        self.recipe_unlocks |= 1 << idx;
        Some(idx)
    }

    /// Prepara a receita `idx`: consome os ingredientes e põe 1 prato na mochila.
    ///
    /// Pré-condições (senão, toast e `false`): estar na casa da fazenda, índice válido, receita
    /// aprendida e todos os ingredientes na mochila. Usa o padrão *snapshot e rollback*: copia a
    /// mochila, consome, e se o prato não couber restaura a cópia, de modo que uma falha nunca
    /// perde ingredientes. Sucesso: +20 XP de Culinária, som de comer e toast. Chamada pela tela
    /// da cozinha dos dois frontends.
    pub fn cook_recipe(&mut self, idx: usize) -> bool {
        if self.map != MapId::Farmhouse
            || idx >= COOKING_RECIPES.len()
            || self.recipe_unlocks & (1 << idx) == 0
        {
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
        // Cópia da mochila (um array `Copy`) para desfazer tudo se o prato não couber.
        let original = self.inv;
        // Consome cada ingrediente varrendo os espaços em ordem; `qty` conta o que ainda falta.
        for &(item, mut qty) in &recipe.ingredients {
            if item == 0 {
                continue;
            }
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
        self.show_toast(&format!(
            "Preparou {}! +20 XP Culinária",
            item_name(recipe.item)
        ));
        true
    }

    /// Se o bônus `kind` está ativo agora: é o bônus atual e ainda resta tempo.
    pub fn buff_active(&self, kind: u8) -> bool {
        self.buff_kind == kind && self.buff_minutes > 0.0
    }
}

/// Testes da culinária: ensino por amizade, pré-condições do fogão, mochila cheia e duração do
/// bônus.
#[cfg(test)]
mod tests {
    use super::*;

    /// Fixa que cada morador só ensina com a amizade mínima e no máximo uma receita por conversa.
    #[test]
    fn villagers_teach_recipes_at_the_required_friendship() {
        let mut game = Game::new();
        // A primeira conversa com Ann ensina o omelete (0 corações; bit 0).
        game.talk_to_npc(NPC_ANN);
        assert_eq!(game.recipe_unlocks & 1, 1);
        assert!(game.dialogue_sub.contains("Omelete Dourado"));
        game.talk_to_npc(NPC_ANN);
        // O bolo (bit 4) pede 2 corações: só sai depois de a amizade chegar a 200 pontos.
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

    /// Fixa as três exigências do fogão (receita, casa da fazenda, ingredientes) e os 20 XP de
    /// Culinária.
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

    /// Fixa o rollback: com a mochila cheia o prato falha sem consumir ingredientes nem dar XP.
    #[test]
    fn a_full_bag_does_not_lose_ingredients() {
        let mut game = Game::new();
        game.map = MapId::Farmhouse;
        game.recipe_unlocks = 1;
        // Ids 200+ não existem no jogo: só ocupam todos os espaços com itens diferentes.
        for (i, slot) in game.inv.iter_mut().enumerate() {
            slot.item = 200 + i as u16;
            slot.count = 1;
        }
        game.inv[0] = InvSlot {
            item: ITEM_EGG,
            count: 3,
        };
        game.inv[1] = InvSlot {
            item: ITEM_MILK,
            count: 2,
        };
        assert!(!game.cook_recipe(0));
        assert_eq!(game.item_count(ITEM_EGG), 3);
        assert_eq!(game.item_count(ITEM_MILK), 2);
        assert_eq!(game.skill_xp[2], 0);
    }

    /// Fixa que um prato com bônus pode ser comido com energia cheia e que o bônus expira com o
    /// relógio do jogo.
    #[test]
    fn eating_at_full_energy_starts_and_expires_a_buff() {
        let mut game = Game::new();
        game.inv[0] = InvSlot {
            item: ITEM_OMELET,
            count: 1,
        };
        game.use_active_item(-1, -1);
        assert_eq!(game.item_count(ITEM_OMELET), 0);
        assert!(game.buff_active(BUFF_VIGOR));
        // 0,05 s reais = 0,35 minuto de jogo, mais que o 0,1 restante.
        game.buff_minutes = 0.1;
        game.tick(0.05);
        assert!(!game.buff_active(BUFF_VIGOR));
    }
}

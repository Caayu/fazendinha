//! Ações do jogador sobre o mundo: interagir (`E`), usar o item na mão (`Espaço`/clique) e a dica
//! de contexto que diz o que cada ação faria agora.

use super::*;
use crate::progression::NODE_MASTER_SEASONING;
use crate::tiles::{self, obstacle};

impl Game {
    pub(super) fn update_context_hint(&mut self) {
        self.context_hint.clear();
        let (fx, fy) = self.front_tile();
        if self.map == MapId::Mine {
            let tile = self.get_tile(self.map, fx, fy);
            self.context_hint = match tile {
                tiles::ROCK..=tiles::CRYSTAL_VEIN => "[Picareta + Espaço / Clique] Quebrar rocha".into(),
                tiles::CHEST => "[E / Clique] Abrir baú de marco".into(),
                tiles::STAIRS_SEALED => format!("Escada selada · {}/{} rochas", self.mine_broken, self.mine_stairs_needed()),
                tiles::MUSHROOM => "[E / Clique] Coletar Cogumelo Luminoso".into(),
                tiles::LIFT => "Elevador de saída · caminhe sobre ele".into(),
                tiles::STAIRS_OPEN => "Escada revelada · caminhe sobre ela".into(),
                _ => format!("Mina {} / {} · {}", self.mine_floor, MINE_FLOORS, crate::mine::mine_biome(self.mine_floor)),
            };
            return;
        }
        if self.map == MapId::Mountain && self.get_tile(self.map, fx, fy) == tiles::CAVE_ENTRANCE {
            self.context_hint.push_str("Entrada da Mina · caminhe pela abertura da caverna");
            return;
        }
        if self.map == MapId::Farmhouse && self.get_tile(self.map, fx, fy) == tiles::STOVE {
            self.context_hint.push_str("[E / Clique] Cozinhar no fogão · [C] livro de receitas");
            return;
        }
        // Check nearby NPC
        if let Some(nid) = self.find_nearby_npc(28.0) {
            let name = NPCS[nid].name;
            let held = self.inv[self.selected_slot].item;
            if NPCS[nid].vendor_kind > 0 {
                self.context_hint.push_str(&format!("[E / Clique] Abrir Loja de {}", name));
            } else if held != ITEM_NONE && !item_is_tool(held) {
                self.context_hint.push_str(&format!(
                    "[E] Conversar • [Espaço/Clique] Entregar {} para {}",
                    item_name(held),
                    name
                ));
            } else {
                self.context_hint.push_str(&format!("[E / Clique] Conversar com {}", name));
            }
            return;
        }

        // Check nearby Animal (in Pasture, Barn, or Coop!)
        if let Some(aidx) = self.find_nearby_animal(24.0) {
            let a = &self.animals[aidx];
            let held = self.inv[self.selected_slot].item;
            if a.kind == AnimalKind::Cow && held == ITEM_MILKER && a.product_ready {
                self.context_hint.push_str(&format!("[Espaço / Clique] Ordenhar {}", a.name));
            } else if a.kind == AnimalKind::Sheep && held == ITEM_SHEARS && a.wool_days == 0 {
                self.context_hint.push_str(&format!("[Espaço / Clique] Tosquiar {}", a.name));
            } else {
                self.context_hint.push_str(&format!("[E / Clique] Fazer carinho em {} ({})", a.name, a.kind.name()));
            }
            return;
        }

        let (ftx, fty) = self.front_tile();
        let t = self.get_tile(self.map, ftx, fty);
        let held = self.inv[self.selected_slot].item;
        if self.fishing.mode == FishingMode::WaitingBite {
            self.context_hint.push_str("🎣 Aguarde o sinal '!' dourado aparecer na boia...");
            return;
        } else if self.fishing.mode == FishingMode::BiteAlert {
            self.context_hint.push_str("⚡ [Espaço / Clique] FISGOU!! Puxe agora!!");
            return;
        } else if held == ITEM_FISHING_ROD && self.find_cast_water_tile(-1, -1).is_some() {
            self.context_hint.push_str("🎣 [Espaço / Clique na Água] Arremessar Vara de Pesca!");
            return;
        }
        match t {
            54 => self.context_hint.push_str("[E / Clique] Cozinhar no fogão"),
            8 => self.context_hint.push_str("[E / Clique] Atender no Balcão da Loja"),
            10 => self.context_hint.push_str("[Espaço / E] Vender item selecionado na Caixa de Envio"),
            11 | 3 | 16 => self.context_hint.push_str("[Espaço] Recarregar Regador na Água"),
            12 => self.context_hint.push_str(&format!("[Espaço / E] Cocho de Ração ({} porções)", self.trough_feed)),
            13 => self.context_hint.push_str("[E / Clique] Dormir na Cama (Avançar para o próximo dia)"),
            _ => {
                if self.map == MapId::Coop && ftx >= 0 && fty >= 0 && (ftx as usize) < INDOOR_W && (fty as usize) < INDOOR_H {
                    if self.coop_eggs[(fty as usize) * INDOOR_W + (ftx as usize)] > 0 {
                        self.context_hint.push_str("[E / Clique] Coletar Ovo do Ninho!");
                    }
                } else if self.map == MapId::Farm && ftx >= 0 && fty >= 0 && (ftx as usize) < FARM_W && (fty as usize) < FARM_H {
                    let plot = &self.farm_plots[(fty as usize) * FARM_W + (ftx as usize)];
                    if plot.harvest_ready {
                        if let Some(ck) = CropKind::from_u8(plot.crop) {
                            self.context_hint.push_str(&format!("[E / Clique] Colher {} maduro!", ck.def().name));
                        }
                    } else if plot.obstacle == obstacle::EGG {
                        self.context_hint.push_str("[E / Clique] Coletar Ovo Fresco!");
                    } else if plot.obstacle == obstacle::WILDFLOWER {
                        self.context_hint.push_str("[E / Clique] Colher Flor Silvestre!");
                    }
                }
            }
        }
    }

    // Interact key ('E' or right-click): Talk, Open Shop Counter, Sleep, Harvest, Collect Egg/Flower, Pet Animal!
    pub fn interact(&mut self) {
        let (ftx, fty) = self.front_tile();
        let t = self.get_tile(self.map, ftx, fty);
        if self.map == MapId::Mine {
            if self.mine_interact_tile(ftx, fty) { return; }
            if self.inv[self.selected_slot].item == ITEM_PICKAXE {
                self.mine_hit(ftx, fty);
            }
            return;
        }
        if self.map == MapId::Farmhouse && t == tiles::STOVE {
            self.kitchen_open = true;
            self.push_sfx(SFX_DOOR);
            return;
        }

        // Shop counter inside any shop!
        if t == tiles::COUNTER {
            self.active_shop = match self.map {
                MapId::GeneralStore => 1,
                MapId::RanchShop => 2,
                MapId::Blacksmith => 3,
                MapId::Tavern => 4,
                _ => 0,
            };
            if self.active_shop != 0 {
                self.push_sfx(SFX_DOOR);
                return;
            }
        }

        // Bed -> Sleep!
        if t == tiles::BED {
            self.advance_day(false);
            return;
        }

        // Nearby NPC -> Talk or open shop!
        if let Some(nid) = self.find_nearby_npc(30.0) {
            if NPCS[nid].vendor_kind > 0 {
                self.active_shop = NPCS[nid].vendor_kind;
                self.push_sfx(SFX_DOOR);
            } else {
                self.talk_to_npc(nid);
            }
            return;
        }

        // Shipping bin
        if t == tiles::SHIPPING_BIN {
            self.ship_selected_item();
            return;
        }

        // Feed trough
        if t == tiles::TROUGH {
            self.fill_trough();
            return;
        }

        // Pet nearby animal!
        if let Some(aidx) = self.find_nearby_animal(26.0) {
            self.pet_animal(aidx);
            return;
        }

        // Check player's own tile or front tile for ripe crop / egg / wildflower
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        if self.try_harvest_or_pickup(ftx, fty) || self.try_harvest_or_pickup(ptx, pty) {
            return;
        }
    }

    // Action / Use Held Item ('Space' or left-click on tile)
    pub fn use_active_item(&mut self, target_tx: i32, target_ty: i32) {
        // If already fishing, handle bite hook / cancel!
        if self.fishing.mode != FishingMode::Idle {
            if self.fishing.mode == FishingMode::WaitingBite {
                self.fishing.mode = FishingMode::Idle;
                self.push_sfx(SFX_ERROR);
                self.show_toast("Puxou cedo demais! Espere o '!' aparecer sobre a boia.");
            } else if self.fishing.mode == FishingMode::BiteAlert {
                self.start_fishing_minigame();
            }
            return;
        }

        // Face towards target
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        let (tx, ty) = if target_tx >= 0 && target_ty >= 0 && (target_tx - ptx).abs() <= 4 && (target_ty - pty).abs() <= 4 {
            if (target_tx - ptx).abs() > (target_ty - pty).abs() {
                self.pdir = if target_tx > ptx { 3 } else { 2 };
            } else if target_ty != pty {
                self.pdir = if target_ty > pty { 0 } else { 1 };
            }
            (target_tx, target_ty)
        } else {
            self.front_tile()
        };

        let held = self.inv[self.selected_slot].item;

        if held == ITEM_FISHING_ROD {
            self.try_cast_fishing_rod(target_tx, target_ty);
            return;
        }

        // Restrict regular farm tools/seeds to 2-tile reach
        let (tx, ty) = if (tx - ptx).abs() <= 2 && (ty - pty).abs() <= 2 {
            (tx, ty)
        } else {
            self.front_tile()
        };

        if self.map == MapId::Mine {
            if held == ITEM_PICKAXE {
                self.mine_hit(tx, ty);
                return;
            }
            if self.mine_interact_tile(tx, ty) { return; }
            if item_edible_energy(held) == 0 {
                self.show_toast("Use a Picareta para minerar. Cogumelos dão energia!");
                return;
            }
        }

        // First: if clicking ripe crop / egg / flower with non-destructive hand/seed, harvest it!
        if !matches!(held, ITEM_PICKAXE | ITEM_AXE) && self.try_harvest_or_pickup(tx, ty) {
            return;
        }

        // Check tile interactions (Shipping Bin, Bed, Shop Counter, Trough)
        let tile = self.get_tile(self.map, tx, ty);
        if matches!(held, ITEM_SCARECROW | ITEM_SPRINKLER | ITEM_SPRINKLER_PLUS) {
            self.place_structure(tx, ty);
            return;
        }
        if (ITEM_STONE_PATH..=ITEM_LAMP).contains(&held) {
            self.place_decoration(tx, ty);
            return;
        }
        if tile == tiles::STOVE && self.map == MapId::Farmhouse {
            self.kitchen_open = true;
            self.push_sfx(SFX_DOOR);
            return;
        }
        if tile == tiles::COUNTER {
            self.interact();
            return;
        }
        if tile == tiles::BED {
            self.advance_day(false);
            return;
        }
        if tile == tiles::SHIPPING_BIN && held != ITEM_NONE && !item_is_tool(held) {
            self.ship_selected_item();
            return;
        }
        if tile == tiles::TROUGH {
            self.fill_trough();
            return;
        }

        // Check gifting to nearby NPC when holding non-tool item!
        if held != ITEM_NONE && !item_is_tool(held) {
            if let Some(nid) = self.find_nearby_npc(28.0) {
                if NPCS[nid].romanceable {
                    self.gift_to_npc(nid, self.selected_slot);
                    return;
                }
            }
        }

        // Check animal care tools (Milker, Shears, Fodder, or Petting!)
        if let Some(aidx) = self.find_nearby_animal(26.0) {
            if self.care_for_animal(aidx) {
                return;
            }
            if held == ITEM_NONE {
                self.pet_animal(aidx);
                return;
            }
        }

        // Check eating edible food if holding food!
        let restore = item_edible_energy(held);
        let (food_buff_kind, food_buff_minutes) = food_buff(held);
        if restore > 0 && (self.energy < self.max_energy || food_buff_kind != BUFF_NONE) && item_is_seed(held).is_none() {
            // Only eat if not clicking shipping bin or NPC
            if tile != tiles::SHIPPING_BIN {
                self.energy = (self.energy + restore).min(self.max_energy);
                if food_buff_kind != BUFF_NONE {
                    self.buff_kind = food_buff_kind;
                    self.buff_minutes = food_buff_minutes + if self.has_node(NODE_MASTER_SEASONING) { 60.0 } else { 0.0 };
                }
                self.consume_slot(self.selected_slot, 1);
                self.push_sfx(SFX_EAT);
                self.spawn_particles(self.px, self.py - 10.0, 8, hex(0x7CE868), 4);
                self.show_toast(&format!("Delícia! +{} Energia{}", restore,
                    if food_buff_kind != BUFF_NONE { " e bônus temporário!" } else { " recuperada!" }));
                return;
            }
        }

        // Planting Seeds on Farm!
        if let Some(crop_kind) = item_is_seed(held) {
            if self.map == MapId::Farm && tx >= 0 && ty >= 0 && (tx as usize) < FARM_W && (ty as usize) < FARM_H {
                let idx = (ty as usize) * FARM_W + (tx as usize);
                let plot = &mut self.farm_plots[idx];
                if plot.tilled && !plot.has_crop && plot.obstacle == obstacle::NONE {
                    plot.has_crop = true;
                    plot.crop = crop_kind as u8;
                    plot.days_grown = 0;
                    plot.harvest_ready = false;
                    self.consume_slot(self.selected_slot, 1);
                    self.push_sfx(SFX_PLANT);
                    self.spawn_particles((tx * 16 + 8) as f32, (ty * 16 + 8) as f32, 6, hex(0x8CE063), 0);
                    return;
                } else if !plot.tilled {
                    self.show_toast("Are a terra com a Enxada (1) antes de plantar!");
                    self.push_sfx(SFX_ERROR);
                    return;
                }
            }
        }

        // Using one of the 5 Core Farm Tools!
        if (ITEM_HOE..=ITEM_SCYTHE).contains(&held) {
            //Refill watering can at any water tile or well without spending energy!
            if held == ITEM_WATERING_CAN && matches!(tile, tiles::WATER | tiles::WELL | tiles::FOUNTAIN) {
                self.water_charges = self.max_water;
                self.swing_timer = 0.32;
                self.push_sfx(SFX_WATER);
                self.spawn_particles((tx * 16 + 8) as f32, (ty * 16 + 8) as f32, 10, hex(0x66CCFF), 2);
                self.show_toast("Regador totalmente recarregado! 💧");
                return;
            }

            let cost = if self.buff_active(BUFF_VIGOR) || held == ITEM_SCYTHE { 1 } else { 2 };
            if self.energy < cost {
                self.show_toast("Sem energia! Coma algo na Pousada ou durma na Cama!");
                self.push_sfx(SFX_ERROR);
                return;
            }

            let tier = self.tool_levels[(held - 1) as usize];
            self.swing_timer = 0.32;

            // Upgraded Hoe & Watering Can affect wider multi-tile areas!
            let tiles_to_affect = self.compute_tool_area(tx, ty, held, tier);
            let mut worked_any = false;
            for (atx, aty) in tiles_to_affect {
                if self.apply_tool_on_tile(held, tier, atx, aty) {
                    worked_any = true;
                }
            }
            if worked_any {
                self.energy = (self.energy - cost).max(0);
            }
        }
    }
}

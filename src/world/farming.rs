//! Lavoura e coleta: área das ferramentas por nível, efeito de cada ferramenta num tile,
//! colheita, coleta de ovos e flores e a caixa de envio.
//!
//! # Onde fica na arquitetura
//!
//! Parte do núcleo de simulação (`src/`), compartilhado pelo jogo 2D (WASM) e pelo app HD-2D
//! (Bevy). Os métodos daqui são chamados pelos despachantes de `actions.rs`
//! (`use_active_item` e `interact`), nunca direto pelos frontends; o resultado aparece nas
//! duas telas porque ambas desenham os mesmos `farm_tiles` e `farm_plots`.
//!
//! # Modelo de dados da lavoura
//!
//! A fazenda tem dois grids paralelos de `FARM_W × FARM_H` tiles, indexados por
//! `y * FARM_W + x`:
//!
//! * `farm_tiles`: o terreno (`src/tiles.rs`): grama, água, cerca, estruturas colocadas...;
//! * `farm_plots`: um `FarmPlot` por tile com o estado agrícola: arado, regado, cultura,
//!   dias de crescimento, maduro e obstáculo natural (`tiles::obstacle`).
//!
//! O ciclo de uma cultura atravessa vários arquivos:
//!
//! ```text
//! enxada (aqui) → semente (actions.rs) → regador (aqui)
//!   → virada do dia (calendar.rs): canteiro regado ganha +1 em days_grown;
//!     days_grown >= days_to_grow ⇒ harvest_ready
//!   → colheita (aqui): itens + XP de Cultivo; culturas que rebrotam voltam alguns dias
//! ```
//!
//! Ordem de leitura sugerida: `compute_tool_area`, `apply_tool_on_tile`,
//! `try_harvest_or_pickup` e `ship_selected_item`.

use super::*;
use crate::progression::{NODE_HARVEST_HANDS, SKILL_FARMING};
use crate::tiles::{self, obstacle};

impl Game {
    /// Lista os tiles que um golpe de ferramenta atinge, conforme o item e o nível dele.
    ///
    /// `tx`, `ty`: tile alvo (em tiles); `item`: id da ferramenta; `tier`: nível em
    /// `tool_levels` (1 normal, 2 cobre, 3 prata, 4 ouro, 5 mithril). Devolve as coordenadas em
    /// tiles, começando pelo alvo; tiles fora da fazenda são descartados depois, em
    /// `apply_tool_on_tile`. Chamada por `use_active_item`. Não muda o estado.
    ///
    /// Só enxada, regador e foice ganham área; machado e picareta atingem sempre um tile. A área
    /// cresce a partir do alvo na direção em que o jogador olha (`pdir`, já virado para o alvo
    /// por `use_active_item`):
    ///
    /// ```text
    /// olhando para o sul (A = alvo, números = passos à frente, x = laterais)
    ///
    /// nível 1    nível 2    nível 3    níveis 4 e 5
    ///    A          A        x A x        x A x
    ///               1        x 1 x        x 1 x
    ///               2          2          x 2 x
    ///  1 tile    3 tiles    7 tiles      9 tiles
    /// ```
    ///
    /// Matemática: `(dx, dy)` é o vetor unitário da direção do olhar e `(-dy, dx)` é esse vetor
    /// girado 90°, a direção lateral. O passo `step` à frente fica em `alvo + step·(dx, dy)` e as
    /// laterais em `alvo + step·(dx, dy) ± (-dy, dx)`. O rótulo da loja para o nível 3 diz
    /// "Área 3x2", mas a forma real é o bloco 3×2 mais a ponta central do passo 2.
    pub(super) fn compute_tool_area(
        &self,
        tx: i32,
        ty: i32,
        item: u16,
        tier: u8,
    ) -> Vec<(i32, i32)> {
        // Capacidade 9: o maior caso (3×3), então o `Vec` nunca realoca.
        let mut out = Vec::with_capacity(9);
        out.push((tx, ty));
        if matches!(item, ITEM_HOE | ITEM_WATERING_CAN | ITEM_SCYTHE) && tier >= 2 {
            // Vetor da direção do olhar, em tiles (`pdir`: 0 sul, 1 norte, 2 oeste, 3 leste).
            let (dx, dy) = match self.pdir {
                0 => (0, 1),
                1 => (0, -1),
                2 => (-1, 0),
                _ => (1, 0),
            };
            // Cobre (2): linha de 3 tiles à frente.
            out.push((tx + dx, ty + dy));
            out.push((tx + dx * 2, ty + dy * 2));
            // Prata (3): laterais dos passos 0 e 1; ouro e mithril (4+): também do passo 2.
            if tier >= 3 {
                // Vetor perpendicular (rotação de 90°); os dois lados entram com `+` e `-`.
                let (px, py) = (-dy, dx);
                for step in 0..=2 {
                    if step == 2 && tier < 4 {
                        break;
                    }
                    out.push((tx + dx * step + px, ty + dy * step + py));
                    out.push((tx + dx * step - px, ty + dy * step - py));
                }
            }
        }
        out
    }

    /// Aplica o efeito de uma ferramenta num único tile e diz se algo mudou.
    ///
    /// `item`: id da ferramenta; `_tier`: nível (hoje não altera o efeito por tile, só a área
    /// calculada em `compute_tool_area`); `tx`, `ty`: tile, em tiles. Chamada por
    /// `use_active_item` para cada tile da área. O retorno `true` ("trabalhou") faz o chamador
    /// cobrar a energia do golpe uma vez, mesmo que vários tiles mudem.
    ///
    /// Efeitos por ferramenta (só na fazenda, fora da borda de 1 tile):
    ///
    /// * **enxada**: ara grama livre fora do pasto; com chuva o canteiro já nasce regado; 1 chance
    ///   em 35 de achar 15 de ouro;
    /// * **regador**: rega canteiro arado e gasta 1 carga (mesmo se já estava regado); só conta
    ///   como trabalho se o canteiro estava seco; sem cargas, avisa e falha;
    /// * **machado**: tira galho (+2 madeira) ou erva daninha;
    /// * **picareta**: recolhe decoração (em qualquer mapa) ou estrutura colocada; quebra pedra
    ///   (+2 pedras) ou rocha com minério (+1 pedra, +2 minérios); desfaz terra arada sem cultura;
    /// * **foice**: corta capim alto (+2 de ração) ou erva daninha (25% de chance de uma semente
    ///   silvestre).
    ///
    /// Também toca o som da ferramenta e solta partículas. Os itens são dados com `add_item` sem
    /// conferir o retorno: com a mochila cheia, o obstáculo some e o item se perde.
    pub(super) fn apply_tool_on_tile(&mut self, item: u16, _tier: u8, tx: i32, ty: i32) -> bool {
        if item == ITEM_PICKAXE && self.retrieve_decoration(tx, ty) {
            return true;
        }
        // Só a fazenda tem lavoura; a borda de 1 tile em volta do mapa nunca é afetada.
        if self.map != MapId::Farm
            || tx < 1
            || ty < 1
            || tx >= (FARM_W as i32 - 1)
            || ty >= (FARM_H as i32 - 1)
        {
            return false;
        }
        let idx = (ty as usize) * FARM_W + (tx as usize);
        let tile = self.farm_tiles[idx];
        // Centro do tile em pixels da simulação, para as partículas.
        let wx = (tx * 16 + 8) as f32;
        let wy = (ty * 16 + 8) as f32;

        match item {
            ITEM_HOE => {
                self.push_sfx(SFX_HOE);
                // Não ara dentro do pasto cercado dos animais (tiles x 26..=40, y 3..=13; o mesmo
                // retângulo barra estruturas em `place_structure`).
                if tile == tiles::GRASS && !((26..=40).contains(&tx) && (3..=13).contains(&ty)) {
                    let obs = self.farm_plots[idx].obstacle;
                    if obs == obstacle::NONE && !self.farm_plots[idx].tilled {
                        self.farm_plots[idx].tilled = true;
                        if self.weather == Weather::Rainy {
                            self.farm_plots[idx].watered = true;
                        }
                        self.spawn_particles(wx, wy, 5, hex(0x8F5D38), 0);
                        // Pequena chance (1 em 35) de desenterrar 15 de ouro.
                        if self.rand_u32().is_multiple_of(35) {
                            self.gold += 15;
                            self.show_toast("Achou +15g enterrados na terra!");
                        }
                        return true;
                    }
                }
                false
            }
            ITEM_WATERING_CAN => {
                if self.water_charges <= 0 {
                    self.show_toast("Regador vazio! Recarregue no Poço ou Lago!");
                    self.push_sfx(SFX_ERROR);
                    return false;
                }
                if self.farm_plots[idx].tilled {
                    let was_dry = !self.farm_plots[idx].watered;
                    self.farm_plots[idx].watered = true;
                    // Uma carga por canteiro que estava seco: regar o que já está regado não
                    // muda nada, então não gasta água — a mesma regra da energia, que só é
                    // cobrada quando algum tile mudou (AUD-10).
                    if was_dry {
                        self.water_charges = (self.water_charges - 1).max(0);
                    }
                    self.push_sfx(SFX_WATER);
                    self.spawn_particles(wx, wy, 6, hex(0x5CC8FF), 2);
                    return was_dry;
                }
                false
            }
            ITEM_AXE => {
                self.push_sfx(SFX_CHOP);
                if self.farm_plots[idx].obstacle == obstacle::BRANCH {
                    // Itens primeiro: sem espaço, o galho fica e o golpe não conta (sem energia).
                    if !self.add_item(ITEM_WOOD, 2) {
                        self.warn_inventory_full();
                        return false;
                    }
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.spawn_particles(wx, wy, 8, hex(0xB57845), 0);
                    return true;
                } else if self.farm_plots[idx].obstacle == obstacle::WEED {
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.spawn_particles(wx, wy, 5, hex(0x59B548), 0);
                    return true;
                }
                false
            }
            ITEM_PICKAXE => {
                self.push_sfx(SFX_PICK);
                if self.retrieve_structure(tx, ty) {
                    return true;
                }
                let obs = self.farm_plots[idx].obstacle;
                if obs == obstacle::STONE {
                    if !self.add_item(ITEM_STONE, 2) {
                        self.warn_inventory_full();
                        return false;
                    }
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.spawn_particles(wx, wy, 8, hex(0x9BA4B5), 0);
                    return true;
                } else if obs == obstacle::ORE_ROCK {
                    // Pedra e minério juntos ou nenhum dos dois (`add_items` é tudo ou nada).
                    if !self.add_items(&[(ITEM_STONE, 1), (ITEM_ORE, 2)]) {
                        self.warn_inventory_full();
                        return false;
                    }
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.spawn_particles(wx, wy, 10, hex(0xFFA03B), 4);
                    self.show_toast("+2 Minérios Brilhantes coletados!");
                    return true;
                } else if self.farm_plots[idx].tilled && !self.farm_plots[idx].has_crop {
                    // Desfaz o arado (útil para liberar espaço para estruturas e decorações).
                    self.farm_plots[idx].tilled = false;
                    self.farm_plots[idx].watered = false;
                    return true;
                }
                false
            }
            ITEM_SCYTHE => {
                self.push_sfx(SFX_SCYTHE);
                let obs = self.farm_plots[idx].obstacle;
                if obs == obstacle::TALL_GRASS {
                    if !self.add_item(ITEM_FODDER, 2) {
                        self.warn_inventory_full();
                        return false;
                    }
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    self.spawn_particles(wx, wy, 7, hex(0x8BE05C), 0);
                    return true;
                } else if obs == obstacle::WEED {
                    self.farm_plots[idx].obstacle = obstacle::NONE;
                    // `& 3 == 0`: 1 chance em 4. A semente sorteada é uma das quatro primeiras
                    // culturas (`ITEM_SEED_BASE + 0..=3`: nabo, batata, morango, cenoura).
                    // O mato sai de qualquer jeito (cortar não rende item garantido); a
                    // semente é um achado de sorte e só é achada se couber na mochila. O
                    // sorteio acontece igual nos dois casos, para não mudar a sequência
                    // do gerador aleatório.
                    if (self.rand_u32() & 3) == 0 {
                        let seed_off = (self.rand_u32() % 4) as u16;
                        if self.add_item(ITEM_SEED_BASE + seed_off, 1) {
                            self.show_toast("Achou uma Semente Silvestre cortando o mato!");
                        } else {
                            self.show_toast("Havia uma semente no mato, mas a mochila está cheia.");
                        }
                    }
                    self.spawn_particles(wx, wy, 6, hex(0x59B548), 0);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    /// Colhe a cultura madura ou recolhe o ovo/flor do tile `(tx, ty)` (em tiles).
    ///
    /// Chamada por `interact` (tile à frente e tile do jogador) e por `use_active_item` (com
    /// qualquer item exceto picareta e machado). Devolve `true` quando a ação foi consumida,
    /// inclusive quando a colheita falha por mochila cheia (o aviso já foi dado).
    ///
    /// Casos:
    ///
    /// * **galinheiro**: `coop_eggs` (0 vazio, 1 ovo, 2 ovo dourado) vira o item correspondente;
    /// * **fazenda, obstáculo**: ovo no chão ou flor silvestre vão para a mochila;
    /// * **fazenda, cultura madura**: rende `qty` unidades (fórmula abaixo); culturas de colheita
    ///   única liberam o canteiro, as que rebrotam voltam `regrow_days` dias no crescimento;
    ///   dá `14 + 4·qty` de XP de Cultivo.
    ///
    /// Quantidade colhida (cada termo booleano vale 0 ou 1):
    ///
    /// ```text
    /// qty = harvest_min + (rand % (harvest_max - harvest_min + 1))   sorteio uniforme na faixa
    ///     + nó "Mãos de Colheita"                                    (NODE_HARVEST_HANDS)
    ///     + espantalho a até 3 tiles                                 (scarecrow_near)
    ///     + bônus de colheita ativo                                  (BUFF_HARVEST)
    /// ```
    ///
    /// Com a mochila cheia nada é recolhido: o ovo, a flor ou a cultura madura ficam onde estão,
    /// com aviso (AUD-03).
    pub(super) fn try_harvest_or_pickup(&mut self, tx: i32, ty: i32) -> bool {
        if self.map == MapId::Coop
            && tx >= 0
            && ty >= 0
            && (tx as usize) < INDOOR_W
            && (ty as usize) < INDOOR_H
        {
            let cidx = (ty as usize) * INDOOR_W + (tx as usize);
            // Conteúdo do ninho: 0 vazio, 1 ovo, 2 ovo dourado.
            let eg = self.coop_eggs[cidx];
            if eg > 0 {
                let it = if eg == 2 { ITEM_GOLDEN_EGG } else { ITEM_EGG };
                if !self.add_item(it, 1) {
                    self.warn_inventory_full();
                    return true;
                }
                self.coop_eggs[cidx] = 0;
                self.push_sfx(SFX_HARVEST);
                self.spawn_particles(
                    (tx * 16 + 8) as f32,
                    (ty * 16 + 8) as f32,
                    7,
                    hex(0xFFF3B0),
                    4,
                );
                self.show_toast(&format!("{} coletado no Galinheiro! 🥚", item_name(it)));
                return true;
            }
            return false;
        }
        if self.map != MapId::Farm
            || tx < 0
            || ty < 0
            || (tx as usize) >= FARM_W
            || (ty as usize) >= FARM_H
        {
            return false;
        }
        let idx = (ty as usize) * FARM_W + (tx as usize);
        // Centro do tile em pixels da simulação, para as partículas.
        let wx = (tx * 16 + 8) as f32;
        let wy = (ty * 16 + 8) as f32;

        if self.farm_plots[idx].obstacle == obstacle::EGG {
            if !self.add_item(ITEM_EGG, 1) {
                self.warn_inventory_full();
                return true;
            }
            self.farm_plots[idx].obstacle = obstacle::NONE;
            self.push_sfx(SFX_HARVEST);
            self.spawn_particles(wx, wy, 7, hex(0xFFF3B0), 4);
            self.show_toast("Ovo Fresco coletado! 🥚");
            return true;
        }
        if self.farm_plots[idx].obstacle == obstacle::WILDFLOWER {
            if !self.add_item(ITEM_WILDFLOWER, 1) {
                self.warn_inventory_full();
                return true;
            }
            self.farm_plots[idx].obstacle = obstacle::NONE;
            self.push_sfx(SFX_HARVEST);
            self.spawn_particles(wx, wy, 6, hex(0xFF85AD), 4);
            self.show_toast("Flor Silvestre colhida! 🌸");
            return true;
        }
        if self.farm_plots[idx].has_crop && self.farm_plots[idx].harvest_ready {
            if let Some(kind) = CropKind::from_u8(self.farm_plots[idx].crop) {
                let def = kind.def();
                // Número de resultados possíveis do sorteio: `harvest_min..=harvest_max`.
                let span = (def.harvest_max - def.harvest_min + 1) as u32;
                let qty = def.harvest_min as u16
                    + (self.rand_u32() % span) as u16
                    + self.has_node(NODE_HARVEST_HANDS) as u16
                    + self.scarecrow_near(tx, ty) as u16
                    + self.buff_active(BUFF_HARVEST) as u16;
                // Os ids das colheitas seguem a ordem de `CropKind` a partir de `ITEM_CROP_BASE`.
                let item_id = ITEM_CROP_BASE + kind as u16;
                if !self.add_item(item_id, qty) {
                    self.warn_inventory_full();
                    return true;
                }
                if def.regrow_days > 0 {
                    // A cultura que rebrota continua plantada: recua `regrow_days` dias no
                    // crescimento e precisa de outras tantas noites regada para amadurecer.
                    self.farm_plots[idx].harvest_ready = false;
                    self.farm_plots[idx].days_grown =
                        def.days_to_grow.saturating_sub(def.regrow_days);
                } else {
                    self.farm_plots[idx].has_crop = false;
                    self.farm_plots[idx].harvest_ready = false;
                    self.farm_plots[idx].days_grown = 0;
                }
                self.push_sfx(SFX_HARVEST);
                let xp = 14 + qty as u32 * 4;
                self.spawn_particles(wx, wy, 10, hex(0xFFE566), 4);
                self.show_toast(&format!("Colheu {}x {}! 🌾 +{} XP", qty, def.name, xp));
                self.gain_skill_xp(SKILL_FARMING, xp);
                return true;
            }
        }
        false
    }

    /// Põe uma unidade do item selecionado na caixa de envio; o ouro chega na manhã seguinte.
    ///
    /// Chamada por `interact` e por `use_active_item` quando o alvo é a caixa de envio. O preço
    /// é `item_sell_price(item, season)` (colheitas valem 30% a mais na estação ideal) e se
    /// acumula em `pending_shipping_gold`, que `advance_day` (`calendar.rs`) paga e zera. Recusa,
    /// com aviso e som de erro, mão vazia, ferramentas e itens sem preço de venda. Diferente de
    /// vender na loja (`shop_sell_slot`), que paga na hora.
    pub(super) fn ship_selected_item(&mut self) {
        let item = self.inv[self.selected_slot].item;
        let price = item_sell_price(item, self.season);
        if item == ITEM_NONE || item_is_tool(item) || price == 0 {
            self.show_toast("Selecione uma colheita, ovo, leite ou recurso para enviar!");
            self.push_sfx(SFX_ERROR);
            return;
        }
        let name = item_name(item);
        self.consume_slot(self.selected_slot, 1);
        self.pending_shipping_gold += price;
        self.push_sfx(SFX_COIN);
        self.spawn_particles(self.px, self.py - 8.0, 8, hex(0xFFD23F), 4);
        self.show_toast(&format!(
            "Enviou {} (+{}g amanhã! Total na caixa: {}g)",
            name, price, self.pending_shipping_gold
        ));
    }
}

/// Testes de como a progressão (estruturas, nós de habilidade) altera a colheita.
#[cfg(test)]
mod progression_tests {
    use super::*;

    /// Um espantalho a 1 tile rende +1 nabo, e o XP cresce junto (14 + 4·2 = 22).
    #[test]
    fn harvesting_near_scarecrow_gives_extra_crop_and_xp() {
        let mut game = Game::new();
        let (tx, ty) = (10, 10);
        let idx = ty as usize * FARM_W + tx as usize;
        game.farm_plots[idx] = FarmPlot {
            tilled: true,
            watered: true,
            has_crop: true,
            crop: CropKind::Turnip as u8,
            days_grown: 4,
            harvest_ready: true,
            obstacle: 0,
        };
        game.structures.push(PlacedStructure {
            x: 11,
            y: 10,
            kind: 0,
        });
        let before = game.item_count(ITEM_CROP_BASE);
        assert!(game.try_harvest_or_pickup(tx, ty));
        assert_eq!(game.item_count(ITEM_CROP_BASE), before + 2);
        assert_eq!(game.skill_xp[0], 22);
    }
}

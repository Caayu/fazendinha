//! Ações do jogador sobre o mundo: interagir (`E` / botão direito), usar o item da mão
//! (`Espaço` / botão esquerdo) e a dica de contexto que diz o que cada ação faria agora.
//!
//! # Onde fica na arquitetura
//!
//! Este arquivo é parte do núcleo de simulação (`src/`), a fonte da verdade compartilhada pelos
//! dois frontends: o jogo 2D do navegador (`web/app.js` + `src/render`, ligado pelas exportações
//! de `src/wasm_api.rs`) e o app HD-2D em Bevy (`crates/cozy_hd2d`). Nenhum frontend decide regra
//! de jogo: eles traduzem teclado, mouse e toque em chamadas a `Game` (quase sempre pelos comandos
//! de `src/commands.rs`) e depois só desenham o estado resultante. Os métodos de `Game` ficam
//! espalhados em vários `impl Game`, um por domínio; aqui ficam os "despachantes" de entrada.
//!
//! # Fluxo
//!
//! ```text
//! E / botão direito        ─► Game::press_interact (commands.rs) ─► interact
//! Espaço                   ─► Game::press_action   (commands.rs) ─► use_active_item(tile à frente)
//! clique esquerdo no mundo ─► Game::click_world    (commands.rs) ─► use_active_item(tile clicado)
//! Game::tick (tick.rs), no fim de cada quadro                    ─► update_context_hint
//! ```
//!
//! `interact` e `use_active_item` olham o mapa, o tile alvo, quem está perto e o item na mão, e
//! delegam ao módulo do domínio certo (`farming.rs`, `fishing.rs`, `livestock.rs`,
//! `villagers.rs`, `src/mine.rs`, `src/progression.rs`, `calendar.rs`). A **ordem dos testes é a
//! regra de prioridade**: o primeiro caso que se aplica consome a ação e retorna.
//!
//! Ordem de leitura sugerida: `interact` (a mais curta), depois `use_active_item` e por fim
//! `update_context_hint`, que espelha as duas para o HUD.
//!
//! Unidades: posições do jogador (`px`, `py`) em pixels da simulação (16 por tile, `y` cresce
//! para o sul); alvos (`tx`, `ty`) em tiles. `(px as i32) >> 4` converte pixel em tile: o
//! deslocamento de 4 bits divide por 16 arredondando para baixo.

use super::*;
use crate::progression::NODE_MASTER_SEASONING;
use crate::tiles::{self, obstacle};

impl Game {
    /// Recalcula `context_hint`, a dica do HUD sobre o que as ações fariam agora.
    ///
    /// Chamada por `Game::tick` no fim de cada quadro. O 2D recebe o texto no campo `hint` do JSON
    /// da UI (`build_ui_json` em `wasm_api.rs`) e o mostra quando não há loja, diálogo nem resumo
    /// da manhã; o HD-2D lê `context_hint` direto (`crates/cozy_hd2d/src/ui/hud.rs`) e também o
    /// esconde durante a pesca. Só escreve em `context_hint`; não muda nenhuma outra parte do jogo.
    ///
    /// Algoritmo: a primeira regra que se aplica escreve a dica e retorna. A ordem imita a
    /// prioridade de `interact` e `use_active_item`:
    ///
    /// 1. na mina: descreve o tile à frente (rocha, baú, escadas, cogumelo, elevador) ou mostra o
    ///    andar e o bioma;
    /// 2. entrada da caverna na montanha; fogão da casa da fazenda;
    /// 3. aldeão a até 28 px: abrir loja, entregar presente (item não ferramenta) ou conversar;
    /// 4. animal a até 24 px: ordenhar, tosquiar ou fazer carinho;
    /// 5. pesca em andamento, ou vara na mão com água ao alcance;
    /// 6. o tile à frente (fogão, balcão, caixa de envio, água, cocho, cama);
    /// 7. ovo no ninho do galinheiro; na fazenda, colheita madura, ovo ou flor silvestre.
    ///
    /// Se nada se aplica, a dica fica vazia. Os raios aqui (28 px e 24 px) são um pouco menores
    /// que os de `interact` (30 px e 26 px). Custo por quadro: O(aldeões + animais) nas buscas de
    /// vizinhos; os ramos com `format!` alocam uma `String` temporária.
    pub(super) fn update_context_hint(&mut self) {
        self.context_hint.clear();
        // Tile à frente do jogador, em tiles.
        let (fx, fy) = self.front_tile();
        if self.map == MapId::Mine {
            let tile = self.get_tile(self.map, fx, fy);
            self.context_hint = match tile {
                tiles::ROCK..=tiles::CRYSTAL_VEIN => {
                    "[Picareta + Espaço / Clique] Quebrar rocha".into()
                }
                tiles::CHEST => "[E / Clique] Abrir baú de marco".into(),
                tiles::STAIRS_SEALED => format!(
                    "Escada selada · {}/{} rochas",
                    self.mine_broken,
                    self.mine_stairs_needed()
                ),
                tiles::MUSHROOM => "[E / Clique] Coletar Cogumelo Luminoso".into(),
                tiles::LIFT => "Elevador de saída · caminhe sobre ele".into(),
                tiles::STAIRS_OPEN => "Escada revelada · caminhe sobre ela".into(),
                _ => format!(
                    "Mina {} / {} · {}",
                    self.mine_floor,
                    MINE_FLOORS,
                    crate::mine::mine_biome(self.mine_floor)
                ),
            };
            return;
        }
        if self.map == MapId::Mountain && self.get_tile(self.map, fx, fy) == tiles::CAVE_ENTRANCE {
            self.context_hint
                .push_str("Entrada da Mina · caminhe pela abertura da caverna");
            return;
        }
        if self.map == MapId::Farmhouse && self.get_tile(self.map, fx, fy) == tiles::STOVE {
            self.context_hint
                .push_str("[E / Clique] Cozinhar no fogão · [C] livro de receitas");
            return;
        }
        // Aldeão ao alcance (`NPC_REACH_PX`, o mesmo de `interact`). `vendor_kind > 0` marca os
        // lojistas, que abrem a loja em vez de conversar.
        if let Some(nid) = self.find_nearby_npc(NPC_REACH_PX) {
            let name = NPCS[nid].name;
            let held = self.inv[self.selected_slot].item;
            if NPCS[nid].vendor_kind > 0 {
                self.context_hint
                    .push_str(&format!("[E / Clique] Abrir Loja de {}", name));
            } else if held != ITEM_NONE && !item_is_tool(held) {
                self.context_hint.push_str(&format!(
                    "[E] Conversar • [Espaço/Clique] Entregar {} para {}",
                    item_name(held),
                    name
                ));
            } else {
                self.context_hint
                    .push_str(&format!("[E / Clique] Conversar com {}", name));
            }
            return;
        }

        // Animal ao alcance (`ANIMAL_CARE_REACH`), em qualquer mapa onde ele esteja (pasto, celeiro
        // ou galinheiro).
        // Ordenha só com a vaca pronta; tosquia só com a lã crescida (`wool_days == 0`).
        if let Some(aidx) = self.find_nearby_animal(crate::commands::ANIMAL_CARE_REACH) {
            let a = &self.animals[aidx];
            let held = self.inv[self.selected_slot].item;
            if a.kind == AnimalKind::Cow && held == ITEM_MILKER && a.product_ready {
                self.context_hint
                    .push_str(&format!("[Espaço / Clique] Ordenhar {}", a.name));
            } else if a.kind == AnimalKind::Sheep && held == ITEM_SHEARS && a.wool_days == 0 {
                self.context_hint
                    .push_str(&format!("[Espaço / Clique] Tosquiar {}", a.name));
            } else {
                self.context_hint.push_str(&format!(
                    "[E / Clique] Fazer carinho em {} ({})",
                    a.name,
                    a.kind.name()
                ));
            }
            return;
        }

        // Daqui em diante a dica depende do tile à frente (o mesmo de `fx, fy`) e do item na mão.
        let (ftx, fty) = self.front_tile();
        let t = self.get_tile(self.map, ftx, fty);
        let held = self.inv[self.selected_slot].item;
        // Pesca: as duas primeiras etapas da máquina de estados (ver `fishing.rs`). Com a vara na
        // mão, `find_cast_water_tile(-1, -1)` procura água só na direção em que o jogador olha.
        if self.fishing.mode == FishingMode::WaitingBite {
            self.context_hint
                .push_str("🎣 Aguarde o sinal '!' dourado aparecer na boia...");
            return;
        } else if self.fishing.mode == FishingMode::BiteAlert {
            self.context_hint
                .push_str("⚡ [Espaço / Clique] FISGOU!! Puxe agora!!");
            return;
        } else if held == ITEM_FISHING_ROD && self.find_cast_water_tile(-1, -1).is_some() {
            self.context_hint
                .push_str("🎣 [Espaço / Clique na Água] Arremessar Vara de Pesca!");
            return;
        }
        // O fogão não aparece aqui: ele só existe na casa da fazenda, tratada acima (o braço que
        // havia era inalcançável; AUD-11).
        match t {
            // Balcão das lojas.
            tiles::COUNTER => self
                .context_hint
                .push_str("[E / Clique] Atender no Balcão da Loja"),
            tiles::SHIPPING_BIN => self
                .context_hint
                .push_str("[Espaço / E] Vender item selecionado na Caixa de Envio"),
            // Onde o regador é recarregado (a dica aparece com qualquer item na mão).
            tiles::WELL | tiles::WATER | tiles::FOUNTAIN => self
                .context_hint
                .push_str("[Espaço] Recarregar Regador na Água"),
            // Mostra quantas porções de ração restam no cocho.
            tiles::TROUGH => self.context_hint.push_str(&format!(
                "[Espaço / E] Cocho de Ração ({} porções)",
                self.trough_feed
            )),
            tiles::BED => self
                .context_hint
                .push_str("[E / Clique] Dormir na Cama (Avançar para o próximo dia)"),
            _ => {
                // Os grids são vetores planos indexados por `y * largura + x`; as comparações com
                // `>= 0` e `< largura/altura` evitam ler fora deles.
                if self.map == MapId::Coop
                    && ftx >= 0
                    && fty >= 0
                    && (ftx as usize) < INDOOR_W
                    && (fty as usize) < INDOOR_H
                {
                    if self.coop_eggs[(fty as usize) * INDOOR_W + (ftx as usize)] > 0 {
                        self.context_hint
                            .push_str("[E / Clique] Coletar Ovo do Ninho!");
                    }
                } else if self.map == MapId::Farm
                    && ftx >= 0
                    && fty >= 0
                    && (ftx as usize) < FARM_W
                    && (fty as usize) < FARM_H
                {
                    let plot = &self.farm_plots[(fty as usize) * FARM_W + (ftx as usize)];
                    if plot.harvest_ready {
                        if let Some(ck) = CropKind::from_u8(plot.crop) {
                            self.context_hint.push_str(&format!(
                                "[E / Clique] Colher {} maduro!",
                                ck.def().name
                            ));
                        }
                    } else if plot.obstacle == obstacle::EGG {
                        self.context_hint
                            .push_str("[E / Clique] Coletar Ovo Fresco!");
                    } else if plot.obstacle == obstacle::WILDFLOWER {
                        self.context_hint
                            .push_str("[E / Clique] Colher Flor Silvestre!");
                    }
                }
            }
        }
    }

    /// Ação de interagir (`E` ou botão direito): conversar, abrir loja, dormir, colher, recolher
    /// ovo ou flor, fazer carinho.
    ///
    /// Chamada por `press_interact` (quando nenhum modal está aberto), por `click_world` (botão
    /// direito, ou clique num animal sem ferramenta de cuidado) e por `use_active_item` quando o
    /// alvo é um balcão. Age sobre o tile à frente do jogador (`front_tile`), nunca sobre o tile
    /// clicado.
    ///
    /// Prioridade (o primeiro caso que se aplica encerra):
    ///
    /// 1. na mina: baú/cogumelo do tile (`mine_interact_tile`) ou, com a picareta, um golpe;
    /// 2. fogão da casa: abre a cozinha (`kitchen_open`, um modal);
    /// 3. balcão: abre a loja do prédio (`active_shop` 1 armazém, 2 rancho, 3 ferraria, 4 taverna);
    /// 4. cama: dorme (`advance_day(false)`, a virada de dia normal);
    /// 5. aldeão a até 30 px: loja (lojistas) ou conversa (`talk_to_npc`);
    /// 6. caixa de envio: envia uma unidade do item selecionado;
    /// 7. cocho: abastece com ração da mochila;
    /// 8. animal a até 26 px: carinho;
    /// 9. colheita madura, ovo ou flor no tile à frente ou no tile onde o jogador está.
    ///
    /// Efeitos: muda o estado do `Game` conforme o caso e enfileira sons (`push_sfx`).
    pub fn interact(&mut self) {
        let (ftx, fty) = self.front_tile();
        let t = self.get_tile(self.map, ftx, fty);
        if self.map == MapId::Mine {
            if self.mine_interact_tile(ftx, fty) {
                return;
            }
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

        // Balcão de qualquer loja: o mapa diz qual loja abrir. Num balcão fora dessas lojas
        // `active_shop` fica 0 e a ação continua para os próximos casos.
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

        // Cama: dormir encerra o dia sem a penalidade de desmaio (`passed_out = false`).
        if t == tiles::BED {
            self.advance_day(false);
            return;
        }

        // Aldeão próximo: lojistas abrem a loja deles (`vendor_kind` usa a mesma numeração de
        // `active_shop`); os demais conversam.
        if let Some(nid) = self.find_nearby_npc(NPC_REACH_PX) {
            if NPCS[nid].vendor_kind > 0 {
                self.active_shop = NPCS[nid].vendor_kind;
                self.push_sfx(SFX_DOOR);
            } else {
                self.talk_to_npc(nid);
            }
            return;
        }

        // Caixa de envio: vende uma unidade do item selecionado (pago na manhã seguinte).
        if t == tiles::SHIPPING_BIN {
            self.ship_selected_item();
            return;
        }

        // Cocho de ração.
        if t == tiles::TROUGH {
            self.fill_trough();
            return;
        }

        // Carinho no animal mais próximo ao alcance.
        if let Some(aidx) = self.find_nearby_animal(crate::commands::ANIMAL_CARE_REACH) {
            self.pet_animal(aidx);
            return;
        }

        // Por último, coleta no tile à frente ou, se não houver nada lá, no tile sob o jogador
        // (o jogador pode estar parado em cima de uma flor ou de um ovo).
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        if !self.try_harvest_or_pickup(ftx, fty) {
            self.try_harvest_or_pickup(ptx, pty);
        }
    }

    /// Ação principal (`Espaço` ou clique esquerdo): usa o item da mão sobre o tile alvo.
    ///
    /// `target_tx`, `target_ty`: tile alvo, em tiles. `press_action` passa o tile à frente;
    /// `click_world` passa o tile clicado. Um valor negativo significa "sem alvo" e cai no tile à
    /// frente. O HD-2D usa `click_target` (`commands.rs`) para não enviar cliques fora de
    /// alcance; mesmo assim este método refaz as checagens de alcance.
    ///
    /// Passos (o primeiro caso que se aplica encerra):
    ///
    /// 1. pesca em curso: em `WaitingBite`, puxar cedo cancela; em `BiteAlert`, fisga e abre o
    ///    minijogo; em `Reeling`, nada (o minijogo é controlado por `fishing.reel_hold`);
    /// 2. vira o jogador para o alvo se ele estiver a até 4 tiles (distância de Chebyshev, o maior
    ///    dos dois eixos); senão usa o tile à frente;
    /// 3. vara de pesca: arremessa (alcance de 4 tiles);
    /// 4. demais itens: alcance de 2 tiles; fora disso, volta ao tile à frente;
    /// 5. mina: picareta golpeia, baú/cogumelo são coletados; só comida segue adiante;
    /// 6. colheita/coleta com qualquer item que não seja picareta ou machado;
    /// 7. coloca espantalho/irrigador ou decoração;
    /// 8. tiles especiais: fogão, balcão, cama, caixa de envio (item vendável), cocho;
    /// 9. presente a um pretendente próximo (item que não é ferramenta);
    /// 10. ferramentas de cuidado (ordenhadeira, tosquiadeira, ração) ou carinho de mão vazia;
    /// 11. comer o item, se ele dá energia e há energia a recuperar ou um bônus a ganhar;
    /// 12. plantar a semente em terra arada da fazenda;
    /// 13. ferramentas básicas (enxada, regador, machado, picareta, foice) na área do nível.
    ///
    /// Efeitos: muda energia, inventário, canteiros e outros campos do `Game`; enfileira sons,
    /// partículas e avisos (`show_toast`).
    pub fn use_active_item(&mut self, target_tx: i32, target_ty: i32) {
        // Pesca em andamento: o mesmo botão serve para fisgar (ou cancelar se ainda é cedo).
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

        // Vira o jogador para o alvo: escolhe o eixo de maior diferença. `pdir`: 0 sul (baixo),
        // 1 norte (cima), 2 oeste (esquerda), 3 leste (direita). Alvo no próprio tile do jogador
        // não muda a direção.
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        let (tx, ty) = if target_tx >= 0
            && target_ty >= 0
            && (target_tx - ptx).abs() <= 4
            && (target_ty - pty).abs() <= 4
        {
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

        // A vara recebe o alvo original: `find_cast_water_tile` tem as próprias regras de alcance.
        if held == ITEM_FISHING_ROD {
            self.try_cast_fishing_rod(target_tx, target_ty);
            return;
        }

        // Ferramentas e sementes alcançam até 2 tiles em cada eixo (o mesmo `reach` de
        // `click_target`); além disso a ação cai no tile à frente.
        let (tx, ty) = if (tx - ptx).abs() <= 2 && (ty - pty).abs() <= 2 {
            (tx, ty)
        } else {
            self.front_tile()
        };

        // Na mina só a picareta, os tiles interativos e a comida fazem algo.
        if self.map == MapId::Mine {
            if held == ITEM_PICKAXE {
                self.mine_hit(tx, ty);
                return;
            }
            if self.mine_interact_tile(tx, ty) {
                return;
            }
            if item_edible_energy(held) == 0 {
                self.show_toast("Use a Picareta para minerar. Cogumelos dão energia!");
                return;
            }
        }

        // Primeiro: colher/coletar no alvo com qualquer item "não destrutivo". Picareta e machado
        // ficam de fora porque o golpe deles tem outro efeito no mesmo tile.
        if !matches!(held, ITEM_PICKAXE | ITEM_AXE) && self.try_harvest_or_pickup(tx, ty) {
            return;
        }

        // Itens que se colocam no mundo e tiles com interação própria.
        let tile = self.get_tile(self.map, tx, ty);
        if matches!(held, ITEM_SCARECROW | ITEM_SPRINKLER | ITEM_SPRINKLER_PLUS) {
            self.place_structure(tx, ty);
            return;
        }
        // `ITEM_STONE_PATH..=ITEM_LAMP` é a faixa contígua de ids das seis decorações.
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

        // Presente: só para pretendentes (`romanceable`) ao alcance, e só com item que não seja
        // ferramenta. Vale o aldeão mais próximo, não necessariamente o tile clicado.
        if held != ITEM_NONE && !item_is_tool(held) {
            if let Some(nid) = self.find_nearby_npc(NPC_REACH_PX) {
                if NPCS[nid].romanceable {
                    self.gift_to_npc(nid, self.selected_slot);
                    return;
                }
            }
        }

        // Animal ao alcance: ferramenta de cuidado (ordenhadeira, tosquiadeira, ração) ou
        // carinho de mão vazia. Com outros itens a ação segue adiante.
        if let Some(aidx) = self.find_nearby_animal(crate::commands::ANIMAL_CARE_REACH) {
            if self.care_for_animal(aidx) {
                return;
            }
            if held == ITEM_NONE {
                self.pet_animal(aidx);
                return;
            }
        }

        // Comer: `restore` é a energia que o item devolve (0 = não comestível); pratos da cozinha
        // também dão um bônus temporário (`food_buff`: tipo e duração em minutos de jogo). Come
        // se há energia a recuperar ou se o prato traz bônus.
        let restore = item_edible_energy(held);
        let (food_buff_kind, food_buff_minutes) = food_buff(held);
        if restore > 0
            && (self.energy < self.max_energy || food_buff_kind != BUFF_NONE)
            && item_is_seed(held).is_none()
        {
            // Não come quando o alvo é a caixa de envio (nesse ponto ela já foi tratada acima
            // para itens vendáveis, então a checagem é só uma garantia).
            if tile != tiles::SHIPPING_BIN {
                self.energy = (self.energy + restore).min(self.max_energy);
                if food_buff_kind != BUFF_NONE {
                    self.buff_kind = food_buff_kind;
                    // O nó "Tempero de Mestre" estende o bônus em 60 minutos de jogo.
                    self.buff_minutes = food_buff_minutes
                        + if self.has_node(NODE_MASTER_SEASONING) {
                            60.0
                        } else {
                            0.0
                        };
                }
                self.consume_slot(self.selected_slot, 1);
                self.push_sfx(SFX_EAT);
                self.spawn_particles(self.px, self.py - 10.0, 8, hex(0x7CE868), 4);
                self.show_toast(&format!(
                    "Delícia! +{} Energia{}",
                    restore,
                    if food_buff_kind != BUFF_NONE {
                        " e bônus temporário!"
                    } else {
                        " recuperada!"
                    }
                ));
                return;
            }
        }

        // Plantar: só na fazenda, em terra arada, sem cultura e sem obstáculo. A semente vira
        // `plot.crop` (o `CropKind` como número) e o crescimento recomeça do dia 0.
        if let Some(crop_kind) = item_is_seed(held) {
            if self.map == MapId::Farm
                && tx >= 0
                && ty >= 0
                && (tx as usize) < FARM_W
                && (ty as usize) < FARM_H
            {
                let idx = (ty as usize) * FARM_W + (tx as usize);
                let plot = &mut self.farm_plots[idx];
                if plot.tilled && !plot.has_crop && plot.obstacle == obstacle::NONE {
                    plot.has_crop = true;
                    plot.crop = crop_kind as u8;
                    plot.days_grown = 0;
                    plot.harvest_ready = false;
                    self.consume_slot(self.selected_slot, 1);
                    self.push_sfx(SFX_PLANT);
                    // `tx * 16 + 8`: centro do tile em pixels da simulação.
                    self.spawn_particles(
                        (tx * 16 + 8) as f32,
                        (ty * 16 + 8) as f32,
                        6,
                        hex(0x8CE063),
                        0,
                    );
                    return;
                } else if !plot.tilled {
                    self.show_toast("Are a terra com a Enxada (1) antes de plantar!");
                    self.push_sfx(SFX_ERROR);
                    return;
                }
            }
        }

        // As cinco ferramentas básicas têm ids 1..=5 (`ITEM_HOE..=ITEM_SCYTHE`), na mesma ordem
        // de `tool_levels`.
        if (ITEM_HOE..=ITEM_SCYTHE).contains(&held) {
            // Regador sobre água, poço ou fonte: recarga total, sem gastar energia.
            if held == ITEM_WATERING_CAN
                && matches!(tile, tiles::WATER | tiles::WELL | tiles::FOUNTAIN)
            {
                self.water_charges = self.max_water;
                self.swing_timer = 0.32;
                self.push_sfx(SFX_WATER);
                self.spawn_particles(
                    (tx * 16 + 8) as f32,
                    (ty * 16 + 8) as f32,
                    10,
                    hex(0x66CCFF),
                    2,
                );
                self.show_toast("Regador totalmente recarregado! 💧");
                return;
            }

            // Custo em energia por golpe: 2, ou 1 com o bônus de vigor ou para a foice. A energia
            // precisa bastar antes do golpe, mas só é cobrada se algum tile mudou.
            let cost = if self.buff_active(BUFF_VIGOR) || held == ITEM_SCYTHE {
                1
            } else {
                2
            };
            if self.energy < cost {
                self.show_toast("Sem energia! Coma algo na Pousada ou durma na Cama!");
                self.push_sfx(SFX_ERROR);
                return;
            }

            // Nível da ferramenta (1 normal .. 5 mithril); `held - 1` é o índice em `tool_levels`.
            let tier = self.tool_levels[(held - 1) as usize];
            // Duração da animação de golpe, em segundos reais (decrementada em `tick`).
            self.swing_timer = 0.32;

            // Enxada, regador e foice melhorados afetam vários tiles (`compute_tool_area`).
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

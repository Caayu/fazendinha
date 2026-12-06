//! Comandos do jogador compartilhados por todos os frontends (jogo 2D em WASM e app HD-2D em
//! Bevy): modais, ações, clique no mundo, inventário, lojas e preços.
//!
//! # Por que este arquivo existe
//!
//! Estas regras moravam dentro das exportações `extern "C"` (hoje em `src/wasm_api.rs`), que só
//! funcionavam sobre o `Game` global do WASM. Como métodos de `Game`, cada frontend dirige a sua
//! própria instância com regras idênticas, e as exportações viraram cascas finas que só convertem
//! tipos numéricos. O HD-2D chama os mesmos métodos sobre o `Game` que guarda num `Resource`
//! (`crates/cozy_hd2d/src/sim.rs` e `ui/screens.rs`). `Game` (`src/world/mod.rs`) continua sendo a
//! única fonte da verdade; os frontends só traduzem entrada em comandos e desenham o resultado.
//!
//! # Conteúdo
//!
//! * **modais da simulação**: `modal_open`, `close_modals`, `press_interact`;
//! * **entrada no mundo**: `press_action`, `click_world` e os testes de acerto de clique
//!   (`npc_at_click`, `animal_at_click`, `click_target`), com as constantes de área e alcance;
//! * **inventário**: `select_slot`, `swap_slots`;
//! * **lojas e preços**: `item_buy_price`, `tool_upgrade_cost`, `shop_buy_item`,
//!   `shop_sell_slot`, `shop_buy_animal`, `shop_upgrade_tool`;
//! * **diversos**: `gift_dialogue_npc`, `sleep_now` e os nomes dos animais (`animal_name`).
//!
//! As regras de jogo em si (o que a enxada faz, como se pesca...) ficam em `src/world/`; aqui
//! fica a camada de "comando": checar se a ação é permitida agora e encaminhar.
//!
//! Ordem de leitura sugerida: `modal_open`, `press_interact` e `press_action`, `click_world` com
//! os testes de acerto, e depois as lojas.

use crate::npcs::{NPCS, NPC_COUNT};
use crate::types::*;
use crate::world::*;

/// Nomes das vacas, em rodízio: a n-ésima vaca recebe `COW_NAMES[n % 6]` (ver `animal_name`).
pub const COW_NAMES: [&str; 6] = ["Mimosa", "Malhada", "Estrela", "Bela", "Amora", "Caramelo"];
/// Nomes das galinhas, no mesmo rodízio de `COW_NAMES`.
pub const CHICKEN_NAMES: [&str; 6] = ["Cocó", "Pintadinha", "Pipoca", "Mel", "Canjica", "Nina"];
/// Nomes das ovelhas, no mesmo rodízio de `COW_NAMES`.
pub const SHEEP_NAMES: [&str; 6] = ["Nuvem", "Algodão", "Floco", "Pérola", "Lua", "Baunilha"];

/// Número máximo de animais que pasto, celeiro e galinheiro comportam juntos.
///
/// `shop_buy_animal` recusa a compra quando `animals.len()` chega a este valor. O texto do aviso
/// repete o número 14 literalmente; mudar a constante exige mudar a mensagem também.
pub const ANIMAL_CAPACITY: usize = 14;

/// Meia largura da área clicável de um aldeão, em pixels da simulação.
///
/// Junto com `NPC_CLICK_HALF_H` define o retângulo de `npc_at_click`: aumentar facilita acertar
/// o aldeão, mas rouba cliques dos tiles vizinhos.
pub const NPC_CLICK_HALF_W: f32 = 14.0;
/// Meia altura da área clicável de um aldeão, em pixels da simulação.
pub const NPC_CLICK_HALF_H: f32 = 18.0;
/// Quanto o centro da área clicável de um aldeão fica acima dos pés, em pixels da simulação.
///
/// A posição guardada do aldeão é o ponto de apoio (os pés); o corpo do sprite fica acima dele.
pub const NPC_CLICK_LIFT: f32 = 6.0;
/// Distância máxima (pixels da simulação) entre o jogador e um aldeão para o clique valer.
///
/// 48 px = 3 tiles. Um aldeão mais longe é ignorado e o clique segue para o tile embaixo.
pub const NPC_CLICK_REACH: f32 = 48.0;
/// Raio da área clicável de um animal, em pixels da simulação.
pub const ANIMAL_CLICK_RADIUS: f32 = 14.0;
/// Distância máxima (pixels da simulação) entre o jogador e um animal para o clique valer.
pub const ANIMAL_CLICK_REACH: f32 = 44.0;
/// Distância máxima (pixels da simulação) para ordenhar, tosquiar ou alimentar pelo clique.
///
/// É o mesmo raio de 26 px que `use_active_item` usa para achar o animal mais próximo.
pub const ANIMAL_CARE_REACH: f32 = 26.0;

/// Preço de compra de uma unidade de `item`, em ouro; 0 significa "não está à venda".
///
/// Sementes custam o `seed_price` da cultura (`CROPS`); os demais itens têm preço fixo.
/// Usada por `shop_buy_item` e pelas vitrines do HD-2D (`ui/screens.rs`). Os preços de venda
/// ficam em `item_sell_price` (`src/types.rs`).
pub fn item_buy_price(item: u16) -> u32 {
    // Os ids das sementes são contíguos: `ITEM_SEED_BASE + CropKind`.
    if item >= ITEM_SEED_BASE && item < ITEM_SEED_BASE + CROP_COUNT as u16 {
        return CROPS[(item - ITEM_SEED_BASE) as usize].seed_price;
    }
    match item {
        ITEM_FODDER => 20,
        ITEM_MILKER => 250,
        ITEM_SHEARS => 250,
        ITEM_FISHING_ROD => 250,
        ITEM_ORE => 110,
        ITEM_BREAD => 65,
        ITEM_OMELET => 120,
        ITEM_CAKE => 210,
        ITEM_JUICE => 130,
        ITEM_BOUQUET => 350,
        ITEM_BLUE_FEATHER => 1000,
        _ => 0,
    }
}

/// Custo de levar uma ferramenta ao nível `next_tier`: `(ouro, minérios, rótulo do nível)`.
///
/// Níveis: 2 cobre, 3 prata, 4 ouro, 5 mithril; qualquer outro valor devolve `(0, 0, "Máximo")`.
/// O rótulo descreve a área de enxada, regador e foice calculada em `compute_tool_area`
/// (`src/world/farming.rs`). Usada por `shop_upgrade_tool` e pela tela da ferraria no HD-2D.
pub fn tool_upgrade_cost(next_tier: u8) -> (u32, u16, &'static str) {
    match next_tier {
        2 => (300, 2, "Cobre (Área 1x3)"),
        // 3 à frente + 2 de cada lado nos dois primeiros passos = 7 tiles (`compute_tool_area`);
        // o rótulo antigo dizia "3x2" (AUD-14).
        3 => (650, 4, "Prata (Área de 7)"),
        4 => (1200, 6, "Ouro (Área 3x3)"),
        5 => (2200, 8, "Mithril (Mestre 3x3)"),
        _ => (0, 0, "Máximo"),
    }
}

/// Rótulo curto do nível `level` de uma ferramenta (1 Normal .. 5 Mithril), com a área afetada
/// por golpe entre parênteses; `""` fora de 1..=5.
///
/// Fonte única para as telas dos dois frontends (o HD-2D lê daqui; o `web/app.js` ainda tem uma
/// cópia em `TIER_LABELS`, que precisa acompanhar esta função — AUD-15). A área é a de
/// `Game::compute_tool_area` para enxada, regador e foice.
pub fn tool_tier_label(level: u8) -> &'static str {
    match level {
        1 => "Normal",
        2 => "Cobre (1x3)",
        3 => "Prata (área de 7)",
        4 => "Ouro (3x3)",
        5 => "Mithril (3x3)",
        _ => "",
    }
}

/// Nome do animal de espécie `kind` que é o `index_of_kind`-ésimo (a partir de 0) dessa espécie.
///
/// Os nomes não são gravados no save: compra (`shop_buy_animal`) e carregamento
/// (`Game::read_animals`, em `src/save.rs`) usam o mesmo rodízio, por isso o nome sobrevive
/// a salvar e carregar. Depois de 6 animais da mesma espécie os nomes se repetem.
pub fn animal_name(kind: AnimalKind, index_of_kind: usize) -> &'static str {
    match kind {
        AnimalKind::Cow => COW_NAMES[index_of_kind % COW_NAMES.len()],
        AnimalKind::Chicken => CHICKEN_NAMES[index_of_kind % CHICKEN_NAMES.len()],
        AnimalKind::Sheep => SHEEP_NAMES[index_of_kind % SHEEP_NAMES.len()],
    }
}

impl Game {
    /// Diz se há um modal da simulação aberto (loja, diálogo, cozinha ou resumo da manhã).
    ///
    /// É a única definição de "modal aberto". Enquanto vale, `Game::tick` congela o relógio, o
    /// movimento e a pesca, e `press_action`/`click_world` ignoram a entrada. O HD-2D também
    /// consulta este método para esconder a dica e bloquear o movimento. Painéis que só existem no
    /// frontend (menus HTML do 2D, painéis do HD-2D) não contam: cada frontend os trata sozinho.
    pub fn modal_open(&self) -> bool {
        self.active_shop != 0
            || self.active_dialogue_npc >= 0
            || self.kitchen_open
            || !self.morning_summary.is_empty()
    }

    /// Fecha todos os modais da simulação e cancela uma pesca em andamento.
    ///
    /// Chamada pelo 2D (exportação `close_modals`) ao abrir menus e painéis HTML, e pelo HD-2D
    /// (tecla Esc, painéis, resumo da manhã). A pesca volta a `FishingMode::Idle` sem aviso.
    pub fn close_modals(&mut self) {
        self.active_shop = 0;
        self.kitchen_open = false;
        self.active_dialogue_npc = -1;
        self.morning_summary.clear();
        if self.fishing.mode != FishingMode::Idle {
            self.fishing.mode = FishingMode::Idle;
        }
    }

    /// Tecla `E` / botão direito: fecha o modal de cima; sem modal, interage com o mundo.
    ///
    /// Fecha um modal por chamada, nesta ordem: resumo da manhã, diálogo, loja, cozinha. Sem
    /// nenhum aberto, chama `interact` (`src/world/actions.rs`).
    pub fn press_interact(&mut self) {
        if !self.morning_summary.is_empty() {
            self.morning_summary.clear();
            return;
        }
        if self.active_dialogue_npc >= 0 {
            self.active_dialogue_npc = -1;
            return;
        }
        if self.active_shop != 0 {
            self.active_shop = 0;
            return;
        }
        if self.kitchen_open {
            self.kitchen_open = false;
            return;
        }
        self.interact();
    }

    /// Tecla `Espaço`: usa o item selecionado no tile à frente do jogador.
    ///
    /// Ignorada com modal aberto. Também é o comando que fisga e cancela a pesca (o tratamento
    /// fica em `use_active_item`).
    pub fn press_action(&mut self) {
        if self.modal_open() {
            return;
        }
        let (ftx, fty) = self.front_tile();
        self.use_active_item(ftx, fty);
    }

    /// O aldeão (índice em `npcs`) sob um clique em `(wx, wy)`, se houver um ao alcance.
    ///
    /// `(wx, wy)` está em pixels da simulação. Só contam aldeões no mapa atual e a até
    /// `NPC_CLICK_REACH` do jogador. A área clicável é um retângulo de `2 × NPC_CLICK_HALF_W`
    /// por `2 × NPC_CLICK_HALF_H` centrado `NPC_CLICK_LIFT` pixels acima dos pés (o corpo do
    /// sprite fica acima do ponto de apoio). É a única definição da regra: `click_world` e o
    /// HD-2D usam esta função.
    ///
    /// Teste de acerto (bordas inclusivas):
    ///
    /// ```text
    /// |n.x − wx| ≤ 14  e  |(n.y − 6) − wy| ≤ 18  e  distância(jogador, pés do aldeão) ≤ 48
    /// ```
    ///
    /// Se dois aldeões se sobrepõem, vence o de menor índice, não o mais perto do cursor.
    /// Custo: O(`NPC_COUNT`) por clique.
    pub fn npc_at_click(&self, wx: f32, wy: f32) -> Option<usize> {
        (0..NPC_COUNT).find(|&i| {
            let n = &self.npcs[i];
            if n.map != self.map {
                return false;
            }
            // Distâncias por eixo do clique ao centro da caixa, e euclidiana do jogador aos pés.
            let dx_click = (n.x - wx).abs();
            let dy_click = ((n.y - NPC_CLICK_LIFT) - wy).abs();
            let dist_player = ((n.x - self.px).powi(2) + (n.y - self.py).powi(2)).sqrt();
            dx_click <= NPC_CLICK_HALF_W
                && dy_click <= NPC_CLICK_HALF_H
                && dist_player <= NPC_CLICK_REACH
        })
    }

    /// O animal sob um clique em `(wx, wy)`, se houver um ao alcance, e a distância ao jogador.
    ///
    /// `(wx, wy)` está em pixels da simulação. Só contam animais no mapa atual e a até
    /// `ANIMAL_CLICK_REACH` do jogador. A área clicável é um círculo de raio
    /// `ANIMAL_CLICK_RADIUS` em volta do centro do animal (`x + 8`, `y + 8`: a posição guardada é
    /// o canto do quadrado de 16 px). A distância devolvida, em pixels, vai do centro do animal ao
    /// jogador e decide se as ferramentas de cuidado alcançam (`ANIMAL_CARE_REACH`).
    ///
    /// Teste de acerto: `‖centro − clique‖ ≤ 14` e `‖centro − jogador‖ ≤ 44` (distâncias
    /// euclidianas, bordas inclusivas). Vence o primeiro na ordem de `animals`. Custo: O(animais).
    pub fn animal_at_click(&self, wx: f32, wy: f32) -> Option<(usize, f32)> {
        self.animals.iter().enumerate().find_map(|(i, a)| {
            if a.map != self.map {
                return None;
            }
            let ax = a.x + 8.0;
            let ay = a.y + 8.0;
            let dist_click = ((ax - wx).powi(2) + (ay - wy).powi(2)).sqrt();
            let dist_player = ((ax - self.px).powi(2) + (ay - self.py).powi(2)).sqrt();
            (dist_click <= ANIMAL_CLICK_RADIUS && dist_player <= ANIMAL_CLICK_REACH)
                .then_some((i, dist_player))
        })
    }

    /// Clique do mouse (ou toque) no mundo, nas coordenadas `(wx, wy)` em pixels da simulação.
    ///
    /// `right_click`: `true` para o botão direito. O 2D converte o pixel da tela somando a câmera
    /// (exportação `click_canvas`); o HD-2D intersecta o raio do cursor com o plano do chão
    /// (`Y = 0`) e converte o ponto para pixels da simulação. Ignorado com modal aberto.
    ///
    /// Prioridade: personagens e animais sob o cursor vêm antes do tile.
    ///
    /// 1. aldeão (`npc_at_click`): lojista abre a loja; clique esquerdo com item que não é
    ///    ferramenta dá presente; o resto conversa;
    /// 2. animal (`animal_at_click`): clique esquerdo com ordenhadeira, tosquiadeira ou ração
    ///    cuida *desse* animal se ele estiver a até `ANIMAL_CARE_REACH`; senão usa o item no tile;
    ///    outros cliques fazem carinho *nesse* animal ao alcance, ou pedem para chegar perto;
    /// 3. tile: o botão esquerdo usa o item na mão no tile clicado (`use_active_item`) e o direito
    ///    interage (`interact`, que age no tile à frente).
    pub fn click_world(&mut self, wx: f32, wy: f32, right_click: bool) {
        if self.modal_open() {
            return;
        }
        // Tile clicado: `floor` antes de converter e o deslocamento aritmético (`>> 4`, divisão
        // por 16 arredondando para baixo) mantêm o resultado certo também para pixels negativos.
        let tx = (wx.floor() as i32) >> 4;
        let ty = (wy.floor() as i32) >> 4;

        if let Some(i) = self.npc_at_click(wx, wy) {
            let held = self.inv[self.selected_slot].item;
            if NPCS[i].vendor_kind > 0 {
                self.active_shop = NPCS[i].vendor_kind;
                self.push_sfx(SFX_DOOR);
            } else if !right_click && held != ITEM_NONE && !item_is_tool(held) {
                self.gift_to_npc(i, self.selected_slot);
            } else {
                self.talk_to_npc(i);
            }
            return;
        }

        if let Some((i, dist_player)) = self.animal_at_click(wx, wy) {
            let held = self.inv[self.selected_slot].item;
            if !right_click && (held == ITEM_MILKER || held == ITEM_SHEARS || held == ITEM_FODDER) {
                // Ferramentas de cuidado agem sobre o animal clicado ou tocado, não sobre o que
                // por acaso estiver mais perto do jogador.
                if dist_player <= ANIMAL_CARE_REACH && self.care_for_animal(i) {
                    return;
                }
                self.use_active_item(tx, ty);
            } else if dist_player <= ANIMAL_CARE_REACH {
                // Carinho no animal **clicado** (antes `interact()` escolhia o mais próximo do
                // jogador, o mesmo erro do BUG-25; AUD-12).
                self.pet_animal(i);
            } else {
                let name = self.animals[i].name;
                self.show_toast(&format!("Chegue mais perto de {name} para fazer carinho."));
            }
            return;
        }

        if right_click {
            self.interact();
        } else {
            self.use_active_item(tx, ty);
        }
    }

    /// Seleciona o espaço `slot` da mochila (0 a `INV_SIZE - 1`); valores fora disso são ignorados.
    ///
    /// O item do espaço selecionado é o "item na mão" de todas as ações. A barra rápida mostra os
    /// `HOTBAR_SIZE` primeiros espaços, mas qualquer um dos `INV_SIZE` pode ser selecionado.
    pub fn select_slot(&mut self, slot: usize) {
        if slot < INV_SIZE {
            self.selected_slot = slot;
        }
    }

    /// Troca o conteúdo de dois espaços da mochila (arrastar e soltar nos frontends).
    ///
    /// Índices inválidos ou iguais são ignorados. Não mexe em `selected_slot`.
    pub fn swap_slots(&mut self, a: usize, b: usize) {
        if a < INV_SIZE && b < INV_SIZE && a != b {
            self.inv.swap(a, b);
        }
    }

    /// Compra `qty` unidades de `item` (no mínimo 1) pelo preço de `item_buy_price`.
    ///
    /// Não confere qual loja está aberta: a vitrine de cada frontend decide o que oferecer. Itens
    /// sem preço são ignorados em silêncio. Recusa, com aviso e som de erro: ouro insuficiente,
    /// ferramenta que já está na mochila e mochila cheia. Em caso de sucesso desconta o ouro,
    /// guarda o item e toca a moeda.
    pub fn shop_buy_item(&mut self, item: u16, qty: u16) {
        let qty = qty.max(1);
        // Preço unitário e total, em ouro.
        let unit = item_buy_price(item);
        let total = unit * (qty as u32);
        if unit == 0 {
            return;
        }
        if self.gold < total {
            self.show_toast("Ouro insuficiente! Venda colheitas, ovos, leite ou lã!");
            self.push_sfx(SFX_ERROR);
            return;
        }
        if item_is_tool(item) && self.inv.iter().any(|s| s.item == item) {
            self.show_toast("Você já possui esta ferramenta na mochila!");
            self.push_sfx(SFX_ERROR);
            return;
        }
        if self.add_item(item, qty) {
            self.gold -= total;
            self.push_sfx(SFX_COIN);
            self.show_toast(&format!(
                "Comprou {}x {} (-{}g)!",
                qty,
                item_name(item),
                total
            ));
        } else {
            self.show_toast("Mochila cheia!");
            self.push_sfx(SFX_ERROR);
        }
    }

    /// Vende na loja uma unidade (ou a pilha inteira, com `sell_all`) do espaço `slot`.
    ///
    /// Paga na hora, pelo preço de `item_sell_price` na estação atual, e soma em `total_earned`.
    /// Diferente da caixa de envio (`ship_selected_item`), que paga só na manhã seguinte. Recusa
    /// ferramentas, espaços vazios e itens sem preço de venda.
    pub fn shop_sell_slot(&mut self, slot: usize, sell_all: bool) {
        if slot >= INV_SIZE {
            return;
        }
        let item = self.inv[slot].item;
        let count = self.inv[slot].count;
        let unit = item_sell_price(item, self.season);
        if item == ITEM_NONE || item_is_tool(item) || unit == 0 || count == 0 {
            self.show_toast("Este item não pode ser vendido.");
            self.push_sfx(SFX_ERROR);
            return;
        }
        let qty = if sell_all { count } else { 1 };
        let earned = unit * (qty as u32);
        let iname = item_name(item);
        self.consume_slot(slot, qty);
        self.gold += earned;
        self.total_earned += earned;
        self.push_sfx(SFX_COIN);
        self.show_toast(&format!("Vendeu {}x {} por +{}g!", qty, iname, earned));
    }

    /// Compra um animal no rancho e o solta no pasto da fazenda; devolve se a compra aconteceu.
    ///
    /// `kind_id`: 0 = galinha, 1 = vaca, qualquer outro valor = ovelha (contrato herdado da
    /// exportação do 2D). Recusa com o limite `ANIMAL_CAPACITY` atingido ou ouro insuficiente.
    ///
    /// O animal nasce alimentado, com 1 coração (`affection` 100) e emote de coração; vacas e
    /// ovelhas já chegam com produto pronto, galinhas não. A posição é sorteada no pasto (tiles
    /// 29,0 a 36,9 em x e 8,0 a 11,4 em y). Depois `sync_animal_locations` o leva para o abrigo se
    /// for noite ou chover, e o cocho ganha 2 porções de ração de brinde.
    pub fn shop_buy_animal(&mut self, kind_id: u32) -> bool {
        if self.animals.len() >= ANIMAL_CAPACITY {
            self.show_toast("O pasto já atingiu a capacidade máxima de 14 animais!");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        let kind = match kind_id {
            0 => AnimalKind::Chicken,
            1 => AnimalKind::Cow,
            _ => AnimalKind::Sheep,
        };
        let price = kind.buy_price();
        if self.gold < price {
            self.show_toast("Ouro insuficiente para comprar este animal!");
            self.push_sfx(SFX_ERROR);
            return false;
        }
        // Quantos animais dessa espécie já existem: é a posição do novo no rodízio de nomes.
        let idx_same = self.animals.iter().filter(|a| a.kind == kind).count();
        let name = animal_name(kind, idx_same);
        self.gold -= price;
        // Posição sorteada em tiles (passos de 0,1 tile), convertida para pixels abaixo.
        let rx = 29.0 + ((self.rand_u32() % 80) as f32) * 0.1;
        let ry = 8.0 + ((self.rand_u32() % 35) as f32) * 0.1;
        self.animals.push(Animal {
            kind,
            name,
            map: MapId::Farm,
            x: rx * 16.0,
            y: ry * 16.0,
            vx: 0.0,
            vy: 0.0,
            dir: 0,
            move_timer: 1.0,
            anim_phase: 0.0,
            fed_today: true,
            petted_today: false,
            product_ready: kind != AnimalKind::Chicken,
            wool_days: 0,
            affection: 100,
            emote_timer: 2.0,
            emote_kind: 1,
        });
        self.sync_animal_locations();
        self.trough_feed += 2;
        self.push_sfx(match kind {
            AnimalKind::Cow => SFX_COW,
            AnimalKind::Chicken => SFX_CHICKEN,
            AnimalKind::Sheep => SFX_SHEEP,
        });
        self.show_toast(&format!(
            "Nova {} ({}) enviada para o pasto da sua fazenda! ❤️",
            kind.name(),
            name
        ));
        true
    }

    /// Melhora a ferramenta `idx` na ferraria (0 = enxada .. 4 = foice); devolve se melhorou.
    ///
    /// O índice segue `tool_levels`, e o id do item é `idx + 1`. Cobra ouro e minérios de
    /// `tool_upgrade_cost(nível + 1)`, tirando o minério de quantos espaços da mochila for
    /// preciso. O regador (`idx` 1) também ganha 30 cargas de capacidade e volta cheio. Recusa
    /// índice inválido, nível máximo (5, mithril) e recursos insuficientes.
    pub fn shop_upgrade_tool(&mut self, idx: usize) -> bool {
        if idx >= 5 {
            return false;
        }
        let cur = self.tool_levels[idx];
        if cur >= 5 {
            self.show_toast("Esta ferramenta já está no nível máximo (Mithril)!");
            return false;
        }
        let (gold_cost, ore_cost, tier_label) = tool_upgrade_cost(cur + 1);
        // Minério somado em todos os espaços da mochila.
        let total_ore: u16 = self
            .inv
            .iter()
            .filter(|s| s.item == ITEM_ORE)
            .map(|s| s.count)
            .sum();
        if self.gold < gold_cost || total_ore < ore_cost {
            self.show_toast(&format!(
                "Precisa de {}g e {}x Minério Brilhante!",
                gold_cost, ore_cost
            ));
            self.push_sfx(SFX_ERROR);
            return false;
        }
        self.gold -= gold_cost;
        // Minério que ainda falta tirar da mochila.
        let mut rem_ore = ore_cost;
        for sl in 0..INV_SIZE {
            if self.inv[sl].item == ITEM_ORE && rem_ore > 0 {
                let take = self.inv[sl].count.min(rem_ore);
                self.consume_slot(sl, take);
                rem_ore -= take;
            }
        }
        self.tool_levels[idx] = cur + 1;
        if idx == 1 {
            self.max_water += 30;
            self.water_charges = self.max_water;
        }
        self.push_sfx(SFX_UPGRADE);
        let tname = item_name((idx + 1) as u16);
        self.show_toast(&format!("✨ {} aprimorada para {}!", tname, tier_label));
        true
    }

    /// Dá o item do espaço `slot` ao aldeão cujo diálogo está aberto (botão de presente da UI).
    ///
    /// Sem diálogo aberto, não faz nada. As regras do presente ficam em `gift_to_npc`.
    pub fn gift_dialogue_npc(&mut self, slot: usize) {
        if self.active_dialogue_npc >= 0 {
            let nid = self.active_dialogue_npc as usize;
            self.gift_to_npc(nid, slot);
        }
    }

    /// Dorme na hora, como o atalho de dormir do atlas no 2D (`advance_day(false)`).
    ///
    /// Os frontends só devem chamar isto a partir de uma ação explícita do jogador (a cama ou o
    /// botão de dormir do atlas).
    pub fn sleep_now(&mut self) {
        self.advance_day(false);
    }

    /// O tile sobre o qual um clique esquerdo em `(tx, ty)` agiria, espelhando `use_active_item`.
    ///
    /// Devolve `None` quando o clique está fora de alcance: o frontend deve então ignorar o clique,
    /// em vez de agir em silêncio sobre o tile à frente do jogador. Alcance, em tiles e em cada
    /// eixo (distância de Chebyshev): 4 com a vara de pesca, 2 com qualquer outro item. O HD-2D
    /// usa isto para pintar a mira (amarela ao alcance, vermelha fora) e para filtrar cliques.
    pub fn click_target(&self, tx: i32, ty: i32) -> Option<(i32, i32)> {
        if tx < 0 || ty < 0 {
            return None;
        }
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        let held = self.inv[self.selected_slot].item;
        let reach = if held == ITEM_FISHING_ROD { 4 } else { 2 };
        if (tx - ptx).abs() <= reach && (ty - pty).abs() <= reach {
            Some((tx, ty))
        } else {
            None
        }
    }
}

/// Testes dos comandos: modais, cliques, lojas e alcance.
#[cfg(test)]
mod tests {
    use super::*;

    /// Com modal aberto o clique no mundo não faz nada, e `press_interact` fecha um modal por vez.
    #[test]
    fn modal_state_blocks_world_actions_and_closes_in_order() {
        let mut g = Game::new();
        g.morning_summary.push_str("Bom dia");
        g.active_shop = 1;
        assert!(g.modal_open());
        let gold = g.gold;
        g.click_world(g.px, g.py + 16.0, false);
        assert_eq!(g.gold, gold);
        g.press_interact();
        assert!(g.morning_summary.is_empty());
        assert_eq!(
            g.active_shop, 1,
            "the shop stays open until dismissed separately"
        );
        g.press_interact();
        assert!(!g.modal_open());
    }

    /// Ciclo completo só com cliques: arar, plantar, regar a cada dia até amadurecer e colher.
    #[test]
    fn a_crop_planted_by_clicks_grows_when_watered_and_is_harvested_by_a_click() {
        let mut g = Game::new();
        g.map = MapId::Farm;
        g.px = 12.5 * 16.0;
        g.py = 12.5 * 16.0;
        let free = |g: &Game, x: i32, y: i32| {
            g.get_tile(MapId::Farm, x, y) == 0 && {
                let p = g.farm_plots[y as usize * FARM_W + x as usize];
                p.obstacle == 0 && !p.tilled && !p.has_crop
            }
        };
        let (x, y) = [(13, 12), (12, 13), (13, 13), (11, 12), (12, 11)]
            .into_iter()
            .find(|&(x, y)| free(&g, x, y))
            .expect("a free grass tile next to the player");
        let plot = |g: &Game| g.farm_plots[y as usize * FARM_W + x as usize];
        let click =
            |g: &mut Game| g.click_world(x as f32 * 16.0 + 8.0, y as f32 * 16.0 + 8.0, false);
        let slot_of = |g: &Game, item: u16| g.inv.iter().position(|s| s.item == item).unwrap();

        g.select_slot(slot_of(&g, ITEM_HOE));
        click(&mut g);
        assert!(plot(&g).tilled, "hoe click tills");
        g.select_slot(slot_of(&g, ITEM_SEED_BASE + CropKind::Turnip as u16));
        click(&mut g);
        assert!(plot(&g).has_crop, "seed click plants");
        let days = CropKind::Turnip.def().days_to_grow as u32;
        for _ in 0..days + 2 {
            if plot(&g).harvest_ready {
                break;
            }
            g.select_slot(slot_of(&g, ITEM_WATERING_CAN));
            g.water_charges = g.max_water;
            click(&mut g);
            assert!(
                plot(&g).watered,
                "watering can click waters on day {}",
                g.day
            );
            g.advance_day(false);
            // Fecha o resumo da manhã (um modal bloqueia cliques no mundo, como no jogo).
            g.close_modals();
            g.map = MapId::Farm;
            g.px = 12.5 * 16.0;
            g.py = 12.5 * 16.0;
        }
        assert!(
            plot(&g).harvest_ready,
            "a watered turnip is ripe after {days} days"
        );
        let before = g.item_count(ITEM_CROP_BASE + CropKind::Turnip as u16);
        let xp = g.skill_xp[0];
        click(&mut g);
        assert!(
            g.item_count(ITEM_CROP_BASE + CropKind::Turnip as u16) > before,
            "click harvests the turnip"
        );
        assert!(g.skill_xp[0] > xp, "harvest gives farming XP");
        assert!(!plot(&g).has_crop, "turnips do not regrow");
    }

    /// Ração dada por clique alimenta o animal clicado, não o que está mais perto do jogador.
    #[test]
    fn care_tools_act_on_the_clicked_animal_not_the_nearest_one() {
        let mut g = Game::new();
        let sheep = g
            .animals
            .iter()
            .position(|a| a.kind == AnimalKind::Sheep)
            .unwrap();
        let cow = g
            .animals
            .iter()
            .position(|a| a.kind == AnimalKind::Cow)
            .unwrap();
        g.map = MapId::Farm;
        for a in g.animals.iter_mut() {
            a.map = MapId::Barn;
        }
        g.px = 30.0 * 16.0;
        g.py = 12.0 * 16.0;
        // A vaca fica colada no jogador; a ovelha um pouco mais longe, ainda ao alcance.
        g.animals[cow].map = MapId::Farm;
        g.animals[cow].x = g.px - 8.0 + 10.0;
        g.animals[cow].y = g.py - 8.0;
        g.animals[sheep].map = MapId::Farm;
        g.animals[sheep].x = g.px - 8.0 - 22.0;
        g.animals[sheep].y = g.py - 8.0;
        g.inv[9] = InvSlot {
            item: ITEM_FODDER,
            count: 3,
        };
        g.select_slot(9);
        let (cow_love, sheep_love) = (g.animals[cow].affection, g.animals[sheep].affection);
        let (sx, sy) = (g.animals[sheep].x + 8.0, g.animals[sheep].y + 8.0);
        g.click_world(sx, sy, false);
        assert_eq!(
            g.animals[sheep].affection,
            sheep_love + 25,
            "the clicked sheep is fed"
        );
        assert_eq!(
            g.animals[cow].affection, cow_love,
            "the nearer cow is left alone"
        );
        assert_eq!(g.inv[9].count, 2, "one fodder from the held stack");
    }

    /// As áreas clicáveis de animais e aldeões batem exatamente com as constantes documentadas.
    #[test]
    fn click_hit_tests_cover_exactly_the_documented_areas() {
        let mut g = Game::new();
        g.map = MapId::Farm;
        g.px = 30.0 * 16.0;
        g.py = 12.0 * 16.0;
        for a in g.animals.iter_mut() {
            a.map = MapId::Barn;
        }
        for n in g.npcs.iter_mut() {
            n.map = MapId::Town;
        }
        // Animal: centro 20 px a leste do jogador; o círculo clicável tem raio 14 (inclusivo).
        g.animals[0].map = MapId::Farm;
        g.animals[0].x = g.px + 12.0;
        g.animals[0].y = g.py - 8.0;
        let (ax, ay) = (g.px + 20.0, g.py);
        assert_eq!(
            g.animal_at_click(ax + ANIMAL_CLICK_RADIUS, ay),
            Some((0, 20.0))
        );
        assert_eq!(g.animal_at_click(ax + ANIMAL_CLICK_RADIUS + 0.5, ay), None);
        g.animals[0].x = g.px + ANIMAL_CLICK_REACH; // centro além do alcance do jogador
        assert_eq!(g.animal_at_click(g.px + ANIMAL_CLICK_REACH + 8.0, ay), None);
        // Aldeão: a caixa clicável fica centrada 6 px acima dos pés.
        g.npcs[0].map = MapId::Farm;
        g.npcs[0].x = g.px + 30.0;
        g.npcs[0].y = g.py;
        let (nx, ny) = (g.npcs[0].x, g.npcs[0].y - NPC_CLICK_LIFT);
        assert_eq!(
            g.npc_at_click(nx + NPC_CLICK_HALF_W, ny + NPC_CLICK_HALF_H),
            Some(0)
        );
        assert_eq!(g.npc_at_click(nx + NPC_CLICK_HALF_W + 0.5, ny), None);
        assert_eq!(g.npc_at_click(nx, ny - NPC_CLICK_HALF_H - 0.5), None);
    }

    /// A vaca comprada nasce na fazenda com o próximo nome do rodízio (a 2ª vaca é "Malhada").
    #[test]
    fn buying_an_animal_spawns_it_on_the_farm_with_rotating_names() {
        let mut g = Game::new();
        g.gold = 10_000;
        let before = g.animals.len();
        assert!(g.shop_buy_animal(1));
        assert_eq!(g.animals.len(), before + 1);
        let cow = g.animals.last().unwrap();
        assert_eq!(cow.kind, AnimalKind::Cow);
        assert_eq!(cow.name, COW_NAMES[1]);
    }

    /// Melhorar a enxada para cobre gasta 300 de ouro e 2 minérios; prata exige 4 minérios.
    #[test]
    fn upgrading_a_tool_spends_gold_and_ore() {
        let mut g = Game::new();
        g.gold = 1000;
        g.add_item(ITEM_ORE, 3);
        assert!(g.shop_upgrade_tool(0));
        assert_eq!(g.tool_levels[0], 2);
        assert_eq!(g.gold, 700);
        assert_eq!(g.item_count(ITEM_ORE), 1);
        assert!(!g.shop_upgrade_tool(0), "silver needs 4 ore");
    }

    /// `click_target` recusa cliques além de 2 tiles, e a vara de pesca alcança 4.
    #[test]
    fn out_of_reach_clicks_have_no_target() {
        let mut g = Game::new();
        let ptx = (g.px as i32) >> 4;
        let pty = (g.py as i32) >> 4;
        g.selected_slot = 0;
        assert_eq!(g.click_target(ptx + 2, pty), Some((ptx + 2, pty)));
        assert_eq!(g.click_target(ptx + 3, pty), None);
        g.selected_slot = 7; // a vara de pesca alcança mais longe
        assert_eq!(g.inv[7].item, ITEM_FISHING_ROD);
        assert_eq!(g.click_target(ptx + 4, pty), Some((ptx + 4, pty)));
    }
}

//! A virada do dia (`Game::advance_day`): tudo o que acontece "durante a noite".
//!
//! # Onde fica na arquitetura
//!
//! É chamada de três lugares: por `tick` quando o relógio chega às 02:00 (desmaio), pela cama
//! (`interact` e `use_active_item` em `actions.rs`) e pelo atalho `sleep_now`
//! (`src/commands.rs`), usado pelo botão de dormir do atlas e por ferramentas de
//! desenvolvimento. Não há outra passagem de tempo entre dias: o crescimento das culturas, a
//! produção dos animais e o calendário só avançam aqui.
//!
//! Em ordem: paga a caixa de envio, avança o calendário e sorteia o clima, faz as culturas
//! crescerem e refaz a rega, espalha mato novo, cuida dos animais (ração, afeição, ovos, leite,
//! lã), zera os contadores diários dos aldeões, acorda o jogador em casa às 06:00 e escreve o
//! resumo da manhã (que os frontends mostram como modal).

use super::*;
use crate::tiles::{self, obstacle};

impl Game {
    /// Vira o dia: fecha as contas de hoje e prepara a manhã seguinte.
    ///
    /// `passed_out` indica desmaio às 02:00: o jogador acorda com 3/4 da energia máxima em vez
    /// da energia cheia.
    ///
    /// Etapas, na ordem do código:
    ///
    /// 1. encerra o buff de comida e fecha a cozinha;
    /// 2. paga a caixa de envio (`pending_shipping_gold` → `gold`);
    /// 3. calendário: 14 dias por estação, 4 estações por ano;
    /// 4. clima do novo dia: 58% ensolarado, 22% brisa, 20% chuva (um sorteio de `rand_u32`);
    /// 5. culturas: cada canteiro **regado hoje** avança um dia (`days_grown`) até
    ///    `days_to_grow`, quando fica pronto para colher; sem rega a cultura só não cresce
    ///    (nunca morre, nem com a troca de estação). Depois a rega de todos os canteiros é
    ///    refeita para o dia novo: chuva molha os arados, irrigadores molham a sua área
    ///    (`water_with_sprinklers`);
    /// 6. mato: 5 tentativas de nascer capim alto ou flor silvestre em grama livre;
    /// 7. animais: ração, afeição e produtos (ver os comentários no laço);
    /// 8. aldeões: libera de novo a conversa e o presente do dia;
    /// 9. presente do cônjuge (50% de chance);
    /// 10. acorda às 06:00 na casa da fazenda, fecha lojas e diálogos, reposiciona aldeões e
    ///     animais, toca a moeda e escreve `morning_summary` — que, por não estar vazio, abre o
    ///     modal da manhã e segura o relógio até o jogador dispensá-lo.
    ///
    /// **Rebrota** não é tratada aqui: ao colher uma cultura que rebrota, `farming.rs` volta
    /// `days_grown` para `days_to_grow - regrow_days`, e daí ela só precisa de `regrow_days`
    /// dias regados para ficar pronta de novo pelo mesmo caminho da etapa 5.
    ///
    /// Custo: O(`FARM_W * FARM_H`) canteiros + O(animais) + O(aldeões), uma vez por dia de jogo.
    /// Aloca as `String`s do resumo e da nota do cônjuge.
    pub fn advance_day(&mut self, passed_out: bool) {
        self.buff_kind = BUFF_NONE;
        self.buff_minutes = 0.0;
        self.kitchen_open = false;
        // Paga o que foi posto na caixa de envio ao longo do dia.
        let shipped = self.pending_shipping_gold;
        self.last_shipped_gold = shipped;
        self.gold += shipped;
        self.total_earned += shipped;
        self.pending_shipping_gold = 0;

        // Calendário: 14 dias por estação. `& 3` é o resto da divisão por 4 (as quatro
        // estações em ciclo); voltar à Primavera abre um ano novo.
        self.day += 1;
        if self.day > 14 {
            self.day = 1;
            let next_s = (self.season as u8 + 1) & 3;
            self.season = Season::from_u8(next_s);
            if self.season == Season::Primavera {
                self.year += 1;
            }
        }

        // Clima do novo dia: `wr` em 0..100 → 58% sol, 22% brisa, 20% chuva.
        let wr = self.rand_u32() % 100;
        self.weather = if wr < 58 {
            Weather::Sunny
        } else if wr < 80 {
            Weather::Breezy
        } else {
            Weather::Rainy
        };

        // Culturas: só as regadas hoje crescem um dia. Em seguida a rega é refeita para amanhã
        // (já com o clima novo): chuva molha todo canteiro arado.
        let mut ripe_count = 0u32;
        for idx in 0..(FARM_W * FARM_H) {
            let p = &mut self.farm_plots[idx];
            if p.has_crop {
                if p.watered {
                    if let Some(ck) = CropKind::from_u8(p.crop) {
                        let def = ck.def();
                        if !p.harvest_ready {
                            p.days_grown = p.days_grown.saturating_add(1);
                            if p.days_grown >= def.days_to_grow {
                                p.harvest_ready = true;
                            }
                        }
                    }
                }
                if p.harvest_ready {
                    ripe_count += 1;
                }
            }
            p.watered = self.weather == Weather::Rainy && p.tilled;
        }
        self.water_with_sprinklers();

        // Mato novo: 5 tentativas em posições sorteadas, a 2 tiles das bordas. Só pega em
        // grama não arada e sem obstáculo; vira capim alto ou flor silvestre (50% cada).
        for _ in 0..5 {
            let rx = (self.rand_u32() as usize) % (FARM_W - 4) + 2;
            let ry = (self.rand_u32() as usize) % (FARM_H - 4) + 2;
            let idx = ry * FARM_W + rx;
            if self.farm_tiles[idx] == tiles::GRASS
                && !self.farm_plots[idx].tilled
                && self.farm_plots[idx].obstacle == obstacle::NONE
            {
                self.farm_plots[idx].obstacle = if (self.rand_u32() & 1) == 0 {
                    obstacle::TALL_GRASS
                } else {
                    obstacle::WILDFLOWER
                };
            }
        }

        // Animais durante a noite. Regra do cocho (AUD-07): **uma porção alimenta um animal
        // por um dia**, e toda vez que o cocho alimenta alguém a porção sai do estoque.
        //
        // * noite: quem não comeu hoje (nem na mão, nem pelo cocho de manhã ou ao abastecer)
        //   come uma porção agora, se houver; só quem comeu produz e ganha afeição;
        // * manhã (depois do laço): o cocho serve o dia novo, uma porção por animal enquanto
        //   houver, e marca `fed_today`.
        //
        // O código herdado do 2D fazia `fed_today = trough_feed > 0` na manhã **sem descontar**,
        // então ninguém mais comia do estoque à noite e o cocho nunca esvaziava enquanto tivesse
        // ração (`fed_today` significava ao mesmo tempo "comeu" e "o cocho tem algo").
        let mut eggs_laid = 0u32;
        // Ovos que não couberam em nenhum lugar (ninhos ocupados e mochila cheia).
        let mut eggs_lost = 0u32;
        for i in 0..self.animals.len() {
            let mut fed = self.animals[i].fed_today;
            if !fed && self.trough_feed > 0 {
                self.trough_feed -= 1;
                fed = true;
            }
            self.animals[i].petted_today = false;

            // Só animal alimentado ganha afeição (+10, teto 500 = 5 corações) e produz.
            if fed {
                self.animals[i].affection = (self.animals[i].affection + 10).min(500);
                match self.animals[i].kind {
                    AnimalKind::Chicken => {
                        // Ovo dourado com afeição ≥ 350 (3,5 corações).
                        let high = self.animals[i].affection >= 350;
                        // O ovo vai para o primeiro lugar livre da fileira em frente aos ninhos
                        // do galinheiro (y = 3, x = 3..=7; as caixas de ninho estão em y = 2).
                        // Com os 5 ocupados, vai direto para o inventário; se também não
                        // couber, não é posto, e o resumo da manhã diz quantos faltaram (antes
                        // ele sumia e ainda contava como "ovo novo").
                        let mut placed = false;
                        for cx in 3..=7 {
                            let cidx = 3 * INDOOR_W + cx;
                            if self.coop_eggs[cidx] == 0 {
                                self.coop_eggs[cidx] = if high { 2 } else { 1 };
                                placed = true;
                                eggs_laid += 1;
                                break;
                            }
                        }
                        if !placed {
                            let egg = if high { ITEM_GOLDEN_EGG } else { ITEM_EGG };
                            if self.add_item(egg, 1) {
                                eggs_laid += 1;
                            } else {
                                eggs_lost += 1;
                            }
                        }
                    }
                    AnimalKind::Cow => {
                        // Leite pronto para ordenhar amanhã.
                        self.animals[i].product_ready = true;
                    }
                    AnimalKind::Sheep => {
                        // A lã cresce um dia por noite alimentada; com `wool_days == 0` pode ser
                        // tosquiada.
                        if self.animals[i].wool_days > 0 {
                            self.animals[i].wool_days -= 1;
                        }
                        self.animals[i].product_ready = self.animals[i].wool_days == 0;
                    }
                }
            }
        }

        // Manhã: o cocho serve o dia novo, uma porção por animal, na ordem da lista.
        for a in self.animals.iter_mut() {
            a.fed_today = self.trough_feed > 0;
            if a.fed_today {
                self.trough_feed -= 1;
            }
        }

        // Libera de novo a conversa e o presente diários de cada aldeão.
        for n in self.npcs.iter_mut() {
            n.talked_today = false;
            n.gifted_today = false;
        }

        // Presente do cônjuge: 50% de chance de um Omelete Dourado no inventário. A nota do
        // resumo diz a verdade: com a mochila cheia o omelete não é entregue (antes sumia e a
        // nota dizia que estava na mochila).
        let mut spouse_note = String::new();
        if let Some(sid) = self.married_to {
            if self.rand_u32().is_multiple_of(2) {
                spouse_note = if self.add_item(ITEM_OMELET, 1) {
                    format!(
                        " • {} preparou um Omelete Dourado para você! ❤️",
                        NPCS[sid].name
                    )
                } else {
                    format!(
                        " • {} preparou um Omelete Dourado, mas sua mochila estava cheia.",
                        NPCS[sid].name
                    )
                };
            }
        }
        if eggs_lost > 0 {
            spouse_note.push_str(&format!(
                " • {eggs_lost} ovo(s) não couberam: ninhos e mochila cheios."
            ));
        }

        // Acorda às 06:00 na casa da fazenda, perto da cama (tile 4, 4), olhando para baixo.
        self.minutes = 360.0;
        self.energy = if passed_out {
            (self.max_energy * 3) / 4
        } else {
            self.max_energy
        };
        self.map = MapId::Farmhouse;
        self.px = 4.2 * 16.0;
        self.py = 4.5 * 16.0;
        self.pdir = 0;
        self.active_shop = 0;
        self.active_dialogue_npc = -1;
        self.update_npc_schedules();
        self.push_sfx(SFX_COIN);

        // Texto não vazio = modal da manhã aberto (ver `modal_open` em `commands.rs`).
        self.morning_summary = format!(
            "Dia {} de {} (Ano {}) • Clima: {}{} • Caixa de Envio: +{}g • Colheitas prontas: {} • Ovos novos: {}{}",
            self.day,
            self.season.name(),
            self.year,
            self.weather.name(),
            if self.weather == Weather::Rainy { " (Plantações regadas pela chuva!)" } else { "" },
            shipped,
            ripe_count,
            eggs_laid,
            spouse_note
        );
    }
}

//! Aldeões da Vila Mineral: agenda, rotas, convivência, conversa e presentes.
//!
//! Agenda por horário e clima, rotas pela vila, passo de lado quando empurrados, conversa e
//! presentes.
//!
//! # Como funciona
//!
//! São 9 aldeões (`NPC_COUNT`): 5 pretendentes (`0..ROMANCE_COUNT`), que andam pela vila de dia,
//! e 4 lojistas, sempre atrás do balcão. A IA é simples e determinística (nenhum sorteio):
//!
//! * **agenda** (`update_npc_schedules`, a cada hora cheia): decide *em que mapa* cada um está —
//!   vila de dia; taverna ou rancho à noite e com chuva; casa da fazenda para o cônjuge cedo e
//!   tarde;
//! * **rota** (`tick_villager`, a cada passo): na vila, cada pretendente percorre em laço uma
//!   lista fixa de waypoints (`npc_town_route`), esperando um pouco em cada um. Não há
//!   pathfinding: os trechos entre waypoints são retas traçadas sobre chão livre, e um
//!   contorno lateral simples resolve encontros com outros personagens;
//! * **convivência**: cumprimentam o jogador quando ele chega perto, dão passagem quando
//!   esbarrados e nunca param dentro de uma zona de passagem livre (`src/traffic.rs`).
//!
//! Aldeões fora da vila ficam parados onde a agenda os pôs. Relacionamento: `points` vai de 0 a
//! 1000, 100 pontos por coração; conversa e presentes sobem os pontos, e o Buquê e a Pena Azul
//! mudam o estado da relação.
//!
//! Os dois frontends desenham os aldeões a partir de `Game::npcs` (posição, `dir`, `walk_anim`).

use super::*;
use crate::traffic::{keep_clear_at, Blocker, Yield, YIELD_SECS, YIELD_SPEED_VILLAGER};

impl Game {
    /// A rota de um pretendente pela vila: waypoints em tiles (o centro de um tile é `x.5`).
    ///
    /// A lista é um laço: depois do último ponto vem o primeiro. O primeiro ponto é também onde
    /// o aldeão aparece ao chegar à vila. Os trechos entre pontos consecutivos são percorridos
    /// em linha reta, então precisam passar só por chão livre (o teste
    /// `villagers_follow_walkable_routes_without_overlapping` confere). O braço `_` é o de Gray
    /// (`NPC_GRAY`); os lojistas não têm rota.
    pub(super) fn npc_town_route(id: usize) -> &'static [(f32, f32)] {
        match id {
            NPC_KAREN => &[
                (21.5, 16.2),
                (17.5, 16.2),
                (10.5, 15.5),
                (10.5, 10.2),
                (10.5, 15.5),
                (21.5, 19.5),
            ],
            NPC_ANN => &[
                (27.5, 26.5),
                (24.5, 26.5),
                (24.5, 20.0),
                (26.5, 18.5),
                (20.5, 18.5),
                (24.5, 20.0),
            ],
            NPC_POPURI => &[
                (14.5, 26.5),
                (10.5, 26.5),
                (10.5, 19.5),
                (17.5, 19.5),
                (18.5, 13.0),
                (10.5, 19.5),
            ],
            NPC_CLIFF => &[
                (42.5, 14.5),
                (38.5, 14.5),
                (32.0, 14.5),
                (27.5, 13.5),
                (32.0, 14.5),
                (38.5, 14.5),
            ],
            _ => &[
                (31.5, 10.2),
                (30.5, 14.8),
                (25.0, 14.2),
                (19.5, 14.2),
                (25.0, 14.2),
                (30.5, 14.8),
            ],
        }
    }

    /// Põe cada aldeão no mapa certo para a hora e o clima atuais.
    ///
    /// Chamada por `tick` a cada hora cheia nova, por `advance_day` e por `new`. Regras:
    ///
    /// * lojistas: sempre atrás do balcão da sua loja (7,5; 2,8 tiles);
    /// * cônjuge: em casa (casa da fazenda) antes das 9h e a partir das 20h;
    /// * pretendentes a partir das 18h ou com chuva: taverna (Karen, Ann, Cliff, Gray) ou
    ///   rancho (Popuri), cada um num ponto fixo;
    /// * senão, na vila: quem acabou de chegar aparece no 1.º waypoint, mirando o 2.º, com 1,5 s
    ///   de espera; quem já estava na vila continua de onde parou.
    ///
    /// Só move quem muda de mapa (`place_npc`), então chamar de novo na mesma hora não
    /// teletransporta ninguém. Depois da meia-noite `hour` passa de 23 (vai até 25), o que mantém
    /// verdadeiras as comparações "≥ 18" e "≥ 20". No fim, `sync_animal_locations` aplica a
    /// lógica de horário aos animais.
    pub fn update_npc_schedules(&mut self) {
        let hour = ((self.minutes as u32) / 60) as u8;
        let evening_or_rain = hour >= 18 || self.weather == Weather::Rainy;

        // Os 4 lojistas ficam sempre atrás do balcão.
        self.place_npc(NPC_JEFF, MapId::GeneralStore, 7.5, 2.8, 0);
        self.place_npc(NPC_BARLEY, MapId::RanchShop, 7.5, 2.8, 0);
        self.place_npc(NPC_SAIBARA, MapId::Blacksmith, 7.5, 2.8, 0);
        self.place_npc(NPC_DOUG, MapId::Tavern, 7.5, 2.8, 0);

        // Os 5 pretendentes.
        for id in 0..ROMANCE_COUNT {
            if self.married_to == Some(id) && !(9..20).contains(&hour) {
                self.place_npc(id, MapId::Farmhouse, 5.5, 5.5, 0);
                continue;
            }
            if evening_or_rain {
                match id {
                    NPC_KAREN => self.place_npc(id, MapId::Tavern, 4.5, 7.0, 3),
                    NPC_ANN => self.place_npc(id, MapId::Tavern, 10.5, 6.2, 2),
                    NPC_POPURI => self.place_npc(id, MapId::RanchShop, 11.5, 6.5, 0),
                    NPC_CLIFF => self.place_npc(id, MapId::Tavern, 6.5, 7.0, 2),
                    _ => self.place_npc(id, MapId::Tavern, 12.0, 7.5, 2),
                }
            } else if self.npcs[id].map != MapId::Town {
                // Chegando à vila: começa no 1.º waypoint, já mirando o 2.º.
                let route = Self::npc_town_route(id);
                let (sx, sy) = route[0];
                self.place_npc(id, MapId::Town, sx, sy, 0);
                self.npcs[id].route_step = 1;
                self.npcs[id].target_x = route[1].0 * 16.0;
                self.npcs[id].target_y = route[1].1 * 16.0;
                self.npcs[id].wait_timer = 1.5;
            }
        }
        self.sync_animal_locations();
    }

    /// Teletransporta o aldeão `id` para `map`, se ele ainda não estiver lá.
    ///
    /// `(tx, ty)` em tiles; `dir` como em `Game::pdir` (0 baixo, 1 cima, 2 esquerda, 3 direita).
    /// Também iguala o alvo de caminhada à nova posição, zera a animação e grava `home_x`/`home_y`
    /// (que hoje nenhum código lê). Se o aldeão já está em `map`, não faz nada — é o que torna
    /// `update_npc_schedules` idempotente.
    fn place_npc(&mut self, id: usize, map: MapId, tx: f32, ty: f32, dir: u8) {
        let n = &mut self.npcs[id];
        if n.map != map {
            n.map = map;
            n.x = tx * 16.0;
            n.y = ty * 16.0;
            n.home_x = tx * 16.0;
            n.home_y = ty * 16.0;
            n.target_x = tx * 16.0;
            n.target_y = ty * 16.0;
            n.walk_anim = 0.0;
            n.dir = dir;
        }
    }

    /// Um passo de um pretendente (`i < ROMANCE_COUNT`) na sua rota pela vila.
    ///
    /// Chamada por `tick` para cada pretendente, mesmo com modal aberto. `bump` é o esbarrão do
    /// jogador neste passo (`traffic.player_bump`); só vale se o alvo for `Npc(i)` e o jogador
    /// estiver na vila. Prioridades, da primeira que se aplica:
    ///
    /// 1. fora da vila: fica parado (e descarta qualquer desvio pendente);
    /// 2. esbarrado: começa um desvio de `YIELD_SECS` (0,6 s) a `YIELD_SPEED_VILLAGER`
    ///    (30 px/s) na direção de `pick_sidestep`; se já estava desviando, só renova o tempo,
    ///    sem trocar de lado (nada de tremer);
    /// 3. desviando: anda de lado; se bater em algo, encerra o desvio;
    /// 4. jogador a menos de 30 px, fora de zona de passagem livre: para e olha para ele
    ///    (cumprimento);
    /// 5. esperando num waypoint: conta o tempo — mas dentro de zona livre a espera é cancelada;
    /// 6. chegou ao alvo (menos de 3 px): passa ao próximo waypoint e espera
    ///    2,6 s + 0,6 s × `i` (cada aldeão um tempo diferente), ou 0 s dentro de zona livre;
    /// 7. anda até o alvo a 28 px/s; se o passo direto estiver bloqueado (outro aldeão, o
    ///    jogador, um animal), tenta um passo perpendicular de mesmo tamanho (o lado depende da
    ///    paridade de `i`) para contornar, em vez de travar as duas rotas.
    ///
    /// A direção do sprite segue o eixo dominante do movimento. Raio 6 contra tiles e caixa
    /// 7 × 6 contra personagens. Custo: O(aldeões + animais) por chamada, pelos testes de
    /// colisão.
    pub(super) fn tick_villager(&mut self, i: usize, dt: f32, bump: Option<(Blocker, f32, f32)>) {
        // Fase de animação do aldeão; corre sempre (hoje nenhum renderizador a usa para
        // aldeões — só a dos animais é lida).
        self.npcs[i].anim_phase =
            advance_phase(self.npcs[i].anim_phase, dt * 2.0, ANIM_PHASE_PERIOD);
        if self.npcs[i].map != MapId::Town {
            self.npcs[i].walk_anim = 0.0;
            self.traffic.npc_yield[i] = Yield::default();
            return;
        }
        let center = (self.npcs[i].x, self.npcs[i].y);
        let body = (7.0, 6.0);
        if let Some((Blocker::Npc(b), push_x, push_y)) = bump {
            if b == i && self.map == MapId::Town {
                if self.traffic.npc_yield[i].timer > 0.0 {
                    // Ainda empurrado: mantém a direção e só renova o tempo.
                    self.traffic.npc_yield[i].timer = YIELD_SECS;
                } else {
                    let d = self.pick_sidestep(
                        MapId::Town,
                        center,
                        (push_x, push_y),
                        (self.px, self.py),
                        6.0,
                        body,
                        None,
                        Some(i),
                    );
                    self.traffic.npc_yield[i] = Yield {
                        timer: YIELD_SECS,
                        vx: d.0 * YIELD_SPEED_VILLAGER,
                        vy: d.1 * YIELD_SPEED_VILLAGER,
                    };
                }
            }
        }
        if self.traffic.npc_yield[i].timer > 0.0 {
            // Desviando: anda de lado; bloqueado, desiste (o próximo esbarrão escolhe de novo).
            let y = self.traffic.npc_yield[i];
            self.traffic.npc_yield[i].timer -= dt;
            let to = (center.0 + y.vx * dt, center.1 + y.vy * dt);
            let moved =
                self.actor_can_move(MapId::Town, center, to, 6.0, body, None, Some(i), true);
            let n = &mut self.npcs[i];
            if moved {
                n.x = to.0;
                n.y = to.1;
                n.walk_anim = advance_phase(n.walk_anim, dt * 6.5, WALK_ANIM_PERIOD);
                n.dir = if y.vx.abs() > y.vy.abs() {
                    if y.vx > 0.0 {
                        3
                    } else {
                        2
                    }
                } else if y.vy > 0.0 {
                    0
                } else {
                    1
                };
            } else {
                n.walk_anim = 0.0;
                self.traffic.npc_yield[i].timer = 0.0;
            }
            return;
        }

        let in_zone = keep_clear_at(MapId::Town, center.0, center.1).is_some();
        let (dx_p, dy_p) = (self.px - center.0, self.py - center.1);
        if self.map == MapId::Town && !in_zone && (dx_p * dx_p + dy_p * dy_p) < 30.0 * 30.0 {
            // Para e olha para o jogador (nunca numa porta, na ponte ou numa saída).
            let n = &mut self.npcs[i];
            n.walk_anim = 0.0;
            if dx_p.abs() > dy_p.abs() {
                n.dir = if dx_p > 0.0 { 3 } else { 2 };
            } else {
                n.dir = if dy_p > 0.0 { 0 } else { 1 };
            }
            return;
        }
        let n = &mut self.npcs[i];
        if n.wait_timer > 0.0 {
            if in_zone {
                n.wait_timer = 0.0;
            } else {
                n.wait_timer -= dt;
                n.walk_anim = 0.0;
                return;
            }
        }
        let dx = n.target_x - n.x;
        let dy = n.target_y - n.y;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 3.0 {
            let route = Self::npc_town_route(i);
            n.route_step = (n.route_step + 1) % (route.len() as u8);
            let (nx, ny) = route[n.route_step as usize];
            n.target_x = nx * 16.0;
            n.target_y = ny * 16.0;
            // Um waypoint numa porta só faz o aldeão dar a volta: nada de esperar no caminho.
            n.wait_timer = if in_zone { 0.0 } else { 2.6 + (i as f32) * 0.6 };
            n.walk_anim = 0.0;
            return;
        }
        // Passo deste quadro: 28 px/s, sem passar do alvo. `(mx, my)` é o vetor do passo.
        let step = (28.0 * dt).min(dist);
        let mx = (dx / dist) * step;
        let my = (dy / dist) * step;
        let from = (n.x, n.y);
        let to = (n.x + mx, n.y + my);
        let moved_to = if self.actor_can_move(MapId::Town, from, to, 6.0, body, None, Some(i), true)
        {
            Some(to)
        } else {
            // Contorna outro personagem em vez de travar as duas rotas: `(-my, mx)` e
            // `(my, -mx)` são o vetor do passo girado 90° para um lado ou para o outro.
            let side = if i & 1 == 0 { (-my, mx) } else { (my, -mx) };
            let next = (from.0 + side.0, from.1 + side.1);
            self.actor_can_move(MapId::Town, from, next, 6.0, body, None, Some(i), true)
                .then_some(next)
        };
        let n = &mut self.npcs[i];
        if let Some((nx, ny)) = moved_to {
            n.x = nx;
            n.y = ny;
            n.walk_anim = advance_phase(n.walk_anim, dt * 6.5, WALK_ANIM_PERIOD);
        } else {
            n.walk_anim = 0.0;
        }
        if dx.abs() > dy.abs() {
            n.dir = if dx > 0.0 { 3 } else { 2 };
        } else {
            n.dir = if dy > 0.0 { 0 } else { 1 };
        }
    }

    /// O aldeão mais próximo do jogador no mesmo mapa, a menos de `max_dist` pixels.
    ///
    /// Compara distâncias ao quadrado (sem raiz). Usada por `interact` (30 px), pela dica de
    /// contexto e pelo presente de `use_active_item` (28 px) e pelos testes. O(`NPC_COUNT`).
    pub fn find_nearby_npc(&self, max_dist: f32) -> Option<usize> {
        let mut best = None;
        let mut best_d2 = max_dist * max_dist;
        for (i, n) in self.npcs.iter().enumerate() {
            if n.map == self.map {
                let dx = n.x - self.px;
                let dy = n.y - self.py;
                let d2 = dx * dx + dy * dy;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = Some(i);
                }
            }
        }
        best
    }

    /// Conversa com o aldeão `nid`: abre o diálogo e conta afeição.
    ///
    /// * primeira conversa do dia: +25 pontos (teto 1000 = 10 corações);
    /// * a fala depende de estação, clima e hora (`get_dialogue` em `npcs.rs`). Se ela trouxer
    ///   uma linha de evento e o aldeão for pretendente, marca o primeiro evento de coração
    ///   ainda não visto cujo limiar já foi atingido — bits 1, 2, 4 e 8 de `heart_events_seen`
    ///   para 2, 4, 6 e 8 corações; os de 2 e 4 dão +20 pontos — e toca `SFX_HEART`; senão toca
    ///   `SFX_DOOR`;
    /// * preenche `active_dialogue_npc`, `dialogue_text` e `dialogue_sub` (abre o modal);
    /// * pode ensinar uma receita (`teach_recipe_from_npc`), anunciada na linha secundária com
    ///   `SFX_UPGRADE`.
    ///
    /// Chamada por `interact` e pelo clique num aldeão (`click_world`). `nid` inválido é
    /// ignorado.
    pub fn talk_to_npc(&mut self, nid: usize) {
        if nid >= NPC_COUNT {
            return;
        }
        if !self.npcs[nid].talked_today {
            self.npcs[nid].talked_today = true;
            self.npcs[nid].points = (self.npcs[nid].points + 25).min(1000);
        }
        let hour = ((self.minutes as u32) / 60) as u8;
        let (line, ev_sub) = get_dialogue(&self.npcs[nid], self.season, self.weather, hour);

        // Evento de coração: no máximo um marcado por conversa (cadeia de `else if`).
        let hearts = self.npcs[nid].points / 100;
        if NPCS[nid].romanceable && ev_sub.is_some() {
            if hearts >= 2 && (self.npcs[nid].heart_events_seen & 1) == 0 {
                self.npcs[nid].heart_events_seen |= 1;
                self.npcs[nid].points = (self.npcs[nid].points + 20).min(1000);
            } else if hearts >= 4 && (self.npcs[nid].heart_events_seen & 2) == 0 {
                self.npcs[nid].heart_events_seen |= 2;
                self.npcs[nid].points = (self.npcs[nid].points + 20).min(1000);
            } else if hearts >= 6 && (self.npcs[nid].heart_events_seen & 4) == 0 {
                self.npcs[nid].heart_events_seen |= 4;
            } else if hearts >= 8 && (self.npcs[nid].heart_events_seen & 8) == 0 {
                self.npcs[nid].heart_events_seen |= 8;
            }
            self.push_sfx(SFX_HEART);
        } else {
            self.push_sfx(SFX_DOOR);
        }

        self.active_dialogue_npc = nid as i32;
        self.dialogue_text.clear();
        self.dialogue_text.push_str(line);
        self.dialogue_sub.clear();
        if let Some(sub) = ev_sub {
            self.dialogue_sub.push_str(sub);
        }
        if let Some(recipe) = self.teach_recipe_from_npc(nid) {
            if !self.dialogue_sub.is_empty() {
                self.dialogue_sub.push_str(" · ");
            }
            self.dialogue_sub.push_str(&format!(
                "📖 Aprendeu: {}! Veja no livro de receitas (C).",
                item_name(COOKING_RECIPES[recipe].item)
            ));
            self.push_sfx(SFX_UPGRADE);
        }
    }

    /// Entrega ao aldeão `nid` o item do espaço `slot` do inventário.
    ///
    /// Ignora índices inválidos, espaço vazio e ferramentas. Três casos:
    ///
    /// * **Buquê** (`ITEM_BOUQUET`): só pretendentes com 6+ corações; vira namoro
    ///   (`RelationStatus::Dating`) e +100 pontos. O cônjuge recusa (sem gastar o buquê);
    /// * **Pena Azul** (`ITEM_BLUE_FEATHER`): pretendente com 8+ corações e jogador ainda não
    ///   casado; casamento (`Married`, 1000 pontos, `married_to`). Não exige namoro antes;
    /// * **presente comum**: um por aldeão por dia; `evaluate_gift` (`npcs.rs`) dá os pontos e
    ///   o nível da reação (2 = amou, 1 = gostou, outro = neutro), que escolhe a fala.
    ///
    /// Os itens especiais não contam para o limite diário. Com sucesso: consome 1 unidade, abre
    /// o diálogo com a reação, toca um som e solta corações (partículas tipo 1) sobre o aldeão.
    /// Recusas mostram um toast (quase sempre com `SFX_ERROR`). Chamada pelo clique ou pela ação
    /// perto de um aldeão com item na mão, e pelo botão de presente do diálogo
    /// (`gift_dialogue_npc`).
    pub fn gift_to_npc(&mut self, nid: usize, slot: usize) {
        if nid >= NPC_COUNT || slot >= INV_SIZE {
            return;
        }
        let item = self.inv[slot].item;
        if item == ITEM_NONE || item_is_tool(item) {
            return;
        }
        let name = NPCS[nid].name;
        let hearts = self.npcs[nid].points / 100;

        // Itens especiais de romance: Buquê (namoro com 6+ corações) e Pena Azul (casamento com
        // 8+ corações).
        if item == ITEM_BOUQUET {
            if !NPCS[nid].romanceable {
                self.show_toast("Apenas pretendentes solteiros aceitam o Buquê!");
                return;
            }
            // O cônjuge recusa o Buquê sem gastá-lo: aceitar rebaixava o casamento para namoro
            // com `married_to` ainda apontando para ele (AUD-08). Se namoro com outra pessoa
            // durante o casamento deve ser possível é uma decisão de regra, não tratada aqui.
            if self.npcs[nid].status == RelationStatus::Married {
                self.show_toast(&format!("Você e {} já são casados! 💍", name));
                return;
            }
            if hearts < 6 {
                self.show_toast(&format!(
                    "{} precisa ter pelo menos 6 ❤️ para aceitar o Buquê!",
                    name
                ));
                self.push_sfx(SFX_ERROR);
                return;
            }
            self.consume_slot(slot, 1);
            self.npcs[nid].status = RelationStatus::Dating;
            self.npcs[nid].points = (self.npcs[nid].points + 100).min(1000);
            self.active_dialogue_npc = nid as i32;
            self.dialogue_text = format!(
                "💐 {} cora profundamente e abraça você: 'Eu aceito namorar com você! Estava sonhando com esse momento!'",
                name
            );
            self.dialogue_sub = String::from("Vocês agora estão namorando! 💕");
            self.push_sfx(SFX_HEART);
            // Corações saem 10 px acima do centro do aldeão.
            let nx = self.npcs[nid].x;
            let ny = self.npcs[nid].y - 10.0;
            self.spawn_particles(nx, ny, 14, hex(0xFF4769), 1);
            return;
        }

        if item == ITEM_BLUE_FEATHER {
            if !NPCS[nid].romanceable {
                return;
            }
            if hearts < 8 {
                self.show_toast(&format!(
                    "Alcance 8 ❤️ com {} antes de entregar a Pena Azul!",
                    name
                ));
                self.push_sfx(SFX_ERROR);
                return;
            }
            if self.married_to.is_some() {
                self.show_toast("Você já se casou na Vila Mineral!");
                return;
            }
            self.consume_slot(slot, 1);
            self.npcs[nid].status = RelationStatus::Married;
            self.npcs[nid].points = 1000;
            self.married_to = Some(nid);
            self.active_dialogue_npc = nid as i32;
            self.dialogue_text = format!(
                "🪶💍 {} segura a Pena Azul com lágrimas de alegria: 'SIM! Mil vezes sim! Vamos viver juntos na Fazenda Vale Verde para sempre!'",
                name
            );
            self.dialogue_sub = format!("Casamento celebrado com {}! ❤️🎉", name);
            self.push_sfx(SFX_UPGRADE);
            let nx = self.npcs[nid].x;
            let ny = self.npcs[nid].y - 10.0;
            self.spawn_particles(nx, ny, 22, hex(0xFF4769), 1);
            return;
        }

        if self.npcs[nid].gifted_today {
            self.show_toast(&format!("Você já entregou um presente para {} hoje!", name));
            self.push_sfx(SFX_ERROR);
            return;
        }

        // Presente comum: `pts` = pontos ganhos, `tier` = intensidade da reação.
        let (pts, tier) = evaluate_gift(nid, item);
        let iname = item_name(item);
        self.consume_slot(slot, 1);
        self.npcs[nid].gifted_today = true;
        self.npcs[nid].points = (self.npcs[nid].points + pts).min(1000);

        let msg = match tier {
            2 => format!(
                "😍 'Uau!! Eu AMO {}! Muito obrigado(a), você lembrou do meu favorito!'",
                iname
            ),
            1 => format!(
                "😊 'Que gentileza! Eu gosto bastante de {}! Obrigado(a)!'",
                iname
            ),
            _ => format!(
                "🙂 'Obrigado(a) pelo presente ({})! Foi muita consideração sua.'",
                iname
            ),
        };
        self.active_dialogue_npc = nid as i32;
        self.dialogue_text = msg;
        self.dialogue_sub = format!(
            "+{} Afeição com {} ({}/10 ❤️)",
            pts,
            name,
            self.npcs[nid].points / 100
        );
        self.push_sfx(SFX_HEART);
        let nx = self.npcs[nid].x;
        let ny = self.npcs[nid].y - 10.0;
        self.spawn_particles(nx, ny, 10, hex(0xFF4769), 1);
    }
}

//! Animais da fazenda: onde ficam, como passeiam e os cuidados do jogador.
//!
//! Onde ficam (pasto, celeiro, galinheiro), como passeiam, dão passagem e saem das portas, e os
//! cuidados do jogador (carinho, ração, ordenha e tosquia).
//!
//! # Coordenadas
//!
//! `Animal::x`/`y` guardam o canto superior esquerdo do sprite 16 × 16, em pixels da simulação;
//! o centro usado em colisões e distâncias é sempre `(x + 8, y + 8)`.
//!
//! # A vida de um animal a cada passo
//!
//! `tick_animal` é uma pequena máquina de estados, reavaliada a cada passo na ordem de
//! prioridade abaixo (o primeiro modo que se aplica vence):
//!
//! ```text
//! Yield   desviando: esbarrado pelo jogador ou por um vizinho encurralado
//! Leave   dentro de uma zona de passagem livre (porta, porteira): anda para fora dela
//! Wander  vagando: anda numa das 8 direções ou descansa, por 1,2 a 3,5 s
//! ```
//!
//! As decisões de vagar vêm de um hash por animal (`Traffic::next_decision`), não do RNG global
//! nem do contador de quadros: as mesmas entradas dão sempre os mesmos caminhos. Vagando, um
//! animal nunca entra numa zona de passagem livre; e quem fica encurralado pede ao vizinho que
//! abra espaço (empurrão encadeado), para que um grupo parado não bloqueie uma porta.
//!
//! # Necessidades
//!
//! Comer (cocho ou na mão) e carinho aumentam a afeição (`0..=500`, 100 por coração); afeição
//! a partir de 350 melhora os produtos (ovo dourado, leite especial, lã real). A produção
//! acontece na virada do dia (`calendar.rs`); aqui ficam a coleta (ordenha, tosquia) e os
//! cuidados. Os ovos são recolhidos em `farming.rs`.
//!
//! Os dois frontends desenham os animais a partir de `Game::animals` (posição, `dir`,
//! `anim_phase`, emoção).

use super::*;
use crate::traffic::{
    keep_clear_at, Blocker, Yield, YIELD_SECS, YIELD_SPEED_LARGE, YIELD_SPEED_SMALL,
};

impl Game {
    /// Põe cada animal no mapa certo: abrigado com chuva ou a partir das 18:30, no pasto senão.
    ///
    /// Galinhas vão para o galinheiro; vacas e ovelhas, para o celeiro. Só quem muda de mapa é
    /// reposicionado, num ponto fixo derivado do índice `i` (sem sorteio):
    ///
    /// ```text
    /// pasto:   x = 28,5 + (3i mod 10) tiles    y = 8 + (i mod 4) tiles
    /// abrigo:  x = 4 + (2i mod 8) tiles        y = 5 + (i mod 3) tiles
    /// ```
    ///
    /// Chamada por `update_npc_schedules` (a cada hora cheia, na virada do dia e em `new`) e ao
    /// comprar um animal (`src/commands.rs`). Como só roda nas horas cheias, o limite de 18:30
    /// (1110 min) na prática vale a partir das 19:00. O(animais).
    pub fn sync_animal_locations(&mut self) {
        let shelter_inside = self.weather == Weather::Rainy || self.minutes >= 1110.0;
        for (i, a) in self.animals.iter_mut().enumerate() {
            let target_map = if shelter_inside {
                if a.kind == AnimalKind::Chicken {
                    MapId::Coop
                } else {
                    MapId::Barn
                }
            } else {
                MapId::Farm
            };
            if a.map != target_map {
                a.map = target_map;
                if target_map == MapId::Farm {
                    a.x = (28.5 + ((i * 3) % 10) as f32) * 16.0;
                    a.y = (8.0 + (i % 4) as f32) * 16.0;
                } else {
                    a.x = (4.0 + ((i * 2) % 8) as f32) * 16.0;
                    a.y = (5.0 + (i % 3) as f32) * 16.0;
                }
            }
        }
    }

    /// Meia-largura, em px, do quadrado do animal que colide com tiles.
    ///
    /// Galinha 5, vaca e ovelha 8 (um quadrado de 10 ou 16 px de lado).
    pub(super) fn animal_radius(kind: AnimalKind) -> f32 {
        if kind == AnimalKind::Chicken {
            5.0
        } else {
            8.0
        }
    }

    /// Caixa onde o canto do sprite de um animal pode ficar no seu mapa.
    ///
    /// Devolve `(min_x, max_x, min_y, max_y)` em pixels. Na fazenda é o pasto (x de 27,3 a 38,8
    /// tiles, y de 7,2 a 12,0); qualquer outro mapa usa a caixa do interior do celeiro e do
    /// galinheiro (x de 2,5 a 12,5, y de 4,2 a 8,6). É um limite além da colisão: `tick_animal`
    /// prende a posição nela com `clamp`, então o animal não sai do pasto nem pela abertura da
    /// cerca (a porteira na linha 13, x 27..=29).
    fn animal_bounds(map: MapId) -> (f32, f32, f32, f32) {
        if map == MapId::Farm {
            (27.3 * 16.0, 38.8 * 16.0, 7.2 * 16.0, 12.0 * 16.0)
        } else {
            (2.5 * 16.0, 12.5 * 16.0, 4.2 * 16.0, 8.6 * 16.0)
        }
    }

    /// Um passo de um animal: dar passagem, sair de zona de passagem livre ou vagar.
    ///
    /// Chamada por `tick` para cada animal, mesmo com modal aberto. `bump` é o esbarrão do
    /// jogador neste passo; só vale se o alvo for `Animal(i)` e o jogador estiver no mesmo mapa.
    ///
    /// **Algoritmo**:
    ///
    /// 1. desconta o timer do balão de emoção;
    /// 2. **pedidos de passagem**: um esbarrão do jogador começa um desvio (`pick_sidestep`) de
    ///    `YIELD_SECS` a `YIELD_SPEED_SMALL` (galinha, 34 px/s) ou `YIELD_SPEED_LARGE`
    ///    (24 px/s); se já estava desviando, só renova o tempo (mesma direção, sem tremer). Um
    ///    pedido encadeado de um vizinho (`traffic.animal_push`) também inicia um desvio, se não
    ///    houver outro em curso;
    /// 3. **modo**: `Yield` se há desvio em curso; senão `Leave` se o centro está numa zona de
    ///    passagem livre (anda na direção de `zone_exit_direction`); senão `Wander` (quando
    ///    `move_timer` zera, tira nova velocidade e duração de `wander_choice`);
    /// 4. **movimento por eixo** (x, depois y — o deslizamento de `movement.rs`), com a posição
    ///    presa a `animal_bounds` e cada eixo testado por `actor_blocker` (contando o jogador).
    ///    Vagando, entrar numa zona livre conta como bloqueio;
    /// 5. **depois do movimento**: vagando e bloqueado, zera o componente barrado e encurta a
    ///    decisão para no máximo 0,25 s (logo escolhe outra direção). Desviando ou saindo e
    ///    totalmente travado (`stuck`): cancela o desvio (o próximo esbarrão escolhe o outro
    ///    lado) e, se quem trava é outro animal, pede a ele que abra espaço — o **empurrão
    ///    encadeado** (`animal_push[j]`), que impede um grupo parado de segurar uma porta ou o
    ///    jogador para sempre;
    /// 6. direção do sprite (só esquerda/direita) e fase da animação.
    ///
    /// O pedido encadeado é lido no próximo `tick_animal` do vizinho: ainda neste passo se
    /// `j > i`, no seguinte se `j < i`. A ordem é fixa, então o resultado é determinístico.
    ///
    /// Custo: O(aldeões + animais) por chamada, pelos testes de colisão.
    pub(super) fn tick_animal(&mut self, i: usize, dt: f32, bump: Option<(Blocker, f32, f32)>) {
        if self.animals[i].emote_timer > 0.0 {
            self.animals[i].emote_timer = (self.animals[i].emote_timer - dt).max(0.0);
        }
        let (kind, map) = (self.animals[i].kind, self.animals[i].map);
        let radius = Self::animal_radius(kind);
        let body = Self::animal_body(kind);
        let center = (self.animals[i].x + 8.0, self.animals[i].y + 8.0);
        // Velocidade (px/s) ao desviar ou sair de zona: galinhas são mais ligeiras.
        let yield_speed = if kind == AnimalKind::Chicken {
            YIELD_SPEED_SMALL
        } else {
            YIELD_SPEED_LARGE
        };

        if let Some((Blocker::Animal(b), push_x, push_y)) = bump {
            if b == i && map == self.map {
                if self.traffic.animal_yield[i].timer > 0.0 {
                    // Ainda empurrado: segue na mesma direção (sem tremer).
                    self.traffic.animal_yield[i].timer = YIELD_SECS;
                } else {
                    let d = self.pick_sidestep(
                        map,
                        center,
                        (push_x, push_y),
                        (self.px, self.py),
                        radius,
                        body,
                        Some(i),
                        None,
                    );
                    self.traffic.animal_yield[i] = Yield {
                        timer: YIELD_SECS,
                        vx: d.0 * yield_speed,
                        vy: d.1 * yield_speed,
                    };
                }
            }
        }
        // Um vizinho que precisava desviar mas ficou encurralado por este animal pede que ele
        // abra espaço. O pedido traz a direção do empurrão e o centro de quem pediu.
        if let Some((push_x, push_y, ox, oy)) = self.traffic.animal_push[i].take() {
            if self.traffic.animal_yield[i].timer <= 0.0 {
                let d = self.pick_sidestep(
                    map,
                    center,
                    (push_x, push_y),
                    (ox, oy),
                    radius,
                    body,
                    Some(i),
                    None,
                );
                self.traffic.animal_yield[i] = Yield {
                    timer: YIELD_SECS,
                    vx: d.0 * yield_speed,
                    vy: d.1 * yield_speed,
                };
            }
        }

        // Os três modos da máquina de estados (enum local, só existe dentro desta função).
        // `(vx, vy)` é a velocidade deste passo, em px/s.
        enum Mode {
            Yield,
            Leave,
            Wander,
        }
        let (mode, vx, vy) = if self.traffic.animal_yield[i].timer > 0.0 {
            let y = &mut self.traffic.animal_yield[i];
            y.timer -= dt;
            (Mode::Yield, y.vx, y.vy)
        } else if let Some(zone) = keep_clear_at(map, center.0, center.1) {
            let d = self.zone_exit_direction(map, center, zone, radius, body, i);
            (Mode::Leave, d.0 * yield_speed, d.1 * yield_speed)
        } else {
            self.animals[i].move_timer -= dt;
            if self.animals[i].move_timer <= 0.0 {
                let h = self.traffic.next_decision(i);
                let (wx, wy, timer) = self.wander_choice(i, h);
                let a = &mut self.animals[i];
                a.move_timer = timer;
                a.vx = wx;
                a.vy = wy;
            }
            (Mode::Wander, self.animals[i].vx, self.animals[i].vy)
        };
        let wandering = matches!(mode, Mode::Wander);

        // Um eixo de cada vez contra sólidos, o jogador, aldeões e outros animais. As
        // posições testadas são centros (`+ 8`); as gravadas, cantos do sprite.
        let (min_x, max_x, min_y, max_y) = Self::animal_bounds(map);
        let mut blocked_x = false;
        let mut blocked_y = false;
        // O animal que barrou um dos passos, para o empurrão encadeado lá embaixo.
        let mut in_the_way = None;
        let a = &self.animals[i];
        let next_x = (a.x + vx * dt).clamp(min_x, max_x);
        let from = (a.x + 8.0, a.y + 8.0);
        let to = (next_x + 8.0, from.1);
        let into_zone = wandering && keep_clear_at(map, to.0, to.1).is_some();
        let blocker = if into_zone {
            Some(Blocker::Solid)
        } else {
            self.actor_blocker(map, from, to, radius, body, Some(i), None, true)
        };
        if blocker.is_none() {
            self.animals[i].x = next_x;
        } else if vx != 0.0 {
            blocked_x = true;
            if let Some(Blocker::Animal(j)) = blocker {
                in_the_way = Some(j);
            }
        }
        let a = &self.animals[i];
        let next_y = (a.y + vy * dt).clamp(min_y, max_y);
        let from = (a.x + 8.0, a.y + 8.0);
        let to = (from.0, next_y + 8.0);
        let into_zone = wandering && keep_clear_at(map, to.0, to.1).is_some();
        let blocker = if into_zone {
            Some(Blocker::Solid)
        } else {
            self.actor_blocker(map, from, to, radius, body, Some(i), None, true)
        };
        if blocker.is_none() {
            self.animals[i].y = next_y;
        } else if vy != 0.0 {
            blocked_y = true;
            if let Some(Blocker::Animal(j)) = blocker {
                in_the_way.get_or_insert(j);
            }
        }
        // Travado: tentou andar e não andou em nenhum dos eixos que tentou.
        let stuck =
            (vx != 0.0 || vy != 0.0) && (vx == 0.0 || blocked_x) && (vy == 0.0 || blocked_y);

        let a = &mut self.animals[i];
        match mode {
            Mode::Wander => {
                if blocked_x {
                    a.vx = 0.0;
                }
                if blocked_y {
                    a.vy = 0.0;
                }
                if blocked_x || blocked_y {
                    a.move_timer = a.move_timer.min(0.25);
                }
            }
            Mode::Yield | Mode::Leave => {
                if stuck {
                    if matches!(mode, Mode::Yield) {
                        // Sem saída por aqui: o próximo esbarrão escolhe outro lado.
                        self.traffic.animal_yield[i].timer = 0.0;
                    }
                    // Encurralado por outro animal: pede a ele que abra espaço (empurrão
                    // encadeado), para um grupo parado não segurar uma porta ou o jogador para
                    // sempre.
                    if let Some(j) = in_the_way {
                        self.traffic.animal_push[j] = Some((vx, vy, center.0, center.1));
                    }
                }
                // Mostrado andando; terminado o desvio, vem logo uma decisão de vagar nova
                // (`move_timer = 0`).
                a.vx = if blocked_x { 0.0 } else { vx };
                a.vy = if blocked_y { 0.0 } else { vy };
                a.move_timer = 0.0;
            }
        }
        // Animais só olham para os lados: 3 = direita, 2 = esquerda (como `pdir`).
        if a.vx.abs() > 0.05 {
            a.dir = if a.vx >= 0.0 { 3 } else { 2 };
        }
        if a.vx.abs() + a.vy.abs() > 0.1 {
            a.anim_phase = advance_phase(a.anim_phase, dt * 7.0, ANIM_PHASE_PERIOD);
        }
    }

    /// Uma decisão de vagar a partir do hash `h`: `(vx, vy, segundos)`, velocidades em px/s.
    ///
    /// As escolhas saem de partes de `h`, que já vem bem misturado por `traffic::mix`: duração e
    /// descanso dos bits baixos, direção dos bits a partir do 8.º.
    ///
    /// ```text
    /// duração    = 1,2 + (h mod 20) · 0,12      → 1,20 a 3,48 s
    /// descansa   se h & 3 == 0                  → 1 decisão em 4
    /// direção    = ((h >> 8) mod 8) · 45°       → uma das 8 direções (0° = leste, 90° = sul)
    /// velocidade = 22 px/s (galinha) ou 14 px/s
    /// ```
    ///
    /// Como 4 divide 20, `h & 3 == 0` (isto é, `h mod 4 == 0`) força `h mod 20` a ser múltiplo
    /// de 4: um descanso sempre dura 1,20, 1,68, 2,16, 2,64 ou 3,12 s. O ângulo vira vetor por
    /// `(cos, sin)`; como `y` cresce para o sul, 90° aponta para baixo na tela. Se o ponto 24 px
    /// adiante cair numa zona de passagem livre, tenta a direção seguinte (45° a mais), até dar a
    /// volta; se todas caírem em zona, descansa. O(1).
    fn wander_choice(&self, i: usize, h: u32) -> (f32, f32, f32) {
        let a = &self.animals[i];
        let timer = 1.2 + ((h % 20) as f32) * 0.12;
        if (h & 3) == 0 {
            return (0.0, 0.0, timer);
        }
        let speed = if a.kind == AnimalKind::Chicken {
            22.0
        } else {
            14.0
        };
        let center = (a.x + 8.0, a.y + 8.0);
        let first = (h >> 8) % 8;
        for k in 0..8 {
            let ang = (((first + k) % 8) as f32) * std::f32::consts::FRAC_PI_4;
            let (dx, dy) = (ang.cos(), ang.sin());
            if keep_clear_at(a.map, center.0 + dx * 24.0, center.1 + dy * 24.0).is_none() {
                return (dx * speed, dy * speed, timer);
            }
        }
        (0.0, 0.0, timer)
    }

    /// Para onde um animal dentro de `zone` deve andar para sair dela (vetor unitário).
    ///
    /// 1. direção base: `zone.leave`, definida por zona (sul nas portas do celeiro e do
    ///    galinheiro, norte na porteira e dentro dos abrigos). Se a zona não tiver uma (as da
    ///    vila e a saída leste da fazenda), usa a direção radial do centro da zona até o animal
    ///    — `(x0 + x1) * 8` é `(x0 + x1) / 2` tiles × 16 px, o centro em pixels; no centro exato,
    ///    sul;
    /// 2. tenta a base girada por 0°, +45°, −45°, +90° e −90°, com a matriz de rotação
    ///    `(x·cos θ − y·sin θ, x·sin θ + y·cos θ)`, e fica com a primeira em que uma sonda de
    ///    10 px está livre;
    /// 3. tudo bloqueado: `(0, 0)` — espera parado até abrir espaço.
    ///
    /// Custo: até cinco chamadas a `actor_can_move`.
    fn zone_exit_direction(
        &self,
        map: MapId,
        center: (f32, f32),
        zone: &crate::traffic::Zone,
        radius: f32,
        body: (f32, f32),
        i: usize,
    ) -> (f32, f32) {
        let mut out = zone.leave;
        if out == (0.0, 0.0) {
            let mid = ((zone.x0 + zone.x1) * 8.0, (zone.y0 + zone.y1) * 8.0);
            let d = (center.0 - mid.0, center.1 - mid.1);
            let l = (d.0 * d.0 + d.1 * d.1).sqrt();
            out = if l > 1e-3 {
                (d.0 / l, d.1 / l)
            } else {
                (0.0, 1.0)
            };
        }
        // Gira o vetor `d` pelo ângulo `ang` (radianos).
        let turn = |d: (f32, f32), ang: f32| {
            (
                d.0 * ang.cos() - d.1 * ang.sin(),
                d.0 * ang.sin() + d.1 * ang.cos(),
            )
        };
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
        for ang in [0.0, FRAC_PI_4, -FRAC_PI_4, FRAC_PI_2, -FRAC_PI_2] {
            let d = turn(out, ang);
            let probe = (center.0 + d.0 * 10.0, center.1 + d.1 * 10.0);
            if self.actor_can_move(map, center, probe, radius, body, Some(i), None, true) {
                return d;
            }
        }
        (0.0, 0.0)
    }

    /// Meias-medidas, em px, da caixa do animal contra outros personagens.
    ///
    /// Galinha 6 × 6, vaca e ovelha 9 × 8 (caixas de 12 × 12 e 18 × 16 px).
    pub(super) fn animal_body(kind: AnimalKind) -> (f32, f32) {
        if kind == AnimalKind::Chicken {
            (6.0, 6.0)
        } else {
            (9.0, 8.0)
        }
    }

    /// O animal mais próximo do jogador no mesmo mapa (pelo centro), a menos de `max_dist` px.
    ///
    /// Compara distâncias ao quadrado (sem raiz). Usada por `interact` e `use_active_item`
    /// (26 px), pela dica de contexto (24 px) e pelos testes. O(animais).
    pub fn find_nearby_animal(&self, max_dist: f32) -> Option<usize> {
        let mut best = None;
        let mut best_d2 = max_dist * max_dist;
        for (i, a) in self.animals.iter().enumerate() {
            if a.map == self.map {
                let dx = a.x + 8.0 - self.px;
                let dy = a.y + 8.0 - self.py;
                let d2 = dx * dx + dy * dy;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = Some(i);
                }
            }
        }
        best
    }

    /// Abastece o cocho com uma ração do inventário (a da mão ou, senão, a primeira achada).
    ///
    /// Cada ração rende 3 porções em `trough_feed`. Os animais que ainda não comeram hoje comem
    /// na hora, uma porção cada, enquanto houver (a mesma regra da virada do dia em
    /// `calendar.rs`: uma porção alimenta um animal por um dia; AUD-07). Antes, abastecer
    /// marcava **todos** como alimentados sem descontar nada. Sem ração, só informa quantas
    /// porções restam. Chamada
    /// ao interagir com um tile `TROUGH` (`interact` e `use_active_item`, em `actions.rs`).
    pub(super) fn fill_trough(&mut self) {
        // Procura Feno/Ração: primeiro o item da mão, depois o inventário inteiro.
        let mut f_slot = None;
        if self.inv[self.selected_slot].item == ITEM_FODDER {
            f_slot = Some(self.selected_slot);
        } else {
            for (i, s) in self.inv.iter().enumerate() {
                if s.item == ITEM_FODDER {
                    f_slot = Some(i);
                    break;
                }
            }
        }
        if let Some(sl) = f_slot {
            self.consume_slot(sl, 1);
            self.trough_feed += 3;
            for a in self.animals.iter_mut().filter(|a| !a.fed_today) {
                if self.trough_feed == 0 {
                    break;
                }
                self.trough_feed -= 1;
                a.fed_today = true;
            }
            self.push_sfx(SFX_PLANT);
            self.show_toast(&format!(
                "Abasteceu o cocho! Ração disponível: {} porções 🌾",
                self.trough_feed
            ));
        } else {
            self.show_toast(&format!(
                "Cocho tem {} porções. Corte grama alta com a Foice para obter Feno!",
                self.trough_feed
            ));
        }
    }

    /// Faz carinho no animal `idx`.
    ///
    /// Dá +35 de afeição uma vez por dia e mostra balão de coração, som e partículas. O toast
    /// mostra os corações atuais (`affection / 100`, de 0 a 5). Repetir no mesmo dia só repete a
    /// reação, sem afeição extra. Chamada por `interact` e `use_active_item` (mão vazia) com o
    /// animal mais próximo a até 26 px, e por `click_world` com o animal clicado.
    pub(crate) fn pet_animal(&mut self, idx: usize) {
        // Corações saem do topo do sprite (`y` sem `+ 8`), centrados em x.
        let ax = self.animals[idx].x + 8.0;
        let ay = self.animals[idx].y;
        let kind = self.animals[idx].kind;
        let name = self.animals[idx].name;
        if !self.animals[idx].petted_today {
            self.animals[idx].petted_today = true;
            self.animals[idx].affection = (self.animals[idx].affection + 35).min(500);
        }
        // Balão de coração (`emote_kind` 1) por 1,4 s.
        self.animals[idx].emote_timer = 1.4;
        self.animals[idx].emote_kind = 1;
        let hearts = self.animals[idx].affection / 100;
        self.push_sfx(match kind {
            AnimalKind::Cow => SFX_COW,
            AnimalKind::Chicken => SFX_CHICKEN,
            AnimalKind::Sheep => SFX_SHEEP,
        });
        self.spawn_particles(ax, ay, 5, hex(0xFF4769), 1);
        self.show_toast(&format!("{} adorou o carinho! ({}/5 ❤️)", name, hearts));
    }

    /// Usa no animal `idx` a ferramenta de cuidado da mão; devolve se ela se aplicava a ele.
    ///
    /// Ordenhadeira só em vaca, tosquiadeira só em ovelha, ração em qualquer um. Se aplicar,
    /// vira o jogador para o animal (eixo dominante, como `use_active_item` faz com o tile
    /// alvo) e chama `milk_cow`, `shear_sheep` ou `hand_feed_animal`. Devolve `true` mesmo que
    /// a ação em si seja recusada (vaca já ordenhada, lã ainda crescendo): a entrada foi
    /// "consumida". Chamada pelo clique num animal (`click_world`) e por `use_active_item`.
    pub(crate) fn care_for_animal(&mut self, idx: usize) -> bool {
        let held = self.inv[self.selected_slot].item;
        let kind = self.animals[idx].kind;
        let applies = match held {
            ITEM_MILKER => kind == AnimalKind::Cow,
            ITEM_SHEARS => kind == AnimalKind::Sheep,
            ITEM_FODDER => true,
            _ => false,
        };
        if !applies {
            return false;
        }
        // Olha para o animal, como `use_active_item` olha para o tile alvo.
        let (dx, dy) = (
            self.animals[idx].x + 8.0 - self.px,
            self.animals[idx].y + 8.0 - self.py,
        );
        self.pdir = if dx.abs() > dy.abs() {
            if dx > 0.0 {
                3
            } else {
                2
            }
        } else if dy > 0.0 {
            0
        } else {
            1
        };
        match held {
            ITEM_MILKER => self.milk_cow(idx),
            ITEM_SHEARS => self.shear_sheep(idx),
            _ => self.hand_feed_animal(idx),
        }
        true
    }

    /// Dá ração na mão ao animal `idx`.
    ///
    /// Gasta 1 ração do espaço selecionado, marca o animal como alimentado hoje e dá +25 de
    /// afeição. Diferente do carinho, não tem limite diário: cada ração dada soma afeição de novo
    /// (até o teto de 500).
    fn hand_feed_animal(&mut self, idx: usize) {
        if self.consume_slot(self.selected_slot, 1) {
            self.animals[idx].fed_today = true;
            self.animals[idx].affection = (self.animals[idx].affection + 25).min(500);
            self.animals[idx].emote_timer = 1.3;
            self.animals[idx].emote_kind = 1;
            let name = self.animals[idx].name;
            self.push_sfx(SFX_HEART);
            self.show_toast(&format!("Alimentou {} com Feno fresquinho! 🌾", name));
        }
    }

    /// Ordenha a vaca `idx` se o leite estiver pronto (uma vez por dia, renovado na virada).
    ///
    /// Afeição ≥ 350 dá Leite Especial em vez de Leite Fresco. Se o item couber: zera
    /// `product_ready`, +15 de afeição, gesto de ferramenta (0,22 s) e mugido. Com a mochila
    /// cheia o leite continua pronto e o jogador é avisado (AUD-03).
    fn milk_cow(&mut self, idx: usize) {
        if !self.animals[idx].product_ready {
            self.show_toast("Esta vaca já foi ordenhada hoje!");
            return;
        }
        let high = self.animals[idx].affection >= 350;
        let item = if high { ITEM_GOLDEN_MILK } else { ITEM_MILK };
        if self.add_item(item, 1) {
            self.animals[idx].product_ready = false;
            self.animals[idx].affection = (self.animals[idx].affection + 15).min(500);
            self.swing_timer = 0.22;
            self.push_sfx(SFX_COW);
            self.show_toast(&format!(
                "Ordenhou {} e obteve {}! 🥛",
                self.animals[idx].name,
                item_name(item)
            ));
        } else {
            self.warn_inventory_full();
        }
    }

    /// Tosquia a ovelha `idx` se a lã estiver crescida (`wool_days == 0`).
    ///
    /// Afeição ≥ 350 dá Lã Real em vez de Lã Macia. Se o item couber: a lã volta a precisar de
    /// 3 noites alimentadas (`wool_days = 3`), +20 de afeição, gesto de ferramenta e balido.
    /// Lã ainda crescendo mostra quantos dias faltam; com a mochila cheia a lã continua na
    /// ovelha e o jogador é avisado.
    fn shear_sheep(&mut self, idx: usize) {
        if self.animals[idx].wool_days > 0 {
            self.show_toast(&format!(
                "A lã de {} crescerá novamente em {} dia(s)!",
                self.animals[idx].name, self.animals[idx].wool_days
            ));
            return;
        }
        let high = self.animals[idx].affection >= 350;
        let item = if high { ITEM_FINE_WOOL } else { ITEM_WOOL };
        if self.add_item(item, 1) {
            self.animals[idx].wool_days = 3;
            self.animals[idx].product_ready = false;
            self.animals[idx].affection = (self.animals[idx].affection + 20).min(500);
            self.swing_timer = 0.22;
            self.push_sfx(SFX_SHEEP);
            self.show_toast(&format!(
                "Tosquiou {} e obteve {}! 🧶",
                self.animals[idx].name,
                item_name(item)
            ));
        } else {
            self.warn_inventory_full();
        }
    }
}

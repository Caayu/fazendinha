//! Pesca: escolha da água, arremesso, sorteio da espécie, espera da mordida e o minijogo da
//! barra de captura.
//!
//! # Onde fica na arquitetura
//!
//! Parte do núcleo de simulação (`src/`). Todo o estado da pesca mora em `Game::fishing`
//! (`FishingState`, em `src/types.rs`) e avança aqui; os frontends só leem esse estado e
//! escrevem um único bit de entrada, `fishing.reel_hold` ("botão segurado"):
//!
//! * 2D: `web/app.js` lê as exportações `fishing_*` de `src/wasm_api.rs` a cada quadro, desenha o
//!   widget da barra em HTML e chama `set_reel_hold` quando Espaço ou o botão esquerdo é
//!   segurado ou solto;
//! * HD-2D: `crates/cozy_hd2d/src/sim.rs` escreve `game.fishing.reel_hold` direto.
//!
//! # A máquina de estados (`FishingMode`)
//!
//! ```text
//!            use_active_item com a vara e água ao alcance (try_cast_fishing_rod)
//!   Idle ──────────────────────────────────────────────► WaitingBite
//!    ▲  ◄── puxar antes da hora (use_active_item) ──────────┤
//!    │  ◄── tecla de andar (Game::tick) ────────────────────┤ timer: 1,1 a 2,4 s
//!    │                                                      ▼
//!    │  ◄── 1,65 s sem reagir: o peixe foge ─────────── BiteAlert ("!" na boia)
//!    │                                                      │ use_active_item
//!    │                                                      ▼ (start_fishing_minigame)
//!    └── progress ≥ 1 (captura) ou ≤ 0 (fuga) ◄──────── Reeling (minijogo da barra)
//! ```
//!
//! `close_modals` e o desmaio das 02:00 (`Game::tick`) também voltam para `Idle`. O avanço no
//! tempo acontece em `tick_fishing`, chamado por `Game::tick` a cada quadro enquanto o modo não é
//! `Idle`; com um modal aberto o relógio para e a pesca congela junto.
//!
//! # O minijogo da barra (`Reeling`)
//!
//! Uma coluna vertical onde 0 é o fundo e 1 é o topo; todas as posições e tamanhos são frações
//! da altura da coluna, as velocidades são "colunas por segundo". O jogador controla uma barra
//! verde (`bar_pos` = base, `bar_size` = altura) segurando o botão para subir; o peixe
//! (`fish_pos`) nada sozinho. Com o peixe dentro da barra o progresso enche, fora dela esvazia.
//! Detalhes da física e da IA do peixe em `tick_fishing`.
//!
//! Ordem de leitura sugerida: `try_cast_fishing_rod` (com `find_cast_water_tile`),
//! `start_fishing_minigame` e `tick_fishing`.

use super::*;
use crate::progression::{
    NODE_GENEROUS_ANGLER, NODE_STEADY_HAND, NODE_TREASURE_HUNTER, SKILL_FISHING,
};
use crate::tiles;

impl Game {
    /// Acha o tile de água onde a boia cairia: `Some((tx, ty, id do tile))` ou `None`.
    ///
    /// `target_tx`, `target_ty`: tile clicado, em tiles; negativos significam "sem alvo".
    /// Água é `tiles::WATER` (rio, lagos) ou `tiles::FOUNTAIN` (fonte da praça).
    ///
    /// Algoritmo:
    ///
    /// 1. se o alvo está a até 4 tiles do jogador (em cada eixo) e é água, usa o alvo;
    /// 2. senão sonda a linha em frente ao jogador (direção `pdir`) a 2, 3, 1 e 4 tiles, nessa
    ///    ordem de preferência, e usa a primeira água encontrada.
    ///
    /// Chamada por `try_cast_fishing_rod` e por `update_context_hint` (com `(-1, -1)`, para
    /// saber se dá para pescar na direção do olhar). Não muda o estado.
    pub fn find_cast_water_tile(&self, target_tx: i32, target_ty: i32) -> Option<(i32, i32, u8)> {
        // Tile do jogador (pixels da simulação ÷ 16).
        let ptx = (self.px as i32) >> 4;
        let pty = (self.py as i32) >> 4;
        if target_tx >= 0
            && target_ty >= 0
            && (target_tx - ptx).abs() <= 4
            && (target_ty - pty).abs() <= 4
        {
            let t = self.get_tile(self.map, target_tx, target_ty);
            if matches!(t, tiles::WATER | tiles::FOUNTAIN) {
                return Some((target_tx, target_ty, t));
            }
        }
        // Vetor unitário da direção do olhar (`pdir`: 0 sul, 1 norte, 2 oeste, 3 leste).
        let (dx, dy) = match self.pdir {
            0 => (0, 1),
            1 => (0, -1),
            2 => (-1, 0),
            _ => (1, 0),
        };
        for dist in [2, 3, 1, 4] {
            let wx = ptx + dx * dist;
            let wy = pty + dy * dist;
            let t = self.get_tile(self.map, wx, wy);
            if matches!(t, tiles::WATER | tiles::FOUNTAIN) {
                return Some((wx, wy, t));
            }
        }
        None
    }

    /// Arremessa a vara: gasta energia, sorteia o peixe e entra em `FishingMode::WaitingBite`.
    ///
    /// `target_tx`, `target_ty`: tile clicado (em tiles) ou negativos para "à frente". Chamada
    /// por `use_active_item` quando o item na mão é a vara. Sem água ao alcance, só avisa.
    ///
    /// Efeitos: gasta 4 de energia (3 com o bônus de vigor), vira o jogador para a água, preenche
    /// `self.fishing` inteiro (a espécie já fica decidida no arremesso), toca som e solta
    /// partículas na boia.
    ///
    /// Sorteio da espécie, com `r = rand % 100` (a primeira linha que casa decide):
    ///
    /// ```text
    /// r < 10                              → 7 Rei Dourado   (10% em qualquer água)
    /// chuva ou depois das 18:00, r < 48   → 6 Enguia da Chuva
    /// fonte:  r < 65 → 3 Carpa Rosada;  senão 0 Lambari Prateado
    /// vila:   r < 42 → 2 Truta;  r < 72 → 5 Salmão;  r < 88 → 4 Tucunaré;  senão 0 Lambari
    /// outras: r < 38 → 1 Tilápia;  r < 65 → 0 Lambari;  r < 84 → 3 Carpa;  senão 4 Tucunaré
    /// ```
    ///
    /// Como as linhas de cima consomem os valores baixos de `r`, a chance real de cada faixa é a
    /// largura que sobra: de dia na vila a Truta tem `10..42` = 32%; à noite ou com chuva, 0%.
    pub(super) fn try_cast_fishing_rod(&mut self, target_tx: i32, target_ty: i32) {
        if let Some((wtx, wty, wtile)) = self.find_cast_water_tile(target_tx, target_ty) {
            // Validar antes de efetivar: a espécie só é sorteada abaixo, então o arremesso exige
            // espaço para qualquer peixe. Sem ele, nenhuma energia é gasta (AUD-03).
            if !(0..FISH_COUNT as u16).all(|f| self.can_add(ITEM_FISH_BASE + f, 1)) {
                self.show_toast("Mochila cheia! Libere um espaço antes de pescar.");
                self.push_sfx(SFX_ERROR);
                return;
            }
            let cost = if self.buff_active(BUFF_VIGOR) { 3 } else { 4 };
            if self.energy < cost {
                self.show_toast("Sem energia para pescar! Coma algo ou descanse!");
                self.push_sfx(SFX_ERROR);
                return;
            }
            self.energy -= cost;
            // Vira o jogador para a água pelo eixo de maior diferença (mesma regra do
            // `use_active_item`).
            let ptx = (self.px as i32) >> 4;
            let pty = (self.py as i32) >> 4;
            if (wtx - ptx).abs() > (wty - pty).abs() {
                self.pdir = if wtx > ptx { 3 } else { 2 };
            } else {
                self.pdir = if wty > pty { 0 } else { 1 };
            }

            // Sorteio da espécie pelo lugar, pelo clima e pela hora (índices em `FISHES`).
            let r = self.rand_u32() % 100;
            // 1080 minutos de jogo = 18:00.
            let night_or_rain = self.weather == Weather::Rainy || self.minutes >= 1080.0;
            let fish_idx = if r < 10 {
                7 // Rei Dourado
            } else if night_or_rain && r < 48 {
                6 // Enguia da Chuva
            } else if wtile == tiles::FOUNTAIN {
                if r < 65 {
                    3
                } else {
                    0
                } // Carpa Rosada na fonte; senão Lambari
            } else if self.map == MapId::Town {
                if r < 42 {
                    2 // Truta Arco-Íris
                } else if r < 72 {
                    5 // Salmão Rubi
                } else if r < 88 {
                    4 // Tucunaré Dourado
                } else {
                    0 // Lambari Prateado
                }
            } else {
                // Lago da fazenda (e qualquer outra água fora da vila).
                if r < 38 {
                    1 // Tilápia do Vale
                } else if r < 65 {
                    0 // Lambari Prateado
                } else if r < 84 {
                    3 // Carpa Rosada
                } else {
                    4 // Tucunaré Dourado
                }
            };

            // Boia no centro do tile de água, em pixels da simulação.
            let bx = (wtx * 16 + 8) as f32;
            let by = (wty * 16 + 8) as f32;
            // Estado inicial da pesca. Posições e tamanhos da barra são frações da coluna
            // (0 = fundo, 1 = topo); tempos em segundos reais.
            self.fishing = FishingState {
                mode: FishingMode::WaitingBite,
                bobber_x: bx,
                bobber_y: by,
                // Espera até a mordida: 1,1 a 2,4 s, em passos de 0,1 s.
                timer: 1.1 + ((self.rand_u32() % 14) as f32) * 0.1,
                fish_idx,
                bar_pos: 0.12,
                bar_vel: 0.0,
                // Altura da barra: 30% da coluna, 39% com o nó "Mão Firme", e +10 pontos com o
                // bônus de pesca. Barra maior = mais fácil manter o peixe dentro.
                bar_size: if self.has_node(NODE_STEADY_HAND) {
                    0.39
                } else {
                    0.30
                } + if self.buff_active(BUFF_FISHING) {
                    0.10
                } else {
                    0.0
                },
                fish_pos: 0.22,
                fish_vel: 0.0,
                fish_target: 0.55,
                fish_ai_timer: 0.6,
                progress: 0.36,
                // Chance de haver baú: 35%, ou 60% com o nó "Caçador de Tesouros".
                has_treasure: (self.rand_u32() % 100)
                    < if self.has_node(NODE_TREASURE_HUNTER) {
                        60
                    } else {
                        35
                    },
                // Posição fixa do baú na coluna: 0,20 a 0,79.
                treasure_pos: 0.20 + ((self.rand_u32() % 60) as f32) * 0.01,
                treasure_prog: 0.0,
                treasure_claimed: false,
                reel_hold: false,
            };
            self.push_sfx(SFX_WATER);
            self.spawn_particles(bx, by, 8, hex(0x8CD6FF), 2);
            self.show_toast("🎣 Boia na água! Aperte Espaço ou Clique quando surgir '!'");
        } else {
            self.show_toast("Chegue perto do Lago, Rio ou Fonte para arremessar a Vara de Pesca!");
            self.push_sfx(SFX_ERROR);
        }
    }

    /// Fisga o peixe: entra em `FishingMode::Reeling` e reinicia a barra e o progresso.
    ///
    /// Chamada por `use_active_item` quando o jogador reage dentro da janela de `BiteAlert`.
    /// Mantém a espécie, o baú e o alvo do peixe sorteados no arremesso. O progresso começa em
    /// 0,36: o jogador tem margem antes de perder o peixe.
    pub fn start_fishing_minigame(&mut self) {
        self.fishing.mode = FishingMode::Reeling;
        self.fishing.progress = 0.36;
        self.fishing.bar_pos = 0.12;
        self.fishing.bar_vel = 0.0;
        self.fishing.fish_pos = 0.24;
        self.push_sfx(SFX_HARVEST);
    }

    /// Avança a pesca em `dt` segundos reais: espera, janela da mordida e o minijogo da barra.
    ///
    /// Chamada por `Game::tick` a cada quadro enquanto `fishing.mode != Idle` e nenhum modal está
    /// aberto; `dt` já chega limitado a 0,05 s. Lê `fishing.reel_hold`, escrito pelos frontends.
    ///
    /// **Física da barra** (integração de Euler semi-implícita: velocidade primeiro, posição
    /// depois):
    ///
    /// ```text
    /// v   += (segurando ? +2,65 : −2,25) · dt     impulso para cima / gravidade para baixo
    /// v   *= max(0, 1 − 3·dt)                     atrito: perde ~3·v por segundo
    /// pos += v · dt
    /// pos < 0        → pos = 0; quica com v = −0,28·v se caía a mais de 0,2/s, senão para
    /// pos > 1 − size → pos = 1 − size; v = 0     (o teto não quica)
    /// ```
    ///
    /// A aceleração `a` está em colunas/s². No equilíbrio o atrito anula a aceleração
    /// (`3·v = a`), então a velocidade terminal é `a / 3`: cerca de 0,88 coluna/s subindo e 0,75
    /// descendo. A constante de tempo do atrito é ~1/3 s, o que dá à barra a sensação de "peso".
    ///
    /// **IA do peixe** (`diff` = `FishDef::difficulty`, de 0,26 a 0,82):
    ///
    /// ```text
    /// a cada fish_ai_timer segundos: alvo novo, uniforme em 0,08..0,89
    ///     próximo intervalo = max(1,25 − 0,65·diff, 0,38) + U(0 .. 0,39) s
    /// desejada = clamp((alvo − pos) · (2,2 + 2·diff), ±(0,30 + 0,62·diff))
    /// vel     += (desejada − vel) · min(5,5·dt, 1)
    /// pos      = clamp(pos + vel·dt, 0,04, 0,95)
    /// ```
    ///
    /// É um controlador proporcional (velocidade proporcional à distância até o alvo, com teto)
    /// seguido de um filtro de primeira ordem (constante de tempo ~0,18 s) que dá inércia ao peixe.
    /// Peixes difíceis trocam de alvo mais vezes, aceleram mais e têm velocidade máxima maior.
    ///
    /// **Progresso e tesouro**: a zona de contato é a barra com 0,03 de folga em cada ponta
    /// (o JS repete essa folga para pintar a barra). Peixe dentro: `progress` sobe 0,32/s; fora:
    /// desce 0,15/s. Saindo de 0,36, são ao menos 2 s de contato para capturar e 2,4 s longe
    /// para perder. O baú enche `treasure_prog` a 0,60/s quando está na zona (~1,7 s) e esvazia
    /// a 0,20/s fora; ao chegar a 1 fica garantido, mas só é pago se o peixe for capturado.
    ///
    /// **Fim**: captura (progress ≥ 1) dá o peixe, conta em `fish_caught`, XP de Pesca
    /// `20 + 30·diff` (truncado), um peixe extra com 20% de chance pelo nó "Pescador Generoso",
    /// e o baú (+95 de ouro, +2 minérios). Fuga (progress ≤ 0) só avisa. Os dois voltam a `Idle`.
    pub(super) fn tick_fishing(&mut self, dt: f32) {
        match self.fishing.mode {
            FishingMode::WaitingBite => {
                // Contagem regressiva até a mordida.
                self.fishing.timer -= dt;
                if self.fishing.timer <= 0.0 {
                    self.fishing.mode = FishingMode::BiteAlert;
                    self.fishing.timer = 1.65; // Janela de reação: 1,65 s.
                    self.push_sfx(SFX_HEART);
                    let bx = self.fishing.bobber_x;
                    let by = self.fishing.bobber_y;
                    self.spawn_particles(bx, by, 10, hex(0xFFE03B), 4);
                }
            }
            FishingMode::BiteAlert => {
                // O "!" pisca sobre a boia; se a janela acaba sem reação, o peixe foge.
                self.fishing.timer -= dt;
                if self.fishing.timer <= 0.0 {
                    self.fishing.mode = FishingMode::Idle;
                    self.push_sfx(SFX_ERROR);
                    self.show_toast("💨 O peixe beliscou a isca e fugiu! Seja rápido no '!'");
                }
            }
            FishingMode::Reeling => {
                // Minijogo da barra vertical de captura (no estilo de Stardew Valley).
                let diff = FISHES[self.fishing.fish_idx as usize].difficulty;
                // Impulso (segurando) ou gravidade (soltou), em colunas/s².
                if self.fishing.reel_hold {
                    self.fishing.bar_vel += 2.65 * dt;
                } else {
                    self.fishing.bar_vel -= 2.25 * dt;
                }
                // Atrito: decaimento exponencial aproximado da velocidade.
                self.fishing.bar_vel *= (1.0 - 3.0 * dt).max(0.0);
                self.fishing.bar_pos += self.fishing.bar_vel * dt;

                // Limites: a base da barra vai de 0 a `1 - bar_size` (o topo encosta em 1).
                let max_bar = 1.0 - self.fishing.bar_size;
                if self.fishing.bar_pos < 0.0 {
                    self.fishing.bar_pos = 0.0;
                    // Quique no fundo com coeficiente de restituição 0,28, só em quedas rápidas.
                    if self.fishing.bar_vel < -0.2 {
                        self.fishing.bar_vel = -self.fishing.bar_vel * 0.28;
                    } else {
                        self.fishing.bar_vel = 0.0;
                    }
                } else if self.fishing.bar_pos > max_bar {
                    self.fishing.bar_pos = max_bar;
                    self.fishing.bar_vel = 0.0;
                }

                // IA do peixe: de tempos em tempos escolhe uma altura nova para onde nadar.
                self.fishing.fish_ai_timer -= dt;
                if self.fishing.fish_ai_timer <= 0.0 {
                    // Alvo novo em 0,08..0,89 (o `clamp` a 0,06..0,92 nunca corta).
                    let span = ((self.rand_u32() % 82) as f32) * 0.01 + 0.08;
                    self.fishing.fish_target = span.clamp(0.06, 0.92);
                    self.fishing.fish_ai_timer =
                        (1.25 - diff * 0.65).max(0.38) + ((self.rand_u32() % 40) as f32) * 0.01;
                }
                // `delta`: distância até o alvo; `max_spd`: teto de velocidade (colunas/s);
                // `desired_v`: velocidade do controlador proporcional, com ganho `2,2 + 2·diff`.
                let delta = self.fishing.fish_target - self.fishing.fish_pos;
                let max_spd = 0.30 + diff * 0.62;
                let desired_v = (delta * (2.2 + diff * 2.0)).clamp(-max_spd, max_spd);
                // Filtro de primeira ordem: a velocidade real persegue a desejada (inércia).
                self.fishing.fish_vel += (desired_v - self.fishing.fish_vel) * (5.5 * dt).min(1.0);
                self.fishing.fish_pos =
                    (self.fishing.fish_pos + self.fishing.fish_vel * dt).clamp(0.04, 0.95);

                // Zona de contato: a barra com 0,03 de folga embaixo (`b0`) e em cima (`b1`).
                let fpos = self.fishing.fish_pos;
                let b0 = self.fishing.bar_pos - 0.03;
                let b1 = self.fishing.bar_pos + self.fishing.bar_size + 0.03;
                if fpos >= b0 && fpos <= b1 {
                    self.fishing.progress = (self.fishing.progress + 0.32 * dt).min(1.0);
                } else {
                    self.fishing.progress = (self.fishing.progress - 0.15 * dt).max(0.0);
                }

                // Baú: enche enquanto está na zona de contato; uma vez garantido, não esvazia.
                if self.fishing.has_treasure && !self.fishing.treasure_claimed {
                    let tpos = self.fishing.treasure_pos;
                    if tpos >= b0 && tpos <= b1 {
                        self.fishing.treasure_prog += 0.60 * dt;
                        if self.fishing.treasure_prog >= 1.0 {
                            self.fishing.treasure_claimed = true;
                            self.push_sfx(SFX_COIN);
                        }
                    } else {
                        self.fishing.treasure_prog =
                            (self.fishing.treasure_prog - 0.20 * dt).max(0.0);
                    }
                }

                // Fim do minijogo: captura ou fuga.
                if self.fishing.progress >= 1.0 {
                    let fidx = self.fishing.fish_idx as usize;
                    // Os ids dos peixes seguem a ordem de `FISHES` a partir de `ITEM_FISH_BASE`.
                    let item_id = ITEM_FISH_BASE + fidx as u16;
                    let got_chest = self.fishing.treasure_claimed;
                    let bx = self.fishing.bobber_x;
                    let by = self.fishing.bobber_y;
                    self.fishing.mode = FishingMode::Idle;
                    // O arremesso já garantiu espaço; se a mochila mudou no meio (não deveria),
                    // o peixe é solto: não conta como capturado nem dá XP.
                    if !self.add_item(item_id, 1) {
                        self.show_toast("Mochila cheia! O peixe foi solto.");
                        self.push_sfx(SFX_ERROR);
                        return;
                    }
                    self.fish_caught[fidx] = self.fish_caught[fidx].saturating_add(1);
                    // Peixe extra (nó "Pescador Generoso", 20%): só conta se coube na mochila.
                    let bonus_fish = self.has_node(NODE_GENEROUS_ANGLER)
                        && self.rand_u32() % 100 < 20
                        && self.add_item(item_id, 1);
                    if bonus_fish {
                        self.fish_caught[fidx] = self.fish_caught[fidx].saturating_add(1);
                    }
                    let xp = 20 + (FISHES[fidx].difficulty * 30.0) as u32;
                    // Tamanho em centímetros: só decorativo, aparece apenas no aviso.
                    let cm = 18 + (self.rand_u32() % 42) + (fidx as u32) * 5;
                    let bonus = if bonus_fish { " + peixe extra!" } else { "" };
                    // O baú é tudo ou nada: ouro e minérios só se os minérios couberem.
                    let chest_fits = got_chest && self.add_item(ITEM_ORE, 2);
                    if got_chest && !chest_fits {
                        self.show_toast(&format!(
                            "🐟 Pescou {} ({}cm){} · +{} XP · o baú não coube na mochila",
                            FISHES[fidx].name, cm, bonus, xp
                        ));
                    } else if chest_fits {
                        self.gold += 95;
                        self.show_toast(&format!(
                            "🐟 Pescou {} ({}cm){} + 🎁 Baú (+95g e 2 Minérios) · +{} XP",
                            FISHES[fidx].name, cm, bonus, xp
                        ));
                    } else {
                        self.show_toast(&format!(
                            "🐟 Pescou {} ({}cm){} · +{} XP",
                            FISHES[fidx].name, cm, bonus, xp
                        ));
                    }
                    self.gain_skill_xp(SKILL_FISHING, xp);
                    self.push_sfx(SFX_UPGRADE);
                    self.spawn_particles(bx, by, 14, hex(0xFFE059), 4);
                    self.spawn_particles(self.px, self.py - 12.0, 10, hex(0x7CE8FF), 4);
                } else if self.fishing.progress <= 0.0 {
                    self.fishing.mode = FishingMode::Idle;
                    self.push_sfx(SFX_ERROR);
                    self.show_toast(
                        "💨 O peixe escapou! Segure Espaço ou Clique para controlar a barra verde.",
                    );
                }
            }
            FishingMode::Idle => {}
        }
    }
}

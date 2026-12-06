//! O passo da simulação (`Game::tick`): tudo o que acontece com o mundo a cada quadro.
//!
//! # Onde fica na arquitetura
//!
//! Os dois frontends chamam `tick(dt)` uma vez por quadro com o tempo real decorrido: o 2D a
//! partir do laço de `requestAnimationFrame` em `web/app.js` (pela exportação `tick_game` de
//! `src/wasm_api.rs`), o HD-2D no sistema `step_simulation` de `crates/cozy_hd2d/src/sim.rs`.
//! Não há passo fixo: cada etapa escala com `dt`, que é limitado a 0,05 s.
//!
//! # Etapas, em ordem
//!
//! 1. contadores e timers de interface;
//! 2. relógio do jogo e desmaio às 02:00 (só sem modal aberto);
//! 3. pesca, ou movimento do jogador e portas (`movement.rs`, `warps.rs`);
//! 4. animais e aldeões (`livestock.rs`, `villagers.rs`);
//! 5. bichinhos do cenário, fumaça de chaminé e partículas ambientes;
//! 6. dica de contexto (`actions.rs`).
//!
//! O `///` de `Game::tick` detalha cada etapa.

use super::*;

impl Game {
    /// Avança o mundo em `dt` segundos reais (limitado a `0.0..=0.05`).
    ///
    /// Chamada pelos frontends uma vez por quadro. Ordem das etapas:
    ///
    /// 1. `tick_count` avança (com volta) e `toast_timer` e `swing_timer` são descontados;
    /// 2. **sem modal aberto** (`modal_open`): o relógio anda `7·dt` minutos de jogo, e o buff
    ///    de comida junto; a cada hora cheia nova, `update_npc_schedules` reposiciona aldeões e
    ///    animais; ao chegar a 1560 min (02:00) o jogador desmaia — `advance_day(true)` — e o
    ///    passo termina ali;
    /// 3. ainda sem modal: com pesca em andamento, `tick_fishing` (e andar recolhe a linha
    ///    enquanto se espera a mordida); senão, movimento do jogador pelas teclas de
    ///    `input_mask`, um eixo por vez, seguido de `check_warps`;
    /// 4. **sempre**, mesmo com modal: animais (`tick_animal`) e aldeões pretendentes
    ///    (`tick_villager`), que recebem o esbarrão que o jogador deu neste passo
    ///    (`traffic.player_bump`);
    /// 5. borboletas e pardais; fumaça de chaminé a cada 28 passos e partículas ambientes a
    ///    cada 4 passos (só ao ar livre); integração de todas as partículas;
    /// 6. `update_context_hint`.
    ///
    /// **Relógio**: 1 s real = 7 min de jogo; o dia de 06:00 a 02:00 (1200 min) dura cerca de
    /// 171 s reais (~2,9 min).
    ///
    /// **Efeito do limite de `dt`**: o passo máximo do jogador fica em 96 px/s × 0,05 s = 4,8 px
    /// (5,5 px com o buff de velocidade), bem menor que um tile de 16 px. Como a colisão testa
    /// só a posição de destino (`actor_blocker`), passos curtos impedem atravessar paredes. Em
    /// troca, abaixo de 20 quadros por segundo o jogo anda mais devagar que o tempo real.
    ///
    /// As partes contadas em passos (fumaça, partículas ambientes, pulinho dos pardais) dependem
    /// da taxa de quadros, não do tempo; são só cosméticas.
    pub fn tick(&mut self, dt: f32) {
        self.tick_count = self.tick_count.wrapping_add(1);
        let dt = dt.clamp(0.0, 0.05);

        if self.toast_timer > 0.0 {
            self.toast_timer = (self.toast_timer - dt).max(0.0);
        }
        if self.swing_timer > 0.0 {
            self.swing_timer = (self.swing_timer - dt).max(0.0);
        }

        // Loja, diálogo, cozinha ou resumo da manhã abertos congelam relógio e jogador.
        let paused_modal = self.modal_open();

        if !paused_modal {
            // Relógio: 1 s real = 7 min de jogo (o dia de 06:00 a 02:00 dura ~2,9 min reais).
            // A hora é comparada antes e depois para detectar a virada de hora cheia.
            let prev_hour = (self.minutes as u32) / 60;
            self.minutes += dt * 7.0;
            self.buff_minutes = (self.buff_minutes - dt * 7.0).max(0.0);
            if self.buff_minutes == 0.0 {
                self.buff_kind = BUFF_NONE;
            }
            let new_hour = (self.minutes as u32) / 60;
            if new_hour != prev_hour {
                self.update_npc_schedules();
            }
            if self.minutes >= 1560.0 {
                // 02:00 (26 × 60 = 1560 min): o jogador desmaia. A pesca é cancelada, o dia
                // vira agora e o resto deste passo é pulado.
                self.fishing.mode = FishingMode::Idle;
                self.advance_day(true);
                return;
            }

            if self.fishing.mode != FishingMode::Idle {
                self.walk_anim = 0.0;
                self.tick_fishing(dt);
                // Andar enquanto espera a mordida recolhe a linha. Só em `WaitingBite`: na
                // mordida e no minijogo as teclas de movimento não cancelam a pesca.
                if self.fishing.mode == FishingMode::WaitingBite && self.input_mask != 0 {
                    self.fishing.mode = FishingMode::Idle;
                    self.show_toast("Recolheu a linha de pesca.");
                }
            } else {
                // Movimento do jogador. Bits de `input_mask`: 1 cima, 2 baixo, 4 esquerda,
                // 8 direita. `pdir` fica com a última tecla testada, então com duas teclas a
                // horizontal vence a vertical (e a direita vence a esquerda).
                let mut dx = 0.0f32;
                let mut dy = 0.0f32;
                if (self.input_mask & 1) != 0 {
                    dy -= 1.0;
                    self.pdir = 1;
                }
                if (self.input_mask & 2) != 0 {
                    dy += 1.0;
                    self.pdir = 0;
                }
                if (self.input_mask & 4) != 0 {
                    dx -= 1.0;
                    self.pdir = 2;
                }
                if (self.input_mask & 8) != 0 {
                    dx += 1.0;
                    self.pdir = 3;
                }

                if dx != 0.0 || dy != 0.0 {
                    // Normaliza `(dx, dy)` para a diagonal não ser √2 vezes mais rápida.
                    // Velocidade: 96 px/s (6 tiles/s), ou 110,4 px/s (+15%) com o buff.
                    let len = (dx * dx + dy * dy).sqrt();
                    let speed = if self.buff_active(BUFF_SPEED) {
                        110.4
                    } else {
                        96.0
                    };
                    let vx = (dx / len) * speed * dt;
                    let vy = (dy / len) * speed * dt;
                    self.walk_anim = advance_phase(self.walk_anim, dt * 9.0, WALK_ANIM_PERIOD);

                    // Um eixo de cada vez: se o x bate numa parede, o y ainda anda — é isso
                    // que faz o jogador deslizar rente a obstáculos em vez de grudar neles.
                    self.try_move_player(vx, 0.0);
                    self.try_move_player(0.0, vy);
                    self.check_warps();
                } else {
                    self.walk_anim = 0.0;
                }
            }
        }

        // Animais (pasto, celeiro, galinheiro) e rotas dos aldeões; as regras de espaço
        // compartilhado ficam em `src/traffic.rs`. `fit` mantém as tabelas por personagem do
        // tamanho das listas (a de animais muda com compras e saves). O esbarrão do
        // jogador neste passo é retirado (`take`) e entregue a todos; só o alvo reage. Só os
        // pretendentes (`0..ROMANCE_COUNT`) andam: os lojistas ficam atrás do balcão.
        self.traffic.fit(self.animals.len(), self.npcs.len());
        let bump = self.traffic.player_bump.take();
        for i in 0..self.animals.len() {
            self.tick_animal(i, dt, bump);
        }
        for i in 0..ROMANCE_COUNT {
            self.tick_villager(i, dt, bump);
        }
        let (p_map, px, py) = (self.map, self.px, self.py);

        // Borboletas e pardais. `Critter` é `Copy`: edita-se uma cópia local `c` (para poder
        // ler outros campos de `self`, como `tick_count`) e grava-se de volta no fim.
        for i in 0..self.critters.len() {
            let mut c = self.critters[i];
            c.phase += dt * 3.0;
            if c.kind == 0 {
                // Borboleta: velocidade senoidal com frequências diferentes em x (0,9) e y
                // (1,4). Integrada, a posição descreve uma curva de Lissajous pequena
                // (≈ ±5,2 px em x e ±2,4 px em y) em vez de seguir em linha reta. `z` (altura
                // acima do chão, em px) oscila entre 3,5 e 8,5.
                c.vx = (c.phase * 0.9).cos() * 14.0;
                c.vy = (c.phase * 1.4).sin() * 10.0;
                c.x += c.vx * dt;
                c.y += c.vy * dt;
                c.z = 6.0 + (c.phase * 2.5).sin() * 2.5;
            } else {
                // Pardal: com o jogador a menos de 36 px no mesmo mapa (distâncias comparadas
                // ao quadrado, sem raiz), levanta voo para o lado oposto: 58 px/s na
                // horizontal, subindo na tela a 22 px/s e ganhando altura a 38 px/s.
                if c.map == p_map && !c.scared {
                    let d2 = (c.x - px).powi(2) + (c.y - py).powi(2);
                    if d2 < 36.0 * 36.0 {
                        c.scared = true;
                        c.vx = if c.x >= px { 58.0 } else { -58.0 };
                        c.vy = -22.0;
                    }
                }
                if c.scared {
                    c.x += c.vx * dt;
                    c.y += c.vy * dt;
                    c.z += 38.0 * dt;
                    if c.z > 65.0 {
                        // Fora de vista: "pousa" de novo num ponto fixo derivado do índice `i`
                        // (sem RNG), na vila ou na fazenda.
                        c.scared = false;
                        c.z = 0.0;
                        c.x = if c.map == MapId::Town {
                            22.0 * 16.0
                        } else {
                            16.0 * 16.0
                        } + ((i * 23 % 140) as f32);
                        c.y = (11.0 + (i % 10) as f32) * 16.0;
                        c.vx = 0.0;
                        c.vy = 0.0;
                    }
                } else if (self.tick_count + i as u32 * 13).is_multiple_of(90) {
                    // Parado: a cada 90 passos (defasado por `i * 13` para não pularem todos
                    // juntos) dá um pulinho de 2,25 px — sempre para o mesmo lado (`i` par vai
                    // para leste, ímpar para oeste).
                    c.vx = if (i & 1) == 0 { 9.0 } else { -9.0 };
                    c.x += c.vx * 0.25;
                }
            }
            self.critters[i] = c;
        }

        // Fumaça de chaminé a cada 28 passos, ao ar livre: na fazenda sai da casa; na vila
        // alterna entre a forja da ferraria e a cozinha da taverna. Uma partícula por vez
        // (tipo 5, sobe devagar, vive 1,8 s); com o pool cheio, nada sai. A montanha não tem.
        if !self.map.is_indoor() && self.tick_count.is_multiple_of(28) {
            let chimney = if self.map == MapId::Farm {
                Some((10.2 * 16.0, 2.3 * 16.0))
            } else if self.map == MapId::Town {
                if (self.tick_count / 28) & 1 == 0 {
                    Some((34.2 * 16.0, 3.3 * 16.0)) // Forja da ferraria.
                } else {
                    Some((34.2 * 16.0, 20.3 * 16.0)) // Cozinha da taverna.
                }
            } else {
                None
            };
            if let Some((smx, smy)) = chimney {
                for p in self.particles.iter_mut() {
                    if !p.active {
                        p.active = true;
                        p.x = smx;
                        p.y = smy;
                        p.vx = 6.0;
                        p.vy = -12.0;
                        p.max_life = 1.8;
                        p.life = 1.8;
                        p.color = rgba(235, 240, 248, 165);
                        p.size = 3;
                        p.kind = 5;
                        break;
                    }
                }
            }
        }

        // Partículas ambientes a cada 4 passos, ao ar livre, num ponto sorteado dentro da área
        // visível (`camera_pos` = canto superior esquerdo da tela, em px):
        // * chuva: gotas (tipo 2) nascem 80 px acima e caem a 190 px/s, com vento para oeste;
        // * à noite (a partir de 19:00 = 1140 min, em qualquer estação): vagalumes que sobem;
        // * de dia, Primavera: pétalas rosadas; Outono: folhas — caindo a 16 px/s.
        // Verão e Inverno, de dia e sem chuva, não têm partícula ambiente. Os sorteios avançam
        // o RNG global, por isso a sequência de `rand_u32` depende do número de quadros.
        if !self.map.is_indoor() && self.tick_count.is_multiple_of(4) {
            let cam_x = self.camera_pos().0 as f32;
            let cam_y = self.camera_pos().1 as f32;
            let rx = cam_x + (self.rand_u32() % (SCREEN_W as u32)) as f32;
            let ry = cam_y + (self.rand_u32() % (SCREEN_H as u32)) as f32;
            if self.weather == Weather::Rainy {
                for p in self.particles.iter_mut() {
                    if !p.active {
                        p.active = true;
                        p.x = rx;
                        p.y = ry - 80.0;
                        p.vx = -35.0;
                        p.vy = 190.0;
                        p.max_life = 0.8;
                        p.life = 0.8;
                        p.color = hex(0x8FD3FF);
                        p.kind = 2;
                        break;
                    }
                }
            } else if self.season == Season::Primavera
                || self.season == Season::Outono
                || self.minutes >= 1140.0
            {
                for p in self.particles.iter_mut() {
                    if !p.active {
                        p.active = true;
                        p.x = rx;
                        p.y = ry - 20.0;
                        p.vx = -12.0;
                        p.vy = if self.minutes >= 1140.0 { -6.0 } else { 16.0 };
                        p.max_life = 2.4;
                        p.life = 2.4;
                        p.color = if self.minutes >= 1140.0 {
                            hex(0xEBFF75) // Vagalumes à noite.
                        } else if self.season == Season::Primavera {
                            hex(0xFFA6C4) // Pétalas de cerejeira.
                        } else {
                            hex(0xF07B32) // Folhas de bordo no outono.
                        };
                        p.kind = 3;
                        break;
                    }
                }
            }
        }

        // Integra todas as partículas (Euler explícito: posição += velocidade × dt). Só o tipo
        // 0 ("pixel") sofre gravidade, 65 px/s². Vida esgotada libera o slot do pool.
        for p in self.particles.iter_mut() {
            if p.active {
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                if p.kind == 0 {
                    p.vy += 65.0 * dt;
                }
                p.life -= dt;
                if p.life <= 0.0 {
                    p.active = false;
                }
            }
        }

        self.update_context_hint();
    }
}

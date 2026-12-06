//! Quadro do renderizador 2D: a câmera em pixels e a composição de um quadro inteiro no
//! framebuffer do `Game` (terreno, prédios, personagens, copas, partículas e iluminação).
//!
//! Fluxo: a cada `requestAnimationFrame`, `web/app.js` chama `tick_game(dt)` e depois
//! `render_frame()` (`src/wasm_api.rs`), que roda `Game::render` e devolve o ponteiro de
//! `Game::fb`; o JS embrulha esses 480×270 pixels RGBA num `ImageData` e os copia para o
//! `<canvas>` com `putImageData`. `Game::camera_pos` também serve para converter tela → mundo
//! (cliques e mouse em `wasm_api.rs`) e para posicionar a chuva (`Game::tick`).
//!
//! O HUD do 2D (relógio, ouro, energia, barra de itens, janelas) não é desenhado aqui: é DOM,
//! montado por `web/app.js` a partir do JSON de `build_ui_json`. Este arquivo pinta só o que
//! está no mundo, incluindo as miras de tile (tile à frente do jogador e tile sob o mouse).
//!
//! Coordenadas: posições do jogo estão em pixels da simulação (16 por tile, `y` para o sul); a
//! tela é o mundo menos a câmera (`sx = x − cam_x`, e `tx·16 − cam_x` para o canto de um tile).

use super::*;
use crate::mine::MINE_W;
use crate::tiles;
use crate::world::*;

// Rust permite vários blocos `impl` do mesmo tipo espalhados pelo crate: estes métodos de
// `Game` moram aqui, junto do renderizador, e não em `world/`.
impl Game {
    /// Canto superior esquerdo da câmera no mundo, em pixels da simulação: `(cam_x, cam_y)`.
    ///
    /// Para cada eixo, com `pw` = largura do mapa em pixels (tiles × 16) e `W = SCREEN_W` (480):
    ///
    /// ```text
    /// se pw ≤ W:  cam_x = −(W − pw) / 2               mapa menor que a tela: centraliza
    /// senão:      cam_x = clamp(px − W/2, 0, pw − W)  segue o jogador, presa às bordas
    /// ```
    ///
    /// * `px − W/2` põe o jogador no centro da tela;
    /// * o `clamp` impede mostrar além do mapa: 0 encosta a borda esquerda do mapa na da tela, e
    ///   `pw − W` encosta a borda direita. Perto das bordas o jogador sai do centro em vez de a
    ///   câmera mostrar o vazio;
    /// * mapas menores que a tela (os interiores têm 16×12 tiles = 256×192 px) dão câmera
    ///   negativa (−112, −39): o mapa fica centralizado, cercado pelo fundo que `render` pinta.
    ///
    /// O eixo vertical é igual, com `SCREEN_H` (270) e `py`. A câmera é inteira, sem subpixel,
    /// para o pixel art não borrar. Tela → mundo é só somar a câmera (`click_canvas`,
    /// `set_hover_pixel`). Não muda estado; O(1).
    pub fn camera_pos(&self) -> (i32, i32) {
        let (mw, mh) = self.map_dims(self.map);
        let pw = (mw as i32) * 16;
        let ph = (mh as i32) * 16;
        let cx = if pw <= SCREEN_W as i32 {
            -(SCREEN_W as i32 - pw) / 2
        } else {
            (self.px as i32 - (SCREEN_W as i32) / 2).clamp(0, pw - SCREEN_W as i32)
        };
        let cy = if ph <= SCREEN_H as i32 {
            -(SCREEN_H as i32 - ph) / 2
        } else {
            (self.py as i32 - (SCREEN_H as i32) / 2).clamp(0, ph - SCREEN_H as i32)
        };
        (cx, cy)
    }

    /// Desenha o quadro inteiro em `self.fb` (480×270) a partir do estado atual do jogo.
    ///
    /// Não muda a simulação: só lê o estado e escreve pixels (o `&mut self` existe para poder
    /// escrever em `self.fb`). Chamada por `render_frame` (`wasm_api.rs`) uma vez por quadro,
    /// depois de `tick`.
    ///
    /// Ordem de pintura ("algoritmo do pintor": o que vem depois cobre o que veio antes):
    ///
    /// ```text
    /// 0. fundo escuro (aparece em volta de mapas menores que a tela)
    /// 1. chão: draw_tile/draw_mine_tile por tile visível + canteiros (fazenda) e ovos (galinheiro)
    ///    1b. fachada da caverna (montanha)   1c. miras de tile (fazenda e mina)
    /// 2. prédios externos e a fonte (peças de vários tiles)
    /// 3. animais → moradores → jogador (+ pesca ou golpe) → árvores inteiras → bichinhos
    /// 4. partículas
    /// 5. luz ao ar livre: tinta de chuva/pôr do sol/noite na tela toda + brilhos aditivos
    /// ```
    ///
    /// Não há ordenação por profundidade (y-sort): a ordem é fixa por categoria. Animais ficam
    /// sempre sob moradores, moradores sob o jogador, e as árvores (tronco e copa) por cima de
    /// todos — inclusive de quem está logo ao sul de uma árvore e encosta no desenho do tronco.
    /// Um y-sort ordenaria todos os desenháveis pelo `y` do pé antes de pintar.
    ///
    /// Só os tiles visíveis são percorridos. Cada etapa cria seu próprio `Canvas` num bloco `{ }`:
    /// o `Canvas` empresta `self.fb` de forma exclusiva (`&mut`), e esse empréstimo precisa acabar
    /// antes de chamar métodos como `self.get_tile`, que emprestam o `Game` inteiro. Ler campos
    /// diretamente (`self.farm_plots[...]`) com o canvas vivo é permitido, porque o compilador
    /// enxerga que são campos diferentes de `self.fb`.
    ///
    /// Custo por quadro: O(tiles visíveis + entidades), mais passadas pela tela inteira — o `fill`
    /// do fundo e, ao ar livre com tinta ativa, o `blend` da iluminação.
    pub fn render(&mut self) {
        let (cam_x, cam_y) = self.camera_pos();
        let (mw, mh) = self.map_dims(self.map);
        let map = self.map;
        let season = self.season;
        // Relógio das animações: +1 a cada `tick` (quadro).
        let tick = self.tick_count;
        let is_night = self.minutes >= 1110.0; // a partir de 18:30 (1110 min): janelas acesas

        // 0. Fundo azul-noite, visível em volta dos mapas menores que a tela.
        self.fb.fill(hex(0x181C28));

        // Faixa de tiles visível. `>> 4` divide por 16 arredondando para baixo (inclusive com
        // câmera negativa); o `+ 2` é margem para arte que transborda do tile; tudo limitado ao
        // mapa.
        let tx0 = (cam_x >> 4).max(0);
        let ty0 = (cam_y >> 4).max(0);
        let tx1 = (((cam_x + SCREEN_W as i32) >> 4) + 2).min(mw as i32);
        let ty1 = (((cam_y + SCREEN_H as i32) >> 4) + 2).min(mh as i32);

        let view = FrameView {
            cam_x,
            cam_y,
            map,
            season,
            tick,
            is_night,
            tx0,
            ty0,
            tx1,
            ty1,
        };
        self.render_ground(&view);
        self.render_buildings(&view);
        self.render_entities(&view);
        self.render_particles(&view);
        self.render_lighting(&view);
    }

    /// Etapa 1 de `render`: o chão tile a tile (`draw_tile`, `draw_farm_plot`, `draw_mine_tile`),
    /// a fachada da caverna na montanha e as miras de tile da fazenda e da mina.
    ///
    /// Corpo movido sem alteração de `render` (o teste dourado `full_frames_are_unchanged` prova
    /// que nenhum pixel mudou).
    fn render_ground(&mut self, view: &FrameView) {
        let FrameView {
            cam_x,
            cam_y,
            map,
            season,
            tick,
            tx0,
            ty0,
            tx1,
            ty1,
            ..
        } = *view;

        // 1. Chão, linha por linha de cima para baixo (arte que sobe para o tile de cima, como
        // juncos e culturas altas, cobre o que já foi pintado), com auto-tiling de 4 vizinhos.
        for ty in ty0..ty1 {
            for tx in tx0..tx1 {
                // Consultas ao `Game` antes de criar o `Canvas` (ver a doc da função: empréstimos).
                let tile = self.get_tile(map, tx, ty);
                let nmask = self.tile_neighbors(map, tx, ty, tile);
                let smask = if map == MapId::Farm {
                    self.soil_neighbors(tx, ty)
                } else {
                    0
                };
                // Canto do tile na tela.
                let sx = tx * 16 - cam_x;
                let sy = ty * 16 - cam_y;
                {
                    let mut cv = Canvas {
                        buf: &mut self.fb,
                        w: SCREEN_W as i32,
                        h: SCREEN_H as i32,
                    };
                    // A mina tem paleta e objetos próprios, e o dano acumulado de cada rocha.
                    if map == MapId::Mine {
                        let damage = self.mine_damage[ty as usize * MINE_W + tx as usize];
                        draw_mine_tile(
                            &mut cv,
                            sx,
                            sy,
                            tx,
                            ty,
                            tile,
                            self.mine_floor,
                            damage,
                            tick,
                        );
                    } else {
                        draw_tile(&mut cv, sx, sy, tx, ty, tile, nmask, map, season, tick);
                    }
                    // Por cima do chão: canteiro da fazenda (solo, obstáculo, cultura) ou ovo no
                    // galinheiro.
                    if map == MapId::Farm {
                        let plot = &self.farm_plots[(ty as usize) * FARM_W + (tx as usize)];
                        draw_farm_plot(&mut cv, sx, sy, plot, smask, tick);
                    } else if map == MapId::Coop {
                        let eg = self.coop_eggs[(ty as usize) * INDOOR_W + (tx as usize)];
                        // `coop_eggs`: 0 nenhum, 1 ovo, 2 ovo de ouro.
                        if eg > 0 {
                            let col = if eg == 2 {
                                hex(0xFFD23F)
                            } else {
                                hex(0xFFFFFF)
                            };
                            cv.ellipse_shadow(sx + 8, sy + 13, 4, 2);
                            cv.rect(sx + 5, sy + 6, 6, 7, hex(0xEAE0CE));
                            cv.rect(sx + 6, sy + 5, 4, 7, col);
                        }
                    }
                }
            }
        }

        // 1b. Fachada da caverna (5×5 tiles a partir de (27, 9)), por cima do chão da montanha.
        if map == MapId::Mountain {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            draw_mountain_cave(&mut cv, 27 * 16 - cam_x, 9 * 16 - cam_y);
        }

        // 1c. Miras de tile na fazenda e na mina: cantoneiras no tile à frente do jogador (onde a
        // ação vai agir) e contorno amarelo no tile sob o mouse.
        if map == MapId::Farm || map == MapId::Mine {
            let held = self.inv[self.selected_slot].item;
            // Cantoneiras só com ferramenta ou semente na mão (fazenda) ou com a picareta (mina).
            if (map == MapId::Farm && (item_is_tool(held) || item_is_seed(held).is_some()))
                || (map == MapId::Mine && held == ITEM_PICKAXE)
            {
                let (ftx, fty) = self.front_tile();
                let fsx = ftx * 16 - cam_x;
                let fsy = fty * 16 - cam_y;
                let mut cv = Canvas {
                    buf: &mut self.fb,
                    w: SCREEN_W as i32,
                    h: SCREEN_H as i32,
                };
                // Retícula discreta: 8 traços de 4 px nos quatro cantos do tile (branco, alfa 130).
                let col = rgba(255, 255, 255, 130);
                cv.rect(fsx + 1, fsy + 1, 4, 1, col);
                cv.rect(fsx + 1, fsy + 1, 1, 4, col);
                cv.rect(fsx + 11, fsy + 1, 4, 1, col);
                cv.rect(fsx + 14, fsy + 1, 1, 4, col);
                cv.rect(fsx + 1, fsy + 14, 4, 1, col);
                cv.rect(fsx + 1, fsy + 11, 1, 4, col);
                cv.rect(fsx + 11, fsy + 14, 4, 1, col);
                cv.rect(fsx + 14, fsy + 11, 1, 4, col);
            }
            // Tile sob o mouse (`set_hover_pixel`; −1 = mouse fora do canvas).
            if self.hover_tx >= 0 && self.hover_ty >= 0 {
                let hsx = self.hover_tx * 16 - cam_x;
                let hsy = self.hover_ty * 16 - cam_y;
                let mut cv = Canvas {
                    buf: &mut self.fb,
                    w: SCREEN_W as i32,
                    h: SCREEN_H as i32,
                };
                cv.rect_outline(hsx + 1, hsy + 1, 14, 14, rgba(255, 240, 140, 175));
            }
        }
    }

    /// Etapa 2 de `render`: prédios externos e fonte, peças de vários tiles pintadas inteiras
    /// por cima de todo o chão.
    ///
    /// Corpo movido sem alteração de `render` (o teste dourado `full_frames_are_unchanged` prova
    /// que nenhum pixel mudou).
    fn render_buildings(&mut self, view: &FrameView) {
        let FrameView {
            cam_x,
            cam_y,
            map,
            tick,
            is_night,
            ..
        } = *view;

        // 2. Prédios externos e fonte: peças de vários tiles pintadas inteiras, depois de todo o
        // chão. As posições (em tiles) repetem as pegadas de `WALL` de `world/maps.rs`.
        {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            if map == MapId::Farm {
                // Casa da fazenda (bx=5, by=3, 6×4, porta na coluna 3); telhado por `house_style`
                draw_building(
                    &mut cv,
                    5 * 16 - cam_x,
                    3 * 16 - cam_y,
                    6,
                    4,
                    match self.house_style {
                        1 => hex(0x4D789F),
                        2 => hex(0xB66483),
                        _ => hex(0xC94C42),
                    },
                    if self.house_level >= 2 {
                        hex(0xFFF0D6)
                    } else {
                        hex(0xF5E6CB)
                    },
                    3,
                    0,
                    is_night,
                );
                let (hx, hy) = (5 * 16 - cam_x, 3 * 16 - cam_y);
                if self.house_level >= 1 {
                    // Varanda de madeira e floreiras: a 1ª reforma (house_level ≥ 1) fica visível.
                    cv.rect(hx + 31, hy + 49, 48, 4, hex(0x704629));
                    cv.rect(hx + 34, hy + 53, 3, 11, hex(0x9B6B43));
                    cv.rect(hx + 73, hy + 53, 3, 11, hex(0x9B6B43));
                    for px in [hx + 10, hx + 75] {
                        cv.rect(px, hy + 54, 12, 3, hex(0x855131));
                        cv.pset(px + 3, hy + 53, hex(0xF284A2));
                        cv.pset(px + 8, hy + 52, hex(0xFFD879));
                    }
                }
                if self.house_level >= 2 {
                    // Segunda reforma: águas-furtadas, frisos dourados e um degrau largo.
                    for px in [hx + 14, hx + 67] {
                        cv.rect(px, hy + 14, 14, 15, hex(0x68422F));
                        cv.rect(
                            px + 2,
                            hy + 16,
                            10,
                            10,
                            if is_night {
                                hex(0xFFE4A0)
                            } else {
                                hex(0x8DCCDD)
                            },
                        );
                        cv.rect(px + 6, hy + 16, 2, 10, hex(0x68422F));
                        cv.rect(px - 2, hy + 12, 18, 3, hex(0xE9C66C));
                    }
                    cv.rect(hx + 47, hy + 60, 32, 3, hex(0xD7C39A));
                    cv.rect(hx + 51, hy + 63, 24, 2, hex(0xB9A477));
                }
                // Celeiro (bx=27, by=2, 6×4, porta na coluna 3 → tile 30,5)
                draw_building(
                    &mut cv,
                    27 * 16 - cam_x,
                    2 * 16 - cam_y,
                    6,
                    4,
                    hex(0xB83D35),
                    hex(0xE09B5A),
                    3,
                    2,
                    is_night,
                );
                // Galinheiro (bx=34, by=2, 5×4, porta na coluna 2 → tile 36,5)
                draw_building(
                    &mut cv,
                    34 * 16 - cam_x,
                    2 * 16 - cam_y,
                    5,
                    4,
                    hex(0xD9822B),
                    hex(0xF5E3C4),
                    2,
                    0,
                    is_night,
                );
            } else if map == MapId::Town {
                // Armazém Geral (7, 4; 7×5; porta na coluna 3; placa 1)
                draw_building(
                    &mut cv,
                    7 * 16 - cam_x,
                    4 * 16 - cam_y,
                    7,
                    5,
                    hex(0x3B8C5E),
                    hex(0xF2E5CE),
                    3,
                    1,
                    is_night,
                );
                // Rancho Yodel (7, 21; 7×5; porta na coluna 3; placa 2)
                draw_building(
                    &mut cv,
                    7 * 16 - cam_x,
                    21 * 16 - cam_y,
                    7,
                    5,
                    hex(0xBA5A36),
                    hex(0xF5DEC4),
                    3,
                    2,
                    is_night,
                );
                // Ferraria Saibara (28, 4; 7×5; porta na coluna 3; placa 3)
                draw_building(
                    &mut cv,
                    28 * 16 - cam_x,
                    4 * 16 - cam_y,
                    7,
                    5,
                    hex(0x4E576B),
                    hex(0xC5CBD6),
                    3,
                    3,
                    is_night,
                );
                // Pousada & Taverna (27, 21; 8×5; porta na coluna 3; placa 4)
                draw_building(
                    &mut cv,
                    27 * 16 - cam_x,
                    21 * 16 - cam_y,
                    8,
                    5,
                    hex(0xAD3D48),
                    hex(0xF5E4C8),
                    3,
                    4,
                    is_night,
                );
                // Fonte ornamental da Praça das Rosas (2×2 tiles em 24, 16)
                draw_fountain(&mut cv, 24 * 16 - cam_x, 16 * 16 - cam_y, tick);
            }
        }
    }

    /// Etapa 3 de `render`: animais, moradores, jogador (com pesca ou golpe), árvores e
    /// bichinhos, nesta ordem fixa por categoria (sem y-sort; ver o comentário de `render`).
    /// É a etapa que uma futura ordenação por profundidade (AUD-17) substituiria.
    ///
    /// Corpo movido sem alteração de `render` (o teste dourado `full_frames_are_unchanged` prova
    /// que nenhum pixel mudou).
    fn render_entities(&mut self, view: &FrameView) {
        let FrameView {
            cam_x,
            cam_y,
            map,
            season,
            tick,
            is_night,
            tx0,
            ty0,
            tx1,
            ty1,
            ..
        } = *view;

        // 3. Entidades, em ordem fixa por categoria (não há y-sort): animais, moradores, jogador e,
        // por último, as árvores e os bichinhos.
        // Vento nas copas: 0 ou 1 px, alternando a cada 45 quadros (o `- 0` não tem efeito).
        let sway = ((tick / 45) & 1) as i32;

        // Animais do mapa atual (pasto, celeiro ou galinheiro)
        {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            for a in self.animals.iter() {
                if a.map == map {
                    draw_animal(&mut cv, (a.x as i32) - cam_x, (a.y as i32) - cam_y, a, tick);
                }
            }
        }

        // Moradores do mapa atual, com animação de caminhada
        {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            for (i, n) in self.npcs.iter().enumerate() {
                if n.map == map {
                    // `self.npcs[i]` é o estado (posição, pontos); `NPCS[i]`, a definição fixa
                    // (cores, se aceita romance).
                    let def = &NPCS[i];
                    let n_wf = (n.walk_anim as u8) & 3;
                    // `(x − 8, y − 10)`: da posição do personagem para a referência de
                    // `draw_humanoid`.
                    draw_humanoid(
                        &mut cv,
                        (n.x as i32) - 8 - cam_x,
                        (n.y as i32) - 10 - cam_y,
                        n.dir,
                        n_wf,
                        hex(def.skin_color & 0xFFFFFF),
                        hex(def.hair_color & 0xFFFFFF),
                        hex(def.outfit_color & 0xFFFFFF),
                        hex(def.accent_color & 0xFFFFFF),
                        false,
                    );
                    // Coração sobre a cabeça: personagem de romance com 2+ corações (200 pontos)
                    if def.romanceable && n.points >= 200 {
                        draw_mini_heart(
                            &mut cv,
                            (n.x as i32) - 3 - cam_x,
                            (n.y as i32) - 24 - cam_y,
                            hex(0xFF5C82),
                        );
                    }
                }
            }
        }

        // Jogador e, por cima dele, a pesca ou o golpe da ferramenta
        {
            let psx = (self.px as i32) - 8 - cam_x;
            let psy = (self.py as i32) - 10 - cam_y;
            let wf = (self.walk_anim as u8) & 3;
            let held = self.inv[self.selected_slot].item;
            // Itens 1..=5 (enxada, regador, machado, picareta, foice) têm nível em `tool_levels`.
            let tier = if (1..=5).contains(&held) {
                self.tool_levels[(held - 1) as usize]
            } else {
                1
            };
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            // Cores fixas do fazendeiro (pele, cabelo, roupa, detalhe) e chapéu de palha.
            draw_humanoid(
                &mut cv,
                psx,
                psy,
                self.pdir,
                wf,
                hex(0xFFDBBE),
                hex(0x734629),
                hex(0x3B6EC2),
                hex(0xD94848),
                true,
            );
            if self.fishing.mode != FishingMode::Idle {
                let bx = (self.fishing.bobber_x as i32) - cam_x;
                let by = (self.fishing.bobber_y as i32) - cam_y;
                draw_fishing_world(
                    &mut cv,
                    psx,
                    psy,
                    self.pdir,
                    bx,
                    by,
                    self.fishing.mode,
                    tick,
                );
            } else if self.swing_timer > 0.0 && item_is_tool(held) {
                // `swing_timer` desce de 0,32 s até 0: o progresso vai de 0 a 1.
                let progress = (1.0 - self.swing_timer / 0.32).clamp(0.0, 1.0);
                draw_tool_swing(&mut cv, psx, psy, self.pdir, held, tier, progress);
            }
        }

        // Árvores inteiras (tronco e copa) por cima das entidades; depois os bichinhos.
        for ty in ty0..ty1 {
            for tx in tx0..tx1 {
                if self.get_tile(map, tx, ty) == tiles::TREE {
                    let mut cv = Canvas {
                        buf: &mut self.fb,
                        w: SCREEN_W as i32,
                        h: SCREEN_H as i32,
                    };
                    draw_tree(&mut cv, tx * 16 - cam_x, ty * 16 - cam_y, season, sway);
                }
            }
        }
        // Bichinhos só ao ar livre (`is_indoor` também vale para a mina), sem chuva e antes das
        // 18:30.
        if !map.is_indoor() && self.weather != Weather::Rainy && !is_night {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            for c in self.critters.iter() {
                if c.map == map {
                    draw_critter(&mut cv, (c.x as i32) - cam_x, (c.y as i32) - cam_y, c, tick);
                }
            }
        }
    }

    /// Etapa 4 de `render`: partículas (corações, gotas de chuva, poeira), em pixels do mundo.
    ///
    /// Corpo movido sem alteração de `render` (o teste dourado `full_frames_are_unchanged` prova
    /// que nenhum pixel mudou).
    fn render_particles(&mut self, view: &FrameView) {
        let FrameView { cam_x, cam_y, .. } = *view;

        // 4. Partículas (posições em pixels do mundo): 1 = coração; 2 com chuva = gota em diagonal;
        // as demais (inclusive gotas sem chuva) = quadrado de `size` px.
        {
            let mut cv = Canvas {
                buf: &mut self.fb,
                w: SCREEN_W as i32,
                h: SCREEN_H as i32,
            };
            for p in self.particles.iter() {
                if p.active {
                    let sx = (p.x as i32) - cam_x;
                    let sy = (p.y as i32) - cam_y;
                    if p.kind == 1 {
                        draw_mini_heart(&mut cv, sx - 3, sy - 3, p.color);
                    } else if p.kind == 2 && self.weather == Weather::Rainy {
                        cv.pset(sx, sy, p.color);
                        cv.pset(sx - 1, sy + 2, p.color);
                    } else {
                        cv.rect(sx, sy, p.size as i32, p.size as i32, p.color);
                    }
                }
            }
        }
    }

    /// Etapa 5 de `render`: tinta de hora e clima sobre a tela toda e brilhos aditivos à noite,
    /// só ao ar livre.
    ///
    /// Corpo movido sem alteração de `render` (o teste dourado `full_frames_are_unchanged` prova
    /// que nenhum pixel mudou).
    fn render_lighting(&mut self, view: &FrameView) {
        let FrameView {
            cam_x,
            cam_y,
            map,
            tx0,
            ty0,
            tx1,
            ty1,
            ..
        } = *view;

        // 5. Iluminação ao ar livre (não nos interiores nem na mina): uma "tinta" (cor + alfa)
        // misturada na tela toda conforme a hora e o clima e, a partir das 18:00, brilhos aditivos.
        if !map.is_indoor() {
            let mins = self.minutes;
            // Alfa em 1/256 (`blend`). Chuva antes das 18:00: azul fixo, 52. Pôr do sol
            // 17:00–19:00: laranja de 0 a 68, linear em 120 min. Noite a partir das 19:00:
            // azul-escuro de 45 subindo 125 a cada 120 min, com teto 145 (atingido por volta das
            // 20:36). Às 19:00 a tinta troca de uma vez (laranja 68 → azul 45). De dia: nada.
            let (tint_col, alpha) = if self.weather == Weather::Rainy && mins < 1080.0 {
                (hex(0x283C5E), 52u32)
            } else if (1020.0..1140.0).contains(&mins) {
                // Pôr do sol 17:00–19:00: laranja-coral quente
                let t = ((mins - 1020.0) / 120.0 * 68.0) as u32;
                (hex(0xC9582E), t)
            } else if mins >= 1140.0 {
                // Noite: azul profundo
                let t = (((mins - 1140.0) / 120.0).min(1.0) * 125.0) as u32 + 45;
                (hex(0x141B38), t.min(145))
            } else {
                (0, 0)
            };

            // Uma passada pelos 129.600 pixels da tela.
            if alpha > 0 {
                for px in self.fb.iter_mut() {
                    *px = blend(*px, tint_col, alpha);
                }
            }

            // Brilhos a partir das 18:00 (1080 min).
            if mins >= 1080.0 {
                // Coleta os postes visíveis ANTES de criar o `Canvas`: `get_tile` empresta o `Game`
                // todo, o que o compilador não permite enquanto `self.fb` está emprestado como
                // `&mut`. (Aloca um `Vec` pequeno por quadro, à noite.)
                let mut lamps = Vec::with_capacity(12);
                for ty in ty0..ty1 {
                    for tx in tx0..tx1 {
                        if self.get_tile(map, tx, ty) == tiles::STREETLAMP {
                            lamps.push((tx * 16 + 8 - cam_x, ty * 16 + 2 - cam_y));
                        }
                    }
                }
                let mut cv = Canvas {
                    buf: &mut self.fb,
                    w: SCREEN_W as i32,
                    h: SCREEN_H as i32,
                };
                // Aura de lampião em volta do jogador (raio 54 px, tom quente)
                cv.add_light(
                    (self.px as i32) - cam_x,
                    (self.py as i32) - cam_y,
                    54,
                    68,
                    48,
                    18,
                );
                // Postes (raio 58 px), centrados no topo do tile, onde fica a lâmpada
                for (lx, ly) in lamps {
                    cv.add_light(lx, ly, 58, 95, 70, 22);
                }
            }
        }
    }
}

/// Valores de um quadro calculados uma vez no começo de `Game::render` e repassados às etapas
/// (`render_ground`, `render_buildings`...). `Copy` e pequeno (10 valores): passar `&FrameView`
/// custa o mesmo que as variáveis locais de antes, quando tudo era uma função só.
#[derive(Clone, Copy)]
struct FrameView {
    /// Canto superior esquerdo da câmera, em pixels do mundo (`Game::camera_pos`).
    cam_x: i32,
    /// Ver `cam_x`.
    cam_y: i32,
    /// Mapa sendo desenhado.
    map: MapId,
    /// Estação (paletas de grama, árvores e culturas).
    season: Season,
    /// Relógio das animações (`Game::tick_count`, +1 por quadro).
    tick: u32,
    /// A partir de 18:30: janelas acesas, sem bichinhos.
    is_night: bool,
    /// Primeira coluna de tiles visível (inclusive).
    tx0: i32,
    /// Primeira linha de tiles visível (inclusive).
    ty0: i32,
    /// Última coluna visível + 1, já com a margem e limitada ao mapa.
    tx1: i32,
    /// Última linha visível + 1, já com a margem e limitada ao mapa.
    ty1: i32,
}

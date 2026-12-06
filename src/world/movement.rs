//! Colisão e movimento de todos os personagens: jogador, aldeões e animais.
//!
//! Aqui ficam o teste de passo de qualquer personagem contra tiles sólidos e contra os outros
//! personagens, o movimento do jogador, a escolha do passo de lado e o tile à frente.
//!
//! # Modelo de colisão
//!
//! Tudo em pixels da simulação, com posições no **centro** de cada personagem:
//!
//! * **contra o cenário**: um quadrado de meia-largura `radius` em volta do centro; o passo é
//!   barrado se algum dos 4 cantos cair num tile sólido (`is_solid`);
//! * **entre personagens**: caixas alinhadas aos eixos (AABB) com meias-medidas `body` (jogador
//!   e aldeões 7 × 6, vaca e ovelha 9 × 8, galinha 6 × 6); o passo é barrado se *criar ou
//!   aprofundar* uma sobreposição (`deepens_overlap`), o que ainda deixa sair de uma
//!   sobreposição antiga (depois de carregar um save ou de um warp).
//!
//! O movimento é discreto: testa só o ponto de destino, sem varredura do caminho. Com
//! `dt ≤ 0,05 s` os passos são de poucos pixels, bem menores que um tile, e isso basta para
//! ninguém atravessar uma parede.
//!
//! **Deslizamento**: quem anda testa um eixo de cada vez (x, depois y). Se um eixo é barrado, o
//! outro continua — o personagem escorrega rente ao obstáculo em vez de parar.
//!
//! Quem usa: `tick` (jogador), `tick_animal` e `tick_villager` (personagens), `pick_sidestep`
//! e os testes. O motivo de cada bloqueio (`Blocker`) alimenta as regras de `src/traffic.rs`.

use super::*;
use crate::traffic::{keep_clear_at, sidesteps, Blocker};

impl Game {
    /// Diz se ir de `from` para `to` cria ou aumenta a sobreposição com um personagem em `other`.
    ///
    /// `half_width`/`half_height` são a **soma** das meias-medidas das duas caixas (a soma de
    /// Minkowski): com ela, basta comparar o centro de um com o centro do outro.
    ///
    /// ```text
    /// área(p) = max(0, hw - |p.x - other.x|) · max(0, hh - |p.y - other.y|)
    /// barra se  área(to) > 0  e  ( área(from) == 0  ou  área(to) > área(from) + 0,001 )
    /// ```
    ///
    /// Cada fator é a profundidade de penetração naquele eixo (px); o produto mede a sobreposição
    /// (≈ área, em px²): cresce ao se aproximar e diminui ao se afastar. Quem já está sobreposto
    /// pode andar para fora (a área diminui), mas não para dentro; a folga de 0,001 absorve o
    /// erro de ponto flutuante quando a área fica igual. Encostar (área 0) é permitido. O(1).
    fn deepens_overlap(
        from: (f32, f32),
        to: (f32, f32),
        other: (f32, f32),
        half_width: f32,
        half_height: f32,
    ) -> bool {
        let area = |p: (f32, f32)| {
            (half_width - (p.0 - other.0).abs()).max(0.0)
                * (half_height - (p.1 - other.1).abs()).max(0.0)
        };
        let old_area = area(from);
        let new_area = area(to);
        // Barra entrar e aprofundar; deixa escapar de uma sobreposição antiga (save, warp).
        new_area > 0.0 && (old_area == 0.0 || new_area > old_area + 0.001)
    }

    /// Atalho de `actor_blocker`: `true` se nada impede o passo.
    ///
    /// Os parâmetros são os mesmos de `actor_blocker`. Usada pela IA (aldeões, animais) e por
    /// `pick_sidestep` quando só importa *se* o passo é possível.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn actor_can_move(
        &self,
        map: MapId,
        from: (f32, f32),
        to: (f32, f32),
        radius: f32,
        body: (f32, f32),
        ignore_animal: Option<usize>,
        ignore_npc: Option<usize>,
        collide_player: bool,
    ) -> bool {
        self.actor_blocker(
            map,
            from,
            to,
            radius,
            body,
            ignore_animal,
            ignore_npc,
            collide_player,
        )
        .is_none()
    }

    /// O que impediria um personagem de dar o passo de `from` para `to`, se algo impedir.
    ///
    /// Parâmetros (posições no centro do personagem, em pixels da simulação):
    ///
    /// * `map`: mapa onde o passo acontece; só colide com quem está nele;
    /// * `radius`: meia-largura do quadrado testado contra tiles (jogador 5, aldeão 6,
    ///   galinha 5, vaca e ovelha 8);
    /// * `body`: meias-medidas da caixa do personagem contra os outros personagens;
    /// * `ignore_animal` / `ignore_npc`: o próprio personagem, para não colidir consigo;
    /// * `collide_player`: se o jogador conta como obstáculo (falso quando quem anda é ele).
    ///
    /// **Algoritmo** (o primeiro bloqueio encontrado vence):
    ///
    /// 1. converte os 4 cantos do quadrado `to ± radius` em tiles (`floor` e depois `>> 4`, a
    ///    divisão por 16 que arredonda para baixo mesmo com coordenadas negativas) → `Solid`
    ///    se algum for sólido;
    /// 2. o jogador (caixa 7 × 6) → `Player`;
    /// 3. cada aldeão no mesmo mapa (caixa 7 × 6) → `Npc(i)`;
    /// 4. cada animal no mesmo mapa → `Animal(i)`. O centro do animal é `(x + 8, y + 8)`, porque
    ///    `x`/`y` guardam o canto do sprite 16 × 16.
    ///
    /// Testar só os cantos basta porque o quadrado nunca é maior que um tile (`radius ≤ 8`):
    /// ele toca no máximo 2 × 2 tiles, e cada um deles contém um dos cantos.
    ///
    /// Custo: O(aldeões + animais) por chamada; cada personagem chama algumas vezes por passo.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn actor_blocker(
        &self,
        map: MapId,
        from: (f32, f32),
        to: (f32, f32),
        radius: f32,
        body: (f32, f32),
        ignore_animal: Option<usize>,
        ignore_npc: Option<usize>,
        collide_player: bool,
    ) -> Option<Blocker> {
        // `as` tem precedência maior que `>>`: cada coordenada vira `i32` e depois tile.
        let corners = [
            (
                (to.0 - radius).floor() as i32 >> 4,
                (to.1 - radius).floor() as i32 >> 4,
            ),
            (
                (to.0 + radius).floor() as i32 >> 4,
                (to.1 - radius).floor() as i32 >> 4,
            ),
            (
                (to.0 - radius).floor() as i32 >> 4,
                (to.1 + radius).floor() as i32 >> 4,
            ),
            (
                (to.0 + radius).floor() as i32 >> 4,
                (to.1 + radius).floor() as i32 >> 4,
            ),
        ];
        if corners.iter().any(|&(tx, ty)| self.is_solid(map, tx, ty)) {
            return Some(Blocker::Solid);
        }
        // Meias-medidas somadas: as do personagem (`body`) + as do outro (7 × 6 para jogador e
        // aldeões, `animal_body` para animais).
        if collide_player
            && map == self.map
            && Self::deepens_overlap(from, to, (self.px, self.py), body.0 + 7.0, body.1 + 6.0)
        {
            return Some(Blocker::Player);
        }
        for (i, n) in self.npcs.iter().enumerate() {
            if Some(i) != ignore_npc
                && n.map == map
                && Self::deepens_overlap(from, to, (n.x, n.y), body.0 + 7.0, body.1 + 6.0)
            {
                return Some(Blocker::Npc(i));
            }
        }
        for (i, a) in self.animals.iter().enumerate() {
            let animal_body = Self::animal_body(a.kind);
            if Some(i) != ignore_animal
                && a.map == map
                && Self::deepens_overlap(
                    from,
                    to,
                    (a.x + 8.0, a.y + 8.0),
                    body.0 + animal_body.0,
                    body.1 + animal_body.1,
                )
            {
                return Some(Blocker::Animal(i));
            }
        }
        None
    }

    /// Tenta mover o jogador `(dx, dy)` pixels; se um personagem barrar, registra o esbarrão.
    ///
    /// `tick` chama duas vezes por passo, uma por eixo (`(vx, 0)` e depois `(0, vy)`): é isso
    /// que produz o **deslizamento** — se o eixo x bate numa parede, o eixo y ainda anda, e o
    /// jogador escorrega rente ao obstáculo em vez de parar. Raio 5 contra tiles e caixa 7 × 6
    /// contra personagens; o jogador não colide consigo (`collide_player = false`).
    ///
    /// Resultado:
    ///
    /// * livre: move;
    /// * barrado por animal ou aldeão: não move e grava `traffic.player_bump = (quem, empurrão)`.
    ///   Se o mesmo personagem barrar os dois eixos no mesmo passo, os empurrões se somam (vira
    ///   a direção diagonal real). No mesmo passo, `tick` entrega o esbarrão ao alvo, que dá
    ///   passagem (`tick_animal` / `tick_villager`);
    /// * barrado por tile: só não move.
    pub(super) fn try_move_player(&mut self, dx: f32, dy: f32) {
        let nx = self.px + dx;
        let ny = self.py + dy;
        match self.actor_blocker(
            self.map,
            (self.px, self.py),
            (nx, ny),
            5.0,
            (7.0, 6.0),
            None,
            None,
            false,
        ) {
            None => {
                self.px = nx;
                self.py = ny;
            }
            // Esbarrar num personagem pede que ele dê passagem (ver `src/traffic.rs`).
            Some(b @ (Blocker::Animal(_) | Blocker::Npc(_))) => {
                self.traffic.player_bump = match self.traffic.player_bump {
                    Some((prev, x, y)) if prev == b => Some((b, x + dx, y + dy)),
                    _ => Some((b, dx, dy)),
                };
            }
            Some(_) => {}
        }
    }

    /// Escolhe para onde um personagem empurrado anda de lado; devolve um vetor unitário.
    ///
    /// * `center`: centro de quem vai ceder;
    /// * `push`: direção do empurrão (não precisa ser unitária);
    /// * `pusher`: centro de quem empurrou — o jogador, ou um animal encurralado (empurrão
    ///   encadeado);
    /// * `radius`, `body`, `me_animal`, `me_npc`: como em `actor_blocker`.
    ///
    /// **Algoritmo**:
    ///
    /// 1. `sidesteps(push, rel)` (`src/traffic.rs`) dá as duas direções laterais ao empurrão,
    ///    cada uma com um pouco de avanço para a frente: `a` leva para longe da linha do
    ///    empurrão (o lado em que o personagem já está em relação a quem empurrou), `b` é o
    ///    outro lado;
    /// 2. cada candidata é testada com uma sonda de 10 px: `free` (o passo seria permitido por
    ///    `actor_can_move`, contando o jogador) e `clear` (o ponto não cai numa zona de passagem
    ///    livre — porta, porteira, ponte, saída);
    /// 3. fica com a primeira de `[a, b]` livre **e** fora de zona; senão, a primeira de
    ///    `[a, b, ahead]` só livre (`ahead` = seguir na direção do empurrão); senão, `a` (o
    ///    desvio vai travar e as regras de "preso" de quem chamou entram em ação).
    ///
    /// A sonda de 10 px é menor que um tile, então um único teste de destino basta. Custo: até
    /// cinco chamadas a `actor_can_move` (as sondas da primeira passada não são guardadas).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pick_sidestep(
        &self,
        map: MapId,
        center: (f32, f32),
        push: (f32, f32),
        pusher: (f32, f32),
        radius: f32,
        body: (f32, f32),
        me_animal: Option<usize>,
        me_npc: Option<usize>,
    ) -> (f32, f32) {
        // Posição de quem cede relativa a quem empurrou: diz de que lado da linha ele está.
        let rel = (center.0 - pusher.0, center.1 - pusher.1);
        let [a, b] = sidesteps(push, rel);
        // `max(1e-6)` evita divisão por zero com empurrão nulo.
        let len = (push.0 * push.0 + push.1 * push.1).sqrt().max(1e-6);
        let ahead = (push.0 / len, push.1 / len);
        let free = |d: (f32, f32)| {
            let probe = (center.0 + d.0 * 10.0, center.1 + d.1 * 10.0);
            self.actor_can_move(map, center, probe, radius, body, me_animal, me_npc, true)
        };
        let clear = |d: (f32, f32)| {
            keep_clear_at(map, center.0 + d.0 * 10.0, center.1 + d.1 * 10.0).is_none()
        };
        [a, b]
            .into_iter()
            .find(|&d| free(d) && clear(d))
            .or_else(|| [a, b, ahead].into_iter().find(|&d| free(d)))
            .unwrap_or(a)
    }

    /// O tile imediatamente à frente do jogador, segundo `pdir`.
    ///
    /// O tile do jogador é o do seu centro (`px >> 4`, `py >> 4`). É o alvo padrão das ações
    /// (`Espaço`, `E`) e da dica de contexto, e o tile destacado pelo HD-2D quando o mouse não
    /// está sobre o mapa (`crates/cozy_hd2d/src/sim.rs`).
    pub fn front_tile(&self) -> (i32, i32) {
        let tx = (self.px as i32) >> 4;
        let ty = (self.py as i32) >> 4;
        match self.pdir {
            0 => (tx, ty + 1),
            1 => (tx, ty - 1),
            2 => (tx - 1, ty),
            _ => (tx + 1, ty),
        }
    }
}

/// Testes de colisão e movimento sobre um `Game::new()` real.
#[cfg(test)]
mod collision_tests {
    use super::*;

    /// O jogador para rente a vaca e aldeão, desliza no outro eixo e sai de sobreposição antiga.
    #[test]
    fn player_stops_at_characters_but_can_slide_and_leave_an_overlap() {
        let mut game = Game::new();
        let cow = &game.animals[0];
        let (cow_x, cow_y) = (cow.x + 8.0, cow.y + 8.0);
        game.px = cow_x - 22.0;
        game.py = cow_y;
        // Meias-larguras somadas: 7 (jogador) + 9 (vaca) = 16 px; deve parar a 16 px.
        for _ in 0..12 {
            game.try_move_player(2.0, 0.0);
        }
        assert!(game.px <= cow_x - 13.0);
        let stopped_x = game.px;
        game.try_move_player(0.0, 4.0);
        assert_eq!(game.px, stopped_x);
        assert!(game.py > cow_y);
        assert_eq!(game.find_nearby_animal(28.0), Some(0));

        game.map = MapId::Town;
        let (npc_x, npc_y) = (game.npcs[NPC_KAREN].x, game.npcs[NPC_KAREN].y);
        game.px = npc_x - 20.0;
        game.py = npc_y;
        for _ in 0..12 {
            game.try_move_player(2.0, 0.0);
        }
        assert!(game.px <= npc_x - 11.0);
        assert_eq!(game.find_nearby_npc(28.0), Some(NPC_KAREN));

        // Em cima do aldeão (como depois de um save): sair tem que ser permitido.
        game.px = npc_x;
        game.py = npc_y;
        game.try_move_player(-2.0, 0.0);
        assert!(game.px < npc_x, "existing overlaps must be escapable");
    }

    /// Andar em diagonal rente ao canto de um animal não deixa o jogador entrar na caixa dele.
    #[test]
    fn player_cannot_cut_through_an_animals_corner() {
        let mut game = Game::new();
        for i in 0..game.animals.len() {
            let animal = &game.animals[i];
            let (half_w, half_h) = Game::animal_body(animal.kind);
            let center_x = animal.x + 8.0;
            let center_y = animal.y + 8.0;
            // Encostado na quina superior esquerda: sobreposição 0 nos dois eixos.
            game.px = center_x - half_w - 7.0;
            game.py = center_y - half_h - 6.0;
            let start = (game.px, game.py);
            game.try_move_player(2.0, 0.0);
            game.try_move_player(0.0, 2.0);
            assert!(game.px > start.0, "player should reach animal {i}");
            assert_eq!(game.py, start.1, "player entered animal {i} diagonally");
        }
    }

    /// Animais vagando não entram no jogador nem uns nos outros, e cercas os barram.
    #[test]
    fn roaming_animals_respect_player_each_other_and_fences() {
        let mut game = Game::new();
        let (cow_x, cow_y) = (game.animals[0].x + 8.0, game.animals[0].y + 8.0);
        game.px = cow_x + 18.0;
        game.py = cow_y;
        // Vaca andando para a direita, contra o jogador parado, por 2 s de jogo.
        game.animals[0].vx = 14.0;
        game.animals[0].vy = 0.0;
        game.animals[0].move_timer = 100.0;
        for _ in 0..40 {
            game.tick(0.05);
        }
        assert!(game.px - (game.animals[0].x + 8.0) >= 13.0 - 0.01);

        // Vaca andando contra a galinha parada.
        game.px = 11.5 * 16.0;
        game.py = 8.2 * 16.0;
        game.animals[0].x = 30.5 * 16.0;
        game.animals[0].y = 9.0 * 16.0;
        game.animals[0].vx = 14.0;
        game.animals[0].move_timer = 100.0;
        game.animals[1].x = game.animals[0].x + 25.0;
        game.animals[1].y = game.animals[0].y;
        game.animals[1].vx = 0.0;
        game.animals[1].vy = 0.0;
        game.animals[1].move_timer = 100.0;
        for _ in 0..40 {
            game.tick(0.05);
        }
        let dx = game.animals[1].x - game.animals[0].x;
        let dy = game.animals[1].y - game.animals[0].y;
        assert!(
            dx * dx + dy * dy >= 13.0 * 13.0 - 0.1,
            "cow=({}, {}) chicken=({}, {})",
            game.animals[0].x,
            game.animals[0].y,
            game.animals[1].x,
            game.animals[1].y
        );

        // A cerca oeste do pasto fica na coluna 26.
        let from = (27.5 * 16.0, 10.0 * 16.0);
        let into_fence = (26.5 * 16.0, 10.0 * 16.0);
        assert!(!game.actor_can_move(
            MapId::Farm,
            from,
            into_fence,
            8.0,
            (9.0, 8.0),
            Some(0),
            None,
            true
        ));
    }

    /// Em 60 s de jogo, aldeões seguem as rotas sem entrar em paredes nem se sobrepor.
    #[test]
    fn villagers_follow_walkable_routes_without_overlapping() {
        let mut game = Game::new();
        // 1200 passos de 0,05 s = 60 s de jogo.
        for frame in 0..1200 {
            game.tick(0.05);
            for i in 0..ROMANCE_COUNT {
                let npc = &game.npcs[i];
                if npc.map != MapId::Town {
                    continue;
                }
                let corners = [
                    (npc.x - 6.0, npc.y - 6.0),
                    (npc.x + 6.0, npc.y - 6.0),
                    (npc.x - 6.0, npc.y + 6.0),
                    (npc.x + 6.0, npc.y + 6.0),
                ];
                for (x, y) in corners {
                    assert!(
                        !game.is_solid(MapId::Town, x.floor() as i32 >> 4, y.floor() as i32 >> 4),
                        "NPC {i} crossed a wall"
                    );
                }
                // Caixas 14 × 12 (somadas) sem sobreposição implicam distância ≥ 12 px.
                for other in game.npcs.iter().take(i) {
                    if other.map != MapId::Town {
                        continue;
                    }
                    let d2 = (npc.x - other.x).powi(2) + (npc.y - other.y).powi(2);
                    assert!(
                        d2 >= 12.0 * 12.0 - 0.1,
                        "villagers {i} and {} overlapped at frame {frame}: ({}, {}) and ({}, {})",
                        other.id,
                        npc.x,
                        npc.y,
                        other.x,
                        other.y
                    );
                }
            }
        }
        assert!(
            game.npcs[NPC_ANN].y < 25.0 * 16.0,
            "Ann should leave the shop avenue"
        );
    }

    /// A estrada leste da fazenda e a ponte da vila levam a pé até a montanha e à mina.
    #[test]
    fn east_road_and_bridge_reach_the_mountain_on_foot() {
        let mut game = Game::new();
        for x in 8..FARM_W {
            assert!(
                !game.is_solid(MapId::Farm, x as i32, 15),
                "farm road blocked at {x}"
            );
        }
        for x in 1..TOWN_W {
            assert!(
                !game.is_solid(MapId::Town, x as i32, 15),
                "town road blocked at {x}"
            );
        }

        game.map = MapId::Town;
        game.px = 41.5 * 16.0;
        game.py = 16.5 * 16.0;
        for _ in 0..48 {
            game.try_move_player(2.0, 0.0);
            game.check_warps();
            if game.map == MapId::Mountain {
                break;
            }
        }
        assert_eq!(
            game.map,
            MapId::Mountain,
            "the town road should lead to the mountain"
        );
        // 40 = `tiles::CAVE_ENTRANCE`.
        assert_eq!(game.get_tile(MapId::Mountain, 28, 12), 40);
        game.px = 27.5 * 16.0;
        game.py = 12.5 * 16.0;
        for _ in 0..8 {
            game.try_move_player(2.0, 0.0);
            game.check_warps();
            if game.map == MapId::Mine {
                break;
            }
        }
        assert_eq!(
            game.map,
            MapId::Mine,
            "walking into the cave should enter the mine"
        );
        assert_eq!(game.mine_floor, 1);
    }
}

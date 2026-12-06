//! Transições entre mapas: portas, saídas pela borda e a entrada/saída da mina.
//!
//! # Como funciona
//!
//! Tudo é decidido pelo tile onde está o **centro** do jogador (`px >> 4`, `py >> 4`), testado
//! depois de cada movimento (`tick` chama `check_warps`). Não há tabela de portas: as coordenadas
//! estão escritas aqui e precisam bater com o layout de `maps.rs` e com as zonas de passagem
//! livre de `src/traffic.rs`, que ficam justamente na frente de cada porta. Ao trocar de mapa o
//! jogador é teletransportado para o ponto de chegada. O 2D simplesmente desenha o mapa novo no
//! quadro seguinte; o HD-2D percebe que a chave da cena (`SceneKey`: mapa, estação...) mudou e
//! monta a cena 3D do mapa novo (`crates/cozy_hd2d/src/scene/mod.rs`).
//!
//! ```text
//!   Casa, Celeiro, Galinheiro              Armazém, Rancho, Ferraria, Taverna
//!          | portas                                 | capachos
//!       Fazenda == borda leste/oeste ==        Vila        == borda leste/oeste == Montanha
//!                                                                                   | caverna
//!                                                                       Mina (andares 1..=100)
//! ```

use super::*;
use crate::tiles;

impl Game {
    /// Troca de mapa se o jogador está sobre uma porta, saída ou escada.
    ///
    /// Chamada por `tick` depois de cada movimento do jogador (e pelos testes). Usa o tile do
    /// centro do jogador. Ao trocar: põe o jogador no ponto de chegada (tiles × 16 = pixels),
    /// ajusta para onde ele olha, toca `SFX_DOOR` e, em geral, mostra um toast com o nome do
    /// lugar.
    ///
    /// * **Fazenda**: última coluna, linhas 14..=17 → Vila; portas da casa (8, 6), do celeiro
    ///   (30, 5) e do galinheiro (36, 5);
    /// * **Vila**: última coluna → Montanha; primeira coluna → Fazenda; capachos (`DOOR_MAT`)
    ///   das quatro lojas;
    /// * **Montanha**: boca da caverna (x 28..=29, y 12..=13) → andar 1 da mina
    ///   (`enter_mine_floor`); primeira coluna → Vila;
    /// * **Mina**: elevador (`LIFT`) → Montanha (`leave_mine`); escada aberta (`STAIRS_OPEN`) →
    ///   próximo andar, até `MINE_FLOORS`;
    /// * **interiores**: capacho de saída (x 7..=8, y ≥ 10) → em frente à porta do prédio.
    ///
    /// Cada ponto de chegada fica fora do gatilho de volta (por exemplo, chega-se à vila em
    /// x = 1,6 tile, e a volta exige a coluna 0): por isso uma travessia não se desfaz no passo
    /// seguinte. O(1).
    pub(super) fn check_warps(&mut self) {
        // Tile do centro do jogador (`>> 4` = divisão por 16).
        let tx = (self.px as i32) >> 4;
        let ty = (self.py as i32) >> 4;

        match self.map {
            MapId::Farm => {
                // Estrada leste (linhas 14..=17) → borda oeste da vila.
                if tx >= (FARM_W as i32 - 1) && (14..=17).contains(&ty) {
                    self.map = MapId::Town;
                    self.px = 1.6 * 16.0;
                    self.py = 15.8 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Vila Mineral • Lojas, Praça da Rosa e Romances!");
                    return;
                }
                // Portas dos prédios da fazenda; nos interiores o jogador chega logo acima do
                // capacho de saída (8,0; 9,2 tiles), olhando para cima.
                if tx == 8 && ty == 6 {
                    self.map = MapId::Farmhouse;
                    self.px = 8.0 * 16.0;
                    self.py = 9.2 * 16.0;
                    self.pdir = 1;
                    self.push_sfx(SFX_DOOR);
                } else if tx == 30 && ty == 5 {
                    self.map = MapId::Barn;
                    self.px = 8.0 * 16.0;
                    self.py = 9.2 * 16.0;
                    self.pdir = 1;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Celeiro • Vacas & Ovelhas");
                } else if tx == 36 && ty == 5 {
                    self.map = MapId::Coop;
                    self.px = 8.0 * 16.0;
                    self.py = 9.2 * 16.0;
                    self.pdir = 1;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Galinheiro • Galinhas & Ninhos de Ovos");
                }
            }
            MapId::Town => {
                // Borda leste → início da trilha da montanha.
                if tx >= TOWN_W as i32 - 1 && (14..=17).contains(&ty) {
                    self.map = MapId::Mountain;
                    self.px = 1.6 * 16.0;
                    self.py = 15.5 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Trilha da Montanha · siga o caminho até a caverna!");
                    return;
                }
                // Borda oeste → fim da estrada leste da fazenda.
                if tx <= 0 && (14..=17).contains(&ty) {
                    self.map = MapId::Farm;
                    self.px = (FARM_W as f32 - 2.0) * 16.0;
                    self.py = 15.8 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Fazenda Vale Verde");
                    return;
                }
                // Lojas: o capacho certo (posição exata) leva ao interior correspondente.
                if self.get_tile(MapId::Town, tx, ty) == tiles::DOOR_MAT {
                    let dest = if tx == 10 && ty == 8 {
                        Some(MapId::GeneralStore)
                    } else if tx == 10 && ty == 25 {
                        Some(MapId::RanchShop)
                    } else if tx == 31 && ty == 8 {
                        Some(MapId::Blacksmith)
                    } else if tx == 30 && ty == 25 {
                        Some(MapId::Tavern)
                    } else {
                        None
                    };
                    if let Some(d) = dest {
                        self.map = d;
                        self.px = 8.0 * 16.0;
                        self.py = 9.2 * 16.0;
                        self.pdir = 1;
                        self.push_sfx(SFX_DOOR);
                        self.show_toast(d.name());
                    }
                }
            }
            MapId::Mountain => {
                // Boca da caverna (2 × 2 tiles) → andar 1 da mina.
                if (28..=29).contains(&tx) && (12..=13).contains(&ty) {
                    self.enter_mine_floor(1);
                    return;
                }
                // Borda oeste → borda leste da vila, olhando para a esquerda.
                if tx <= 0 && (14..=17).contains(&ty) {
                    self.map = MapId::Town;
                    self.px = (TOWN_W as f32 - 2.0) * 16.0;
                    self.py = 15.5 * 16.0;
                    self.pdir = 2;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("De volta à Vila Mineral");
                }
            }
            MapId::Mine => {
                // Elevador de saída ou escada aberta. No último andar a escada não leva a lugar
                // nenhum.
                match self.get_tile(MapId::Mine, tx, ty) {
                    tiles::LIFT => self.leave_mine(),
                    tiles::STAIRS_OPEN if self.mine_floor < MINE_FLOORS => {
                        self.enter_mine_floor(self.mine_floor + 1)
                    }
                    _ => {}
                }
            }
            indoor => {
                // Todos os interiores têm o capacho de saída em x 7..=8, y 10..=11. O destino é
                // a frente da porta do prédio, um tile abaixo do gatilho de entrada, olhando
                // para baixo. O braço `_` é a taverna.
                if ty >= 10 && (7..=8).contains(&tx) {
                    let (out_map, ox, oy) = match indoor {
                        MapId::Farmhouse => (MapId::Farm, 8.5, 7.5),
                        MapId::Barn => (MapId::Farm, 30.5, 6.6),
                        MapId::Coop => (MapId::Farm, 36.5, 6.6),
                        MapId::GeneralStore => (MapId::Town, 10.5, 9.6),
                        MapId::RanchShop => (MapId::Town, 10.5, 26.6),
                        MapId::Blacksmith => (MapId::Town, 31.5, 9.6),
                        _ => (MapId::Town, 30.5, 26.6),
                    };
                    self.map = out_map;
                    self.px = ox * 16.0;
                    self.py = oy * 16.0;
                    self.pdir = 0;
                    self.push_sfx(SFX_DOOR);
                }
            }
        }
    }
}

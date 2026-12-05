//! Transições entre mapas: portas, saídas de borda e a entrada/saída da mina.

use super::*;
use crate::tiles;

impl Game {
    pub(super) fn check_warps(&mut self) {
        let tx = (self.px as i32) >> 4;
        let ty = (self.py as i32) >> 4;

        match self.map {
            MapId::Farm => {
                if tx >= (FARM_W as i32 - 1) && (14..=17).contains(&ty) {
                    self.map = MapId::Town;
                    self.px = 1.6 * 16.0;
                    self.py = 15.8 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Vila Mineral • Lojas, Praça da Rosa e Romances!");
                    return;
                }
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
                if tx >= TOWN_W as i32 - 1 && (14..=17).contains(&ty) {
                    self.map = MapId::Mountain;
                    self.px = 1.6 * 16.0;
                    self.py = 15.5 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Trilha da Montanha · siga o caminho até a caverna!");
                    return;
                }
                if tx <= 0 && (14..=17).contains(&ty) {
                    self.map = MapId::Farm;
                    self.px = (FARM_W as f32 - 2.0) * 16.0;
                    self.py = 15.8 * 16.0;
                    self.push_sfx(SFX_DOOR);
                    self.show_toast("Fazenda Vale Verde");
                    return;
                }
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
                if (28..=29).contains(&tx) && (12..=13).contains(&ty) {
                    self.enter_mine_floor(1);
                    return;
                }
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
                match self.get_tile(MapId::Mine, tx, ty) {
                    47 => self.leave_mine(),
                    48 if self.mine_floor < MINE_FLOORS => self.enter_mine_floor(self.mine_floor + 1),
                    _ => {}
                }
            }
            indoor => {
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

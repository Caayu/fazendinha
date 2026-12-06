//! Fonte única das conversões entre o espaço da simulação e o mundo 3D do HD-2D.
//!
//! O núcleo (`fazendinha_wasm`, em `src/`) é a fonte da verdade e pensa em **pixels da
//! simulação**: `TILE = 16` pixels por tile, `x` cresce para o leste e `y` para o sul; atores
//! ficam "de pé" no ponto `(x, y)`. O app HD-2D (esta crate) desenha esse mesmo mundo em 3D,
//! em **unidades de mundo**: 1 unidade por tile, `X = x / 16`, `Z = y / 16` e o chão andável em
//! `Y = 0`. O tile `(tx, ty)` cobre o quadrado `[tx, tx + 1] x [ty, ty + 1]` do plano `XZ`.
//!
//! ```text
//!   simulação (2D, pixels)            mundo (3D, unidades)
//!   (0,0) ──► x (leste)               Y (para cima)
//!     │                                │
//!     ▼ y (sul)                        └──► X (leste)
//!                                     ╱
//!                                    Z (sul, na direção da câmera)
//! ```
//!
//! Toda a crate usa estas funções em vez de dividir/multiplicar por 16 na mão: assim o picking
//! do cursor (`sim::update_hover`), a posição dos sprites (`actors`) e a colisão do núcleo
//! concordam exatamente sobre qual tile é qual. Arquivo pequeno; leia de cima para baixo.

use bevy::prelude::*;
use fazendinha_wasm::types::TILE;

/// Pixels da simulação por unidade de mundo (= por tile), como `f32`: vale `16.0`.
///
/// Dividir por `T` leva pixels para unidades de mundo; multiplicar faz o caminho inverso.
pub const T: f32 = TILE as f32;

/// Posição no chão (`Y = 0`), em unidades de mundo, de um ponto em pixels da simulação.
///
/// `px`/`py` em pixels da simulação; devolve `(px / 16, 0, py / 16)`. Usada para posicionar
/// câmera, sprites e efeitos sobre o ponto em que o núcleo diz que algo está.
#[inline]
pub fn sim_to_world(px: f32, py: f32) -> Vec3 {
    Vec3::new(px / T, 0.0, py / T)
}

/// Ponto em pixels da simulação correspondente a uma posição no chão do mundo.
///
/// Ignora `p.y` (a altura): só `X` e `Z` voltam para `(x, y)` da simulação. É o inverso exato
/// de `sim_to_world`; usada pelo picking depois que o raio do cursor encontra o plano `Y = 0`.
#[inline]
pub fn world_to_sim(p: Vec3) -> (f32, f32) {
    (p.x * T, p.z * T)
}

/// Tile `(tx, ty)` que contém uma posição do chão do mundo.
///
/// Faz o mesmo arredondamento que o núcleo usa (`floor` seguido de `>> 4`): primeiro volta para
/// pixels, arredonda para baixo e então desloca 4 bits (dividir por 16). O deslocamento
/// aritmético de inteiros com sinal também arredonda para baixo nos negativos (`-1 >> 4 = -1`),
/// então um ponto logo a oeste/norte do mapa cai no tile `-1`, e não no `0`.
#[inline]
pub fn world_to_tile(p: Vec3) -> (i32, i32) {
    ((p.x * T).floor() as i32 >> 4, (p.z * T).floor() as i32 >> 4)
}

/// Tile que contém um ponto em pixels da simulação (só nos testes).
///
/// Usa `as i32`, que trunca em direção a zero: para coordenadas negativas daria um resultado
/// diferente de `world_to_tile`, mas os testes só usam valores não negativos.
#[inline]
#[cfg(test)]
pub fn sim_to_tile(px: f32, py: f32) -> (i32, i32) {
    ((px as i32) >> 4, (py as i32) >> 4)
}

/// Centro de um tile no chão, em unidades de mundo (só nos testes).
#[inline]
#[cfg(test)]
pub fn tile_center(tx: i32, ty: i32) -> Vec3 {
    Vec3::new(tx as f32 + 0.5, 0.0, ty as f32 + 0.5)
}

/// Ponto de apoio (pés) de um animal no mundo, a partir da posição guardada no núcleo.
///
/// O núcleo guarda cada animal pelo canto superior esquerdo do quadrado de 16 px do sprite;
/// o centro desse quadrado, `+8` pixels em `x` e em `y`, é onde o animal "pisa" (é o mesmo
/// centro que `Game::animal_at_click` usa para o clique). Parâmetros em pixels da simulação.
#[inline]
pub fn animal_feet(x: f32, y: f32) -> Vec3 {
    sim_to_world(x + 8.0, y + 8.0)
}

/// Testes das conversões de coordenadas.
#[cfg(test)]
mod tests {
    use super::*;

    /// Fixa que pixel → mundo → tile dá o mesmo tile que o `>> 4` da simulação e que
    /// pixel → mundo → pixel volta ao ponto de partida (com tolerância de `f32`).
    #[test]
    fn tile_round_trip_matches_simulation_rounding() {
        for (px, py) in [(0.0, 0.0), (15.9, 16.0), (183.2, 131.2), (703.0, 255.99)] {
            let w = sim_to_world(px, py);
            assert_eq!(world_to_tile(w), sim_to_tile(px, py));
            let (bx, by) = world_to_sim(w);
            assert!((bx - px).abs() < 1e-3 && (by - py).abs() < 1e-3);
        }
        assert_eq!(world_to_tile(tile_center(7, 3)), (7, 3));
    }
}

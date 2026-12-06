//! Testes "dourados" (golden) do renderizador 2D e dos mapas: provam que uma reorganização de
//! código não mudou nenhum pixel nem nenhum tile.
//!
//! Como funcionam: cada teste desenha (ou monta) um conjunto grande e fixo de casos, passa os
//! bytes resultantes por um hash FNV-1a de 64 bits e compara com um valor gravado aqui. O valor
//! foi capturado *antes* da divisão de `draw_tile`, `Game::render` e `build_maps` em funções
//! menores; o teste continuar passando depois é a prova de que a divisão só mudou a forma do
//! código, não o resultado.
//!
//! Quando atualizar o valor: só quando a mudança *deveria* alterar a arte ou o mapa (um tile
//! novo, uma cor corrigida). Nesse caso, confira o resultado no jogo e troque a constante pelo
//! valor que a mensagem de falha mostra, explicando no commit por que a imagem mudou.
//!
//! Por que hash e não imagens de referência: um `u64` cabe no código, não pesa no repositório e
//! roda sem GPU nem navegador. A desvantagem é não dizer *onde* mudou; para isso, salve os
//! buffers e compare-os à parte.

use super::*;
use crate::types::{MapId, Season};
use crate::world::Game;

/// Variante do FNV-1a de 64 bits que mistura um `u32` inteiro por passo (o FNV original mistura
/// um byte por vez; aqui isso custaria 4× mais e o teste de tiles passaria de 20 s). Determinística
/// em qualquer plataforma, porque opera sobre valores, não sobre bytes na memória; não é
/// criptográfica, nem precisa ser.
fn fnv(hash: &mut u64, words: impl IntoIterator<Item = u32>) {
    for w in words {
        *hash ^= w as u64;
        *hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

/// Valor inicial do FNV-1a de 64 bits (o "offset basis" da especificação).
const FNV_START: u64 = 0xCBF2_9CE4_8422_2325;

/// Todos os ids de tile possíveis (0..=255, inclusive os sem arte, que caem no `_`), as 16
/// máscaras de vizinhança, 4 pares (estação, mapa) e 3 momentos da animação. Os pares cobrem
/// cada estação (paleta da grama) e cada mapa que muda a paleta dos interiores uma vez, sem o
/// produto completo 4 × 4, que quadruplicaria o tempo sem exercitar nenhum ramo novo.
/// Cada caso desenha um tile num canvas 48×48 com fundo fixo, no meio, para pegar também o que
/// vaza para fora dos 16×16 (sombras, bordas).
#[test]
fn draw_tile_output_is_unchanged() {
    let mut buf = vec![0u32; 48 * 48];
    let mut hash = FNV_START;
    let cases = [
        (Season::Primavera, MapId::Farm),
        (Season::Verao, MapId::Tavern),
        (Season::Outono, MapId::RanchShop),
        (Season::Inverno, MapId::Blacksmith),
    ];
    for tile in 0..=255u8 {
        for neighbors in 0..16u8 {
            for (i, &(season, map)) in cases.iter().enumerate() {
                for tick in [0u32, 17, 45] {
                    buf.fill(0xFF20_3040);
                    let mut cv = Canvas {
                        buf: &mut buf,
                        w: 48,
                        h: 48,
                    };
                    // Posições de mapa diferentes por caso alimentam `tile_hash`.
                    let tx = tile as i32 + i as i32 * 7;
                    let ty = neighbors as i32 + i as i32 * 5;
                    draw_tile(&mut cv, 16, 16, tx, ty, tile, neighbors, map, season, tick);
                    fnv(&mut hash, buf.iter().copied());
                }
            }
        }
    }
    assert_eq!(hash, DRAW_TILE_HASH, "draw_tile mudou: {hash:#018X}");
}

/// Hash de `draw_tile_output_is_unchanged` capturado antes da divisão de `draw_tile`.
const DRAW_TILE_HASH: u64 = 0x524B_130D_649B_6428;

/// Quadros inteiros de `Game::render` (480×270) em cada um dos 11 mapas, de dia e à noite, com
/// o jogador no meio do mapa. Cobre a ordem das camadas (chão, prédios, entidades, árvores,
/// iluminação) e o HUD do mundo.
#[test]
fn full_frames_are_unchanged() {
    let mut hash = FNV_START;
    for m in 0..=10u8 {
        for minutes in [600.0f32, 1260.0] {
            let mut g = Game::new();
            let map = MapId::from_u8(m);
            if map == MapId::Mine {
                g.enter_mine_floor(7);
            }
            g.map = map;
            let (w, h) = g.map_dims(map);
            g.px = (w * 16 / 2) as f32;
            g.py = (h * 16 / 2) as f32;
            g.minutes = minutes;
            g.tick_count = 90;
            g.render();
            fnv(&mut hash, g.fb.iter().copied());
        }
    }
    assert_eq!(hash, FRAME_HASH, "Game::render mudou: {hash:#018X}");
}

/// Hash de `full_frames_are_unchanged` capturado antes da divisão de `Game::render`.
const FRAME_HASH: u64 = 0x93D6_DBE5_FD4F_0F75;

/// Todos os tiles de todos os mapas fixos de um jogo novo (`build_maps`), lidos por
/// `get_tile`. A mina fica de fora: é gerada por andar, com outra função.
#[test]
fn built_maps_are_unchanged() {
    let g = Game::new();
    let mut hash = FNV_START;
    for m in 0..=10u8 {
        let map = MapId::from_u8(m);
        if map == MapId::Mine {
            continue;
        }
        let (w, h) = g.map_dims(map);
        for ty in 0..h as i32 {
            for tx in 0..w as i32 {
                fnv(&mut hash, [g.get_tile(map, tx, ty) as u32]);
            }
        }
    }
    assert_eq!(hash, MAPS_HASH, "build_maps mudou: {hash:#018X}");
}

/// Hash de `built_maps_are_unchanged` capturado antes da divisão de `build_maps`.
const MAPS_HASH: u64 = 0xDF96_4499_44C8_412E;

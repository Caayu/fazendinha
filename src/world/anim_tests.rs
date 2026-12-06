//! Regressão do AUD-16: a caminhada do jogo 2D congelava no quadro 3 depois de ~28 s andando
//! sem parar.
//!
//! Causa confirmada: `walk_anim` crescia sem limite (9 unidades/s) e o renderizador 2D faz
//! `walk_anim as u8 & 3`. Em Rust, `f32 as u8` **satura** em 255 (não dá a volta), e
//! `255 & 3 = 3`: a partir de 255 / 9 ≈ 28,3 s o quadro fica fixo. Os testes rodam o `tick` real
//! a 60 Hz por mais tempo que isso — sem janela nem GPU, em milissegundos — e conferem que o
//! quadro continua girando e que a volta em `WALK_ANIM_PERIOD` não muda nenhum quadro visível.

use super::*;

/// Passo fixo, em segundos (60 Hz).
const DT: f32 = 1.0 / 60.0;
/// Bit de `input_mask` para a direita (o mesmo do teclado).
const RIGHT: u32 = 8;
/// Bit de `input_mask` para a esquerda.
const LEFT: u32 = 4;

/// Quadro do ciclo de caminhada como o 2D desenha (`render/frame.rs`).
fn frame_2d(walk_anim: f32) -> u8 {
    (walk_anim as u8) & 3
}

/// 60 s andando (o dobro do ponto de congelamento), indo e voltando na fazenda para nunca
/// parar: nos últimos 2 s os 4 quadros ainda aparecem, e a fase nunca passa de 36.
#[test]
fn a_long_walk_keeps_cycling_the_walk_frames() {
    let mut g = Game::new();
    g.map = MapId::Farm;
    g.px = 10.0 * 16.0;
    g.py = 20.0 * 16.0;
    let mut seen_late = [false; 4];
    for step in 0..60 * 60 {
        // Troca de sentido a cada 1,5 s; parede ou não, `walk_anim` cresce enquanto há tecla.
        g.input_mask = if (step / 90) % 2 == 0 { RIGHT } else { LEFT } as u8;
        g.tick(DT);
        assert!(g.walk_anim > 0.0 && g.walk_anim <= WALK_ANIM_PERIOD);
        if step >= 58 * 60 {
            seen_late[frame_2d(g.walk_anim) as usize] = true;
        }
    }
    assert_eq!(seen_late, [true; 4], "a caminhada congelou");
}

/// A volta não muda nada do que se vê: comparando com o contador antigo (sem limite) durante os
/// primeiros 28 s — enquanto ele ainda era válido —, o quadro do 2D é igual e a fase do HD-2D
/// (`walk_anim / 4,5` para o jogador, `/ 3,6` para aldeões, `mod 1`) difere menos de 1% do
/// ciclo (um quadro é 25%). A diferença que sobra é o erro do contador **antigo**: um `f32` que
/// cresce acumula arredondamento a cada soma; o que dá a volta fica sempre perto de 0 e preciso.
#[test]
fn wrapping_changes_no_visible_frame() {
    let (mut old, mut new) = (0.0f32, 0.0f32);
    for _ in 0..(28 * 60) {
        old += DT * 9.0;
        new = advance_phase(new, DT * 9.0, WALK_ANIM_PERIOD);
        // Perto de uma fronteira de quadro, o erro de arredondamento pode cair dos dois lados.
        if (old.fract() - 0.0).abs() > 1e-3 && (old.fract() - 1.0).abs() > 1e-3 {
            assert_eq!(frame_2d(old), frame_2d(new), "old {old} new {new}");
        }
        for period in [4.5f32, 3.6] {
            let a = (old / period).rem_euclid(1.0);
            let b = (new / period).rem_euclid(1.0);
            let d = (a - b).abs();
            assert!(d.min(1.0 - d) < 0.01, "período {period}: {a} × {b}");
        }
    }
    // E o contador antigo de fato congelava depois de 255: o motivo do defeito.
    assert_eq!(frame_2d(300.0), 3);
    assert_eq!(frame_2d(1000.0), 3);
}

/// Animais e aldeões usam a mesma volta: depois de muito tempo de jogo as fases continuam
/// pequenas (sem perda de precisão) e positivas.
#[test]
fn animal_and_villager_phases_stay_bounded() {
    let mut g = Game::new();
    for _ in 0..(90 * 60) {
        g.tick(DT);
    }
    for a in &g.animals {
        assert!((0.0..=ANIM_PHASE_PERIOD).contains(&a.anim_phase));
    }
    for n in &g.npcs {
        assert!((0.0..=WALK_ANIM_PERIOD).contains(&n.walk_anim));
        assert!((0.0..=ANIM_PHASE_PERIOD).contains(&n.anim_phase));
    }
}

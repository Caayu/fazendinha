//! Sprites RGBA transparentes gerados a partir da pixel art procedural de `crate::render`.
//!
//! O renderizador 2D desenha direto no framebuffer opaco da tela. Este módulo reaproveita as
//! mesmas rotinas (`draw_humanoid`, `draw_tool_swing`, `draw_crop_sprite`, `draw_animal`,
//! `draw_farm_plot`, `render_item_icon_buf`) sobre buffers pequenos que começam transparentes
//! (alfa 0), sem duplicar arte nem tocar em `Game::fb`, e converte o resultado em bytes
//! `[R, G, B, A]` prontos para virar textura (`pack_rgba_bytes`).
//!
//! Quem usa hoje:
//!
//! * o app HD-2D (`crates/cozy_hd2d`) chama `render_item_icon_rgba` para os ícones da interface
//!   (`ui/mod.rs`) e para o item erguido acima da cabeça (`animator.rs`);
//! * as demais funções (fazendeiro, atlas de culturas, obstáculos, animais e moradores) não têm
//!   chamadores fora deste arquivo no momento — `render_farmer_cell` e `render_crop_atlas` só
//!   aparecem no teste. O HD-2D atual desenha personagens, animais e culturas com a própria
//!   pixel art (`crates/cozy_hd2d/src/pixelart`).
//!
//! O jogo 2D não passa por aqui: chama `render_item_icon_buf` e `render_portrait_buf` direto
//! (`wasm_api.rs`); os retratos do HD-2D também usam `render_portrait_buf` direto.
//!
//! Âncoras: cada célula tem tamanho fixo e posiciona o desenho de modo que o pé (ou a base da
//! planta) fique perto da última linha, para o app 3D apoiar o sprite no chão.

use crate::npcs::{NPCS, NPC_COUNT};
use crate::render::{
    draw_animal, draw_crop_sprite, draw_humanoid, draw_tool_swing, hex, render_item_icon_buf,
    Canvas,
};
use crate::types::{item_is_tool, Animal, AnimalKind, CropKind, CROP_COUNT};

/// Converte pixels no formato de `render::rgba` em bytes `[R, G, B, A]` (4 por pixel).
///
/// Com `strip_soft_shadow`, pixels com alfa < 120 viram totalmente transparentes. Isso remove
/// as sombras de chão "assadas" pelo 2D (`ellipse_shadow` usa alfa 85), para que no 3D a
/// sombra venha da própria cena; o limiar 120 preserva traços translúcidos mais fortes, como
/// o rastro do golpe (alfa 175) e o arco de corte (210). Pixels de alfa 0 saem como
/// `[0, 0, 0, 0]`, sem resto de cor. Aloca um `Vec` de `4 · words.len()` bytes.
fn pack_rgba_bytes(words: &[u32], strip_soft_shadow: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(words.len() * 4);
    for &px in words {
        let a = ((px >> 24) & 0xFF) as u8;
        if a == 0 || (strip_soft_shadow && a < 120) {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            out.push((px & 0xFF) as u8);
            out.push(((px >> 8) & 0xFF) as u8);
            out.push(((px >> 16) & 0xFF) as u8);
            out.push(a);
        }
    }
    out
}

/// Largura da célula do sprite do fazendeiro, em pixels.
pub const PLAYER_CELL_W: usize = 40;
/// Altura da célula do sprite do fazendeiro, em pixels (os pés ficam na linha 38).
pub const PLAYER_CELL_H: usize = 40;

/// Desenha um quadro 40×40 transparente do fazendeiro e devolve os bytes RGBA (6400 bytes).
///
/// * `dir`: 0 frente, 1 costas, 2 esquerda, 3 direita (como em `draw_humanoid`);
/// * `walk_frame`: 0..=3, quadro do ciclo de caminhada;
/// * `held_item`, `tool_tier`: ferramenta na mão e o nível dela (cor do metal);
/// * `swing_progress`: `Some(p)`, com `p` de 0,0 a 1,0, desenha o golpe nesse ponto (só se
///   `held_item` for ferramenta); `None` = sem golpe.
///
/// O desenho é feito em `(sx, sy) = (12, 24)`, o que põe o centro dos pés em (20, 38): no
/// meio da célula, a 2 px do fundo. As margens deixam espaço para o chapéu e para o arco da
/// ferramenta. Sombras de chão são removidas. Hoje só o teste do módulo chama esta função.
pub fn render_farmer_cell(
    dir: u8,
    walk_frame: u8,
    held_item: u16,
    tool_tier: u8,
    swing_progress: Option<f32>,
) -> Vec<u8> {
    let mut buf = [0u32; PLAYER_CELL_W * PLAYER_CELL_H];
    {
        let mut cv = Canvas {
            buf: &mut buf,
            w: PLAYER_CELL_W as i32,
            h: PLAYER_CELL_H as i32,
        };
        // Em `draw_humanoid(sx, sy)` a sombra dos pés fica centrada em `sy + 14`: com sx = 12 e
        // sy = 24, o centro dos pés cai em (20, 38).
        let sx = 12;
        let sy = 24;
        draw_humanoid(
            &mut cv,
            sx,
            sy,
            dir,
            walk_frame,
            hex(0xFFDBBE),
            hex(0x734629),
            hex(0x3B6EC2),
            hex(0xD94848),
            true,
        );
        if let Some(prog) = swing_progress {
            if item_is_tool(held_item) {
                draw_tool_swing(&mut cv, sx, sy, dir, held_item, tool_tier, prog);
            }
        }
    }
    pack_rgba_bytes(&buf, true)
}

/// Largura de uma célula do atlas de culturas, em pixels.
pub const CROP_CELL_W: usize = 24;
/// Altura de uma célula do atlas de culturas, em pixels (a base da planta fica em y = 26..27).
pub const CROP_CELL_H: usize = 28;

/// Monta o atlas de culturas: 12 colunas (uma por `CropKind`) × 4 linhas (estágios 0..=3).
///
/// Devolve `(bytes RGBA, largura, altura)` = 288×112 px. O pixel (x, y) da célula
/// (coluna, estágio) fica em `(coluna·24 + x, estágio·28 + y)` no atlas. Cada célula é
/// desenhada num buffer próprio e copiada linha a linha — O(largura·altura do atlas). Sombras
/// de chão são removidas. Hoje só o teste do módulo chama esta função.
pub fn render_crop_atlas() -> (Vec<u8>, u32, u32) {
    // 12 colunas (CropKind) × 4 linhas (estágios 0..=3)
    let cols = CROP_COUNT;
    let rows = 4usize;
    let atlas_w = cols * CROP_CELL_W;
    let atlas_h = rows * CROP_CELL_H;
    let mut words = vec![0u32; atlas_w * atlas_h];

    for col in 0..cols {
        if let Some(kind) = CropKind::from_u8(col as u8) {
            for stage in 0..rows {
                let mut cell = [0u32; CROP_CELL_W * CROP_CELL_H];
                {
                    let mut cv = Canvas {
                        buf: &mut cell,
                        w: CROP_CELL_W as i32,
                        h: CROP_CELL_H as i32,
                    };
                    // Culturas altas (milho, girassol, tomate) sobem até `sy − 6`; com
                    // sy = 13 a base fica em y = 26..27. Com `tick = 15`, `(tick / 15) & 3`
                    // vale 1: o brilho piscante de "madura" do 2D não fica no sprite 3D.
                    draw_crop_sprite(&mut cv, 4, 13, kind, stage as u8, 15);
                }
                // Canto da célula no atlas.
                let ox = col * CROP_CELL_W;
                let oy = stage * CROP_CELL_H;
                for y in 0..CROP_CELL_H {
                    for x in 0..CROP_CELL_W {
                        words[(oy + y) * atlas_w + (ox + x)] = cell[y * CROP_CELL_W + x];
                    }
                }
            }
        }
    }

    (
        pack_rgba_bytes(&words, true),
        atlas_w as u32,
        atlas_h as u32,
    )
}

/// Desenha um obstáculo da fazenda num sprite 24×24 transparente; devolve `(bytes, 24, 24)`.
///
/// `obstacle` é um id de `tiles::obstacle`: 1 erva, 2 pedra, 3 galho, 4 rocha com minério,
/// 5 flor silvestre, 6 capim alto, 7 ovo. Reaproveita `draw_farm_plot` com um canteiro
/// padrão (sem arado nem cultura), máscara 0 e `tick = 0`, desenhando o tile em (4, 9): a
/// base do obstáculo fica perto do fundo da célula. Sombras de chão são removidas. Sem
/// chamadores fora deste arquivo no momento.
pub fn render_obstacle_sprite(obstacle: u8) -> (Vec<u8>, u32, u32) {
    let w = 24usize;
    let h = 24usize;
    let mut buf = vec![0u32; w * h];
    {
        let mut cv = Canvas {
            buf: &mut buf,
            w: w as i32,
            h: h as i32,
        };
        // Canteiro "vazio" (sem arado nem cultura): só o obstáculo será desenhado.
        let plot = crate::types::FarmPlot {
            obstacle,
            ..Default::default()
        };
        crate::render::draw_farm_plot(&mut cv, 4, 9, &plot, 0, 0);
    }
    (pack_rgba_bytes(&buf, true), w as u32, h as u32)
}

/// Desenha um animal num sprite 28×24 transparente; devolve `(bytes, 28, 24)`.
///
/// * `facing_right`: virado para a direita (`dir = 3`) ou para a esquerda (`dir = 2`);
/// * `bob_frame`: quadro "no alto" do passo (corpo 1 px acima);
/// * `wool_ready`: ovelha com lã cheia (ignorado pelos outros animais).
///
/// Monta um `Animal` de mentira só com o que `draw_animal` lê — velocidade e fase para o
/// pulinho, direção e lã; sem emoção nem produto pronto, para não haver balão — e o desenha
/// em (6, 8), com folga lateral para a cabeça. Sem chamadores fora deste arquivo no momento.
pub fn render_animal_sprite(
    kind: AnimalKind,
    facing_right: bool,
    bob_frame: bool,
    wool_ready: bool,
) -> (Vec<u8>, u32, u32) {
    let w = 28usize;
    let h = 24usize;
    let mut buf = vec![0u32; w * h];
    {
        let mut cv = Canvas {
            buf: &mut buf,
            w: w as i32,
            h: h as i32,
        };
        let dummy = Animal {
            kind,
            name: "",
            map: crate::types::MapId::Farm,
            x: 0.0,
            y: 0.0,
            vx: if bob_frame { 1.0 } else { 0.0 },
            vy: 0.0,
            dir: if facing_right { 3 } else { 2 },
            move_timer: 1.0,
            anim_phase: if bob_frame { 1.0 } else { 0.0 },
            fed_today: true,
            petted_today: true,
            product_ready: false,
            wool_days: if wool_ready { 0 } else { 2 },
            affection: 200,
            emote_timer: 0.0,
            emote_kind: 0,
        };
        // Os pés terminam por volta de sy + 15: com sy = 8, ficam em y = 23, a última linha.
        draw_animal(&mut cv, 6, 8, &dummy, 1);
    }
    (pack_rgba_bytes(&buf, true), w as u32, h as u32)
}

/// Desenha um morador num sprite 28×32 transparente; devolve `(bytes, 28, 32)`.
///
/// `npc_id` é limitado a `NPC_COUNT − 1`; `dir` e `walk_frame` como em `draw_humanoid`. Usa
/// as cores de `NPCS`, sem chapéu, desenhando em (6, 17): as botas ocupam y = 26..=30. Sem
/// chamadores fora deste arquivo no momento.
pub fn render_npc_sprite(npc_id: usize, dir: u8, walk_frame: u8) -> (Vec<u8>, u32, u32) {
    let w = 28usize;
    let h = 32usize;
    let mut buf = vec![0u32; w * h];
    let def = &NPCS[npc_id.min(NPC_COUNT - 1)];
    {
        let mut cv = Canvas {
            buf: &mut buf,
            w: w as i32,
            h: h as i32,
        };
        draw_humanoid(
            &mut cv,
            6,
            17,
            dir,
            walk_frame,
            hex(def.skin_color & 0xFFFFFF),
            hex(def.hair_color & 0xFFFFFF),
            hex(def.outfit_color & 0xFFFFFF),
            hex(def.accent_color & 0xFFFFFF),
            false,
        );
    }
    (pack_rgba_bytes(&buf, true), w as u32, h as u32)
}

/// Ícone 16×16 de um item como bytes RGBA (1024 bytes), para a interface do HD-2D.
///
/// Embrulha `render_item_icon_buf` sem remover pixels translúcidos (ícones não têm sombra de
/// chão). Devolve um array de tamanho fixo em vez de `Vec`: o tamanho faz parte do tipo, então
/// quem chama sabe em tempo de compilação que são 16·16·4 bytes. Chamada pela interface do
/// HD-2D (`crates/cozy_hd2d/src/ui/mod.rs`, com cache por item e nível) e por `animator.rs`
/// (item erguido acima da cabeça).
pub fn render_item_icon_rgba(item: u16, tool_tier: u8) -> [u8; 16 * 16 * 4] {
    let mut words = [0u32; 256];
    render_item_icon_buf(&mut words, item, tool_tier);
    // `false`: mantém os pixels translúcidos.
    let vec = pack_rgba_bytes(&words, false);
    let mut out = [0u8; 16 * 16 * 4];
    // `copy_from_slice` exige tamanhos iguais (entra em pânico se não forem): 256 pixels × 4.
    out.copy_from_slice(&vec);
    out
}

/// Testes dos sprites transparentes.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ITEM_HOE;

    /// Fixa tamanhos, fundo transparente e corpo opaco do fazendeiro, e as dimensões do atlas.
    #[test]
    fn transparent_sprites_preserve_alpha_and_strip_ground_shadow() {
        let farmer = render_farmer_cell(0, 0, ITEM_HOE, 1, Some(0.5));
        assert_eq!(farmer.len(), PLAYER_CELL_W * PLAYER_CELL_H * 4);
        // O canto superior esquerdo precisa ser totalmente transparente
        assert_eq!(&farmer[0..4], &[0, 0, 0, 0]);
        // O corpo precisa ter pixels opacos (mais de 80)
        let opaque_count = farmer
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] == 255)
            .count();
        assert!(
            opaque_count > 80,
            "farmer sprite should contain crisp opaque pixels"
        );

        let (crop_atlas, aw, ah) = render_crop_atlas();
        assert_eq!(aw as usize, CROP_COUNT * CROP_CELL_W);
        assert_eq!(ah as usize, 4 * CROP_CELL_H);
        assert_eq!(crop_atlas.len(), (aw * ah * 4) as usize);
    }
}

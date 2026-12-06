//! Pixel art procedural do app HD-2D: humanoides em camadas (fazendeiro e aldeões) com
//! esqueleto 3D, ferramentas de mão, animais e plantações, todos sombreados por pixel a partir
//! de uma única luz principal e quantizados em rampas de cor com deslocamento de matiz.
//!
//! ## Onde fica na arquitetura
//!
//! O núcleo de simulação (`src/`, crate `fazendinha_wasm`) é a fonte da verdade e não sabe nada
//! de gráficos. O app HD-2D (`crates/cozy_hd2d`, Bevy) desenha o mundo em 3D com sprites
//! "em pé"; este módulo é a fábrica desses sprites. **Não há arquivos de imagem**: cada quadro é
//! calculado por código, pixel a pixel, num canvas RGBA (`canvas::Layer`). É uma biblioteca de
//! funções puras: não usa ECS, não guarda estado e só depende de `bevy::math` para vetores.
//!
//! ## Do código à textura
//!
//! ```text
//! Look + Clip + quadro + direção + Extra
//!   └─ anim::pose ──► Pose (esqueleto 3D) ──► humanoid::render ──► Layer (RGBA 64×78)
//!                                                         └─ Layer::bytes() ──► Vec<u8>
//!   materials::make_pixel_art_image(w, h, bytes) ──► Image (Rgba8UnormSrgb, amostragem nearest)
//!   images.add(image) ──► Handle<Image> ──► StandardMaterial / WindMaterial ──► quad no mundo
//! ```
//!
//! No Bevy uma textura é um asset `Image` guardado na coleção `Assets<Image>` (um `Resource`); quem
//! a usa guarda só um `Handle<Image>`, um identificador com contagem de referências (parecido com
//! uma referência a asset na Unity). Não existe atlas: cada quadro vira o seu próprio `Image`, e
//! os chamadores mantêm caches para desenhar cada combinação uma vez só:
//!
//! * jogador (`animator.rs`): `PlayerAnim` guarda os bytes de cada `FrameKey` já desenhado e,
//!   quando o quadro muda, sobrescreve os dados do único `Image` do jogador;
//! * aldeões e animais (`actors.rs`): um material por `(aldeão, clipe, quadro, direção)` ou por
//!   `(espécie, comportamento, quadro, orientação, lã, variante)`, criado sob demanda;
//! * plantações e obstáculos (`actors.rs`): todos gerados na inicialização.
//!
//! ## Submódulos (ordem de leitura sugerida)
//!
//! 1. `canvas`: o canvas RGBA, cores, rampas, primitivas sombreadas, contorno, ruído, PNG;
//! 2. `anim`: clipes de animação como curvas contínuas amostradas em quadros;
//! 3. `humanoid`: esqueleto, IK, projeção nas 4 direções e o desenho de cada parte;
//! 4. `tools`: ferramentas montadas em 3D e projetadas com o corpo;
//! 5. `looks`: a aparência de cada aldeão;
//! 6. `creatures` e `crops`: animais, plantações e obstáculos.
//!
//! ## Folhas de revisão
//!
//! `--sprite-sheet <dir>` (tratado em `main.rs`) chama `export_sheets`, que grava todos os clipes
//! de todos os personagens, animais e plantas como PNG (folhas de contato) para inspeção visual,
//! e encerra o programa sem abrir o jogo.

pub mod anim;
pub mod canvas;
pub mod creatures;
pub mod crops;
pub mod humanoid;
pub mod looks;
pub mod tools;

use fazendinha_wasm::types::Season;
use std::path::Path;

// Reexportações: o resto do app usa `pixelart::Clip`, `pixelart::Look`, `pixelart::CELL_W`...
// sem precisar conhecer em qual submódulo cada item mora.
pub use anim::{Clip, Extra};
pub use humanoid::{Look, CELL_H, CELL_W, FEET_Y};

use canvas::{encode_png, rgb, Layer};

/// Desenha um quadro de um clipe do humanoide: o ponto de entrada de todo sprite de personagem.
///
/// `frame` é o índice na tabela `Clip::frames`; `dir` é a direção (0 baixo, 1 cima,
/// 2 esquerda, 3 direita); `extra` escolhe a cor do metal da ferramenta e a piscada. Devolve
/// uma `Layer` `CELL_W × CELL_H` com os pés na linha `FEET_Y`. Função pura (mesma entrada, mesmos
/// pixels); `animator.rs` e `actors.rs` guardam o resultado em cache para não redesenhar o mesmo
/// quadro.
pub fn render_humanoid(look: &Look, clip: Clip, frame: u8, dir: u8, extra: Extra) -> Layer {
    let pose = anim::pose(clip, frame, dir, extra);
    humanoid::render(look, &pose)
}

/// Cola `src` em `dst` (buffer RGBA de largura `dw` px) na posição `(ox, oy)`, ampliado `k` vezes
/// por vizinho mais próximo, misturando pelo alfa sobre o fundo já pintado.
///
/// Ampliar por vizinho mais próximo (cada pixel vira um bloco `k × k`) mantém as bordas
/// nítidas da pixel art. Pixels transparentes são pulados. A checagem `i + 3 < dst.len()` só
/// evita estourar o fim do buffer; não impede um bloco de "vazar" para a linha seguinte, mas
/// `sheet` dimensiona as células para que isso não aconteça.
fn blit(dst: &mut [u8], dw: usize, src: &Layer, ox: usize, oy: usize, k: usize) {
    for y in 0..src.h as usize {
        for x in 0..src.w as usize {
            let p = src.px[y * src.w as usize + x];
            if p[3] == 0 {
                continue;
            }
            for sy in 0..k {
                for sx in 0..k {
                    // Índice do byte R do pixel de destino (4 bytes por pixel, ordem de linhas).
                    let i = ((oy + y * k + sy) * dw + ox + x * k + sx) * 4;
                    if i + 3 < dst.len() {
                        let a = p[3] as f32 / 255.0;
                        for c in 0..3 {
                            dst[i + c] =
                                (dst[i + c] as f32 * (1.0 - a) + p[c] as f32 * a).round() as u8;
                        }
                    }
                }
            }
        }
    }
}

/// Monta uma folha de contato: uma linha por entrada, uma coluna por quadro, ampliada `k` vezes.
///
/// Todas as células têm o tamanho do maior sprite (`cw × ch`), então sprites de tamanhos
/// diferentes (galinha e vaca) convivem na mesma folha. O fundo é um xadrez de dois verdes de
/// grama, alternando por célula, para enxergar onde cada quadro começa e termina. Devolve
/// `(largura, altura, bytes RGBA)` da imagem inteira.
pub fn sheet(rows: &[Vec<Layer>], k: usize) -> (u32, u32, Vec<u8>) {
    // Tamanho da célula = maior largura e maior altura entre todos os sprites.
    let cw = rows
        .iter()
        .flat_map(|r| r.iter())
        .map(|l| l.w)
        .max()
        .unwrap_or(1) as usize;
    let ch = rows
        .iter()
        .flat_map(|r| r.iter())
        .map(|l| l.h)
        .max()
        .unwrap_or(1) as usize;
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let (w, h) = (cols * cw * k, rows.len() * ch * k);
    let mut out = vec![0u8; w * h * 4];
    let bg_a = rgb(0x86AD5E);
    let bg_b = rgb(0x7BA155);
    for y in 0..h {
        for x in 0..w {
            // Paridade (coluna + linha) da célula: padrão de tabuleiro de xadrez.
            let col = ((x / (cw * k)) + (y / (ch * k))) % 2;
            let bg = if col == 0 { bg_a } else { bg_b };
            let i = (y * w + x) * 4;
            out[i..i + 4].copy_from_slice(&bg);
        }
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, l) in row.iter().enumerate() {
            blit(&mut out, w, l, c * cw * k, r * ch * k, k);
        }
    }
    (w as u32, h as u32, out)
}

/// Codifica `rgba` (`w × h` pixels) como PNG e grava em `path`, sobrescrevendo o arquivo.
///
/// Efeito colateral: escreve no disco. Erros de E/S são devolvidos ao chamador.
pub fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, encode_png(w, h, rgba))
}

/// Grava em `dir` as folhas de revisão de todos os sprites e devolve os nomes dos arquivos.
///
/// Chamada por `main.rs` com `--sprite-sheet <dir>` (cria a pasta se preciso). Arquivos:
///
/// * `farmer_{grupo}_dir{0..3}.png`: o fazendeiro em cada grupo de clipes (movimentos,
///   ferramentas, pesca, cuidados com animais), nas 4 direções, ampliado 3×;
/// * `villagers.png`: cada aldeão parado nas 4 direções e dois quadros de andar;
/// * `animals.png`: vaca, ovelha com e sem lã e galinha, todos os comportamentos e quadros, nas
///   duas orientações;
/// * `crops.png`: os 12 tipos de plantação × 4 estágios e os 7 obstáculos em cada estação;
/// * `farmer_closeup.png`: closes a 6× para julgar o trabalho de pixel.
///
/// Efeitos colaterais: cria a pasta e grava arquivos; para no primeiro erro de E/S.
pub fn export_sheets(dir: &Path) -> std::io::Result<Vec<String>> {
    std::fs::create_dir_all(dir)?;
    let mut written = Vec::new();
    let farmer = Look::farmer();
    // Grupos de clipes: cada um vira uma folha por direção (linhas = clipes, colunas = quadros).
    let groups: [(&str, &[Clip]); 4] = [
        (
            "moves",
            &[
                Clip::Idle,
                Clip::Walk,
                Clip::Interact,
                Clip::Eat,
                Clip::Plant,
                Clip::Harvest,
            ],
        ),
        (
            "tools",
            &[
                Clip::Hoe,
                Clip::Axe,
                Clip::Pickaxe,
                Clip::Scythe,
                Clip::Water,
            ],
        ),
        (
            "fishing",
            &[
                Clip::Cast,
                Clip::FishWait,
                Clip::FishBite,
                Clip::FishReel,
                Clip::Catch,
            ],
        ),
        ("care", &[Clip::Care, Clip::Shear, Clip::Milk]),
    ];
    for (name, clips) in groups {
        for dir_i in 0..4u8 {
            let rows: Vec<Vec<Layer>> = clips
                .iter()
                .map(|&clip| {
                    (0..clip.frames().len() as u8)
                        .map(|f| {
                            render_humanoid(
                                &farmer,
                                clip,
                                f,
                                dir_i,
                                Extra {
                                    tier: 1,
                                    blink: false,
                                },
                            )
                        })
                        .collect()
                })
                .collect();
            let (w, h, px) = sheet(&rows, 3);
            let file = format!("farmer_{name}_dir{dir_i}.png");
            write_png(&dir.join(&file), w, h, &px)?;
            written.push(file);
        }
    }
    // Aldeões: parados nas quatro direções (frente, direita, costas, esquerda) mais dois
    // quadros de andar.
    let npcs: Vec<Vec<Layer>> = (0..fazendinha_wasm::npcs::NPC_COUNT)
        .map(|id| {
            let look = looks::npc_look(id);
            let mut row: Vec<Layer> = [0u8, 3, 1, 2]
                .iter()
                .map(|&d| render_humanoid(&look, Clip::Idle, 0, d, Extra::default()))
                .collect();
            row.push(render_humanoid(&look, Clip::Walk, 2, 3, Extra::default()));
            row.push(render_humanoid(&look, Clip::Walk, 6, 0, Extra::default()));
            row
        })
        .collect();
    let (w, h, px) = sheet(&npcs, 3);
    write_png(&dir.join("villagers.png"), w, h, &px)?;
    written.push("villagers.png".into());
    // Animais: todos os comportamentos e quadros, nas duas orientações (ovelha com e sem lã).
    let mut beasts: Vec<Vec<Layer>> = Vec::new();
    for (sp, wool) in [
        (creatures::Species::Cow, true),
        (creatures::Species::Sheep, true),
        (creatures::Species::Sheep, false),
        (creatures::Species::Chicken, true),
    ] {
        for right in [false, true] {
            let mut row = Vec::new();
            for act in creatures::Act::ALL {
                for f in 0..act.frames() {
                    row.push(creatures::render(sp, act, f, right, wool, 0));
                }
            }
            beasts.push(row);
        }
    }
    let (w, h, px) = sheet(&beasts, 3);
    write_png(&dir.join("animals.png"), w, h, &px)?;
    written.push("animals.png".into());
    // Plantações: uma linha por tipo, quatro estágios; depois os obstáculos, uma linha por
    // estação.
    let mut field: Vec<Vec<Layer>> = (0..12u8)
        .map(|k| (0..4u8).map(|s| crops::render_crop(k, s)).collect())
        .collect();
    for season in [
        Season::Primavera,
        Season::Verao,
        Season::Outono,
        Season::Inverno,
    ] {
        field.push(
            (1..=7u8)
                .map(|o| crops::render_obstacle(o, season))
                .collect(),
        );
    }
    let (w, h, px) = sheet(&field, 3);
    write_png(&dir.join("crops.png"), w, h, &px)?;
    written.push("crops.png".into());
    // Closes a 6× para julgar o trabalho de pixel em si: parado (frente, direita, costas) e o
    // golpe de enxada (antecipação e impacto).
    let e = Extra {
        tier: 1,
        blink: false,
    };
    let close = vec![
        vec![
            render_humanoid(&farmer, Clip::Idle, 0, 0, e),
            render_humanoid(&farmer, Clip::Idle, 0, 3, e),
            render_humanoid(&farmer, Clip::Idle, 0, 1, e),
        ],
        vec![
            render_humanoid(&farmer, Clip::Hoe, 2, 0, e),
            render_humanoid(&farmer, Clip::Hoe, 4, 0, e),
            render_humanoid(&farmer, Clip::Hoe, 4, 3, e),
        ],
    ];
    let (w, h, px) = sheet(&close, 6);
    write_png(&dir.join("farmer_closeup.png"), w, h, &px)?;
    written.push("farmer_closeup.png".into());
    Ok(written)
}

/// Testes de integração do pixel art: clipes completos, tempo de impacto e mãos na ferramenta.
#[cfg(test)]
mod tests {
    use super::*;

    /// Todo quadro de todo clipe, nas 4 direções, desenha um personagem de verdade (> 500 pixels
    /// opacos).
    #[test]
    fn every_clip_renders_in_every_direction() {
        let look = Look::farmer();
        for clip in Clip::ALL {
            for dir in 0..4u8 {
                for f in 0..clip.frames().len() as u8 {
                    let l = render_humanoid(
                        &look,
                        clip,
                        f,
                        dir,
                        Extra {
                            tier: 3,
                            blink: false,
                        },
                    );
                    assert!(
                        l.opaque_count() > 500,
                        "{clip:?} dir {dir} frame {f} is nearly empty"
                    );
                }
            }
        }
    }

    /// Nos golpes (enxada, machado, picareta, foice) o impacto chega entre 0,15 e 0,3 s (há uma
    /// antecipação visível, mas curta) e o clipe inteiro dura menos de 0,5 s.
    #[test]
    fn tool_impact_lands_after_a_visible_anticipation() {
        for clip in [Clip::Hoe, Clip::Axe, Clip::Pickaxe, Clip::Scythe] {
            let t = clip.impact_time();
            assert!((0.15..0.3).contains(&t), "{clip:?} impact at {t}");
            assert!(clip.duration() < 0.5, "{clip:?} too long");
        }
    }

    /// Na pose (antes da IK), a mão direita é exatamente o punho da ferramenta em todo quadro dos
    /// clipes de golpe e de pesca, e no golpe de enxada a mão sobe até a altura da cabeça
    /// (y > 30 px; o centro da cabeça fica em `HEAD_U` = 32,5) e desce perto do chão
    /// (y < 14 px).
    #[test]
    fn arms_follow_the_tool_through_the_swing() {
        // A mão direita fica no cabo em todo quadro de todo clipe de ferramenta.
        for clip in [
            Clip::Hoe,
            Clip::Axe,
            Clip::Pickaxe,
            Clip::Scythe,
            Clip::Cast,
            Clip::FishReel,
        ] {
            for f in 0..clip.frames().len() as u8 {
                let p = anim::pose(clip, f, 0, Extra::default());
                let t = p.tool.expect("tool clip without a tool");
                assert!((p.hand_r - t.grip).length() < 0.01);
            }
        }
        // E as mãos viajam de verdade: erguidas na altura da cabeça, depois embaixo, perto do
        // chão.
        let hi = anim::pose(Clip::Hoe, 2, 0, Extra::default());
        let lo = anim::pose(Clip::Hoe, 4, 0, Extra::default());
        assert!(hi.hand_r.y > 30.0 && lo.hand_r.y < 14.0);
    }
}

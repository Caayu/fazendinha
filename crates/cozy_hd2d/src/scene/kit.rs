//! Kit modular de props, reutilizado por todas as cenas: vegetação, mobiliário urbano, móveis
//! de interior e casas inteiras, todos gerados por código como malhas procedurais.
//!
//! # Como funciona
//!
//! Cada função `push_*` acrescenta os triângulos de um objeto a um `Kit`, que tem um
//! `MeshBuilder` por *família de material* (madeira fosca, verniz, vidro de janela, lampião,
//! brasa, copa com vento, grama com vento, céu de janela interna). Depois, `Kit::flush` despeja
//! cada família no `Batches` da cena (ver `scene/mod.rs`) e cada família vira uma malha: um mapa
//! com centenas de objetos sai em poucas entidades.
//!
//! As cores são **cores por vértice** em espaço linear sobre materiais brancos: o shader
//! multiplica a cor do material (branco = 1) pela cor do vértice, então uma única família de
//! material pinta qualquer número de objetos de cores diferentes. `c(r, g, b)` converte a cor
//! sRGB (a que se escolhe num seletor de cor) para linear, que é o espaço em que a GPU ilumina.
//!
//! # Coordenadas
//!
//! Tudo em unidades de mundo (1 = 1 tile; `X = tx`, `Z = ty`, chão em `Y = 0`, `Y` para cima).
//! A maioria das funções recebe o *centro* do tile (`tx + 0,5`); as que ocupam tiles inteiros
//! (`push_counter`, `push_bed`, `push_stove`, `push_trough`, `push_nest_box`, `push_rug`,
//! `push_fountain`) recebem o *canto* noroeste. As fachadas olham para o sul (`+Z`), que é de
//! onde a câmera olha.
//!
//! # Primitivas de `MeshBuilder` (em `meshes.rs`) e seu custo
//!
//! ```text
//! push_quad                 4 vértices, 2 triângulos; normal = (p1 − p0) × (p2 − p0)
//! push_box                  6 quads = 24 vértices, 12 triângulos (vértices não compartilhados:
//!                           cada face tem sua normal, sombreamento facetado); a base das
//!                           faces laterais é escurecida (oclusão ambiente falsa)
//! push_beam(a, b, t)        caixa de seção quadrada t orientada de a até b (24 vértices)
//! push_tapered_cylinder(n)  tronco de cone com n lados: 2(n+1) vértices + tampa (2n+1, só se
//!                           o raio do topo passa de 0,01); normais levemente inclinadas para
//!                           cima
//! push_foliage_lobe(R, S)   elipsoide em latitude/longitude, R anéis x S setores:
//!                           (R+1)(S+1) vértices, 2RS triângulos, com "calombos" senoidais
//! push_crown_puff           igual ao lobo, mas normal e cor misturadas com as da copa inteira
//! ```
//!
//! # Ordem dos vértices e faces visíveis
//!
//! A frente de um triângulo é o lado de onde seus vértices aparecem em sentido anti-horário
//! (regra da mão direita: a normal `(p1 − p0) × (p2 − p0)` aponta para a frente). Os materiais
//! padrão descartam o verso (`cull_mode` = trás). Por isso superfícies finas vistas dos dois
//! lados (toldo, bandeirolas) recebem dois quads com ordens opostas, e a grama e as flores usam
//! `meadow_foliage_wind`, que tem `cull_mode: None`.
//!
//! # Variação determinística
//!
//! Nada aqui usa um gerador aleatório com estado: a variação (tamanho, inclinação, cor, quais
//! tufos existem) vem de `hash2(x, z)` (`meshes.rs`), que devolve um valor em `0..1` como
//! `fract(sin(127,1x + 311,7z) · 43758,547)`, o clássico "hash de shader". A mesma posição dá
//! sempre o mesmo valor, então reconstruir uma cena produz exatamente a mesma geometria sem
//! guardar sementes.
//!
//! # Ordem sugerida de leitura
//!
//! `Kit`, `Kit::flush` e `append` → `grow_tree` (e `bare_crown`) → `push_meadow_tile` →
//! `push_shell` → `push_outdoor_tiles` e `push_shore`. O resto são variações do mesmo padrão.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use fazendinha_wasm::tiles;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::Game,
};

use super::{ground::HeightField, Batches, SceneMat};
use crate::{
    materials::SharedMaterials,
    meshes::{hash2, srgb_lin, MeshBuilder},
};

/// Cor de vértice neutra (branco opaco): mostra a cor do próprio material sem alteração.
pub const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Cor de vértice a partir de componentes sRGB em `0..1` (as de um seletor de cor), convertida
/// para linear; alfa 1.
pub fn c(r: f32, g: f32, b: f32) -> [f32; 4] {
    srgb_lin(r, g, b)
}

/// Escurece (`k < 1`) ou clareia (`k > 1`) uma cor linear, limitando cada canal a 1; o alfa não
/// muda. Usada para variar tons sem escolher cores novas.
pub fn shade(col: [f32; 4], k: f32) -> [f32; 4] {
    [
        (col[0] * k).min(1.0),
        (col[1] * k).min(1.0),
        (col[2] * k).min(1.0),
        col[3],
    ]
}

/// Acumulador de geometria com um `MeshBuilder` por família de material.
///
/// Uso típico: criar um `Kit` por prédio ou por grupo de props, chamar várias funções `push_*` e
/// terminar com `Kit::flush`. Para que um prédio possa ficar translúcido sozinho, ele precisa do
/// seu próprio `Kit`, finalizado com o seu grupo de oclusão (ver `town.rs`).
#[derive(Default)]
pub struct Kit {
    /// Madeira pintada fosca, reboco, pedra, tecido (`painted`; projeta sombra).
    pub solid: MeshBuilder,
    /// Verniz, vidro, metal (`painted_gloss`, menos rugoso; projeta sombra).
    pub gloss: MeshBuilder,
    /// Vidraças de fachada, que acendem à noite (`window_glow`; sem sombra).
    pub window: MeshBuilder,
    /// Vidro de lampião: sempre um pouco aceso, forte à noite (`lantern_glow`; sem sombra).
    pub lantern: MeshBuilder,
    /// Brasas, forja, cristais, tochas: emissivos coloridos pela cor do vértice
    /// (`ember_glow`; sem sombra).
    pub ember: MeshBuilder,
    /// Copas de árvore e arbustos que balançam ao vento (`tree_canopy_wind`; projeta sombra).
    pub canopy: MeshBuilder,
    /// Grama e flores que balançam ao vento (`meadow_foliage_wind`, sem descarte do verso; sem
    /// sombra).
    pub meadow: MeshBuilder,
    /// Vidraças vistas de dentro dos interiores: luz do dia clara de dia, azul profundo à noite
    /// (`window_indoor`; sem sombra).
    pub sky: MeshBuilder,
}

impl Kit {
    /// Despeja cada família não vazia no lote `"{name}_{família}"` de `b`, com o material
    /// compartilhado correspondente e o grupo de oclusão `group`.
    ///
    /// Consome o `Kit`. Até 8 lotes por chamada (um por família). Chamar `flush` duas vezes com o
    /// mesmo `name` e `group` acrescenta aos mesmos lotes, sem criar malhas novas (é o que
    /// `farm.rs` faz com um `Kit` por arbusto). Vidros, brilhos e grama vão para lotes sem
    /// sombra.
    pub fn flush(self, name: &str, b: &mut Batches, shared: &SharedMaterials, group: Option<u16>) {
        let parts = [
            (
                "solid",
                self.solid,
                SceneMat::Std(shared.painted.clone()),
                true,
            ),
            (
                "gloss",
                self.gloss,
                SceneMat::Std(shared.painted_gloss.clone()),
                true,
            ),
            (
                "window",
                self.window,
                SceneMat::Std(shared.window_glow.clone()),
                false,
            ),
            (
                "lantern",
                self.lantern,
                SceneMat::Std(shared.lantern_glow.clone()),
                false,
            ),
            (
                "ember",
                self.ember,
                SceneMat::Std(shared.ember_glow.clone()),
                false,
            ),
            (
                "canopy",
                self.canopy,
                SceneMat::Wind(shared.tree_canopy_wind.clone()),
                true,
            ),
            (
                "meadow",
                self.meadow,
                SceneMat::Wind(shared.meadow_foliage_wind.clone()),
                false,
            ),
            (
                "sky",
                self.sky,
                SceneMat::Std(shared.window_indoor.clone()),
                false,
            ),
        ];
        for (suffix, builder, mat, shadows) in parts {
            if builder.is_empty() {
                continue;
            }
            let key = format!("{name}_{suffix}");
            let target = if shadows {
                b.get(&key, &mat, group)
            } else {
                b.get_unshadowed(&key, &mat, group)
            };
            append(target, builder);
        }
    }
}

/// Concatena a geometria de `src` no fim de `dst`.
///
/// Os atributos (posição, normal, UV, cor) são simplesmente acrescentados; os índices de `src`
/// apontavam para os vértices de `src` a partir de 0, então cada um é deslocado por `base` (o
/// número de vértices que `dst` já tinha) para continuar apontando para o mesmo vértice.
/// Também usada por `actors.rs` para juntar props dinâmicos.
pub fn append(dst: &mut MeshBuilder, src: MeshBuilder) {
    let base = dst.positions.len() as u32;
    dst.positions.extend(src.positions);
    dst.normals.extend(src.normals);
    dst.uvs.extend(src.uvs);
    dst.colors.extend(src.colors);
    dst.indices
        .extend(src.indices.into_iter().map(|i| i + base));
}

// ---------------------------------------------------------------------------------------------
// Vegetação
// ---------------------------------------------------------------------------------------------

/// Paleta da copa para a estação: `(base, meio, topo)` do gradiente de cor da copa; `None`
/// mantém a paleta de primavera definida em `grow_tree`.
///
/// `hue` (0..0,08, sorteado por árvore com `hash2`) desloca levemente o verde para variar as
/// árvores vizinhas. No outono, árvores floríferas ou com `hue > 0,05` ficam vermelho-alaranjadas
/// e as outras amarelo-douradas. A paleta de inverno só é usada por quem chamar esta função no
/// inverno: `grow_tree` desenha galhos nus nessa estação antes de chegar aqui.
pub fn seasonal_canopy(
    season: Season,
    blossom: bool,
    hue: f32,
) -> Option<([f32; 4], [f32; 4], [f32; 4])> {
    match season {
        Season::Primavera => None,
        Season::Verao => Some((
            c(0.06, 0.26 + hue * 0.3, 0.15),
            c(0.12 + hue * 0.3, 0.46 + hue, 0.14),
            c(0.32 + hue, 0.70, 0.20),
        )),
        Season::Outono => {
            if blossom || hue > 0.05 {
                Some((c(0.46, 0.14, 0.08), c(0.86, 0.36, 0.12), c(1.0, 0.70, 0.26)))
            } else {
                Some((
                    c(0.36, 0.16, 0.05),
                    c(0.80, 0.46, 0.10),
                    c(0.97, 0.72, 0.22),
                ))
            }
        }
        Season::Inverno => Some((c(0.16, 0.26, 0.26), c(0.34, 0.46, 0.44), c(0.93, 0.96, 1.0))),
    }
}

/// Árvore de folhas largas num `Kit` (tronco em `solid`, copa em `canopy`, frutos em `gloss`).
///
/// `(x, z)` é o centro do tile, `base_y` a altura do chão ali (unidades de mundo). `seed` decide
/// as variações da copa; uma em cada 9 sementes inteiras (`seed % 9 == 0`) dá árvore florida.
/// Usada por `push_outdoor_tiles` (vila e montanha).
pub fn push_tree(kit: &mut Kit, x: f32, z: f32, base_y: f32, season: Season, seed: f32) {
    let blossom = (seed as i32).rem_euclid(9) == 0;
    grow_tree(
        &mut kit.solid,
        &mut kit.canopy,
        &mut kit.gloss,
        x,
        z,
        base_y,
        season,
        seed,
        blossom,
    );
}

/// Árvore de folhas largas usada em todos os mapas externos: tronco com raízes aparentes, galhos
/// em forquilha e uma copa "cúmulo" de vários tufos em volta de um núcleo.
///
/// Recebe três builders separados (tronco, copa, frutos) porque a fazenda guarda troncos e copas
/// em malhas próprias. `(x, z)` = centro do tile, `base_y` = chão ali, `seed` = variação da copa,
/// `blossom` = árvore florida (rosa na primavera).
///
/// Algoritmo (tudo escalado por `scale`):
///
/// ```text
/// 1. desloca (x, z) até ±0,12 por hash: fileiras de árvores não ficam alinhadas
/// 2. scale ∈ [0,88; 1,22] por hash; altura do tronco = 1,6·scale
/// 3. tronco: cone de 9 lados, raio 0,25 → 0,13, começando 0,08 abaixo do chão
/// 4. raízes: 4 vigas a ~90° (1,571 rad = π/2) + giro aleatório até 1,2 rad
/// 5. inverno: galhos nus com neve (bare_crown) e termina
/// 6. 3 galhos em forquilha subindo para dentro da copa
/// 7. paleta: da estação ou a de primavera (rosa se florida, verde com `hue` senão)
/// 8. copa: núcleo + anel baixo de 8 tufos + anel alto de 5 + 1 no topo = 15 tufos
/// 9. frutos (verão/outono, árvores não floridas com hash > 0,62): 9 bolinhas
/// ```
///
/// Iluminação "pintada" da copa: cada tufo usa `push_crown_puff`, que mistura a própria normal
/// com a normal do elipsoide da copa inteira (`crown_c`, `crown_r`); assim os tufos se iluminam
/// como um único volume macio. Além disso cada tufo recebe um fator de claridade:
///
/// ```text
/// lit = clamp(0,97 + 0,04·(dir · sol) + 0,05·clamp(off.y/scale, −0,4, 0,8) + ruído ±0,03,
///             0,9, 1,04)
/// ```
///
/// em que `dir` é a direção horizontal do tufo a partir do centro e `sol = (0,12, 0, 1)`
/// normalizado (o sol fica ao sul, do lado da câmera, um pouco a leste). Tufos do lado do sol e
/// do alto ficam mais claros; os de baixo e de trás, mais escuros: lê-se volume e oclusão
/// ambiente. Os frutos se espalham com passo angular de 2,39 rad, quase o ângulo de ouro
/// (≈ 137,5°), que distribui pontos ao redor de um círculo sem formar fileiras.
///
/// Tamanho: cada tufo tem 6 anéis x 10 setores = 77 vértices; a copa soma 15 x 77 = 1.155
/// vértices e a árvore folhosa inteira cerca de 1.360 (mais 252 se tiver frutos).
#[allow(clippy::too_many_arguments)]
pub fn grow_tree(
    trunk: &mut MeshBuilder,
    crown: &mut MeshBuilder,
    fruit: &mut MeshBuilder,
    x: f32,
    z: f32,
    base_y: f32,
    season: Season,
    seed: f32,
    blossom: bool,
) {
    let jx = (hash2(x, z) - 0.5) * 0.24;
    let jz = (hash2(z, x) - 0.5) * 0.24;
    let x = x + jx;
    let z = z + jz;
    // Fator de tamanho da árvore, 0,88..1,22.
    let scale = 0.88 + hash2(x * 2.1, z * 1.7) * 0.34;
    let trunk_h = 1.6 * scale;
    let bark_dark = c(0.30, 0.19, 0.13);
    let bark_warm = c(0.50, 0.33, 0.21);
    trunk.push_tapered_cylinder(
        Vec3::new(x, base_y - 0.08, z),
        trunk_h,
        0.25 * scale,
        0.13 * scale,
        9,
        bark_dark,
        bark_warm,
    );
    // Raízes: 4 vigas do tronco (a 0,2 de altura) até o chão, em ângulos de ~90°.
    for i in 0..4 {
        let a = i as f32 * 1.571 + hash2(x * 1.9, z) * 1.2;
        trunk.push_beam(
            Vec3::new(x, base_y + 0.2 * scale, z),
            Vec3::new(
                x + a.cos() * 0.4 * scale,
                base_y - 0.03,
                z + a.sin() * 0.34 * scale,
            ),
            0.085 * scale,
            bark_dark,
        );
    }
    if season == Season::Inverno {
        // Árvores de folhas largas são caducifólias: galhos nus com neve no inverno (D-29).
        bare_crown(
            trunk,
            Vec3::new(x, base_y, z),
            trunk_h,
            scale,
            seed,
            bark_dark,
            bark_warm,
        );
        return;
    }
    // Galhos em forquilha entrando na copa: (deslocamento x, deslocamento z, fração da altura
    // do tronco onde nascem); cada um sobe mais 0,42 da altura do tronco.
    for (dx, dz, k) in [
        (-0.46f32, -0.16f32, 0.70f32),
        (0.44, 0.2, 0.76),
        (0.06, -0.42, 0.82),
    ] {
        trunk.push_beam(
            Vec3::new(x, base_y + trunk_h * k, z),
            Vec3::new(
                x + dx * scale,
                base_y + trunk_h * (k + 0.42),
                z + dz * scale,
            ),
            0.10 * scale,
            bark_warm,
        );
    }
    // Deslocamento de matiz da árvore, 0..0,08.
    let hue = hash2(x * 5.3, z * 3.9) * 0.08;
    // Cores base / meio / topo do gradiente vertical da copa.
    let (cb, cm, ct) = seasonal_canopy(season, blossom, hue).unwrap_or(if blossom {
        (
            c(0.68, 0.38, 0.54),
            c(0.95, 0.64, 0.76),
            c(1.00, 0.86, 0.90),
        )
    } else {
        (
            c(0.07, 0.27 + hue * 0.5, 0.18),
            c(0.16 + hue * 0.4, 0.52 + hue, 0.18),
            c(0.46 + hue, 0.80, 0.26),
        )
    });
    // Altura do centro da copa: meio tile (escalado) acima do topo do tronco.
    let cy = base_y + trunk_h + 0.5 * scale;
    let center = Vec3::new(x, cy, z);
    // O volume da copa inteira: cada tufo é iluminado e sombreado como parte dele (copa macia,
    // sem bolas separadas), com um pouco da própria redondeza para o detalhe de "tufo".
    let crown_c = center + Vec3::Y * 0.36 * scale;
    // Semi-eixos do elipsoide da copa: mais largo que alto.
    let crown_r = Vec3::new(1.28, 0.92, 1.18) * scale;
    // Massa central (mais escura, quase toda escondida pelos tufos da borda).
    crown.push_crown_puff(
        center + Vec3::Y * 0.12 * scale,
        Vec3::new(0.92, 0.74, 0.86) * scale,
        6,
        10,
        crown_c,
        crown_r,
        (shade(cb, 0.85), shade(cm, 0.85), cm),
        seed,
    );
    // Tufos da borda: um anel baixo e um alto, defasados para a silhueta ficar irregular.
    // O sol fica ao sul do vale (do lado da câmera), indo de leste para oeste.
    let sun = Vec3::new(0.12, 0.0, 1.0).normalize();
    // Closure que emite um tufo: `off` = deslocamento a partir do centro, `r` = raio relativo,
    // `i` = índice (entra no ruído de claridade e na semente do tufo).
    let mut puff = |off: Vec3, r: f32, i: usize| {
        let dir = Vec3::new(off.x, 0.0, off.z).normalize_or_zero();
        // Pequenas variações de claridade por tufo mantêm os tufos legíveis sob o sombreamento
        // compartilhado.
        let lit = (0.97
            + 0.04 * dir.dot(sun)
            + 0.05 * (off.y / scale).clamp(-0.4, 0.8)
            + (hash2(seed, i as f32) - 0.5) * 0.06)
            .clamp(0.9, 1.04);
        // Semi-eixos do tufo: achatado 16% na vertical.
        let rr = Vec3::new(r, r * 0.84, r) * scale;
        crown.push_crown_puff(
            center + off,
            rr,
            6,
            10,
            crown_c,
            crown_r,
            (shade(cb, lit * 0.95), shade(cm, lit), shade(ct, lit)),
            seed * 1.3 + i as f32 * 2.7,
        );
    };
    // Anel baixo: 8 tufos igualmente espaçados (TAU/8), raio 0,78..0,94, achatado 10% em Z.
    let n_low = 8;
    for i in 0..n_low {
        let a = i as f32 / n_low as f32 * TAU + hash2(seed, x) * 0.8;
        let rad = (0.78 + hash2(a, seed) * 0.16) * scale;
        let off = Vec3::new(
            a.cos() * rad,
            -0.08 * scale + hash2(seed, a) * 0.16 * scale,
            a.sin() * rad * 0.9,
        );
        puff(off, 0.44 + hash2(a * 3.1, seed) * 0.12, i);
    }
    // Anel alto: 5 tufos mais perto do eixo (raio 0,46) e 0,52..0,64 acima do centro.
    let n_high = 5;
    for i in 0..n_high {
        let a = i as f32 / n_high as f32 * TAU + 0.6 + hash2(x, seed) * 0.6;
        let rad = 0.46 * scale;
        let off = Vec3::new(
            a.cos() * rad,
            0.52 * scale + hash2(a, x) * 0.12 * scale,
            a.sin() * rad * 0.9,
        );
        puff(off, 0.42 + hash2(seed, a * 1.7) * 0.1, n_low + i);
    }
    // Tufo do topo.
    puff(Vec3::new(0.05, 0.86, 0.0) * scale, 0.42, n_low + n_high);
    // Frutos em algumas árvores no verão e no outono: maçãs vermelhas ou peras douradas nos tufos
    // de fora (3 alturas, passo angular de ~ângulo de ouro).
    let fruiting = !blossom
        && hash2(seed * 0.37, x) > 0.62
        && matches!(season, Season::Verao | Season::Outono);
    if fruiting {
        let col = if hash2(z, seed) > 0.5 {
            c(0.86, 0.16, 0.14)
        } else {
            c(0.96, 0.74, 0.22)
        };
        for i in 0..9 {
            let a = i as f32 * 2.39 + seed;
            let y = -0.1 + (i % 3) as f32 * 0.32;
            let p = center
                + Vec3::new(
                    a.cos() * 0.98 * scale,
                    y * scale,
                    a.sin() * 0.9 * scale + 0.08,
                );
            fruit.push_foliage_lobe(
                p,
                Vec3::splat(0.075),
                3,
                6,
                shade(col, 0.7),
                col,
                shade(col, 1.25),
                a,
            );
        }
    }
}

/// Copa de inverno de uma árvore caducifólia: um galho-guia e cinco galhos abrindo para cima e
/// para fora, cada um terminando em gravetos, com neve sobre os galhos e nas forquilhas.
///
/// `base` = pé do tronco, `trunk_h` = altura do tronco, `scale` e `seed` como em `grow_tree`.
/// Tudo vai para o builder do tronco (madeira e neve são o mesmo material fosco, só a cor muda).
///
/// ```text
/// galho i (5 no total):
///   ângulo a = i·TAU/5 + giro por hash (até 1,3 rad)
///   nasce a 62%, 74% ou 86% da altura do tronco (k = 0,62 + 0,12·(i mod 3))
///   alcance 0,70..1,00 e subida 0,62..0,98 (por hash, escalados)
///   neve: viga fina 0,045 acima do galho, do primeiro quarto até a ponta
///   3 gravetos em leque de ±0,62 rad (~35°) a partir da ponta
///   tufo de neve na forquilha
/// ```
///
/// Tem menos vértices que uma copa folhosa: cerca de 790 contra os 1.155 dos tufos.
fn bare_crown(
    trunk: &mut MeshBuilder,
    base: Vec3,
    trunk_h: f32,
    scale: f32,
    seed: f32,
    bark_dark: [f32; 4],
    bark_warm: [f32; 4],
) {
    let snow = c(0.94, 0.96, 1.0);
    let snow_shade = c(0.74, 0.80, 0.90);
    let twig = shade(bark_dark, 1.25);
    let top = base + Vec3::Y * trunk_h;
    trunk.push_beam(
        top - Vec3::Y * 0.12,
        top + Vec3::new(0.04, 0.78, -0.02) * scale,
        0.09 * scale,
        bark_warm,
    );
    trunk.push_foliage_lobe(
        top + Vec3::new(0.04, 0.80, -0.02) * scale,
        Vec3::new(0.10, 0.05, 0.10) * scale,
        3,
        6,
        snow_shade,
        snow,
        snow,
        seed,
    );
    let n = 5;
    for i in 0..n {
        let a = i as f32 / n as f32 * TAU + hash2(seed, base.x) * 1.3;
        let k = 0.62 + 0.12 * (i % 3) as f32;
        let start = base + Vec3::Y * (trunk_h * k);
        let reach = (0.70 + hash2(a, seed) * 0.30) * scale;
        let rise = (0.62 + hash2(seed, a) * 0.36) * scale;
        let end = start + Vec3::new(a.cos() * reach, rise, a.sin() * reach * 0.9);
        trunk.push_beam(start, end, 0.08 * scale, bark_warm);
        // Neve ao longo do lado de cima do galho.
        let lift = Vec3::Y * 0.045 * scale;
        trunk.push_beam(
            start + lift + (end - start) * 0.25,
            end + lift,
            0.05 * scale,
            snow,
        );
        // Gravetos abrindo em leque a partir da ponta do galho.
        for j in 0..3 {
            let b = a + (j as f32 - 1.0) * 0.62 + (hash2(a, j as f32) - 0.5) * 0.3;
            let tip =
                end + Vec3::new(b.cos() * 0.34, 0.26 + 0.10 * j as f32, b.sin() * 0.30) * scale;
            trunk.push_beam(end, tip, 0.032 * scale, twig);
        }
        // Um tufo de neve preso na forquilha.
        trunk.push_foliage_lobe(
            end + Vec3::Y * 0.03 * scale,
            Vec3::new(0.11, 0.055, 0.11) * scale,
            3,
            6,
            snow_shade,
            snow,
            snow,
            seed + i as f32,
        );
    }
}

/// Pinheiro num `Kit` (tronco em `solid`, cones em `canopy`): cones de folhagem empilhados.
///
/// Usado pela montanha (falésias e `push_outdoor_tiles`) e pelas árvores de cenário da vila.
pub fn push_pine(kit: &mut Kit, x: f32, z: f32, base_y: f32, season: Season) {
    grow_pine(&mut kit.solid, &mut kit.canopy, x, z, base_y, season);
}

/// Pinheiro em builders separados de tronco e copa (a fazenda guarda suas árvores em malhas
/// próprias).
///
/// Perene: as agulhas ficam verde-escuras o ano todo; só a carga de neve muda. Geometria:
///
/// ```text
/// s ∈ [0,90; 1,25] por hash
/// tronco: cone de 6 lados, altura 1,0·s, raio 0,17·s → 0,10·s
/// 4 cones de copa, i = 0..3:
///   base em y = base_y + 0,7·s + 0,62·s·i   (altura de cada cone 0,95·s > passo 0,62·s,
///                                            então os andares se sobrepõem)
///   raio da base (1,05 − 0,22·i)·s, ponta 0,04, 9 lados
///   cor de baixo `lo` (escura) → de cima `hi` (clara; branca de neve no inverno), um pouco
///   mais clara a cada andar
/// ```
pub fn grow_pine(
    trunk: &mut MeshBuilder,
    crown: &mut MeshBuilder,
    x: f32,
    z: f32,
    base_y: f32,
    season: Season,
) {
    // Fator de tamanho do pinheiro.
    let s = 0.9 + hash2(x, z) * 0.35;
    trunk.push_tapered_cylinder(
        Vec3::new(x, base_y - 0.05, z),
        1.0 * s,
        0.17 * s,
        0.10 * s,
        6,
        c(0.30, 0.19, 0.12),
        c(0.42, 0.28, 0.18),
    );
    let (lo, hi) = match season {
        // Perene: agulhas escuras sob uma carga de neve.
        Season::Inverno => (c(0.05, 0.20, 0.12), c(0.92, 0.95, 1.0)),
        Season::Outono => (c(0.07, 0.22, 0.14), c(0.30, 0.50, 0.24)),
        _ => (c(0.05, 0.24, 0.14), c(0.22, 0.52, 0.26)),
    };
    for i in 0..4 {
        let y = base_y + 0.7 * s + i as f32 * 0.62 * s;
        let r = (1.05 - i as f32 * 0.22) * s;
        crown.push_tapered_cylinder(
            Vec3::new(x, y, z),
            0.95 * s,
            r,
            0.04,
            9,
            lo,
            shade(hi, 0.9 + i as f32 * 0.05),
        );
    }
}

/// Arbusto redondo de frutinhas (`tiles::BERRY_BUSH`, 19), centrado em `(x, z)`.
///
/// Três lobos de folhagem (5 anéis x 8 setores, 54 vértices cada) em `canopy` e, fora do
/// inverno, 7 frutinhas (cubos de 0,09) em `gloss`, espalhadas com passo angular de 2,4 rad:
/// azuis no verão (mirtilo), vermelhas nas outras estações. No inverno é um arbusto perene sob
/// neve.
pub fn push_bush(kit: &mut Kit, x: f32, z: f32, season: Season) {
    let (cb, cm, ct) = match season {
        Season::Outono => (
            c(0.32, 0.18, 0.06),
            c(0.70, 0.42, 0.12),
            c(0.95, 0.66, 0.22),
        ),
        // Arbustos perenes: continuam verdes sob a neve.
        Season::Inverno => (c(0.05, 0.20, 0.11), c(0.14, 0.34, 0.18), c(0.90, 0.94, 1.0)),
        _ => (
            c(0.07, 0.28, 0.13),
            c(0.16, 0.50, 0.18),
            c(0.40, 0.74, 0.26),
        ),
    };
    // (deslocamento x, deslocamento z, raio): um lobo central grande e dois menores ao lado.
    for (i, (ox, oz, r)) in [(0.0, 0.0, 0.46), (-0.26, 0.12, 0.32), (0.27, 0.10, 0.30)]
        .into_iter()
        .enumerate()
    {
        kit.canopy.push_foliage_lobe(
            Vec3::new(x + ox, 0.34, z + oz),
            Vec3::new(r, r * 0.82, r),
            5,
            8,
            cb,
            cm,
            ct,
            x * 2.0 + i as f32,
        );
    }
    if season != Season::Inverno {
        for i in 0..7 {
            let a = i as f32 * 2.4 + x;
            let p = Vec3::new(
                x + a.cos() * 0.38,
                0.30 + (i % 3) as f32 * 0.15,
                z + 0.22 + a.sin() * 0.16,
            );
            let berry = if season == Season::Verao {
                c(0.30, 0.22, 0.78)
            } else {
                c(0.86, 0.14, 0.22)
            };
            kit.gloss
                .push_box(p - Vec3::splat(0.045), p + Vec3::splat(0.045), berry);
        }
    }
}

/// Tufos de grama e flores do campo num tile (ignora o que não for grama aberta).
///
/// Tiles de arbusto (`tiles::BERRY_BUSH`, 19) são props sólidos: ficam só com uma franja rala de
/// folhas curtas em volta, para nenhuma grama ou flor atravessar a folhagem. Na fazenda, canteiros
/// arados ou plantados (`FarmPlot::tilled`, `has_crop`) não ganham grama. Fora dos limites do
/// mapa todo tile conta como grama.
///
/// Quem chama: `farm.rs` e `push_outdoor_tiles` para a faixa fora do mapa (1 tufo por tile) e
/// `actors::sync_meadow` para a grama dentro do mapa, reconstruída por blocos de 8 x 8 tiles
/// quando o solo muda (`tufts` = 4 no desktop, 2 na web, de `GraphicsProfile`).
///
/// Algoritmo, para cada tufo `k` em `0..tufts`:
///
/// ```text
/// s1, s2 = hash2 do (tile, k)                  dois números em 0..1 por tufo
/// s1 > 0,62 -> sem tufo                         (~38% somem: densidade irregular)
/// posição (gx, gz) em [0,12; 0,88] do tile      longe das bordas
/// pula: perto do centro de um arbusto (< 0,36) ou chão abaixo de −0,05 (barranco/água)
/// altura: 0,24..0,46 (0,14..0,24 no inverno e em volta de arbustos)
/// 3 folhas a 120° (TAU/3), giradas por s1·TAU; cada folha é UM triângulo:
///     base: dois pontos a ±0,055 do centro, na direção da folha
///     ponta: centro + altura, inclinada 0,09 na direção (ângulo + 0,7 rad)
/// flor (fora do inverno e de arbustos, quando ⌊100·s1⌋ é múltiplo de 5, ~1 em 5):
///     quadradinho de 0,13 x 0,13 logo acima do tufo, cor entre 4 por (|tx| + |ty| + k) mod 4
/// ```
///
/// Detalhes de malha: a normal de cada folha é fixa, `(0; 0,92; 0,38)`, inclinada para o sul
/// (para a câmera): todas as folhas são iluminadas como uma superfície virada para cima e para
/// frente, qualquer que seja a direção em que apontam. A cor vai do escuro na base ao claro na
/// ponta e a GPU interpola entre os vértices. O material `meadow_foliage_wind` não descarta o
/// verso (`cull_mode: None`), então a ordem dos vértices não afeta a visibilidade; o quadradinho
/// da flor passa a normal `+Y` explicitamente. Custo: 9 vértices por tufo (+4 com flor).
#[allow(clippy::too_many_arguments)]
pub fn push_meadow_tile(
    m: &mut MeshBuilder,
    game: &Game,
    map: MapId,
    field: &HeightField,
    tx: i32,
    ty: i32,
    tufts: u32,
    season: Season,
) {
    let (w, h) = game.map_dims(map);
    let in_bounds = tx >= 0 && ty >= 0 && tx < w as i32 && ty < h as i32;
    let bush_tile = in_bounds && game.get_tile(map, tx, ty) == tiles::BERRY_BUSH;
    if in_bounds {
        let t = game.get_tile(map, tx, ty);
        if t != tiles::GRASS && t != tiles::BERRY_BUSH {
            return;
        }
        if map == MapId::Farm {
            let plot = game.farm_plots[ty as usize * w + tx as usize];
            if plot.tilled || plot.has_crop {
                return;
            }
        }
    }
    let count = tufts;
    // Cor da base das folhas (linear) e da ponta (componentes sRGB; o vermelho da ponta ainda
    // ganha variação por tufo antes da conversão).
    let (bot_c, top_base) = match season {
        Season::Verao => (c(0.10, 0.32, 0.10), [0.40, 0.68, 0.18]),
        Season::Outono => (c(0.30, 0.24, 0.08), [0.82, 0.60, 0.20]),
        Season::Inverno => (c(0.30, 0.36, 0.36), [0.86, 0.90, 0.94]),
        Season::Primavera => (c(0.11, 0.36, 0.12), [0.36, 0.72, 0.20]),
    };
    for k in 0..count {
        let s1 = hash2(tx as f32 * 13.7 + k as f32 * 7.1, ty as f32 * 9.3);
        let s2 = hash2(ty as f32 * 17.3 + k as f32 * 5.9, tx as f32 * 11.1);
        if s1 > 0.62 {
            continue;
        }
        let gx = tx as f32 + 0.12 + s1 * 0.76;
        let gz = ty as f32 + 0.12 + s2 * 0.76;
        if bush_tile && Vec2::new(gx - tx as f32 - 0.5, gz - ty as f32 - 0.5).length() < 0.36 {
            continue;
        }
        let gy = field.height(gx, gz);
        if gy < -0.05 {
            continue;
        }
        let hgt = if season == Season::Inverno || bush_tile {
            0.14 + s2 * 0.10
        } else {
            0.24 + s2 * 0.22
        };
        let top_c = c(top_base[0] + s1 * 0.14, top_base[1], top_base[2]);
        for blade in 0..3 {
            // Direção da folha no plano XZ, em radianos.
            let ang = s1 * TAU + blade as f32 * (TAU / 3.0);
            // Meia largura da base (0,055) ao longo dessa direção.
            let (dx, dz) = (ang.cos() * 0.055, ang.sin() * 0.055);
            // Inclinação da ponta: 0,09 numa direção girada 0,7 rad (~40°) da folha.
            let lean = Vec3::new((ang + 0.7).cos() * 0.09, 0.0, (ang + 0.7).sin() * 0.09);
            let p0 = Vec3::new(gx - dx, gy, gz - dz);
            let p1 = Vec3::new(gx + dx, gy, gz + dz);
            let tip = Vec3::new(gx, gy + hgt, gz) + lean;
            // Índice do primeiro vértice desta folha: os três índices abaixo são relativos a ele.
            let idx = m.positions.len() as u32;
            let n = [0.0, 0.92, 0.38];
            m.positions
                .extend_from_slice(&[p0.to_array(), p1.to_array(), tip.to_array()]);
            m.normals.extend_from_slice(&[n, n, n]);
            m.uvs
                .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]]);
            m.colors.extend_from_slice(&[bot_c, bot_c, top_c]);
            m.indices.extend_from_slice(&[idx, idx + 1, idx + 2]);
        }
        let blooms =
            season != Season::Inverno && !bush_tile && ((s1 * 100.0) as u32).is_multiple_of(5);
        if blooms {
            let petal = match (tx.unsigned_abs() + ty.unsigned_abs() + k) % 4 {
                0 => c(1.00, 0.96, 0.88),
                1 => c(1.00, 0.82, 0.24),
                2 => c(0.98, 0.58, 0.72),
                _ => c(0.68, 0.72, 0.98),
            };
            let fc = Vec3::new(gx, gy + hgt + 0.03, gz);
            let r = 0.065;
            m.push_quad_with_normal(
                fc + Vec3::new(-r, 0.01, -r),
                fc + Vec3::new(r, 0.01, -r),
                fc + Vec3::new(r, 0.02, r),
                fc + Vec3::new(-r, 0.02, r),
                Vec3::Y,
                petal,
            );
        }
    }
}

/// Pedregulho com musgo: uma rocha principal, uma menor encostada e um seixo, com o topo verde
/// de musgo (branco de neve no inverno).
///
/// Três lobos de folhagem reaproveitados como pedra (em `solid`, material fosco): o gradiente de
/// cor do lobo (base escura → topo claro) é o que pinta o musgo no alto. `size` escala tudo
/// (1,0 ≈ um tile). Usado na fazenda (onde o tile `tiles::LOG_PILE` é desenhado como
/// pedregulho), nas margens do rio da vila e na nascente da montanha.
pub fn push_boulder(kit: &mut Kit, x: f32, z: f32, size: f32, season: Season) {
    let top = if season == Season::Inverno {
        c(0.90, 0.93, 0.98)
    } else {
        c(0.38, 0.58, 0.30)
    };
    let (lo, mid) = (c(0.36, 0.37, 0.40), c(0.56, 0.57, 0.56));
    let seed = x * 2.3 + z;
    kit.solid.push_foliage_lobe(
        Vec3::new(x, 0.2 * size, z),
        Vec3::new(0.48, 0.34, 0.40) * size,
        5,
        8,
        lo,
        mid,
        top,
        seed,
    );
    let ox = (hash2(x, z) - 0.5) * 0.5;
    kit.solid.push_foliage_lobe(
        Vec3::new(x + 0.42 * size + ox * 0.2, 0.1 * size, z + 0.18 * size),
        Vec3::new(0.24, 0.18, 0.22) * size,
        4,
        7,
        lo,
        mid,
        shade(mid, 1.1),
        seed + 3.0,
    );
    kit.solid.push_foliage_lobe(
        Vec3::new(x - 0.38 * size, 0.06 * size, z + 0.26 * size),
        Vec3::new(0.13, 0.09, 0.12) * size,
        3,
        6,
        lo,
        mid,
        mid,
        seed + 5.0,
    );
}

// ---------------------------------------------------------------------------------------------
// Mobiliário urbano
// ---------------------------------------------------------------------------------------------

/// Poste de ferro com lanterna (`tiles::STREETLAMP`, 14); devolve a posição da lâmpada.
///
/// Peças: base de pedra, haste fina (`gloss`, 1,85 de altura), braço de 0,34 para o sul,
/// lanterna (`lantern`, que brilha) e chapéu. Quem chama cria a luz noturna na posição
/// devolvida, `(x; 1,85; z + 0,35)`, dentro da lanterna.
pub fn push_streetlamp(kit: &mut Kit, x: f32, z: f32) -> Vec3 {
    kit.solid.push_tapered_cylinder(
        Vec3::new(x, 0.0, z),
        0.32,
        0.18,
        0.13,
        8,
        c(0.55, 0.55, 0.58),
        c(0.72, 0.72, 0.74),
    );
    kit.gloss.push_tapered_cylinder(
        Vec3::new(x, 0.30, z),
        1.85,
        0.06,
        0.045,
        8,
        c(0.16, 0.18, 0.21),
        c(0.22, 0.24, 0.27),
    );
    kit.gloss.push_beam(
        Vec3::new(x, 2.08, z),
        Vec3::new(x, 2.08, z + 0.34),
        0.05,
        c(0.18, 0.20, 0.23),
    );
    kit.lantern.push_box(
        Vec3::new(x - 0.11, 1.76, z + 0.23),
        Vec3::new(x + 0.11, 2.02, z + 0.45),
        WHITE,
    );
    kit.gloss.push_tapered_cylinder(
        Vec3::new(x, 2.02, z + 0.34),
        0.14,
        0.16,
        0.02,
        6,
        c(0.18, 0.20, 0.23),
        c(0.22, 0.24, 0.27),
    );
    Vec3::new(x, 1.85, z + 0.35)
}

/// Banco de ripas de madeira virado para o sul (`tiles::BENCH`, 27), centrado em `(x, z)`.
///
/// Dois pés de ferro (com apoio do encosto), 3 ripas de assento a 0,40..0,45 de altura e 2 ripas
/// de encosto do lado norte; 1 tile de largura.
pub fn push_bench(kit: &mut Kit, x: f32, z: f32) {
    let wood = c(0.62, 0.42, 0.25);
    let iron = c(0.20, 0.21, 0.24);
    for sx in [-0.40, 0.40] {
        kit.gloss.push_box(
            Vec3::new(x + sx - 0.04, 0.0, z - 0.18),
            Vec3::new(x + sx + 0.04, 0.42, z + 0.18),
            iron,
        );
        kit.gloss.push_box(
            Vec3::new(x + sx - 0.04, 0.42, z - 0.22),
            Vec3::new(x + sx + 0.04, 0.82, z - 0.16),
            iron,
        );
    }
    for i in 0..3 {
        let zz = z - 0.16 + i as f32 * 0.12;
        kit.solid.push_box(
            Vec3::new(x - 0.50, 0.40, zz),
            Vec3::new(x + 0.50, 0.45, zz + 0.10),
            shade(wood, 0.95 + i as f32 * 0.04),
        );
    }
    for i in 0..2 {
        let y = 0.56 + i as f32 * 0.13;
        kit.solid.push_box(
            Vec3::new(x - 0.50, y, z - 0.23),
            Vec3::new(x + 0.50, y + 0.09, z - 0.19),
            wood,
        );
    }
}

/// Canteiro de flores rente ao chão (`tiles::FLOWERBED`, 9, nos mapas externos).
///
/// O núcleo deixa o jogador atravessá-lo, então não tem borda elevada: só folhas baixas e
/// flores. Fora do inverno: 10 flores em posições por hash dentro de ±0,40 do centro, cada uma
/// com cabeça (lobo em `canopy`) e caule (viga em `meadow`, que balança); cor da paleta da
/// estação escolhida por `(seed + i) mod 5`. No inverno: 5 montinhos de neve em círculo.
/// (Nos interiores o mesmo id vira vaso; ver `interior.rs`.)
pub fn push_flowerbed(kit: &mut Kit, x: f32, z: f32, season: Season, seed: u32) {
    if season == Season::Inverno {
        for i in 0..5 {
            let a = i as f32 * 1.26 + seed as f32;
            kit.canopy.push_foliage_lobe(
                Vec3::new(x + a.cos() * 0.28, 0.06, z + a.sin() * 0.28),
                Vec3::new(0.14, 0.08, 0.14),
                3,
                6,
                c(0.22, 0.30, 0.28),
                c(0.60, 0.68, 0.66),
                c(0.94, 0.96, 1.0),
                x + a,
            );
        }
        return;
    }
    let palette = match season {
        Season::Outono => [
            c(0.96, 0.56, 0.20),
            c(0.86, 0.30, 0.22),
            c(1.0, 0.80, 0.30),
            c(0.70, 0.36, 0.50),
            c(0.98, 0.92, 0.70),
        ],
        _ => [
            c(0.98, 0.52, 0.68),
            c(1.0, 0.86, 0.34),
            c(0.80, 0.64, 0.98),
            c(1.0, 0.97, 0.90),
            c(0.96, 0.40, 0.32),
        ],
    };
    for i in 0..10 {
        let s1 = hash2(x * 3.1 + i as f32, z * 1.3);
        let s2 = hash2(z * 2.7 + i as f32 * 1.7, x * 0.9);
        let fx = x - 0.40 + s1 * 0.80;
        let fz = z - 0.40 + s2 * 0.80;
        let top = palette[(seed as usize + i) % palette.len()];
        let hgt = 0.14 + s2 * 0.12;
        kit.canopy.push_foliage_lobe(
            Vec3::new(fx, hgt, fz),
            Vec3::new(0.11, 0.09, 0.11),
            4,
            6,
            c(0.14, 0.42, 0.16),
            c(0.26, 0.62, 0.22),
            top,
            fx * 3.1 + fz,
        );
        kit.meadow.push_beam(
            Vec3::new(fx, 0.0, fz),
            Vec3::new(fx, hgt, fz),
            0.02,
            c(0.20, 0.50, 0.18),
        );
    }
}

/// Floreira de pedra com um arbusto podado (`tiles::RAISED_PLANTER`, 30).
///
/// Caixa de pedra de 0,52 de altura, borda saliente e um lobo de folhagem redondo (perene: verde
/// o ano todo, com neve no inverno).
pub fn push_planter(kit: &mut Kit, x: f32, z: f32, season: Season) {
    let stone = c(0.78, 0.74, 0.68);
    kit.solid.push_box(
        Vec3::new(x - 0.44, 0.0, z - 0.44),
        Vec3::new(x + 0.44, 0.52, z + 0.44),
        stone,
    );
    kit.solid.push_box(
        Vec3::new(x - 0.48, 0.48, z - 0.48),
        Vec3::new(x + 0.48, 0.58, z + 0.48),
        shade(stone, 1.08),
    );
    // Perene podado: verde o ano todo, com neve por cima no inverno.
    let (cb, cm, ct) = match season {
        Season::Inverno => (c(0.05, 0.22, 0.12), c(0.14, 0.36, 0.18), c(0.90, 0.94, 1.0)),
        Season::Outono => (
            c(0.07, 0.26, 0.14),
            c(0.16, 0.46, 0.20),
            c(0.40, 0.66, 0.26),
        ),
        _ => (
            c(0.08, 0.30, 0.16),
            c(0.16, 0.52, 0.20),
            c(0.40, 0.76, 0.26),
        ),
    };
    kit.canopy.push_foliage_lobe(
        Vec3::new(x, 0.92, z),
        Vec3::new(0.40, 0.40, 0.40),
        5,
        8,
        cb,
        cm,
        ct,
        x + z,
    );
}

/// Mosaico de pedra na praça (`tiles::ROSE_INLAY`, 29), rente ao chão (é caminhável).
///
/// Uma rosácea de 8 setores de 45°: um anel de raio 0,18..0,44 com setores de tons alternados e
/// um miolo rosa (raio 0..0,18). Cada setor é um quad entre os ângulos `a0` e `a1` em
/// coordenadas polares (`x + r·cos a`, `z + r·sin a`); no miolo os dois vértices de raio 0
/// coincidem e o quad vira um triângulo. Fica em `Y = 0,012`, um pouco acima do chão, para não
/// disputar profundidade com o terreno (*z-fighting*: duas superfícies no mesmo plano piscam
/// conforme a precisão do depth buffer).
pub fn push_inlay(kit: &mut Kit, x: f32, z: f32) {
    let ring = c(0.86, 0.80, 0.70);
    let rose = c(0.80, 0.44, 0.46);
    for i in 0..8 {
        let a0 = i as f32 / 8.0 * TAU;
        let a1 = (i as f32 + 1.0) / 8.0 * TAU;
        // Ponto em coordenadas polares (ângulo `a` em radianos, raio `r` em tiles) no plano
        // um pouco acima do chão.
        let p = |a: f32, r: f32| Vec3::new(x + a.cos() * r, 0.012, z + a.sin() * r);
        kit.solid.push_quad_with_normal(
            p(a0, 0.18),
            p(a1, 0.18),
            p(a1, 0.44),
            p(a0, 0.44),
            Vec3::Y,
            if i % 2 == 0 { ring } else { shade(ring, 0.9) },
        );
        kit.solid.push_quad_with_normal(
            p(a0, 0.0),
            p(a1, 0.0),
            p(a1, 0.18),
            p(a0, 0.18),
            Vec3::Y,
            rose,
        );
    }
}

/// Placa de trilha de madeira (`tiles::SIGN`, 53, desenhada por `push_outdoor_tiles` na vila e
/// na montanha).
///
/// Poste de 1,30, tábua e uma faixa clara de "texto". `arrow_east` desloca a tábua para o lado
/// leste (ou oeste), como uma seta apontando para lá.
pub fn push_signpost(kit: &mut Kit, x: f32, z: f32, arrow_east: bool) {
    let post = c(0.40, 0.26, 0.16);
    let board = c(0.70, 0.50, 0.30);
    kit.solid.push_box(
        Vec3::new(x - 0.06, 0.0, z - 0.06),
        Vec3::new(x + 0.06, 1.30, z + 0.06),
        post,
    );
    let (x0, x1) = if arrow_east {
        (x - 0.30, x + 0.48)
    } else {
        (x - 0.48, x + 0.30)
    };
    kit.solid.push_box(
        Vec3::new(x0, 0.86, z - 0.08),
        Vec3::new(x1, 1.16, z + 0.08),
        board,
    );
    kit.solid.push_box(
        Vec3::new(x0 + 0.05, 0.96, z + 0.08),
        Vec3::new(x1 - 0.12, 1.02, z + 0.10),
        c(0.95, 0.90, 0.78),
    );
}

/// Pilha de toras (`tiles::LOG_PILE`, 28, na vila e na montanha).
///
/// Pirâmide de 3 camadas com 4, 3 e 2 toras; cada camada sobe 0,20 e anda meio espaçamento
/// (0,12 de 0,24) para a tora assentar entre as duas de baixo. Cada tora é uma viga de 0,68 ao
/// longo de Z com uma tampa clara (o "anel" da madeira cortada) na ponta sul, virada para a
/// câmera.
pub fn push_log_pile(kit: &mut Kit, x: f32, z: f32) {
    for row in 0..3 {
        for col in 0..(4 - row) {
            let lx = x - 0.36 + col as f32 * 0.24 + row as f32 * 0.12;
            let y = 0.12 + row as f32 * 0.20;
            kit.solid.push_beam(
                Vec3::new(lx, y, z - 0.34),
                Vec3::new(lx, y, z + 0.34),
                0.20,
                c(0.52, 0.34, 0.20),
            );
            kit.solid.push_box(
                Vec3::new(lx - 0.08, y - 0.08, z + 0.34),
                Vec3::new(lx + 0.08, y + 0.08, z + 0.36),
                c(0.86, 0.68, 0.46),
            );
        }
    }
}

/// Barril (`tiles::BARREL`, 20, nos interiores), centrado em `(x, z)`.
///
/// Corpo de 12 lados com 0,82 de altura, um pouco mais estreito no topo, e dois aros de ferro
/// (`gloss`) a 0,14 e 0,62 de altura.
pub fn push_barrel(kit: &mut Kit, x: f32, z: f32) {
    kit.solid.push_tapered_cylinder(
        Vec3::new(x, 0.0, z),
        0.82,
        0.30,
        0.27,
        12,
        c(0.52, 0.33, 0.19),
        c(0.66, 0.44, 0.26),
    );
    for y in [0.14, 0.62] {
        kit.gloss.push_tapered_cylinder(
            Vec3::new(x, y, z),
            0.06,
            0.31,
            0.31,
            12,
            c(0.22, 0.22, 0.24),
            c(0.30, 0.30, 0.32),
        );
    }
}

/// Caixote de madeira de 0,68 x 0,68 e altura `h`, com duas ripas em X na face sul.
///
/// Usado para `tiles::CRATE` (22) nos interiores e como enfeite na boca da mina.
pub fn push_crate(kit: &mut Kit, x: f32, z: f32, h: f32) {
    let wood = c(0.74, 0.56, 0.34);
    kit.solid.push_box(
        Vec3::new(x - 0.34, 0.0, z - 0.34),
        Vec3::new(x + 0.34, h, z + 0.34),
        wood,
    );
    for (a, b) in [
        (
            Vec3::new(x - 0.34, 0.04, z + 0.35),
            Vec3::new(x + 0.34, h - 0.04, z + 0.35),
        ),
        (
            Vec3::new(x + 0.34, 0.04, z + 0.35),
            Vec3::new(x - 0.34, h - 0.04, z + 0.35),
        ),
    ] {
        kit.solid.push_beam(a, b, 0.05, shade(wood, 0.75));
    }
}

/// Fardo de feno (`tiles::HAY_BALE`, 21, nos interiores): uma caixa de palha com duas
/// amarrações mais escuras.
pub fn push_hay_bale(kit: &mut Kit, x: f32, z: f32) {
    let straw = c(0.92, 0.76, 0.36);
    kit.solid.push_box(
        Vec3::new(x - 0.42, 0.0, z - 0.30),
        Vec3::new(x + 0.42, 0.52, z + 0.30),
        straw,
    );
    for sx in [-0.2, 0.2] {
        kit.solid.push_box(
            Vec3::new(x + sx - 0.025, 0.0, z - 0.31),
            Vec3::new(x + sx + 0.025, 0.53, z + 0.31),
            c(0.66, 0.48, 0.22),
        );
    }
}

/// Mourão de cerca de trilhos, ligado às cercas vizinhas.
///
/// `(x, z)` é o centro do tile. Quem chama decide as ligações olhando os tiles vizinhos: `east`
/// estende dois trilhos (alturas 0,32 e 0,66) até o centro do tile a leste, `south` até o do
/// sul. Basta ligar para leste e para sul: o vizinho a oeste/norte é quem desenha o trilho até
/// aqui. Usada por `actors.rs` para as cercas decorativas do jogador (a fazenda desenha as suas
/// em `farm.rs`).
pub fn push_fence(kit: &mut Kit, x: f32, z: f32, east: bool, south: bool) {
    let oak = c(0.58, 0.39, 0.23);
    kit.solid.push_box(
        Vec3::new(x - 0.09, 0.0, z - 0.09),
        Vec3::new(x + 0.09, 0.88, z + 0.09),
        oak,
    );
    kit.solid.push_box(
        Vec3::new(x - 0.11, 0.86, z - 0.11),
        Vec3::new(x + 0.11, 0.93, z + 0.11),
        c(0.35, 0.22, 0.14),
    );
    for ry in [0.32f32, 0.66] {
        if east {
            kit.solid.push_box(
                Vec3::new(x, ry - 0.045, z - 0.035),
                Vec3::new(x + 1.0, ry + 0.045, z + 0.035),
                shade(oak, 1.05),
            );
        }
        if south {
            kit.solid.push_box(
                Vec3::new(x - 0.035, ry - 0.045, z),
                Vec3::new(x + 0.035, ry + 0.045, z + 1.0),
                shade(oak, 1.05),
            );
        }
    }
}

/// Fonte de pedra de 2 x 2 tiles com bacia de água; devolve a origem do jato.
///
/// `(x0, z0)` é o canto noroeste; o centro fica em `(x0 + 1, z0 + 1)`. A bacia é um anel de 16
/// setores (um polígono de 16 lados aproximando o círculo), cada setor com:
///
/// ```text
/// parede externa   raio 1,00, y 0 → 0,50        (normal para fora)
/// borda de cima    raio 1,00 → 0,82, y 0,50 → 0,52
/// parede interna   raio 0,82, y 0,52 → 0,18
/// água             triângulo centro–setor em y 0,40 (quad com um vértice repetido)
/// ```
///
/// No meio: coluna (cone de 10 lados, 1,25 de altura), prato de cima, disco de água no prato e
/// bico. O ponto devolvido é o centro no chão (`Y = 0`); `animate_scene_fx` soma a altura do
/// jato.
pub fn push_fountain(kit: &mut Kit, x0: f32, z0: f32) -> Vec3 {
    let center = Vec3::new(x0 + 1.0, 0.0, z0 + 1.0);
    let stone = c(0.84, 0.80, 0.74);
    let sides = 16;
    for i in 0..sides {
        let a0 = i as f32 / sides as f32 * TAU;
        let a1 = (i + 1) as f32 / sides as f32 * TAU;
        // Ponto do anel: ângulo `a` (rad), raio `r` e altura `y` relativos ao centro.
        let ring = |a: f32, r: f32, y: f32| center + Vec3::new(a.cos() * r, y, a.sin() * r);
        // Parede externa e borda de cima.
        kit.solid.push_quad(
            ring(a1, 1.0, 0.0),
            ring(a0, 1.0, 0.0),
            ring(a0, 1.0, 0.50),
            ring(a1, 1.0, 0.50),
            shade(stone, 0.9),
        );
        kit.solid.push_quad(
            ring(a1, 1.0, 0.50),
            ring(a0, 1.0, 0.50),
            ring(a0, 0.82, 0.52),
            ring(a1, 0.82, 0.52),
            stone,
        );
        kit.solid.push_quad(
            ring(a0, 0.82, 0.52),
            ring(a1, 0.82, 0.52),
            ring(a1, 0.82, 0.18),
            ring(a0, 0.82, 0.18),
            shade(stone, 0.8),
        );
        // Superfície da água dentro da bacia.
        kit.gloss.push_quad(
            center + Vec3::new(0.0, 0.40, 0.0),
            ring(a1, 0.82, 0.40),
            ring(a0, 0.82, 0.40),
            center + Vec3::new(0.0, 0.40, 0.0),
            c(0.30, 0.66, 0.80),
        );
    }
    kit.solid
        .push_tapered_cylinder(center, 1.25, 0.20, 0.14, 10, shade(stone, 0.9), stone);
    kit.solid.push_tapered_cylinder(
        center + Vec3::Y * 1.15,
        0.16,
        0.48,
        0.42,
        12,
        shade(stone, 0.95),
        stone,
    );
    kit.gloss.push_tapered_cylinder(
        center + Vec3::Y * 1.22,
        0.06,
        0.40,
        0.40,
        12,
        c(0.36, 0.72, 0.86),
        c(0.46, 0.80, 0.92),
    );
    kit.solid
        .push_tapered_cylinder(center + Vec3::Y * 1.3, 0.28, 0.08, 0.05, 8, stone, WHITE);
    center
}

// ---------------------------------------------------------------------------------------------
// Móveis de interior
// ---------------------------------------------------------------------------------------------

/// Mesa de madeira (`tiles::TABLE`, 23) centrada em `(x, z)`, com tampo envernizado a 0,74 de
/// altura e 4 pernas.
///
/// Com `cloth`, acrescenta uma toalha dessa cor e um vaso branco. Usada pelos interiores e pelas
/// mesas decorativas do jogador (`actors.rs`).
pub fn push_table(kit: &mut Kit, x: f32, z: f32, cloth: Option<[f32; 4]>) {
    let wood = c(0.60, 0.40, 0.24);
    kit.gloss.push_box(
        Vec3::new(x - 0.44, 0.66, z - 0.40),
        Vec3::new(x + 0.44, 0.74, z + 0.40),
        wood,
    );
    for (dx, dz) in [(-0.36, -0.32), (0.36, -0.32), (-0.36, 0.32), (0.36, 0.32)] {
        kit.solid.push_box(
            Vec3::new(x + dx - 0.04, 0.0, z + dz - 0.04),
            Vec3::new(x + dx + 0.04, 0.66, z + dz + 0.04),
            shade(wood, 0.8),
        );
    }
    if let Some(cloth) = cloth {
        kit.solid.push_box(
            Vec3::new(x - 0.30, 0.74, z - 0.30),
            Vec3::new(x + 0.30, 0.75, z + 0.30),
            cloth,
        );
        kit.gloss.push_tapered_cylinder(
            Vec3::new(x + 0.12, 0.75, z - 0.05),
            0.16,
            0.06,
            0.07,
            8,
            c(0.94, 0.92, 0.88),
            WHITE,
        );
    }
}

/// Cadeira centrada em `(x, z)`: assento a 0,43, 4 pernas e encosto.
///
/// `facing_north` põe o encosto do lado sul (quem senta olha para o norte); `false` põe o
/// encosto ao norte, de frente para a câmera.
pub fn push_chair(kit: &mut Kit, x: f32, z: f32, facing_north: bool) {
    let wood = c(0.56, 0.36, 0.22);
    kit.solid.push_box(
        Vec3::new(x - 0.18, 0.38, z - 0.18),
        Vec3::new(x + 0.18, 0.43, z + 0.18),
        wood,
    );
    for (dx, dz) in [(-0.15, -0.15), (0.15, -0.15), (-0.15, 0.15), (0.15, 0.15)] {
        kit.solid.push_box(
            Vec3::new(x + dx - 0.025, 0.0, z + dz - 0.025),
            Vec3::new(x + dx + 0.025, 0.38, z + dz + 0.025),
            shade(wood, 0.8),
        );
    }
    let bz = if facing_north { z + 0.16 } else { z - 0.18 };
    kit.solid.push_box(
        Vec3::new(x - 0.18, 0.43, bz),
        Vec3::new(x + 0.18, 0.86, bz + 0.03),
        wood,
    );
}

/// Estante alta encostada na parede (`tiles::BOOKSHELF`, 24), com frente para o sul.
///
/// Móvel de 1,9 de altura com 4 prateleiras (a cada 0,45). Os livros são preenchidos da esquerda
/// para a direita até a borda: largura 0,06..0,11 e altura 0,26..0,38 por hash, lombadas em 5
/// cores alternadas; `seed` muda a sequência de uma estante para outra.
pub fn push_bookshelf(kit: &mut Kit, x: f32, z: f32, seed: u32) {
    let wood = c(0.46, 0.29, 0.17);
    kit.solid.push_box(
        Vec3::new(x - 0.46, 0.0, z - 0.30),
        Vec3::new(x + 0.46, 1.9, z + 0.10),
        wood,
    );
    let spines = [
        c(0.72, 0.24, 0.22),
        c(0.24, 0.42, 0.66),
        c(0.30, 0.56, 0.32),
        c(0.90, 0.74, 0.36),
        c(0.56, 0.36, 0.62),
    ];
    for shelf in 0..4 {
        let y = 0.12 + shelf as f32 * 0.45;
        kit.solid.push_box(
            Vec3::new(x - 0.42, y - 0.03, z - 0.24),
            Vec3::new(x + 0.42, y, z + 0.14),
            shade(wood, 1.2),
        );
        // Borda esquerda do próximo livro, andando para leste.
        let mut bx = x - 0.40;
        let mut i = 0;
        while bx < x + 0.36 {
            let wdt = 0.06 + hash2(bx * 9.0 + seed as f32, y) * 0.05;
            let hgt = 0.26 + hash2(y + seed as f32, bx * 7.0) * 0.12;
            kit.solid.push_box(
                Vec3::new(bx, y, z - 0.2),
                Vec3::new(bx + wdt, y + hgt, z + 0.12),
                spines[(i + shelf + seed as usize) % spines.len()],
            );
            bx += wdt + 0.01;
            i += 1;
        }
    }
}

/// Planta num vaso de terracota, centrada em `(x, z)`.
///
/// Vaso cônico (mais largo em cima) e um lobo de folhagem; `flowering` pinta o topo de rosa
/// (flores), senão de verde claro. Nos interiores desenha tanto `tiles::POTTED_PLANT` (florida)
/// quanto `tiles::FLOWERBED` (verde); também é usada pelos vasos decorativos do jogador.
pub fn push_potted_plant(kit: &mut Kit, x: f32, z: f32, flowering: bool) {
    kit.solid.push_tapered_cylinder(
        Vec3::new(x, 0.0, z),
        0.34,
        0.16,
        0.22,
        10,
        c(0.66, 0.34, 0.22),
        c(0.80, 0.46, 0.30),
    );
    let top = if flowering {
        c(0.98, 0.52, 0.68)
    } else {
        c(0.42, 0.74, 0.30)
    };
    kit.canopy.push_foliage_lobe(
        Vec3::new(x, 0.62, z),
        Vec3::new(0.30, 0.34, 0.30),
        5,
        8,
        c(0.10, 0.34, 0.16),
        c(0.20, 0.56, 0.22),
        top,
        x * 4.0 + z,
    );
}

/// Tapete tecido estendido no chão, cobrindo `w x d` tiles a partir do canto `(x0, z0)`.
///
/// Três camadas planas, cada uma um pouco mais alta que a anterior para não haver *z-fighting*
/// (superfícies coplanares piscando): a barra (`trim`, recuo 0,06) em `y = 0,012`, o fundo
/// (`base`, recuo 0,18) 0,002 acima e um losango central 0,004 acima, com meia-diagonal
/// `max(0,28·min(w, d); 0,18)`. Normais `+Y` explícitas.
pub fn push_rug(kit: &mut Kit, x0: f32, z0: f32, w: f32, d: f32, base: [f32; 4], trim: [f32; 4]) {
    let y = 0.012;
    kit.solid.push_quad_with_normal(
        Vec3::new(x0 + 0.06, y, z0 + d - 0.06),
        Vec3::new(x0 + w - 0.06, y, z0 + d - 0.06),
        Vec3::new(x0 + w - 0.06, y, z0 + 0.06),
        Vec3::new(x0 + 0.06, y, z0 + 0.06),
        Vec3::Y,
        trim,
    );
    kit.solid.push_quad_with_normal(
        Vec3::new(x0 + 0.18, y + 0.002, z0 + d - 0.18),
        Vec3::new(x0 + w - 0.18, y + 0.002, z0 + d - 0.18),
        Vec3::new(x0 + w - 0.18, y + 0.002, z0 + 0.18),
        Vec3::new(x0 + 0.18, y + 0.002, z0 + 0.18),
        Vec3::Y,
        base,
    );
    // Losango central.
    let cx = x0 + w * 0.5;
    let cz = z0 + d * 0.5;
    let r = (w.min(d) * 0.28).max(0.18);
    kit.solid.push_quad_with_normal(
        Vec3::new(cx, y + 0.004, cz + r),
        Vec3::new(cx + r, y + 0.004, cz),
        Vec3::new(cx, y + 0.004, cz - r),
        Vec3::new(cx - r, y + 0.004, cz),
        Vec3::Y,
        trim,
    );
}

/// Um segmento de balcão de loja (`tiles::COUNTER`, 8): tampo envernizado sobre frente de
/// painel.
///
/// `(x, z)` é o canto do tile; segmentos vizinhos se emendam formando um balcão contínuo. O
/// tampo (`gloss`) sobra 0,02 dos lados, e um painel em relevo enfeita a face sul.
pub fn push_counter(kit: &mut Kit, x: f32, z: f32, top: [f32; 4], front: [f32; 4]) {
    kit.solid.push_box(
        Vec3::new(x, 0.0, z + 0.12),
        Vec3::new(x + 1.0, 0.92, z + 0.82),
        front,
    );
    kit.gloss.push_box(
        Vec3::new(x - 0.02, 0.92, z + 0.06),
        Vec3::new(x + 1.02, 1.0, z + 0.88),
        top,
    );
    kit.solid.push_box(
        Vec3::new(x + 0.12, 0.16, z + 0.83),
        Vec3::new(x + 0.88, 0.76, z + 0.85),
        shade(front, 1.12),
    );
}

/// Cama de solteiro (`tiles::BED`, 13) ocupando dois tiles no sentido norte-sul a partir do
/// canto `(x, z)`.
///
/// Estrado, cabeceira alta no lado norte, colchão, travesseiro, colcha azul e 4 listras amarelas
/// na colcha (caixas finíssimas, 0,004 de espessura, logo acima dela).
pub fn push_bed(kit: &mut Kit, x: f32, z: f32) {
    let wood = c(0.50, 0.32, 0.20);
    kit.solid.push_box(
        Vec3::new(x + 0.08, 0.0, z + 0.05),
        Vec3::new(x + 0.92, 0.42, z + 1.95),
        wood,
    );
    kit.solid.push_box(
        Vec3::new(x + 0.06, 0.0, z + 0.02),
        Vec3::new(x + 0.94, 1.05, z + 0.16),
        shade(wood, 1.1),
    );
    kit.solid.push_box(
        Vec3::new(x + 0.12, 0.42, z + 0.16),
        Vec3::new(x + 0.88, 0.56, z + 1.90),
        c(0.97, 0.96, 0.93),
    );
    kit.solid.push_box(
        Vec3::new(x + 0.20, 0.56, z + 0.22),
        Vec3::new(x + 0.80, 0.70, z + 0.58),
        WHITE,
    );
    kit.solid.push_box(
        Vec3::new(x + 0.10, 0.50, z + 0.70),
        Vec3::new(x + 0.90, 0.64, z + 1.92),
        c(0.42, 0.62, 0.80),
    );
    for i in 0..4 {
        let zz = z + 0.78 + i as f32 * 0.28;
        kit.solid.push_box(
            Vec3::new(x + 0.10, 0.641, zz),
            Vec3::new(x + 0.90, 0.645, zz + 0.12),
            c(0.96, 0.86, 0.56),
        );
    }
}

/// Fogão a lenha da cozinha (`tiles::STOVE`, 54) ocupando dois tiles no sentido leste-oeste a
/// partir do canto `(x, z)`; devolve a posição da luz da brasa.
///
/// Corpo e chapa de ferro (`gloss`), janela da fornalha com brasa (`ember`, emissiva), porta do
/// forno, uma panela de cobre, uma frigideira e a chaminé (cano de 1,4). A posição devolvida,
/// `(x + 0,6; 0,4; z + 1,1)`, fica logo à frente da fornalha: quem chama põe ali uma luz
/// alaranjada sempre acesa.
pub fn push_stove(kit: &mut Kit, x: f32, z: f32) -> Vec3 {
    let iron = c(0.20, 0.20, 0.22);
    kit.gloss.push_box(
        Vec3::new(x + 0.06, 0.0, z + 0.10),
        Vec3::new(x + 1.94, 0.90, z + 0.86),
        iron,
    );
    kit.gloss.push_box(
        Vec3::new(x + 0.02, 0.90, z + 0.06),
        Vec3::new(x + 1.98, 0.98, z + 0.90),
        c(0.32, 0.32, 0.34),
    );
    kit.ember.push_box(
        Vec3::new(x + 0.30, 0.18, z + 0.87),
        Vec3::new(x + 0.90, 0.52, z + 0.88),
        c(1.0, 0.50, 0.16),
    );
    kit.gloss.push_box(
        Vec3::new(x + 1.10, 0.20, z + 0.87),
        Vec3::new(x + 1.70, 0.70, z + 0.89),
        c(0.36, 0.36, 0.38),
    );
    kit.gloss.push_tapered_cylinder(
        Vec3::new(x + 1.5, 0.98, z + 0.45),
        0.24,
        0.20,
        0.18,
        10,
        c(0.70, 0.40, 0.24),
        c(0.82, 0.52, 0.30),
    );
    kit.gloss.push_tapered_cylinder(
        Vec3::new(x + 0.5, 0.98, z + 0.40),
        0.10,
        0.24,
        0.24,
        10,
        c(0.24, 0.24, 0.26),
        c(0.30, 0.30, 0.32),
    );
    kit.gloss.push_tapered_cylinder(
        Vec3::new(x + 1.8, 0.98, z + 0.24),
        1.4,
        0.10,
        0.10,
        8,
        iron,
        iron,
    );
    Vec3::new(x + 0.6, 0.4, z + 1.1)
}

/// Cocho de ração (`tiles::TROUGH`, 12) com feno, a partir do canto `(x, z)`.
pub fn push_trough(kit: &mut Kit, x: f32, z: f32) {
    let wood = c(0.56, 0.38, 0.22);
    kit.solid.push_box(
        Vec3::new(x + 0.06, 0.0, z + 0.20),
        Vec3::new(x + 0.94, 0.44, z + 0.80),
        wood,
    );
    kit.solid.push_box(
        Vec3::new(x + 0.12, 0.34, z + 0.26),
        Vec3::new(x + 0.88, 0.48, z + 0.74),
        c(0.95, 0.80, 0.36),
    );
}

/// Ninho do galinheiro (`tiles::NESTING_BOX`, 18) com palha, a partir do canto `(x, z)`.
///
/// Caixa baixa, fundo e laterais mais altas (aberta para o sul) e um lobo achatado de palha. Os
/// ovos são dinâmicos (`actors::sync_coop_eggs`).
pub fn push_nest_box(kit: &mut Kit, x: f32, z: f32) {
    let wood = c(0.62, 0.42, 0.26);
    kit.solid.push_box(
        Vec3::new(x + 0.05, 0.0, z + 0.05),
        Vec3::new(x + 0.95, 0.30, z + 0.90),
        wood,
    );
    kit.solid.push_box(
        Vec3::new(x + 0.05, 0.30, z + 0.05),
        Vec3::new(x + 0.95, 0.90, z + 0.16),
        shade(wood, 0.9),
    );
    kit.solid.push_box(
        Vec3::new(x + 0.05, 0.30, z + 0.10),
        Vec3::new(x + 0.12, 0.70, z + 0.90),
        shade(wood, 0.9),
    );
    kit.solid.push_box(
        Vec3::new(x + 0.88, 0.30, z + 0.10),
        Vec3::new(x + 0.95, 0.70, z + 0.90),
        shade(wood, 0.9),
    );
    kit.solid.push_foliage_lobe(
        Vec3::new(x + 0.5, 0.32, z + 0.52),
        Vec3::new(0.34, 0.10, 0.30),
        4,
        8,
        c(0.80, 0.62, 0.26),
        c(0.92, 0.76, 0.36),
        c(0.98, 0.86, 0.46),
        x * 3.0,
    );
}

/// Luminária de chão com cúpula quente; devolve a posição da luz.
///
/// Base e haste de 1,2 (`gloss`) e cúpula cônica (`lantern`, que brilha). A luz fica em
/// `(x; 1,25; z)`, dentro da cúpula. Usada no quarto da casa e pelas luminárias decorativas do
/// jogador.
pub fn push_floor_lamp(kit: &mut Kit, x: f32, z: f32) -> Vec3 {
    kit.gloss.push_tapered_cylinder(
        Vec3::new(x, 0.0, z),
        0.05,
        0.18,
        0.18,
        10,
        c(0.30, 0.24, 0.18),
        c(0.30, 0.24, 0.18),
    );
    kit.gloss.push_tapered_cylinder(
        Vec3::new(x, 0.05, z),
        1.2,
        0.03,
        0.03,
        6,
        c(0.30, 0.24, 0.18),
        c(0.36, 0.30, 0.22),
    );
    kit.lantern.push_tapered_cylinder(
        Vec3::new(x, 1.15, z),
        0.34,
        0.26,
        0.14,
        12,
        c(1.0, 0.90, 0.70),
        c(1.0, 0.94, 0.80),
    );
    Vec3::new(x, 1.25, z)
}

/// Varal de lâmpadas quentes pendurado entre os pontos `a` e `b` (unidades de mundo).
///
/// As `bulbs` lâmpadas ficam igualmente espaçadas em `t = i / (bulbs + 1)`, e o fio cede no
/// meio:
///
/// ```text
/// p(t) = lerp(a, b, t) − Y · 0,25 · sin(π·t)
/// ```
///
/// `sin(π·t)` vale 0 nas pontas e 1 no meio: uma barriga de 0,25 que imita a catenária (a curva
/// real de um cabo pendurado é um cosseno hiperbólico; para pouca flecha o seno é visualmente
/// igual). O fio é feito de vigas de 0,015 entre lâmpadas consecutivas; cada lâmpada é um
/// cubinho de `lantern` 0,06 abaixo do fio.
pub fn push_bulb_string(kit: &mut Kit, a: Vec3, b: Vec3, bulbs: usize) {
    let mut prev = a;
    for i in 1..=bulbs {
        // Fração do vão: as pontas (0 e 1) ficam sem lâmpada.
        let t = i as f32 / (bulbs + 1) as f32;
        let p = a.lerp(b, t) - Vec3::Y * (PI * t).sin() * 0.25;
        kit.gloss.push_beam(prev, p, 0.015, c(0.15, 0.15, 0.15));
        kit.lantern.push_box(
            p - Vec3::splat(0.04) - Vec3::Y * 0.06,
            p + Vec3::splat(0.04) - Vec3::Y * 0.06,
            WHITE,
        );
        prev = p;
    }
    kit.gloss.push_beam(prev, b, 0.015, c(0.15, 0.15, 0.15));
}

// ---------------------------------------------------------------------------------------------
// Construções
// ---------------------------------------------------------------------------------------------

/// Parâmetros de um prédio de telhado de duas águas com a entrada na fachada sul.
///
/// Coordenadas em unidades de mundo; a cumeeira corre ao longo de X. As cores são cores de
/// vértice (`c(...)`). Usado pelas quatro lojas da vila.
pub struct Shell {
    /// Parede oeste.
    pub x0: f32,
    /// Parede leste.
    pub x1: f32,
    /// Parede norte (fundos).
    pub z0: f32,
    /// Fachada sul (frente, onde ficam porta e janelas).
    pub z1: f32,
    /// Altura do topo das paredes (beiral).
    pub wall_h: f32,
    /// Altura da cumeeira.
    pub ridge_h: f32,
    /// Cor das paredes.
    pub wall: [f32; 4],
    /// Cor de acabamentos: cantoneiras, vigas, molduras.
    pub trim: [f32; 4],
    /// Cor das telhas.
    pub roof: [f32; 4],
    /// Cor do embasamento de pedra.
    pub plinth: [f32; 4],
    /// Centro da porta em X (na fachada sul).
    pub door_x: f32,
    /// Cor da folha da porta.
    pub door: [f32; 4],
    /// Centros das janelas da fachada, em X.
    pub windows: Vec<f32>,
    /// Enxaimel: montantes de madeira a cada tile e uma viga a meia altura na fachada.
    pub half_timber: bool,
}

/// Monta a casca de um prédio: embasamento, paredes, oitões, telhado de telhas, cumeeira,
/// cantoneiras, porta e janelas.
///
/// Algoritmo:
///
/// ```text
/// 1. embasamento (caixa de y −0,12 a 0,34) e corpo das paredes (caixa até wall_h)
/// 2. oitões: triângulos de parede em x0 (normal −X) e x1 (normal +X), de wall_h até 0,1 abaixo
///    da cumeeira
/// 3. telhado: push_shingled_gable_roof com beiral de 0,34 para todos os lados, do beiral
///    (wall_h − 0,14) à cumeeira; fiadas de telha = round(3 · (ridge_h − wall_h)), no mínimo 3
///    (cerca de 3 fiadas por unidade de altura do telhado); viga da cumeeira por cima
/// 4. cantoneiras nos 4 cantos; viga do beiral e do peitoril na fachada
/// 5. enxaimel (opcional): montantes a cada 1,0 em X, pulando porta (±0,9) e janelas (±0,65),
///    e uma viga a 55% da altura da parede
/// 6. porta: moldura, folha envernizada, 3 frisos de tábua, maçaneta de latão e um degrau de
///    pedra rente ao chão (o tile da porta é andável, então o degrau não pode ter altura)
/// 7. janelas: push_window em cada centro, vidro de 0,86 x 0,80 começando a 1,15 de altura
/// ```
///
/// Tudo vai para `solid`, exceto folha da porta e maçaneta (`gloss`) e vidros (`window`).
pub fn push_shell(kit: &mut Kit, s: &Shell) {
    let Shell {
        x0,
        x1,
        z0,
        z1,
        wall_h,
        ridge_h,
        ..
    } = *s;
    kit.solid.push_box(
        Vec3::new(x0 - 0.08, -0.12, z0 - 0.08),
        Vec3::new(x1 + 0.08, 0.34, z1 + 0.04),
        s.plinth,
    );
    kit.solid.push_box(
        Vec3::new(x0 + 0.02, 0.34, z0 + 0.02),
        Vec3::new(x1 - 0.02, wall_h, z1 - 0.04),
        s.wall,
    );
    kit.solid.push_gable_wall_triangle(
        x0 + 0.02,
        z0 + 0.02,
        z1 - 0.04,
        wall_h,
        ridge_h - 0.1,
        false,
        s.wall,
    );
    kit.solid.push_gable_wall_triangle(
        x1 - 0.02,
        z0 + 0.02,
        z1 - 0.04,
        wall_h,
        ridge_h - 0.1,
        true,
        s.wall,
    );
    // Número de fiadas de telha: ~3 por unidade de altura do telhado, no mínimo 3.
    let courses = ((ridge_h - wall_h) * 3.0).round().max(3.0) as usize;
    kit.solid.push_shingled_gable_roof(
        x0 - 0.34,
        x1 + 0.34,
        z0 - 0.34,
        z1 + 0.34,
        wall_h - 0.14,
        ridge_h,
        courses,
        s.roof,
    );
    kit.solid.push_beam(
        Vec3::new(x0 - 0.40, ridge_h + 0.02, (z0 + z1) * 0.5),
        Vec3::new(x1 + 0.40, ridge_h + 0.02, (z0 + z1) * 0.5),
        0.13,
        shade(s.trim, 0.8),
    );
    // Cantoneiras e vigas de peitoril / beiral.
    for x in [x0, x1] {
        for z in [z0, z1] {
            kit.solid.push_box(
                Vec3::new(x - 0.07, 0.30, z - 0.07),
                Vec3::new(x + 0.07, wall_h, z + 0.07),
                s.trim,
            );
        }
    }
    kit.solid.push_box(
        Vec3::new(x0, wall_h - 0.12, z1 - 0.06),
        Vec3::new(x1, wall_h, z1 + 0.02),
        s.trim,
    );
    kit.solid.push_box(
        Vec3::new(x0, 0.34, z1 - 0.06),
        Vec3::new(x1, 0.46, z1 + 0.02),
        s.trim,
    );
    if s.half_timber {
        let mut x = x0 + 1.0;
        while x < x1 - 0.5 {
            if (x - s.door_x).abs() > 0.9 && s.windows.iter().all(|w| (x - w).abs() > 0.65) {
                kit.solid.push_box(
                    Vec3::new(x - 0.06, 0.40, z1 - 0.05),
                    Vec3::new(x + 0.06, wall_h, z1 + 0.01),
                    s.trim,
                );
            }
            x += 1.0;
        }
        kit.solid.push_box(
            Vec3::new(x0, wall_h * 0.55, z1 - 0.05),
            Vec3::new(x1, wall_h * 0.55 + 0.1, z1 + 0.01),
            s.trim,
        );
    }
    // Porta: moldura, folha de tábuas, maçaneta de latão e um degrau de pedra plano (o tile é
    // andável, então o degrau fica rente ao chão).
    let dx = s.door_x;
    kit.solid.push_box(
        Vec3::new(dx - 0.52, 0.30, z1 - 0.06),
        Vec3::new(dx + 0.52, 2.12, z1 + 0.03),
        s.trim,
    );
    kit.gloss.push_box(
        Vec3::new(dx - 0.42, 0.34, z1 - 0.03),
        Vec3::new(dx + 0.42, 2.02, z1 + 0.05),
        s.door,
    );
    for i in 0..3 {
        let px = dx - 0.28 + i as f32 * 0.28;
        kit.solid.push_box(
            Vec3::new(px - 0.01, 0.40, z1 + 0.05),
            Vec3::new(px + 0.01, 1.96, z1 + 0.06),
            shade(s.door, 0.7),
        );
    }
    kit.gloss.push_box(
        Vec3::new(dx + 0.24, 1.10, z1 + 0.05),
        Vec3::new(dx + 0.32, 1.20, z1 + 0.10),
        c(0.95, 0.80, 0.36),
    );
    kit.solid.push_box(
        Vec3::new(dx - 0.55, -0.02, z1 + 0.02),
        Vec3::new(dx + 0.55, 0.03, z1 + 0.40),
        shade(s.plinth, 1.1),
    );
    for &wx in &s.windows {
        push_window(kit, wx, z1, 1.15, 0.86, 0.80, s.trim);
    }
}

/// Janela com moldura e cruzeta numa parede voltada para o sul (`z` = face da parede).
///
/// `x` = centro, `y0` = base do vidro, `w` x `h` = tamanho do vidro (unidades de mundo). Peças:
/// moldura (caixa um pouco maior que o vidro), vidro (`window`, quad 0,035 à frente da parede,
/// com a ordem de vértices virada para `+Z`), montante vertical e travessa horizontal formando a
/// cruz, e um peitoril saliente embaixo. O vidro escurece de dia e acende à noite pelo material
/// `window_glow`, que `lighting.rs` ajusta.
pub fn push_window(kit: &mut Kit, x: f32, z: f32, y0: f32, w: f32, h: f32, frame: [f32; 4]) {
    // Meia largura do vidro.
    let hw = w * 0.5;
    kit.solid.push_box(
        Vec3::new(x - hw - 0.07, y0 - 0.07, z - 0.05),
        Vec3::new(x + hw + 0.07, y0 + h + 0.07, z + 0.03),
        frame,
    );
    kit.window.push_quad(
        Vec3::new(x - hw, y0, z + 0.035),
        Vec3::new(x + hw, y0, z + 0.035),
        Vec3::new(x + hw, y0 + h, z + 0.035),
        Vec3::new(x - hw, y0 + h, z + 0.035),
        WHITE,
    );
    kit.solid.push_box(
        Vec3::new(x - 0.025, y0, z + 0.03),
        Vec3::new(x + 0.025, y0 + h, z + 0.06),
        frame,
    );
    kit.solid.push_box(
        Vec3::new(x - hw, y0 + h * 0.5 - 0.02, z + 0.03),
        Vec3::new(x + hw, y0 + h * 0.5 + 0.02, z + 0.06),
        frame,
    );
    kit.solid.push_box(
        Vec3::new(x - hw - 0.12, y0 - 0.14, z - 0.02),
        Vec3::new(x + hw + 0.12, y0 - 0.06, z + 0.14),
        shade(frame, 1.15),
    );
}

/// Floreira de janela com flores, presa à parede em `z`, com topo em `y` e largura `w`.
///
/// Fora do inverno: uma flor a cada 0,19 de largura (`⌊w / 0,19⌋` flores), alternando rosa e
/// amarelo, em `canopy` (balançam ao vento). No inverno: uma camada de neve no lugar das flores.
pub fn push_window_box(kit: &mut Kit, x: f32, z: f32, y: f32, w: f32, season: Season) {
    kit.solid.push_box(
        Vec3::new(x - w * 0.5, y - 0.18, z),
        Vec3::new(x + w * 0.5, y, z + 0.24),
        c(0.56, 0.36, 0.22),
    );
    if season == Season::Inverno {
        kit.solid.push_box(
            Vec3::new(x - w * 0.5, y, z),
            Vec3::new(x + w * 0.5, y + 0.05, z + 0.24),
            c(0.92, 0.95, 1.0),
        );
        return;
    }
    let n = (w / 0.19).floor() as i32;
    for i in 0..n {
        let fx = x - w * 0.5 + 0.1 + i as f32 * 0.19;
        let top = if i % 2 == 0 {
            c(0.98, 0.52, 0.68)
        } else {
            c(1.0, 0.86, 0.34)
        };
        kit.canopy.push_foliage_lobe(
            Vec3::new(fx, y + 0.06, z + 0.12),
            Vec3::new(0.12, 0.10, 0.11),
            4,
            6,
            c(0.14, 0.42, 0.16),
            c(0.26, 0.62, 0.22),
            top,
            fx * 3.1 + z,
        );
    }
}

/// Toldo listrado de tecido sobre uma vitrine, descendo da parede para o sul.
///
/// Vai de `x0` a `x1`, preso à parede (`z`) na altura `y` e caindo 0,55 até `z + depth`. Listras
/// alternam as cores `a` e `b`, com largura próxima de 0,32 (`round(largura / 0,32)` listras, no
/// mínimo 2). Cada listra tem:
///
/// * o tecido de cima (normal para cima e para o sul);
/// * o mesmo quad com a ordem dos vértices invertida, escurecido (0,7), para o lado de baixo: o
///   material descarta o verso dos triângulos, então uma superfície fina vista dos dois lados
///   precisa de duas faces;
/// * a sanefa: uma faixa vertical de 0,19 pendurada na ponta.
#[allow(clippy::too_many_arguments)]
pub fn push_awning(
    kit: &mut Kit,
    x0: f32,
    x1: f32,
    z: f32,
    y: f32,
    depth: f32,
    a: [f32; 4],
    b: [f32; 4],
) {
    let stripes = ((x1 - x0) / 0.32).round().max(2.0) as i32;
    // Largura real de cada listra (divide o vão por igual).
    let sw = (x1 - x0) / stripes as f32;
    for i in 0..stripes {
        let sx0 = x0 + i as f32 * sw;
        let col = if i % 2 == 0 { a } else { b };
        kit.solid.push_quad(
            Vec3::new(sx0, y - 0.55, z + depth),
            Vec3::new(sx0 + sw, y - 0.55, z + depth),
            Vec3::new(sx0 + sw, y, z),
            Vec3::new(sx0, y, z),
            col,
        );
        kit.solid.push_quad(
            Vec3::new(sx0, y, z),
            Vec3::new(sx0 + sw, y, z),
            Vec3::new(sx0 + sw, y - 0.55, z + depth),
            Vec3::new(sx0, y - 0.55, z + depth),
            shade(col, 0.7),
        );
        // Sanefa (faixa vertical na ponta do toldo).
        kit.solid.push_quad(
            Vec3::new(sx0, y - 0.74, z + depth),
            Vec3::new(sx0 + sw, y - 0.74, z + depth),
            Vec3::new(sx0 + sw, y - 0.55, z + depth),
            Vec3::new(sx0, y - 0.55, z + depth),
            col,
        );
    }
}

/// Placa de loja pendurada num suporte, com um emblema de cor simples.
///
/// Suporte de ferro saindo 0,62 da parede (`z`) na altura `y + 0,6`, duas correntes, tábua
/// (`board`) e um retângulo de emblema (`emblem`) na face sul.
pub fn push_hanging_sign(kit: &mut Kit, x: f32, z: f32, y: f32, board: [f32; 4], emblem: [f32; 4]) {
    kit.gloss.push_beam(
        Vec3::new(x, y + 0.6, z),
        Vec3::new(x, y + 0.6, z + 0.62),
        0.05,
        c(0.18, 0.18, 0.20),
    );
    for ox in [-0.22, 0.22] {
        kit.gloss.push_beam(
            Vec3::new(x + ox, y + 0.6, z + 0.48),
            Vec3::new(x + ox, y + 0.40, z + 0.48),
            0.02,
            c(0.18, 0.18, 0.20),
        );
    }
    kit.solid.push_box(
        Vec3::new(x - 0.32, y - 0.06, z + 0.44),
        Vec3::new(x + 0.32, y + 0.40, z + 0.52),
        board,
    );
    kit.solid.push_box(
        Vec3::new(x - 0.16, y + 0.04, z + 0.52),
        Vec3::new(x + 0.16, y + 0.30, z + 0.54),
        emblem,
    );
}

/// Chaminé de 0,6 x 0,6 de `y = 2,0` até `top`, com capitel; devolve o respiro da fumaça.
///
/// O ponto devolvido, 0,2 acima do capitel, vai para `SceneBuild::smoke_vents`.
pub fn push_chimney(kit: &mut Kit, x: f32, z: f32, top: f32, col: [f32; 4]) -> Vec3 {
    kit.solid.push_box(
        Vec3::new(x - 0.30, 2.0, z - 0.30),
        Vec3::new(x + 0.30, top, z + 0.30),
        col,
    );
    kit.solid.push_box(
        Vec3::new(x - 0.36, top, z - 0.36),
        Vec3::new(x + 0.36, top + 0.14, z + 0.36),
        shade(col, 1.2),
    );
    Vec3::new(x, top + 0.2, z)
}

// ---------------------------------------------------------------------------------------------
// Decoração comum dos tiles externos (vila e montanha)
// ---------------------------------------------------------------------------------------------

/// Decora os tiles externos comuns de um mapa e acrescenta o cenário em volta.
///
/// É aqui que "tile do núcleo → prop 3D" acontece para a vila e a montanha (a fazenda tem seu
/// próprio laço em `farm.rs`):
///
/// ```text
/// tiles::TREE (15)            árvore (pinheiro se `pines` e (7tx + 3ty) mod 3 ≠ 0, ou seja,
///                             2 em 3 na montanha) + um Occluder de 2 x 4 x 1,8 em volta
///                             borda do mapa: pula quando (tx + 3ty) é ímpar, ~metade, em
///                             padrão alternado ("ritmo" em vez de muralha)
/// tiles::BERRY_BUSH (19)      push_bush
/// tiles::STREETLAMP (14)      push_streetlamp + luz noturna (18.500 lm, alcance 8,5)
/// tiles::BENCH (27)           push_bench
/// tiles::LOG_PILE (28)        push_log_pile
/// tiles::FLOWERBED (9)        push_flowerbed
/// tiles::ROSE_INLAY (29)      push_inlay
/// tiles::RAISED_PLANTER (30)  push_planter
/// tiles::SIGN (53)            push_signpost
/// ```
///
/// Depois, fora do mapa:
///
/// * árvores de cenário em 3 anéis a 2,5, 5,5 e 9 tiles além das bordas (a fileira sul fica a
///   0,7 dessa distância), com passo `2,6 + 0,3·anel` ao longo do anel, posição sacudida por
///   hash e base afundada 0,05 no morro; pontos com altura < 0,15 (saídas de estrada, rio) ficam
///   vazios; pinheiro se `pines` ou a cada terceira árvore;
/// * `push_shore` (juncos e seixos nas margens);
/// * grama numa faixa de 4 tiles em volta do mapa (1 tufo por tile).
///
/// Efeitos colaterais em `out`: oclusores das árvores e luzes dos postes. Custo: O(largura x
/// altura) mais o perímetro dos anéis.
pub fn push_outdoor_tiles(
    kit: &mut Kit,
    out: &mut super::SceneBuild,
    game: &Game,
    map: MapId,
    field: &HeightField,
    pines: bool,
) {
    let (w, h) = game.map_dims(map);
    let (w, h) = (w as i32, h as i32);
    let season = game.season;
    for ty in 0..h {
        for tx in 0..w {
            let t = game.get_tile(map, tx, ty);
            // Centro do tile em unidades de mundo.
            let cx = tx as f32 + 0.5;
            let cz = ty as f32 + 0.5;
            match t {
                tiles::TREE => {
                    // Árvores na borda do mapa formam fileiras (o núcleo também devolve TREE fora
                    // dos limites); metade delas é omitida em padrão alternado.
                    let border = tx == 0 || ty == 0 || tx == w - 1 || ty == h - 1;
                    if border && (tx + ty * 3) % 2 != 0 {
                        continue;
                    }
                    if pines && (tx * 7 + ty * 3) % 3 != 0 {
                        push_pine(kit, cx, cz, 0.0, season);
                    } else {
                        push_tree(kit, cx, cz, 0.0, season, (tx * 7 + ty * 13) as f32);
                    }
                    out.occluders.push(super::Occluder {
                        min: Vec3::new(cx - 1.0, 0.0, cz - 0.9),
                        max: Vec3::new(cx + 1.0, 4.0, cz + 0.9),
                        group: None,
                    });
                }
                tiles::BERRY_BUSH => push_bush(kit, cx, cz, season),
                tiles::STREETLAMP => {
                    let bulb = push_streetlamp(kit, cx, cz);
                    out.light(bulb, Color::srgb(1.0, 0.80, 0.46), 18_500.0, 8.5, true);
                }
                tiles::BENCH => push_bench(kit, cx, cz),
                tiles::LOG_PILE => push_log_pile(kit, cx, cz),
                tiles::FLOWERBED => push_flowerbed(kit, cx, cz, season, (tx * 3 + ty) as u32),
                tiles::ROSE_INLAY => push_inlay(kit, cx, cz),
                tiles::RAISED_PLANTER => push_planter(kit, cx, cz, season),
                tiles::SIGN => push_signpost(kit, cx, cz, true),
                _ => {}
            }
        }
    }
    // Árvores de cenário nos morros em volta (nunca nas saídas).
    // `i` conta as árvores tentadas: decide pinheiro x folhosa e serve de semente.
    let mut i = 0;
    for ring in [2.5f32, 5.5, 9.0] {
        // Espaçamento ao longo do anel: anéis mais distantes são mais esparsos.
        let step = 2.6 + ring * 0.3;
        // Fileiras norte e sul: `s` percorre X de uma ponta à outra do anel.
        let mut s = -ring;
        while s < w as f32 + ring {
            for (x, z) in [(s, -ring), (s, h as f32 + ring * 0.7)] {
                i += 1;
                let jx = x + (hash2(x, z) - 0.5) * 1.6;
                let jz = z + (hash2(z, x) - 0.5) * 1.2;
                if field.height(jx, jz) < 0.15 {
                    continue; // saídas de estrada, rios
                }
                let y = field.height(jx, jz) - 0.05;
                if pines || i % 3 == 0 {
                    push_pine(kit, jx, jz, y, season);
                } else {
                    push_tree(kit, jx, jz, y, season, i as f32);
                }
            }
            s += step;
        }
        // Colunas oeste e leste: `s` percorre Z.
        let mut s = -ring;
        while s < h as f32 + ring {
            for x in [-ring, w as f32 + ring] {
                let z = s;
                i += 1;
                let jx = x + (hash2(x * 1.3, z) - 0.5) * 1.2;
                let jz = z + (hash2(z, x * 0.7) - 0.5) * 1.6;
                if field.height(jx, jz) < 0.15 {
                    continue; // mantém as saídas de estrada livres
                }
                let y = field.height(jx, jz) - 0.05;
                if pines || i % 3 == 0 {
                    push_pine(kit, jx, jz, y, season);
                } else {
                    push_tree(kit, jx, jz, y, season, i as f32);
                }
            }
            s += step;
        }
    }
    push_shore(kit, field, game, map, season);
    // Tufos de grama além das bordas jogáveis (a grama dentro do mapa é dinâmica:
    // `actors::sync_meadow`).
    for ty in -4..h + 4 {
        for tx in -4..w + 4 {
            if tx < 0 || ty < 0 || tx >= w || ty >= h {
                push_meadow_tile(&mut kit.meadow, game, map, field, tx, ty, 1, season);
            }
        }
    }
}

/// Juncos, taboas e seixos onde a grama encontra a água, para lagos e rios perderem o contorno
/// quadriculado dos tiles. `field` diz quais tiles são água.
///
/// Algoritmo, para cada tile de grama (`tiles::GRASS`) com água num dos 4 vizinhos e para cada
/// lado com água:
///
/// ```text
/// r = hash2(tile, lado)
/// ponto na aresta comum: 0,38 do centro em direção à água, deslocado 0,2..0,8 ao longo dela
/// r < 0,55  -> touceira de 9 juncos (um triângulo cada) inclinados para a água;
///              1 em cada 3 ganha uma "salsicha" de taboa (fora do inverno)
/// r < 0,80  -> 3 seixos arredondados (lobos achatados de cinza variado)
/// senão     -> nada (~20% dos lados ficam limpos)
/// ```
///
/// Cada junco é um triângulo como as folhas de grama: base de largura 0,09 e ponta 0,5..0,95
/// acima. A largura da base usa o vetor `side`, perpendicular (no plano XZ) à inclinação do
/// junco: girar `(dx, dz)` de 90° dá `(−dz, dx)`. Se a inclinação for nula, usa o eixo X.
pub fn push_shore(kit: &mut Kit, field: &HeightField, game: &Game, map: MapId, season: Season) {
    let (w, h) = game.map_dims(map);
    let reed_lo = match season {
        Season::Outono => c(0.40, 0.34, 0.14),
        Season::Inverno => c(0.46, 0.44, 0.36),
        _ => c(0.18, 0.40, 0.16),
    };
    let reed_hi = match season {
        Season::Outono => c(0.80, 0.62, 0.30),
        Season::Inverno => c(0.86, 0.86, 0.80),
        _ => c(0.52, 0.76, 0.30),
    };
    for ty in 0..h as i32 {
        for tx in 0..w as i32 {
            if field.water_at(tx, ty) || game.get_tile(map, tx, ty) != tiles::GRASS {
                continue;
            }
            for (dx, dz) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                if !field.water_at(tx + dx, ty + dz) {
                    continue;
                }
                let r = hash2(tx as f32 * 3.1 + dx as f32, ty as f32 * 1.7 + dz as f32);
                // Ponto junto à aresta comum, um pouco para dentro do tile de grama.
                let along = 0.2 + r * 0.6;
                let (ex, ez) = if dx != 0 {
                    (tx as f32 + 0.5 + dx as f32 * 0.38, ty as f32 + along)
                } else {
                    (tx as f32 + along, ty as f32 + 0.5 + dz as f32 * 0.38)
                };
                if r < 0.55 {
                    // Uma touceira de juncos inclinada sobre a água, alguns com cabeça de taboa.
                    for k in 0..9 {
                        let a = hash2(ex * 7.0 + k as f32, ez) * TAU;
                        let base = Vec3::new(ex + a.cos() * 0.12, -0.02, ez + a.sin() * 0.12);
                        let hgt = 0.5 + hash2(ez + k as f32, ex) * 0.45;
                        let lean = Vec3::new(
                            dx as f32 * 0.12 + a.cos() * 0.05,
                            0.0,
                            dz as f32 * 0.12 + a.sin() * 0.05,
                        );
                        let tip = base + Vec3::Y * hgt + lean;
                        let side = Vec3::new(-(tip - base).z, 0.0, (tip - base).x)
                            .normalize_or_zero()
                            * 0.045;
                        let side = if side.length_squared() < 1e-6 {
                            Vec3::X * 0.045
                        } else {
                            side
                        };
                        let i = kit.meadow.positions.len() as u32;
                        let n = [0.0, 0.9, 0.4];
                        kit.meadow.positions.extend_from_slice(&[
                            (base - side).to_array(),
                            (base + side).to_array(),
                            tip.to_array(),
                        ]);
                        kit.meadow.normals.extend_from_slice(&[n, n, n]);
                        kit.meadow
                            .uvs
                            .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]]);
                        kit.meadow
                            .colors
                            .extend_from_slice(&[reed_lo, reed_lo, reed_hi]);
                        kit.meadow.indices.extend_from_slice(&[i, i + 1, i + 2]);
                        if k % 3 == 0 && season != Season::Inverno {
                            // A taboa ocupa de 82% a 98% da altura do junco.
                            let head = base + (tip - base) * 0.82;
                            kit.solid.push_beam(
                                head,
                                head + (tip - base) * 0.16,
                                0.075,
                                c(0.40, 0.22, 0.12),
                            );
                        }
                    }
                } else if r < 0.8 {
                    // Seixos arredondados da margem.
                    for k in 0..3 {
                        let a = hash2(ex + k as f32 * 1.3, ez) * TAU;
                        let p = Vec3::new(ex + a.cos() * 0.16, 0.0, ez + a.sin() * 0.14);
                        let s = 0.07 + hash2(ez, ex + k as f32) * 0.08;
                        let g = 0.52 + hash2(p.x, p.z) * 0.16;
                        kit.solid.push_foliage_lobe(
                            p,
                            Vec3::new(s * 1.3, s * 0.7, s),
                            3,
                            6,
                            c(g * 0.7, g * 0.7, g * 0.72),
                            c(g, g, g * 1.02),
                            c(g * 1.1, g * 1.1, g * 1.08),
                            p.x,
                        );
                    }
                }
            }
        }
    }
}

/// Varal de bandeirolas triangulares entre os pontos `a` e `b`.
///
/// O cordão cede como em `push_bulb_string`, com barriga de 0,45: `p(t) = lerp(a, b, t) − Y ·
/// 0,45 · sin(π·t)`. A bandeirola `i` fica no meio do trecho, em `t0 = (i − 0,5) / flags`: um
/// triângulo de 0,26 de largura ao longo do cordão com a ponta 0,3 abaixo. O triângulo é emitido
/// com `push_quad` repetindo a ponta (o segundo triângulo do quad tem área zero) e duas vezes,
/// com ordens opostas, para ser visível dos dois lados apesar do descarte do verso. Cores em
/// rodízio de 5.
pub fn push_bunting(kit: &mut Kit, a: Vec3, b: Vec3, flags: usize) {
    let colors = [
        c(0.95, 0.42, 0.42),
        c(1.0, 0.84, 0.36),
        c(0.46, 0.72, 0.92),
        c(0.56, 0.82, 0.50),
        c(0.96, 0.62, 0.80),
    ];
    let mut prev = a;
    for i in 1..=flags {
        let t0 = (i as f32 - 0.5) / flags as f32;
        let t = i as f32 / flags as f32;
        let p = a.lerp(b, t) - Vec3::Y * (PI * t).sin() * 0.45;
        let mid = a.lerp(b, t0) - Vec3::Y * (PI * t0).sin() * 0.45;
        kit.gloss.push_beam(prev, p, 0.012, c(0.9, 0.9, 0.85));
        let dir = (b - a).normalize_or_zero() * 0.13;
        let col = colors[i % colors.len()];
        let tip = mid - Vec3::Y * 0.3;
        kit.solid.push_quad(mid - dir, mid + dir, tip, tip, col);
        kit.solid.push_quad(mid + dir, mid - dir, tip, tip, col);
        prev = p;
    }
}

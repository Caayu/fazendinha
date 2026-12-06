//! Ferramentas de mão desenhadas no referencial 3D do personagem e projetadas com a mesma vista
//! do corpo, para que o cabo sempre termine nas mãos e a cabeça da ferramenta gire com o golpe.
//!
//! Cada ferramenta é descrita por uma `ToolPose` (punho, eixo do cabo, direção da lâmina) vinda
//! de `anim.rs`. Aqui a geometria é montada em 3D (pontos como `punho + eixo * d + lâmina * e`)
//! e cada ponto passa pela projeção `p` recebida do humanoide antes de virar primitiva 2D do
//! canvas (`capsule`, `poly`, `line`...). Por isso, ao girar o eixo, a lâmina da enxada aparece
//! de lado, de frente ou de topo sem nenhum desenho extra.
//!
//! Chamado por `humanoid::draw_part` (camada da ferramenta) e, para a ponta da vara, por
//! `animator.rs` via `rod_tip`. Ordem de leitura: `tier_ramp` → `head_distance` → `draw_tool`
//! (comece pela enxada) → `draw_can`.

use bevy::math::{Vec2, Vec3};

use super::{
    canvas::{rgb, Layer, Ramp},
    humanoid::{ToolKind, ToolPose},
};

/// Rampa de cor do metal para cada nível de ferramenta: 0–1 ferro, 2 cobre, 3 prata, 4 ouro,
/// 5 ou mais mithril (ciano).
///
/// O nível vem do inventário (`Extra::tier`). A tesoura de tosquia usa sempre o nível 3 (prata).
pub fn tier_ramp(tier: u8) -> Ramp {
    Ramp::new(match tier {
        0 | 1 => 0x9AA3B4,
        2 => 0xD9824A,
        3 => 0xDDE5F2,
        4 => 0xF2C53D,
        _ => 0x56D9EE,
    })
}

/// Distância do punho até a ponta de trabalho (cabeça da ferramenta), em pixels de sprite, ao
/// longo do eixo.
///
/// Define o comprimento do cabo desenhado, onde fica o borrão de movimento
/// (`humanoid::draw_smear`) e a ponta da vara (`rod_tip`). Ferramentas sem cabo longo (regador,
/// saquinho, tesoura, balde) usam 5 px.
pub fn head_distance(kind: ToolKind) -> f32 {
    match kind {
        ToolKind::Hoe => 15.0,
        ToolKind::Axe => 13.5,
        ToolKind::Pickaxe => 14.0,
        ToolKind::Scythe => 17.0,
        ToolKind::Rod => 24.0,
        _ => 5.0,
    }
}

/// Vetor unitário atravessando a lâmina (perpendicular ao cabo e à lâmina): `axis × edge`.
///
/// Junto com `axis` e `edge` forma uma base 3D local da cabeça da ferramenta, usada para dar
/// largura e espessura às lâminas. Se os dois vetores forem paralelos (produto vetorial quase
/// nulo), usa `X` como reserva.
fn lateral(axis: Vec3, edge: Vec3) -> Vec3 {
    let w = axis.cross(edge);
    if w.length_squared() < 1e-4 {
        Vec3::X
    } else {
        w.normalize()
    }
}

/// Projeção de um ponto local 3D (px) para pixels do sprite: a `View::p` do humanoide, passada
/// como *trait object* para este módulo não depender do tipo privado `View`.
type Proj<'a> = &'a dyn Fn(Vec3) -> Vec2;
/// Profundidade de um ponto local em direção à câmera (px; + = à frente): `View::depth`.
type Depth<'a> = &'a dyn Fn(Vec3) -> f32;

/// Desenha a ferramenta `t` na camada `l`, projetando cada ponto 3D com `p`.
///
/// Padrão geral: cabo de madeira = cápsula de `punho - eixo * 3` (um pouco atrás da mão) até a
/// cabeça; cabeça = polígonos ou cápsulas em metal do nível (`tier_ramp`), montados na base local
/// `eixo` / `edge` / `lateral`. Lâminas planas são desenhadas duas vezes, deslocadas, para ganhar
/// espessura: a face de trás em tom de sombra, a da frente em tom base, mais um fio claro no
/// gume. `depth` só é usada pelo regador (bico atrás ou na frente do corpo); `side` não é usada
/// (só aparece num `let _ = side;` no ramo da enxada).
pub fn draw_tool(l: &mut Layer, t: &ToolPose, p: Proj, depth: Depth, side: bool) {
    let wood = Ramp::new(0xA8713F);
    let metal = tier_ramp(t.tier);
    let axis = t.axis.normalize_or_zero();
    let edge = t.edge.normalize_or_zero();
    let g = t.grip;
    match t.kind {
        ToolKind::Hoe => {
            let end = g + axis * head_distance(t.kind);
            l.capsule(p(g - axis * 3.0), p(end), 1.15, &wood);
            // Encaixe, depois uma lâmina larga e plana pendendo para trás, em direção ao usuário
            // (uma placa definida pela direção da lâmina e pela largura lateral, com um pouco de
            // espessura ao longo do cabo).
            l.capsule(p(end - axis * 1.0), p(end + edge * 1.6), 1.4, &metal);
            let w = lateral(axis, edge);
            // Quadrilátero da lâmina: começa 1,2 px depois do encaixe, termina a 6,4 px e alarga
            // de 2,4 para 2,9 px de meia largura (lâmina levemente trapezoidal).
            let plate = |off: Vec3| -> Vec<Vec2> {
                [
                    end + edge * 1.2 - w * 2.4,
                    end + edge * 1.2 + w * 2.4,
                    end + edge * 6.4 + w * 2.9,
                    end + edge * 6.4 - w * 2.9,
                ]
                .iter()
                .map(|&v| p(v + off))
                .collect()
            };
            let back = plate(axis * 1.4);
            let front = plate(Vec3::ZERO);
            l.poly(&back, metal.shadow());
            l.poly(&front, metal.base());
            // Face de cima iluminada e um gume brilhante.
            l.line(front[0], front[1], metal.light());
            l.line(front[2], front[3], metal.hi());
            let _ = side;
        }
        ToolKind::Axe => {
            let end = g + axis * head_distance(t.kind);
            l.capsule(p(g - axis * 3.0), p(end + axis * 1.5), 1.2, &wood);
            let c = end;
            let w = lateral(axis, edge);
            // Cabeça em cunha: a traseira (oposta ao gume) curta atrás do cabo, o gume alargado
            // na frente (ao longo de `edge`); duas faces deslocadas ±1,1 px na lateral dão
            // espessura.
            let head = |off: Vec3| -> Vec<Vec2> {
                [
                    c - edge * 2.2 - axis * 1.6,
                    c - edge * 2.2 + axis * 1.6,
                    c + edge * 3.4 + axis * 1.8,
                    c + edge * 5.8 + axis * 3.6,
                    c + edge * 6.4 - axis * 3.4,
                    c + edge * 3.4 - axis * 1.8,
                ]
                .iter()
                .map(|&v| p(v + off))
                .collect()
            };
            l.poly(&head(-w * 1.1), metal.shadow());
            let pts = head(w * 1.1);
            l.poly(&pts, metal.base());
            // Gume brilhante (vértices 3–4), traseira em sombra e um reflexo claro na face.
            l.line(pts[3], pts[4], metal.hi());
            l.line(pts[0], pts[1], metal.shadow());
            l.line(
                p(c - axis * 1.2 + w * 1.1),
                p(c + edge * 3.0 - axis * 1.4 + w * 1.1),
                metal.light(),
            );
        }
        ToolKind::Pickaxe => {
            let end = g + axis * head_distance(t.kind);
            l.capsule(p(g - axis * 3.0), p(end + axis * 1.0), 1.15, &wood);
            // Picareta de duas pontas curvas: para cada lado (`s` = ±1), duas cápsulas afinando
            // (centro → meio → ponta) que recuam ao longo do cabo, formando o arco.
            let c = end;
            for s in [1.0f32, -1.0] {
                let mid = c + edge * (3.6 * s) - axis * 0.4;
                let tip = c + edge * (7.4 * s) - axis * 2.6;
                l.capsule2(p(c), p(mid), 1.9, 1.5, &metal);
                l.capsule2(p(mid), p(tip), 1.5, 0.55, &metal);
            }
            // Olho da picareta (onde o cabo atravessa) e a ponta do cabo aparecendo no meio.
            l.ellipsoid(p(c), Vec2::splat(1.9), &metal);
            l.ellipsoid(p(c + axis * 0.4), Vec2::splat(0.9), &wood);
        }
        ToolKind::Scythe => {
            let end = g + axis * head_distance(t.kind);
            l.capsule(p(g - axis * 4.0), p(end), 1.05, &wood);
            // Manopla lateral, a 6 px do punho.
            l.capsule(
                p(g + axis * 6.0),
                p(g + axis * 6.0 + edge * 2.6),
                0.9,
                &wood,
            );
            // Lâmina em crescente: sai da cabeça na direção de `edge` e curva de volta para o
            // cabo. Curva paramétrica em k = 0..1 (9 segmentos):
            //   ponto(k) = fim + edge * 10.5k - eixo * 3.6k² + eixo * 0.6
            // o termo quadrático (parábola) faz a ponta recuar cada vez mais; o raio afina de
            // 1,5 a 0,45 px até a ponta.
            let mut prev = end;
            for i in 1..=9 {
                let k = i as f32 / 9.0;
                let pt = end + edge * (10.5 * k) - axis * (3.6 * k * k) + axis * 0.6;
                let r = 1.5 - k * 1.05;
                l.capsule2(p(prev), p(pt), r + 0.15, r, &metal);
                prev = pt;
            }
            // Fio brilhante ao longo do gume, numa curva paralela um pouco deslocada.
            let mut prev = end + axis * 0.6;
            for i in 1..=9 {
                let k = i as f32 / 9.0;
                let pt =
                    end + edge * (10.0 * k) - axis * (3.6 * k * k) + axis * 1.4 - axis * k * 0.6;
                l.line(p(prev), p(pt), metal.hi());
                prev = pt;
            }
        }
        ToolKind::Can => draw_can(l, t, p, depth, &metal),
        ToolKind::Rod => {
            let bamboo = Ramp::new(0xD1A64E);
            let cork = Ramp::new(0x8A5A34);
            let len = head_distance(t.kind);
            // Empunhadura de cortiça em volta da mão (3,5 px atrás a 2,5 px à frente do punho).
            l.capsule(p(g - axis * 3.5), p(g + axis * 2.5), 1.3, &cork);
            // A vara verga em direção à linha quando um peixe puxa: cada ponto desce
            // `bend * 6 * k²` px (k = 0 na cortiça, 1 na ponta), uma curva parabólica que se
            // acentua na ponta, como uma vara flexível. 8 segmentos de bambu afinando.
            let down = Vec3::new(0.0, -1.0, 0.0);
            let mut prev = g + axis * 2.5;
            for i in 1..=8 {
                let k = i as f32 / 8.0;
                let pt = g + axis * (2.5 + (len - 2.5) * k) + down * (t.bend * 6.0 * k * k);
                let r = 0.95 - k * 0.5;
                l.capsule2(p(prev), p(pt), r + 0.1, r, &bamboo);
                prev = pt;
            }
            // Carretilha, com um pixel de brilho no centro.
            let reel = g + axis * 1.0 + edge * 1.8;
            l.ellipsoid(p(reel), Vec2::new(1.6, 1.6), &Ramp::new(0x6E7686));
            l.set(p(reel).x as i32, p(reel).y as i32, rgb(0xE8ECF2));
        }
        ToolKind::Pouch => {
            // Saquinho de sementes pendurado logo abaixo da mão, com a amarração em cima.
            let sack = Ramp::new(0xB98C55);
            let c = p(g + Vec3::new(0.0, -1.5, 0.6));
            l.ellipsoid(c, Vec2::new(2.8, 2.4), &sack);
            l.hline(
                c.x as i32 - 1,
                c.x as i32 + 1,
                (c.y - 2.0) as i32,
                Ramp::new(0x6E4A2C).base(),
            );
        }
        ToolKind::Shears => {
            // Duas lâminas de prata abertas em V (±0,9 px na direção `edge`) e o cabo vermelho
            // na mão.
            let m = tier_ramp(3);
            let c = g + axis * 2.0;
            for s in [-1.0f32, 1.0] {
                l.capsule2(p(c), p(c + axis * 5.5 + edge * (0.9 * s)), 0.9, 0.45, &m);
            }
            l.ellipsoid(p(g), Vec2::splat(1.4), &Ramp::new(0xC8423A));
        }
        ToolKind::Bucket => {
            // Balde no chão: cilindro 6 × 5 px abaixo da alça, com as duas hastes da alça
            // subindo até o ponto `grip`.
            let pail = Ramp::new(0xB8C2CE);
            let c = p(g + Vec3::new(0.0, -3.0, 0.5));
            l.cylinder(c.x - 3.0, c.y - 2.0, c.x + 3.0, c.y + 3.0, 1.0, &pail);
            l.line(Vec2::new(c.x - 3.0, c.y - 2.0), p(g), pail.shadow());
            l.line(Vec2::new(c.x + 3.0, c.y - 2.0), p(g), pail.shadow());
        }
    }
}

/// Regador: o corpo pende da alça e o bico aponta ao longo de `edge` (inclinado para despejar).
///
/// O corpo é um `cylinder` 8,8 × 7,2 px centrado 3,8 px abaixo da mão; o bico vai de 3,4 a
/// 9,5 px do centro na direção `edge`, subindo 1,8 px. A ordem de pintura dentro da própria
/// camada depende da profundidade: se a ponta do bico está mais longe da câmera que o corpo, o
/// bico é desenhado antes (fica atrás); senão, depois. Com `pouring`, desenha três filetes de
/// água (7, 9 e 6 px) caindo do bico, com um pixel claro a cada 3.
fn draw_can(l: &mut Layer, t: &ToolPose, p: Proj, depth: Depth, metal: &Ramp) {
    let g = t.grip;
    let spout_dir = t.edge.normalize_or_zero();
    // Centro do corpo abaixo da mão e um pouco à frente, na direção do bico.
    let body = g + Vec3::new(0.0, -3.8, 0.0) + spout_dir * 1.0;
    let c = p(body);
    let spout_base = body + spout_dir * 3.4;
    let spout_tip = body + spout_dir * 9.5 + Vec3::Y * 1.8;
    // Algoritmo do pintor dentro da ferramenta: o bico está atrás do corpo?
    let behind = depth(spout_tip) < depth(body);
    if behind {
        l.capsule2(p(spout_base), p(spout_tip), 1.1, 0.8, metal);
        l.ellipsoid(p(spout_tip), Vec2::splat(1.4), metal);
    }
    l.cylinder(c.x - 4.4, c.y - 3.6, c.x + 4.4, c.y + 3.6, 1.8, metal);
    // Borda de cima e uma faixa pintada.
    l.hline(
        c.x as i32 - 3,
        c.x as i32 + 3,
        (c.y - 3.1) as i32,
        metal.hi(),
    );
    let band = Ramp::new(0x4F8FC0);
    for x in (c.x - 4.2) as i32..=(c.x + 4.0) as i32 {
        l.paint(x, (c.y + 0.8) as i32, band.base());
    }
    // Alça: duas linhas do topo do regador até a mão (uma em sombra, outra no tom base).
    l.line(
        p(body + Vec3::new(0.0, 3.0, 0.0) - spout_dir * 2.2),
        p(g),
        metal.shadow(),
    );
    l.line(
        p(body + Vec3::new(0.0, 3.0, 0.0) + spout_dir * 1.2),
        p(g),
        metal.base(),
    );
    if !behind {
        l.capsule2(p(spout_base), p(spout_tip), 1.1, 0.8, metal);
        l.ellipsoid(p(spout_tip), Vec2::splat(1.5), metal);
    }
    if t.pouring {
        // Água caindo do crivo em alguns filetes de pixels (azul semitransparente).
        let tip = p(spout_tip);
        let water = [150, 214, 255, 230];
        let light = [228, 248, 255, 240];
        // (deslocamento horizontal em px, comprimento do filete em px)
        for (dx, len) in [(-1.0f32, 7.0f32), (0.0, 9.0), (1.0, 6.0)] {
            for k in 0..len as i32 {
                let col = if (k + dx as i32) % 3 == 0 {
                    light
                } else {
                    water
                };
                l.set((tip.x + dx) as i32, (tip.y + 1.0) as i32 + k, col);
            }
        }
    }
}

/// Ponta da vara de pesca no referencial do personagem (px): onde a linha sai da vara.
///
/// Usa a mesma fórmula do último segmento desenhado em `draw_tool` (`punho + eixo * 24` e a
/// queda `bend * 6`), então a linha 3D de `actors.rs` começa exatamente na ponta visível.
/// `animator.rs` projeta o ponto com `humanoid::project` e o converte para o mundo.
pub fn rod_tip(t: &ToolPose) -> Vec3 {
    let axis = t.axis.normalize_or_zero();
    let len = head_distance(ToolKind::Rod);
    t.grip + axis * len + Vec3::new(0.0, -t.bend * 6.0, 0.0)
}

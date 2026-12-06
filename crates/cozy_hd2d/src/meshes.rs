//! Malhas 3D procedurais do HD-2D: arquitetura (caixas, vigas, telhados de telhas), vegetação
//! (troncos, copas), quads de sprite, sombras de contato e a retícula de seleção de tile.
//!
//! Toda estrutura 3D se alinha 1:1 com o grid de tiles do `fazendinha_wasm::world::Game` (a
//! fazenda tem 44 × 32 tiles): `1.0` unidade de mundo = 1 tile = 16 pixels da simulação,
//! `X = tx`, `Z = ty`, chão em `Y = 0.0` (ver `coords.rs`).
//!
//! **Convenções de geometria usadas em todo o arquivo.**
//!
//! * Sistema de coordenadas destro do Bevy: `+X` leste, `+Y` para cima, `+Z` sul (o lado em que
//!   fica a câmera, que olha para o norte e para baixo a 40°).
//! * Malhas indexadas em lista de triângulos (`PrimitiveTopology::TriangleList`): os vértices
//!   ficam em vetores paralelos (posição, normal, UV, cor; o vértice `i` é a entrada `i` de cada
//!   vetor) e `indices` lista os vértices de cada triângulo, de três em três.
//! * *Winding*: a face da frente de um triângulo `(a, b, c)` é a vista de onde os vértices
//!   aparecem em sentido anti-horário, que é o lado para onde aponta `(b - a) × (c - a)` (regra
//!   da mão direita). O Bevy usa esse padrão (`FrontFace::Ccw`) e, por padrão, o
//!   `StandardMaterial` descarta as faces de trás (*back-face culling*); por isso cada função
//!   escolhe a ordem dos índices para a frente apontar para fora.
//! * UV: `(0, 0)` é o canto superior esquerdo da textura e `v` cresce para baixo.
//! * Cores por vértice em RGBA **linear** (`srgb_lin` converte de sRGB): o shader multiplica a
//!   cor do material por elas, então uma única malha branca pode ter várias cores sem texturas.
//!   Juntar muitas peças num só `MeshBuilder` faz delas uma única malha e uma única chamada de
//!   desenho.
//!
//! Quem usa: os construtores de cena (`scene/*.rs`, sobretudo `scene/kit.rs`), os atores
//! (`actors.rs`) e o animador. Ordem de leitura sugerida: `MeshBuilder` → `push_quad` →
//! `push_box` → `push_foliage_lobe` → `build_grounded_sprite_quad` → `build_folded_sprite_quad`.

use std::f32::consts::{PI, TAU};

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Acumulador de geometria indexada (posições, normais, UVs e cores RGBA lineares por vértice).
///
/// Peças arquitetônicas e botânicas de várias partes vão todas para o mesmo builder e viram uma
/// só malha (`into_mesh`), reduzindo as chamadas de desenho. Os quatro vetores de atributos têm
/// sempre o mesmo comprimento (um item por vértice); cada `push_*` acrescenta vértices e os
/// índices dos seus triângulos, com os índices deslocados pelo número de vértices que já havia.
#[derive(Default)]
pub struct MeshBuilder {
    /// Posição de cada vértice, em unidades de mundo (ou locais, se a entidade tiver transform).
    pub positions: Vec<[f32; 3]>,
    /// Normal de cada vértice (vetor unitário usado na iluminação).
    pub normals: Vec<[f32; 3]>,
    /// Coordenada de textura de cada vértice, `0..1`.
    pub uvs: Vec<[f32; 2]>,
    /// Cor RGBA linear de cada vértice, multiplicada pela cor do material.
    pub colors: Vec<[f32; 4]>,
    /// Índices dos vértices, três por triângulo (lista de triângulos).
    pub indices: Vec<u32>,
}

/// Converte uma cor sRGB (0..1 por canal, como as cores escolhidas "a olho") em RGBA linear
/// opaco, o formato esperado nas cores por vértice.
///
/// sRGB é codificado com gama (mais precisão nos tons escuros); a iluminação é calculada em
/// espaço linear. Passar sRGB direto como cor de vértice deixaria tudo claro e desbotado.
pub fn srgb_lin(r: f32, g: f32, b: f32) -> [f32; 4] {
    Color::srgb(r, g, b).to_linear().to_f32_array()
}

/// Pseudoaleatório determinístico em `[0, 1)` a partir de uma posição `(x, z)`.
///
/// É o hash clássico de shaders `fract(sin(dot(p, (127,1; 311,7))) · 43758,547)`: o seno de um
/// produto escalar com constantes "estranhas", multiplicado por um número grande, espalha
/// posições vizinhas em valores sem relação aparente. `s - s.floor()` é a parte fracionária
/// sempre não negativa. Os construtores de cena o usam para variar cor, tamanho e rotação de
/// props pela posição: a mesma cena sai sempre igual, sem guardar sementes.
pub fn hash2(x: f32, z: f32) -> f32 {
    let s = (x * 127.1 + z * 311.7).sin() * 43758.547;
    s - s.floor()
}

impl MeshBuilder {
    /// Verdadeiro se nenhum triângulo foi acrescentado (não vale a pena criar a malha).
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Acrescenta um quadrilátero plano com normal calculada pela regra da mão direita.
    ///
    /// Os cantos `p0..p3` devem seguir o contorno do quad, em sentido anti-horário visto do lado
    /// que deve ficar visível. A normal é `normalize((p1 - p0) × (p2 - p0))`, calculada pelo
    /// primeiro triângulo (supõe um quad plano). Ver `push_quad_with_normal`.
    pub fn push_quad(&mut self, p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, color: [f32; 4]) {
        let normal = (p1 - p0).cross(p2 - p0).normalize_or_zero();
        self.push_quad_with_normal(p0, p1, p2, p3, normal, color);
    }

    /// Acrescenta um quadrilátero com uma normal escolhida (4 vértices, 2 triângulos).
    ///
    /// Útil quando a normal "verdadeira" não é a desejada (por exemplo, sprites cuja normal é
    /// inclinada para cima para receber luz do céu por igual). Mapeamento de UV: `p0 → (0, 1)`
    /// (baixo-esquerda da textura), `p1 → (1, 1)`, `p2 → (1, 0)`, `p3 → (0, 0)` (topo-esquerda).
    /// Os triângulos são `(0, 1, 2)` e `(0, 2, 3)`, um leque a partir de `p0`, ambos com o mesmo
    /// sentido de giro dos cantos.
    pub fn push_quad_with_normal(
        &mut self,
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        p3: Vec3,
        normal: Vec3,
        color: [f32; 4],
    ) {
        // Índice do primeiro vértice novo: os índices deste quad são relativos a ele.
        let base = self.positions.len() as u32;
        let n = normal.to_array();
        self.positions.extend_from_slice(&[
            p0.to_array(),
            p1.to_array(),
            p2.to_array(),
            p3.to_array(),
        ]);
        self.normals.extend_from_slice(&[n, n, n, n]);
        self.uvs
            .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        self.colors.extend_from_slice(&[color, color, color, color]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Caixa alinhada aos eixos de `min` a `max`, com um escurecimento vertical sutil perto da
    /// base (uma oclusão ambiente "de mentira").
    ///
    /// Seis faces de 4 vértices próprios cada (24 vértices, 12 triângulos): os vértices não são
    /// compartilhados entre faces para que cada face tenha a sua normal reta (quinas duras). Nas
    /// quatro laterais a cor vai de `base_dark` embaixo até `color` em cima (`push_quad_gradient`);
    /// o topo usa `color` e a base, `base_dark`. `base_dark` multiplica R, G e B por 0,82, 0,84 e
    /// 0,88: mais escuro e levemente azulado, como uma sombra fria de céu.
    pub fn push_box(&mut self, min: Vec3, max: Vec3, color: [f32; 4]) {
        let base_dark = [color[0] * 0.82, color[1] * 0.84, color[2] * 0.88, color[3]];
        // Cantos nomeados por `pXYZ`, com 0 = mínimo e 1 = máximo em cada eixo.
        let p000 = Vec3::new(min.x, min.y, min.z);
        let p100 = Vec3::new(max.x, min.y, min.z);
        let p101 = Vec3::new(max.x, min.y, max.z);
        let p001 = Vec3::new(min.x, min.y, max.z);
        let p010 = Vec3::new(min.x, max.y, min.z);
        let p110 = Vec3::new(max.x, max.y, min.z);
        let p111 = Vec3::new(max.x, max.y, max.z);
        let p011 = Vec3::new(min.x, max.y, max.z);

        // Frente (+Z, voltada para a câmera), trás (-Z), direita (+X), esquerda (-X), topo (+Y),
        // base (-Y). Em cada lateral os dois primeiros cantos são os de baixo.
        self.push_quad_gradient(p001, p101, p111, p011, base_dark, color);
        self.push_quad_gradient(p100, p000, p010, p110, base_dark, color);
        self.push_quad_gradient(p101, p100, p110, p111, base_dark, color);
        self.push_quad_gradient(p000, p001, p011, p010, base_dark, color);
        self.push_quad(p011, p111, p110, p010, color);
        self.push_quad(p000, p100, p101, p001, base_dark);
    }

    /// Quadrilátero com cor em degradê: `bottom_col` em `p0` e `p1`, `top_col` em `p2` e `p3`.
    ///
    /// A GPU interpola as cores dos vértices ao longo dos triângulos, então o degradê sai de
    /// graça, sem textura. Normal, UVs e índices seguem as mesmas regras de `push_quad`.
    pub fn push_quad_gradient(
        &mut self,
        p0: Vec3,
        p1: Vec3,
        p2: Vec3,
        p3: Vec3,
        bottom_col: [f32; 4],
        top_col: [f32; 4],
    ) {
        let normal = (p1 - p0).cross(p2 - p0).normalize_or_zero().to_array();
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&[
            p0.to_array(),
            p1.to_array(),
            p2.to_array(),
            p3.to_array(),
        ]);
        self.normals
            .extend_from_slice(&[normal, normal, normal, normal]);
        self.uvs
            .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        self.colors
            .extend_from_slice(&[bottom_col, bottom_col, top_col, top_col]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Viga orientada de `a` até `b`, com seção quadrada de lado `thickness` (unidades de mundo).
    ///
    /// Monta uma base ortonormal em volta do eixo da viga:
    ///
    /// ```text
    /// dir  = normalize(b - a)                       eixo da viga
    /// ref  = Y, ou X se a viga for quase vertical   (|dir.y| > 0,92: evita produto vetorial nulo)
    /// side = normalize(dir × ref) · thickness/2     meia largura
    /// up   = normalize(side × dir) · thickness/2    meia altura, perpendicular aos dois
    /// cantos em a e em b: ± side ± up
    /// ```
    ///
    /// Depois acrescenta 4 faces laterais e 2 tampas (6 quads, 24 vértices). Vigas de
    /// comprimento ~0 são ignoradas.
    ///
    /// Observação: com esta ordem de cantos, `(p1 - p0) × (p2 - p0)` aponta para **dentro** da
    /// viga em todas as faces (por exemplo, a face de baixo recebe normal `+Y`). Com o descarte
    /// de faces de trás, o que aparece de fora são as paredes internas do lado oposto.
    pub fn push_beam(&mut self, a: Vec3, b: Vec3, thickness: f32, color: [f32; 4]) {
        let dir = (b - a).normalize_or_zero();
        if dir.length_squared() < 0.001 {
            return;
        }
        let ref_up = if dir.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
        let side = dir.cross(ref_up).normalize() * (thickness * 0.5);
        let up = side.cross(dir).normalize() * (thickness * 0.5);

        // Cantos da seção em `a` (a0..a3) e em `b` (b0..b3), na mesma ordem em volta do eixo.
        let a0 = a - side - up;
        let a1 = a + side - up;
        let a2 = a + side + up;
        let a3 = a - side + up;
        let b0 = b - side - up;
        let b1 = b + side - up;
        let b2 = b + side + up;
        let b3 = b - side + up;

        self.push_quad(a0, a1, b1, b0, color);
        self.push_quad(a1, a2, b2, b1, color);
        self.push_quad(a2, a3, b3, b2, color);
        self.push_quad(a3, a0, b0, b3, color);
        self.push_quad(b0, b1, b2, b3, color);
        self.push_quad(a3, a2, a1, a0, color);
    }

    /// Cilindro vertical afunilado: tronco de árvore, coluna, poste.
    ///
    /// `base_center` é o centro da base (no chão); `height`, `r_bottom` e `r_top` em unidades de
    /// mundo; `sides` é o número de faces laterais. A cor vai de `bottom_col` a `top_col`.
    ///
    /// Algoritmo:
    ///
    /// ```text
    /// para i em 0..=sides:                 (sides + 1 colunas: a última repete a primeira)
    ///     a = i / sides · 2π
    ///     vértice de baixo: base + (cos a · r_bottom, 0,      sin a · r_bottom), uv (i/sides, 1)
    ///     vértice de cima:  base + (cos a · r_top,    height, sin a · r_top),    uv (i/sides, 0)
    /// para cada lado: 2 triângulos ligando as colunas i e i+1 (frente para fora)
    /// se r_top > 0,01: tampa de cima em leque, com vértices próprios e normal +Y
    /// ```
    ///
    /// A coluna repetida existe por causa da costura do UV: o mesmo ponto precisa de `u = 0` e
    /// de `u = 1`. A normal lateral é `normalize(cos a, 0,15, sin a)`, levemente inclinada para
    /// cima (não é a normal exata do cone; faz o tronco pegar um pouco mais de luz do céu). A
    /// tampa não reaproveita os vértices da lateral para manter a quina dura entre as duas. Não
    /// há tampa de baixo (fica apoiada no chão). Vértices: `2(sides + 1)`, mais `2·sides + 1`
    /// com tampa.
    #[allow(clippy::too_many_arguments)]
    pub fn push_tapered_cylinder(
        &mut self,
        base_center: Vec3,
        height: f32,
        r_bottom: f32,
        r_top: f32,
        sides: usize,
        bottom_col: [f32; 4],
        top_col: [f32; 4],
    ) {
        let start = self.positions.len() as u32;
        for i in 0..=sides {
            let a = (i as f32 / sides as f32) * TAU;
            let (s, c) = a.sin_cos();
            let dir = Vec3::new(c, 0.15, s).normalize();
            let pb = base_center + Vec3::new(c * r_bottom, 0.0, s * r_bottom);
            let pt = base_center + Vec3::new(c * r_top, height, s * r_top);
            let u = i as f32 / sides as f32;
            self.positions.push(pb.to_array());
            self.normals.push(dir.to_array());
            self.uvs.push([u, 1.0]);
            self.colors.push(bottom_col);

            self.positions.push(pt.to_array());
            self.normals.push(dir.to_array());
            self.uvs.push([u, 0.0]);
            self.colors.push(top_col);
        }
        for i in 0..sides as u32 {
            // Vértices intercalados: `i0` = baixo da coluna i, `i0 + 1` = cima da coluna i,
            // `i0 + 2` = baixo da coluna i+1, `i0 + 3` = cima da coluna i+1.
            let i0 = start + i * 2;
            self.indices
                .extend_from_slice(&[i0, i0 + 3, i0 + 2, i0, i0 + 1, i0 + 3]);
        }
        // Tampa de cima só se o topo não terminar em ponta (r_top > 0,01).
        if r_top > 0.01 {
            let center_idx = self.positions.len() as u32;
            self.positions
                .push((base_center + Vec3::Y * height).to_array());
            self.normals.push([0.0, 1.0, 0.0]);
            self.uvs.push([0.5, 0.5]);
            self.colors.push(top_col);
            for i in 0..sides as u32 {
                let a = ((i as f32) / sides as f32) * TAU;
                let b = (((i + 1) as f32) / sides as f32) * TAU;
                let p0 = base_center + Vec3::new(a.cos() * r_top, height, a.sin() * r_top);
                let p1 = base_center + Vec3::new(b.cos() * r_top, height, b.sin() * r_top);
                let idx0 = self.positions.len() as u32;
                self.positions
                    .extend_from_slice(&[p0.to_array(), p1.to_array()]);
                self.normals.extend_from_slice(&[[0.0, 1.0, 0.0]; 2]);
                self.uvs.extend_from_slice(&[[0.5, 0.5]; 2]);
                self.colors.extend_from_slice(&[top_col, top_col]);
                // (centro, p1, p0): anti-horário visto de cima, frente para +Y.
                self.indices
                    .extend_from_slice(&[center_idx, idx0 + 1, idx0]);
            }
        }
    }

    /// Telhado de duas águas com a cumeeira paralela ao eixo X, coberto por fiadas de telhas
    /// em degraus, em 3D.
    ///
    /// O telhado ocupa `x0..x1` × `z0..z1`; os beirais ficam na altura `eave_y` (em `z0` e `z1`)
    /// e a cumeeira na altura `ridge_y`, no meio (`z_mid`). `courses` é o número de fiadas por
    /// água; `base_col` é a cor de base (cada fiada varia um pouco).
    ///
    /// ```text
    /// corte visto do leste (Z cresce para a direita, rumo à câmera)
    ///
    ///                  rl/rr  (ridge_y, z_mid)
    ///                   /\
    ///      água de trás /  \ água da frente
    ///                 /    \
    ///   bl/br (eave, z0)    fl/fr (eave, z1)
    ///        └──── base (underside) ────┘
    /// ```
    ///
    /// 1. **Casco**: as duas águas e uma base plana na altura do beiral. A base fecha o volume
    ///    para o mapa de sombra não deixar "vazar" luz por baixo do telhado.
    /// 2. **Fiadas**: para cada fiada `c`, `t0..t1` é o trecho da água entre o beiral (`t = 0`) e
    ///    a cumeeira (`t = 1`). Cada fiada é uma placa levantada `step_lift` (0,045) na borda de
    ///    baixo e `0,35 · step_lift` na de cima, e com a borda de baixo avançada 0,03 para o
    ///    beiral: assim ela cobre a de baixo e forma um degrau. Na água da frente (voltada para
    ///    a câmera) um "lábio" vertical de altura `step_lift` fecha o degrau; a água de trás não
    ///    tem lábio (a câmera não a vê de frente).
    ///
    /// Tom de cada fiada: `shade = 0,88 + 0,20 · ((c·7 mod 5) / 4) + 0,08 · t0`. O termo
    /// `(c·7 mod 5)` percorre 0, 2, 4, 1, 3, ... (uma sequência que parece aleatória), então as
    /// fiadas alternam entre 0,88 e 1,08 do tom de base, ficando um pouco mais claras perto da
    /// cumeeira; cada canal é limitado a 1. Custo: `3 + 3·courses` quads.
    #[allow(clippy::too_many_arguments)]
    pub fn push_shingled_gable_roof(
        &mut self,
        x0: f32,
        x1: f32,
        z0: f32,
        z1: f32,
        eave_y: f32,
        ridge_y: f32,
        courses: usize,
        base_col: [f32; 4],
    ) {
        let z_mid = (z0 + z1) * 0.5;
        // Distância horizontal (em Z) do beiral até a cumeeira.
        let half_span = (z1 - z0) * 0.5;

        // Casco sólido (as duas águas e a base), para não haver vazamento de luz no mapa de
        // sombra. Nome dos cantos: 1ª letra f = frente (z1), b = trás (z0), r = cumeeira
        // (*ridge*); 2ª letra l = x0, r = x1.
        let fl = Vec3::new(x0, eave_y, z1);
        let fr = Vec3::new(x1, eave_y, z1);
        let bl = Vec3::new(x0, eave_y, z0);
        let br = Vec3::new(x1, eave_y, z0);
        let rl = Vec3::new(x0, ridge_y, z_mid);
        let rr = Vec3::new(x1, ridge_y, z_mid);
        // Cor da parte de baixo e dos lábios: o tom de base escurecido (sombra).
        let underside = [
            base_col[0] * 0.55,
            base_col[1] * 0.55,
            base_col[2] * 0.60,
            1.0,
        ];
        self.push_quad(fl, fr, rr, rl, base_col);
        self.push_quad(br, bl, rl, rr, base_col);
        self.push_quad(bl, br, fr, fl, underside);

        // Fiadas de telhas sobrepostas, em 3D, nas duas águas: frente (+Z) e trás (-Z).
        for c in 0..courses {
            // Frações da água ocupadas por esta fiada (0 = beiral, 1 = cumeeira).
            let t0 = c as f32 / courses as f32;
            let t1 = (c + 1) as f32 / courses as f32;
            let shade = 0.88 + 0.20 * ((c * 7 % 5) as f32 / 4.0) + t0 * 0.08;
            let col = [
                (base_col[0] * shade).min(1.0),
                (base_col[1] * shade).min(1.0),
                (base_col[2] * shade).min(1.0),
                1.0,
            ];
            // Altura do degrau entre fiadas, em unidades de mundo.
            let step_lift = 0.045;

            // Água da frente (+Z): t = 0 no beiral z1, t = 1 na cumeeira z_mid.
            let fz0 = z1 - half_span * t0 + 0.03;
            let fz1 = z1 - half_span * t1;
            let fy0 = eave_y + (ridge_y - eave_y) * t0 + step_lift;
            let fy1 = eave_y + (ridge_y - eave_y) * t1 + step_lift * 0.35;
            self.push_quad(
                Vec3::new(x0, fy0, fz0),
                Vec3::new(x1, fy0, fz0),
                Vec3::new(x1, fy1, fz1),
                Vec3::new(x0, fy1, fz1),
                col,
            );
            // Lábio da telha: a face vertical do degrau, voltada para +Z.
            self.push_quad(
                Vec3::new(x0, fy0 - step_lift, fz0),
                Vec3::new(x1, fy0 - step_lift, fz0),
                Vec3::new(x1, fy0, fz0),
                Vec3::new(x0, fy0, fz0),
                underside,
            );

            // Água de trás (-Z): t = 0 no beiral z0, t = 1 na cumeeira z_mid. Mesmas alturas da
            // frente; os cantos vão de x1 para x0 para a face apontar para -Z e para cima.
            let bz0 = z0 + half_span * t0 - 0.03;
            let bz1 = z0 + half_span * t1;
            self.push_quad(
                Vec3::new(x1, fy0, bz0),
                Vec3::new(x0, fy0, bz0),
                Vec3::new(x0, fy1, bz1),
                Vec3::new(x1, fy1, bz1),
                col,
            );
        }
    }

    /// Oitão: o triângulo de parede que fecha a ponta do telhado de duas águas, no plano
    /// `X = x`, de `z0` a `z1` na altura `eave_y` até a cumeeira `ridge_y` em `z_mid`.
    ///
    /// `facing_pos_x` escolhe para que lado a face aponta (`+X` ou `-X`); a normal é fixada
    /// nesse eixo e a ordem dos índices é invertida conforme o lado, para que o triângulo seja
    /// anti-horário visto de fora. UVs: os cantos do beiral embaixo, a ponta no meio do topo.
    #[allow(clippy::too_many_arguments)]
    pub fn push_gable_wall_triangle(
        &mut self,
        x: f32,
        z0: f32,
        z1: f32,
        eave_y: f32,
        ridge_y: f32,
        facing_pos_x: bool,
        color: [f32; 4],
    ) {
        let z_mid = (z0 + z1) * 0.5;
        let base = self.positions.len() as u32;
        let n = if facing_pos_x {
            [1.0, 0.0, 0.0]
        } else {
            [-1.0, 0.0, 0.0]
        };
        let p0 = Vec3::new(x, eave_y, z0);
        let p1 = Vec3::new(x, eave_y, z1);
        let p2 = Vec3::new(x, ridge_y, z_mid);
        self.positions
            .extend_from_slice(&[p0.to_array(), p1.to_array(), p2.to_array()]);
        self.normals.extend_from_slice(&[n, n, n]);
        self.uvs
            .extend_from_slice(&[[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]]);
        self.colors.extend_from_slice(&[color, color, color]);
        if facing_pos_x {
            self.indices.extend_from_slice(&[base + 1, base, base + 2]);
        } else {
            self.indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }

    /// Tufo de folhagem esculpido: um esferoide em latitude/longitude com uma ondulação
    /// orgânica suave e degradê de cor por altura (sol em cima, céu frio embaixo).
    ///
    /// `center` e `radii` (raios por eixo, em unidades de mundo) definem o elipsoide; `rings`
    /// são as divisões de latitude e `sectors` as de longitude; as três cores formam o degradê
    /// de baixo, do meio e de cima; `seed` desloca a ondulação para tufos vizinhos não ficarem
    /// iguais.
    ///
    /// Matemática (para cada vértice da grade `(r, s)`):
    ///
    /// ```text
    /// v = r / rings,   φ = v·π        (0 = topo, π = base)
    /// u = s / sectors, θ = u·2π       (volta em torno de Y)
    /// unit = (sin φ · cos θ, cos φ, sin φ · sin θ)          ponto da esfera unitária
    /// bump = 1 + 0,11 · sin(3θ + seed) · sin φ + 0,07 · cos(4φ + 1,7·seed)
    /// pos  = center + unit · radii · bump                   (produto componente a componente)
    /// n    = normalize(unit + 0,35·Y)
    /// ```
    ///
    /// `sin(3θ)` faz três "gomos" em volta do tufo e `cos(4φ)` quatro faixas de cima a baixo; o
    /// fator `sin φ` zera os gomos nos polos, onde todos os vértices de um anel coincidem (sem
    /// isso o polo ficaria rasgado). A normal não é a do elipsoide ondulado: é a da esfera
    /// puxada para cima, para a copa ler como iluminada de cima, macia, num visual pintado.
    ///
    /// Cor: `h = cos φ · 0,5 + 0,5` (1 no topo, 0 na base); de 0 a 0,5 vai de `bottom_col` a
    /// `mid_col`, de 0,5 a 1 vai de `mid_col` a `top_col`. Vértices: `(rings + 1)(sectors + 1)`
    /// (linha e coluna repetidas na costura e nos polos); triângulos: `2·rings·sectors`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_foliage_lobe(
        &mut self,
        center: Vec3,
        radii: Vec3,
        rings: usize,
        sectors: usize,
        bottom_col: [f32; 4],
        mid_col: [f32; 4],
        top_col: [f32; 4],
        seed: f32,
    ) {
        let start = self.positions.len() as u32;
        for r in 0..=rings {
            let v = r as f32 / rings as f32;
            let phi = v * PI; // 0 = topo (+Y), PI = base (-Y)
            let (sin_p, cos_p) = phi.sin_cos();

            let h_t = (cos_p * 0.5 + 0.5).clamp(0.0, 1.0); // 1 no topo, 0 na base
            let col = if h_t > 0.5 {
                let k = (h_t - 0.5) * 2.0;
                [
                    mid_col[0] + (top_col[0] - mid_col[0]) * k,
                    mid_col[1] + (top_col[1] - mid_col[1]) * k,
                    mid_col[2] + (top_col[2] - mid_col[2]) * k,
                    1.0,
                ]
            } else {
                let k = h_t * 2.0;
                [
                    bottom_col[0] + (mid_col[0] - bottom_col[0]) * k,
                    bottom_col[1] + (mid_col[1] - bottom_col[1]) * k,
                    bottom_col[2] + (mid_col[2] - bottom_col[2]) * k,
                    1.0,
                ]
            };

            for s in 0..=sectors {
                let u = s as f32 / sectors as f32;
                let theta = u * TAU;
                let (sin_t, cos_t) = theta.sin_cos();
                let unit = Vec3::new(sin_p * cos_t, cos_p, sin_p * sin_t);

                // Ondulação orgânica suave, para as copas parecerem fofas e esculpidas à mão.
                let lobe_bump = 1.0
                    + 0.11 * (theta * 3.0 + seed).sin() * sin_p
                    + 0.07 * (phi * 4.0 + seed * 1.7).cos();
                let pos = center + unit * radii * lobe_bump;
                // Normal "pintada", puxada para cima: luz farta e macia na copa, como nas
                // ilustrações de Ghibli/Animal Crossing.
                let painterly_n = (unit + Vec3::Y * 0.35).normalize_or_zero();

                self.positions.push(pos.to_array());
                self.normals.push(painterly_n.to_array());
                self.uvs.push([u, v]);
                self.colors.push(col);
            }
        }

        // Vértices por anel (a coluna da costura é repetida).
        let stride = (sectors + 1) as u32;
        for r in 0..rings as u32 {
            for s in 0..sectors as u32 {
                // Quad da grade: i0 = (r, s), i1 = (r, s+1), i2 = (r+1, s), i3 = (r+1, s+1).
                let i0 = start + r * stride + s;
                let i1 = i0 + 1;
                let i2 = i0 + stride;
                let i3 = i2 + 1;
                self.indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
            }
        }
    }

    /// Um tufo de folhagem que faz parte de uma copa maior.
    ///
    /// Cada vértice mistura o arredondado do próprio tufo com o volume da copa inteira
    /// (`crown_center`, `crown_radii`), tanto na normal quanto no degradê de cor: os tufos
    /// recebem luz e sombra como uma única copa macia com tufos suaves, e não como uma pilha de
    /// bolas facetadas separadas (decisão D-29). Mesmo número de vértices de
    /// `push_foliage_lobe`; `cols` = (baixo, meio, cima).
    ///
    /// ```text
    /// pos     = center + unit · radii · bump         (bump menor: 0,09 e 0,05)
    /// rel     = (pos - crown_center) / crown_radii   posição na copa, ≈ -1..1 por eixo
    /// crown_n = normalize(rel / crown_radii)         normal do elipsoide da copa
    /// n       = normalize(unit · 0,32 + crown_n · 0,68 + 0,22·Y)
    /// h       = 0,35 · h_tufo + 0,65 · h_copa        altura para o degradê, 0..1
    /// ```
    ///
    /// A normal de um elipsoide `Σ (pᵢ / rᵢ)² = 1` é o gradiente `2·pᵢ / rᵢ²`, ou seja
    /// `relᵢ / rᵢ` (daí a segunda divisão por `crown_radii`). `VOLUME` (0,68) é o peso da normal
    /// da copa: 1 deixaria a copa lisa como um único elipsoide, 0 voltaria aos tufos isolados.
    #[allow(clippy::too_many_arguments)]
    pub fn push_crown_puff(
        &mut self,
        center: Vec3,
        radii: Vec3,
        rings: usize,
        sectors: usize,
        crown_center: Vec3,
        crown_radii: Vec3,
        cols: ([f32; 4], [f32; 4], [f32; 4]),
        seed: f32,
    ) {
        // Peso da normal da copa inteira na normal final (o resto vem do próprio tufo).
        const VOLUME: f32 = 0.68;
        let (bottom_col, mid_col, top_col) = cols;
        // Degradê de três paradas: baixo → meio em `h` 0..0,5, meio → cima em 0,5..1.
        let grad = |h: f32| -> [f32; 4] {
            let (a, b, k) = if h > 0.5 {
                (mid_col, top_col, (h - 0.5) * 2.0)
            } else {
                (bottom_col, mid_col, h * 2.0)
            };
            [
                a[0] + (b[0] - a[0]) * k,
                a[1] + (b[1] - a[1]) * k,
                a[2] + (b[2] - a[2]) * k,
                1.0,
            ]
        };
        let start = self.positions.len() as u32;
        for r in 0..=rings {
            let v = r as f32 / rings as f32;
            let phi = v * PI;
            let (sin_p, cos_p) = phi.sin_cos();
            for s in 0..=sectors {
                let u = s as f32 / sectors as f32;
                let theta = u * TAU;
                let (sin_t, cos_t) = theta.sin_cos();
                let unit = Vec3::new(sin_p * cos_t, cos_p, sin_p * sin_t);
                let lobe_bump = 1.0
                    + 0.09 * (theta * 3.0 + seed).sin() * sin_p
                    + 0.05 * (phi * 4.0 + seed * 1.7).cos();
                let pos = center + unit * radii * lobe_bump;
                // Posição dentro da copa inteira, em -1..1 por eixo.
                let rel = (pos - crown_center) / crown_radii;
                // Normal do elipsoide da copa neste ponto.
                let crown_n = (rel / crown_radii).normalize_or_zero();
                let n =
                    (unit * (1.0 - VOLUME) + crown_n * VOLUME + Vec3::Y * 0.22).normalize_or_zero();
                // Cor: sobretudo pela altura na copa, um pouco pela altura no tufo.
                let h_puff = cos_p * 0.5 + 0.5;
                let h_crown = (rel.y * 0.5 + 0.5).clamp(0.0, 1.0);
                let h = (h_puff * 0.35 + h_crown * 0.65).clamp(0.0, 1.0);
                self.positions.push(pos.to_array());
                self.normals.push(n.to_array());
                self.uvs.push([u, v]);
                self.colors.push(grad(h));
            }
        }
        // Mesma grade de índices de `push_foliage_lobe`.
        let stride = (sectors + 1) as u32;
        for r in 0..rings as u32 {
            for s in 0..sectors as u32 {
                let i0 = start + r * stride + s;
                let i1 = i0 + 1;
                let i2 = i0 + stride;
                let i3 = i2 + 1;
                self.indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
            }
        }
    }

    /// Converte o acumulado num `Mesh` do Bevy (consome o builder).
    ///
    /// Os `Vec`s são movidos para dentro da malha, sem cópia. `RenderAssetUsages::MAIN_WORLD |
    /// RENDER_WORLD` mantém os dados também no mundo principal depois do envio à GPU (o padrão
    /// do Bevy para malhas criadas em código), além de enviá-los ao mundo de renderização. O
    /// chamador guarda o resultado com `Assets<Mesh>::add`.
    pub fn into_mesh(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// Quad de sprite com pivô na base (`y = 0.0`), inclinado 6° para trás e compensado para a
/// projeção ortográfica, de modo que a pixel art apareça na tela com pixels quadrados.
///
/// `width` e `visual_height` são a largura e a altura que o sprite deve ter **na tela**, em
/// unidades de mundo. A inclinação é pequena, para o topo do sprite não avançar sobre paredes
/// e cercas vizinhas.
///
/// Matemática: a câmera ortográfica olha para baixo a 40°; o vetor "para cima" da tela, no
/// mundo, é `(0, cos 40°, -sin 40°)`. Um segmento de comprimento `L` inclinado 6° para trás,
/// direção `(0, cos 6°, -sin 6°)`, aparece na tela com altura
///
/// ```text
/// L · (cos 6° · cos 40° + sin 6° · sin 40°) = L · cos(40° - 6°) = L · cos 34°
/// ```
///
/// Logo `L = visual_height / cos 34°` faz a altura na tela ser exatamente `visual_height`. A
/// largura (eixo X) não sofre encurtamento numa projeção ortográfica, então largura e altura
/// ficam na mesma escala. A normal `(0; 0,58; 0,81)` aponta para cima e para a câmera: os
/// sprites recebem sol e luz do céu por igual, sem ficarem escuros por estarem "de pé".
pub fn build_grounded_sprite_quad(width: f32, visual_height: f32) -> Mesh {
    let lean_rad = -6.0_f32.to_radians();
    // Compensa a altura para a câmera a 40° (com a inclinação de -6° do sprite, o ângulo entre
    // o sprite e o plano da tela é 34°).
    let world_h = visual_height / 34.0_f32.to_radians().cos();
    // Topo do sprite: sobe `world_h · cos 6°` e recua `world_h · sin 6°` (z negativo).
    let top_y = world_h * lean_rad.cos();
    let top_z = world_h * lean_rad.sin();
    let hw = width * 0.5;

    let mut mb = MeshBuilder::default();
    // Normal levemente para cima e para a câmera, para os sprites receberem sol e luz do céu
    // de forma suave e uniforme.
    let sprite_normal = Vec3::new(0.0, 0.58, 0.81).normalize();
    mb.push_quad_with_normal(
        Vec3::new(-hw, 0.0, 0.0),
        Vec3::new(hw, 0.0, 0.0),
        Vec3::new(hw, top_y, top_z),
        Vec3::new(-hw, top_y, top_z),
        sprite_normal,
        [1.0, 1.0, 1.0, 1.0],
    );
    mb.into_mesh()
}

/// Inclinação dos sprites em pé, em graus (negativo = topo para trás, para longe da câmera).
pub const SPRITE_LEAN_DEG: f32 = -6.0;
/// Ângulo, em graus, entre o sprite inclinado e o plano da tela (40° da câmera − 6°); a altura
/// no mundo é a altura na tela dividida por `cos` dele. Compartilhado por todo sprite em pé.
pub const SPRITE_COMP_DEG: f32 = 34.0;

/// Quad de sprite "dobrado": a parte de cima fica em pé e a faixa de baixo (`apron_visual`, em
/// unidades de tela) deita no chão à frente do personagem (decisão D-23).
///
/// As linhas abaixo da linha dos pés ficam deitadas na frente do personagem, então uma
/// ferramenta que golpeia o tile à frente (vista de frente) cai sobre esse tile em vez de
/// afundar no terreno. A fração de cima da textura, `upright_visual / (upright_visual +
/// apron_visual)`, vai para a parte em pé.
///
/// ```text
///  textura            malha (vista de lado; câmera à direita, acima)
///  v = 0  ┌──┐ topo          topo
///         │  │                 \   parte em pé (inclinada 6°)
///  v_split├──┤ pés        pés ──\________ aba deitada (y = 0,022), comprimento apron_len
///  v = 1  └──┘ borda                     borda da frente (+Z)
/// ```
///
/// A parte em pé segue a mesma conta de `build_grounded_sprite_quad`. Para a aba: um segmento
/// no chão ao longo de Z aparece na tela com altura `L · sin 40°`, então
/// `apron_len = apron_visual / sin 40°` mantém o mesmo tamanho de pixel. A aba fica 0,022 acima
/// do chão para não disputar profundidade com o terreno (*z-fighting*). As duas partes usam a
/// mesma normal inclinada, então a dobra não aparece como uma quina de luz. 8 vértices, 4
/// triângulos, ambos voltados para cima/para a câmera.
pub fn build_folded_sprite_quad(width: f32, upright_visual: f32, apron_visual: f32) -> Mesh {
    let lean = SPRITE_LEAN_DEG.to_radians();
    let world_h = upright_visual / SPRITE_COMP_DEG.to_radians().cos();
    let top_y = world_h * lean.cos();
    let top_z = world_h * lean.sin();
    // Comprimento no chão que mostra a aba com o mesmo tamanho de pixel na tela (câmera a 40°).
    let apron_len = apron_visual / 40.0_f32.to_radians().sin();
    // Coordenada `v` da textura na linha dos pés.
    let v_split = upright_visual / (upright_visual + apron_visual);
    let hw = width * 0.5;
    let n = Vec3::new(0.0, 0.58, 0.81).normalize().to_array();
    let mut mb = MeshBuilder::default();
    let y_apron = 0.022;
    mb.positions.extend_from_slice(&[
        // 0..3: parte em pé (pés esquerdo, pés direito, topo direito, topo esquerdo).
        [-hw, 0.0, 0.0],
        [hw, 0.0, 0.0],
        [hw, top_y, top_z],
        [-hw, top_y, top_z],
        // 4..7: aba no chão (borda da frente esquerda/direita, pés direito/esquerdo).
        [-hw, y_apron, apron_len],
        [hw, y_apron, apron_len],
        [hw, y_apron, 0.0],
        [-hw, y_apron, 0.0],
    ]);
    mb.normals.extend_from_slice(&[n; 8]);
    mb.uvs.extend_from_slice(&[
        [0.0, v_split],
        [1.0, v_split],
        [1.0, 0.0],
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, v_split],
        [0.0, v_split],
    ]);
    mb.colors.extend_from_slice(&[[1.0, 1.0, 1.0, 1.0]; 8]);
    mb.indices
        .extend_from_slice(&[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
    mb.into_mesh()
}

/// Deslocamento no mundo, a partir da âncora do sprite no chão, de um ponto de um sprite em pé
/// desenhado com `px` unidades de mundo por pixel.
///
/// `sx` é a distância em pixels à direita do centro e `above` a altura em pixels acima da
/// linha dos pés. Segue a mesma geometria de `build_folded_sprite_quad`:
///
/// ```text
/// h = above · px / cos 34°                  comprimento ao longo do sprite inclinado
/// offset = (sx · px, h · cos(-6°), h · sin(-6°))
/// ```
///
/// Serve para prender coisas (partículas, ferramentas) a um ponto exato do desenho.
pub fn upright_sprite_offset(sx: f32, above: f32, px: f32) -> Vec3 {
    let lean = SPRITE_LEAN_DEG.to_radians();
    let h = above * px / SPRITE_COMP_DEG.to_radians().cos();
    Vec3::new(sx * px, h * lean.cos(), h * lean.sin())
}

/// Elipse de sombra de contato no chão (`y = 0.014`), que "assenta" personagens, animais e
/// culturas no solo.
///
/// `rx` e `rz` são os raios em X e Z, em unidades de mundo. É um leque de 16 triângulos em
/// volta de um vértice central: o centro tem alfa 1 e a borda alfa 0, e a GPU interpola o alfa
/// entre eles, criando um degradê radial sem textura (o material precisa de mistura alfa). O
/// último vértice da borda repete o primeiro para fechar o anel. A altura de 0,014 evita
/// *z-fighting* com o terreno. Triângulos `(0, i + 1, i)`: anti-horários vistos de cima.
pub fn build_contact_shadow_disc(rx: f32, rz: f32) -> Mesh {
    let segs = 16usize;
    let mut positions = vec![[0.0, 0.014, 0.0]];
    let mut normals = vec![[0.0, 1.0, 0.0]];
    let mut uvs = vec![[0.5, 0.5]];
    let mut colors = vec![[1.0, 1.0, 1.0, 1.0]];
    let mut indices = Vec::with_capacity(segs * 3);

    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * TAU;
        positions.push([a.cos() * rx, 0.014, a.sin() * rz]);
        normals.push([0.0, 1.0, 0.0]);
        uvs.push([0.5 + a.cos() * 0.5, 0.5 + a.sin() * 0.5]);
        colors.push([1.0, 1.0, 1.0, 0.0]);
    }
    for i in 1..=segs as u32 {
        indices.extend_from_slice(&[0, i + 1, i]);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

/// Retícula de seleção de tile: quatro cantoneiras em "L" flutuando logo acima do chão
/// (`y = 0.024`).
///
/// Em coordenadas locais do tile, `0..1` em X e em Z: `actors::sync_reticle` põe a entidade no
/// canto noroeste `(tx, ty)` do tile apontado. Cada canto fica recuado 0,03 da borda e
/// é feito de dois quads finos (braço de 0,28 de comprimento por 0,065 de largura), um ao longo
/// de X e outro ao longo de Z. O sinal `sx`/`sz` faz o braço apontar para dentro do tile; os
/// `min`/`max` reordenam as coordenadas para que o quad fique sempre anti-horário visto de
/// cima (`+Y`). A altura local de 0,024 fica acima das sombras de contato (0,014) e da aba dos
/// sprites (0,022). Malha branca: a cor (amarela, ou vermelha fora de alcance) vem do material
/// de cada uma das duas entidades de retícula.
pub fn build_tile_selector_mesh() -> Mesh {
    let mut mb = MeshBuilder::default();
    let y = 0.024;
    // Largura do traço e comprimento de cada braço do "L", em unidades de mundo.
    let w = 0.065;
    let arm = 0.28;
    let col = [1.0, 1.0, 1.0, 1.0];

    // Quatro cantos em "L" dentro de `[0,03..0,97] x [0,03..0,97]`; (posição do canto, sinal
    // que aponta para dentro do tile).
    for &(cx, sx) in &[(0.03f32, 1.0f32), (0.97f32, -1.0f32)] {
        for &(cz, sz) in &[(0.03f32, 1.0f32), (0.97f32, -1.0f32)] {
            // Braço ao longo de X.
            let x_a = cx.min(cx + sx * arm);
            let x_b = cx.max(cx + sx * arm);
            let z_w0 = cz.min(cz + sz * w);
            let z_w1 = cz.max(cz + sz * w);
            mb.push_quad_with_normal(
                Vec3::new(x_a, y, z_w1),
                Vec3::new(x_b, y, z_w1),
                Vec3::new(x_b, y, z_w0),
                Vec3::new(x_a, y, z_w0),
                Vec3::Y,
                col,
            );

            // Braço ao longo de Z.
            let x_w0 = cx.min(cx + sx * w);
            let x_w1 = cx.max(cx + sx * w);
            let z_a = cz.min(cz + sz * arm);
            let z_b = cz.max(cz + sz * arm);
            mb.push_quad_with_normal(
                Vec3::new(x_w0, y, z_b),
                Vec3::new(x_w1, y, z_b),
                Vec3::new(x_w1, y, z_a),
                Vec3::new(x_w0, y, z_a),
                Vec3::Y,
                col,
            );
        }
    }
    mb.into_mesh()
}

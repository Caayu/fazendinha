//! Tela de pixels (canvas RGBA) usada por todos os sprites procedurais do app HD-2D.
//!
//! O app HD-2D (`crates/cozy_hd2d`, Bevy) não carrega nenhum arquivo de imagem para o fazendeiro,
//! os aldeões, os animais, as ferramentas e as plantas: cada sprite é *desenhado por código* neste
//! canvas e só depois vira textura do Bevy (`Layer::bytes` → `materials::make_pixel_art_image` →
//! `Image`). Este arquivo é a caixa de ferramentas de baixo nível; quem desenha de fato são
//! `humanoid.rs`, `tools.rs`, `creatures.rs` e `crops.rs`.
//!
//! ## Ideia central: volumes iluminados, não retângulos chapados
//!
//! As formas são desenhadas como *volumes* (elipsoides, cápsulas, cilindros). Para cada pixel
//! calcula-se a normal da superfície 3D imaginária naquele ponto e o seu produto escalar com uma
//! única luz principal (`light_dir`: de cima e da esquerda, vindo do lado do observador). O
//! resultado é quantizado em 5 tons de uma rampa de cor (`Ramp`) com deslocamento de matiz: as
//! sombras puxam para azul-violeta e as luzes para amarelo quente. Cada parte do corpo é pintada
//! numa camada (`Layer`) própria, recebe um contorno seletivo ("sel-out") num tom escuro da sua
//! própria cor e é composta sobre as outras de trás para a frente. O resultado lembra a pixel art
//! sombreada à mão dos jogos comerciais sem que ninguém posicione pixel por pixel.
//!
//! ## Convenções
//!
//! * Espaço do canvas: `x` para a direita, `y` para **baixo**, origem no canto superior
//!   esquerdo; unidade = 1 pixel de sprite. As primitivas amostram o *centro* do pixel
//!   (`x + 0.5`, `y + 0.5`), por isso as formas ficam simétricas.
//! * Normais no espaço do canvas: `x` para a direita, `y` para baixo e `z` saindo da tela em
//!   direção ao observador (uma normal `(0, 0, 1)` encara a câmera).
//! * Cor = `Px` = `[r, g, b, a]` em `u8`, com alfa "reto" (não pré-multiplicado).
//!
//! ## Ordem de leitura sugerida
//!
//! `Px`/`rgb`/`mix` → conversão HSL e `Ramp::from_px` → `shade_index` → `Layer` (primitivas na
//! ordem `set`, `line`, `ellipsoid_tilt`, `capsule2`, `cylinder`, `poly`, `sel_outline`, `over`)
//! → `noise` → `encode_png`.

use bevy::math::{Vec2, Vec3};

/// Uma cor RGBA com 8 bits por canal: `[r, g, b, a]`.
///
/// O alfa é "reto": `a = 0` é transparente, `a = 255` é opaco e o RGB não vem multiplicado pelo
/// alfa. É o mesmo layout de bytes que a textura `Rgba8UnormSrgb` do Bevy espera.
pub type Px = [u8; 4];

/// Pixel totalmente transparente: valor inicial de toda `Layer` e o que `Layer::get` devolve fora
/// dos limites.
pub const CLEAR: Px = [0, 0, 0, 0];

/// Direção da luz principal (unitária) no espaço do canvas: `x` direita, `y` baixo, `z` para o
/// observador.
///
/// `(-0.52, -0.68, 0.52)` aponta para a esquerda (`x < 0`), para cima (`y < 0`, porque `y` cresce
/// para baixo) e para fora da tela (`z > 0`): a luz vem do alto à esquerda, do lado de quem
/// olha. Todo o sombreamento (`shade_index`) e o contorno seletivo (`Layer::sel_outline`) assumem
/// essa direção, e os animais são desenhados nas duas orientações (em vez de espelhados) para
/// manter a luz sempre desse lado.
pub fn light_dir() -> Vec3 {
    Vec3::new(-0.52, -0.68, 0.52).normalize()
}

/// Converte uma cor hexadecimal `0xRRGGBB` num `Px` opaco.
///
/// Cada canal ocupa 8 bits: o vermelho está nos bits 16–23 (`hex >> 16`), o verde nos bits 8–15
/// e o azul nos bits 0–7; `& 0xFF` isola o byte. Bits acima do 23 (um eventual alfa `0xAA` de
/// `0xAARRGGBB`) são descartados.
pub fn rgb(hex: u32) -> Px {
    [
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
        255,
    ]
}

/// Interpolação linear entre duas cores, canal a canal (inclusive o alfa).
///
/// ```text
/// resultado = a + (b - a) * t      com t limitado a 0..1
/// ```
///
/// `t = 0` devolve `a`, `t = 1` devolve `b`. É a operação de mistura usada para transparência
/// (`Layer::set`), para escurecer rampas (`darker`) e para tons de contorno.
pub fn mix(a: Px, b: Px, t: f32) -> Px {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3])]
}

/// Multiplica o RGB por `k` (escurece com `k < 1`, clareia com `k > 1`) e preserva o alfa.
///
/// Os canais são saturados em 0..255. Diferente de `mix`, não muda o matiz: é um escurecimento
/// "neutro", usado no contorno seletivo e na sombra do chapéu.
pub fn scale(a: Px, k: f32) -> Px {
    let s = |x: u8| (x as f32 * k).round().clamp(0.0, 255.0) as u8;
    [s(a[0]), s(a[1]), s(a[2]), a[3]]
}

/// Converte RGB para HSL: matiz `h` em graus (0..360), saturação `s` e luminosidade `l` em 0..1.
///
/// HSL separa "qual cor" (matiz) de "quão viva" (saturação) e "quão clara" (luminosidade), o que
/// permite construir uma rampa mexendo em cada eixo isoladamente.
///
/// ```text
/// max, min = maior e menor canal (0..1);  d = max - min  (croma)
/// l = (max + min) / 2
/// s = d / (2 - max - min)  se l > 0.5,   senão d / (max + min)
/// h = 60 * ((g - b)/d mod 6)   se max = r
///     60 * ((b - r)/d + 2)     se max = g
///     60 * ((r - g)/d + 4)     se max = b
/// ```
///
/// Cinzas (`d ≈ 0`) não têm matiz: devolve `(0, 0, l)`.
fn to_hsl(p: Px) -> (f32, f32, f32) {
    let r = p[0] as f32 / 255.0;
    let g = p[1] as f32 / 255.0;
    let b = p[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-5 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (h, s, l)
}

/// Converte HSL (matiz em graus, saturação e luminosidade em 0..1) de volta para um `Px` opaco.
///
/// Fórmula padrão por setores de 60°:
///
/// ```text
/// C  = (1 - |2l - 1|) * s          croma (distância do cinza)
/// H' = (h mod 360) / 60            setor 0..5 do hexágono de cores
/// X  = C * (1 - |H' mod 2 - 1|)    segundo maior canal dentro do setor
/// (r, g, b) = permutação de (C, X, 0) escolhida pelo setor
/// m  = l - C/2                     soma-se m a todos os canais para acertar a luminosidade
/// ```
fn from_hsl(h: f32, s: f32, l: f32) -> Px {
    // Croma: com l = 0.5 a cor pode ser totalmente saturada; perto de 0 ou 1 tende ao preto/branco.
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    let q = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    [q(r), q(g), q(b), 255]
}

/// Move o matiz `h` em direção a `target` em no máximo `amount` graus, pelo arco mais curto.
///
/// O círculo de matizes dá a volta em 360°, então a diferença é levada para -180..180 antes de
/// ser limitada: ir de 350° para 10° anda +20°, não -340°. O resultado pode sair de 0..360;
/// `from_hsl` normaliza com `rem_euclid`.
fn hue_towards(h: f32, target: f32, amount: f32) -> f32 {
    // Diferença angular em 0..360, depois trazida para -180..180.
    let mut d = (target - h).rem_euclid(360.0);
    if d > 180.0 {
        d -= 360.0;
    }
    h + d.clamp(-amount, amount)
}

/// Rampa (paleta) de seis tons de um material, do mais escuro ao mais claro.
///
/// Índices do array: `0` contorno, `1` sombra profunda, `2` sombra, `3` base (a cor original),
/// `4` luz, `5` brilho. Os índices 1..=5 são os tons de sombreamento escolhidos por
/// `shade_index`; o 0 fica reservado ao contorno.
///
/// As sombras derivam para azul-violeta e as luzes para amarelo quente (*hue shifting*), do
/// jeito que pixel artists montam rampas à mão: escurecer só diminuindo a luminosidade deixaria
/// a cor "barrenta". Como é `Copy` (6 × 4 = 24 bytes), as rampas são copiadas livremente (por
/// exemplo em `darker`, que devolve uma versão escurecida).
#[derive(Clone, Copy, Debug)]
pub struct Ramp(pub [Px; 6]);

impl Ramp {
    /// Rampa a partir de uma cor base hexadecimal `0xRRGGBB` (atalho para `from_px(rgb(hex))`).
    pub fn new(base_hex: u32) -> Self {
        Self::from_px(rgb(base_hex))
    }

    /// Gera os seis tons a partir de uma cor base, no espaço HSL.
    ///
    /// Cada tom é `tone(dl, dh, alvo, ds)`: soma `dl` à luminosidade, gira o matiz até `dh` graus
    /// em direção a `alvo` e soma `ds` à saturação.
    ///
    /// ```text
    /// tom          Δluminosidade        giro de matiz      Δsaturação
    /// sombra prof. -0.26 * (0.6 + l)    16° rumo a 235°    +0.06    (235° = azul)
    /// sombra       -0.13 * (0.6 + l)     9° rumo a 235°    +0.04
    /// base          0 (a própria cor)
    /// luz          +0.10 * (1.2 - l)     6° rumo a  52°    -0.02    (52° = amarelo)
    /// brilho       +0.20 * (1.25 - l)   12° rumo a  52°    -0.10
    /// contorno     l * 0.30 em 0.06..0.18, 26° rumo a 285° (violeta), sat. s*0.55+0.12 (≤ 0.6)
    /// ```
    ///
    /// Os fatores `(0.6 + l)` e `(1.2 - l)` adaptam o passo à cor: bases claras ganham sombras
    /// mais fundas, bases escuras ganham luzes mais fortes. A luminosidade fica em 0.02..0.98.
    /// Duas proteções garantem a ordem escuro → claro (fixada pelo teste
    /// `ramps_get_darker_towards_the_outline_and_lighter_towards_the_highlight`):
    ///
    /// * em bases quase brancas, uma "luz" que saísse mais escura que a base vira a própria base;
    /// * em bases quase pretas, um contorno mais claro que a sombra profunda vira a sombra
    ///   profunda.
    ///
    /// A comparação usa `lum = 3R + 6G + B`, uma luminância aproximada com pesos ~0,3/0,6/0,1
    /// (o olho é mais sensível ao verde).
    pub fn from_px(base: Px) -> Self {
        let (h, s, l) = to_hsl(base);
        // Matizes-alvo em graus: azul frio para as sombras, amarelo quente para as luzes.
        let cool = 235.0;
        let warm = 52.0;
        let tone = |dl: f32, dh: f32, target: f32, ds: f32| {
            from_hsl(
                hue_towards(h, target, dh),
                (s + ds).clamp(0.0, 1.0),
                (l + dl).clamp(0.02, 0.98),
            )
        };
        // Contorno: matiz rumo ao violeta (285°), saturação moderada e luminosidade bem baixa.
        let outline = {
            let (oh, os, ol) = (
                hue_towards(h, 285.0, 26.0),
                (s * 0.55 + 0.12).min(0.6),
                (l * 0.30).clamp(0.06, 0.18),
            );
            from_hsl(oh, os, ol)
        };
        // Luminância aproximada (pesos 3/6/1 para R/G/B), só para comparar tons entre si.
        let lum = |p: Px| p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32;
        // Bases quase brancas não conseguem clarear: as luzes ficam no mínimo tão claras quanto a
        // base.
        let lighter = |p: Px| if lum(p) < lum(base) { base } else { p };
        let deep = tone(-0.26 * (0.6 + l), 16.0, cool, 0.06);
        // Bases quase pretas: o contorno nunca pode ficar mais claro que a sombra mais funda.
        let outline = if lum(outline) > lum(deep) {
            deep
        } else {
            outline
        };
        Ramp([
            outline,
            deep,
            tone(-0.13 * (0.6 + l), 9.0, cool, 0.04),
            base,
            lighter(tone(0.10 * (1.2 - l), 6.0, warm, -0.02)),
            lighter(tone(0.20 * (1.25 - l), 12.0, warm, -0.10)),
        ])
    }

    /// Tom 0: contorno (o mais escuro, puxado para violeta).
    pub fn outline(&self) -> Px {
        self.0[0]
    }
    /// Tom 1: sombra profunda (lado oposto à luz, oclusões, solas de bota).
    pub fn deep(&self) -> Px {
        self.0[1]
    }
    /// Tom 2: sombra (detalhes pintados dentro de uma forma: costuras, frisos, dobras).
    pub fn shadow(&self) -> Px {
        self.0[2]
    }
    /// Tom 3: a cor base original, sem alteração.
    pub fn base(&self) -> Px {
        self.0[3]
    }
    /// Tom 4: luz (faces voltadas para a luz principal).
    pub fn light(&self) -> Px {
        self.0[4]
    }
    /// Tom 5: brilho especular / realce (o ponto mais claro).
    pub fn hi(&self) -> Px {
        self.0[5]
    }

    /// Tom da rampa para uma normal de superfície `n` no espaço do canvas.
    ///
    /// É o coração do sombreamento por pixel: as primitivas de `Layer` calculam a normal e esta
    /// função escolhe o tom via `shade_index` (índices 1..=5, nunca o contorno).
    pub fn lit(&self, n: Vec3) -> Px {
        self.0[shade_index(n)]
    }
}

/// Quantiza a iluminação de uma normal em um índice de rampa de 1 a 5 (0 é o contorno).
///
/// Calcula o termo difuso de Lambert `i = n̂ · luz` (o cosseno do ângulo entre a normal e a luz) e
/// o corta em faixas, em vez de usar o valor contínuo. É essa quantização que dá a aparência de
/// pixel art (poucos tons, bordas nítidas entre eles) em vez de um degradê 3D.
///
/// ```text
/// i > 0.80   (ângulo < ~37°)   → 5 brilho
/// i > 0.42   (ângulo < ~65°)   → 4 luz
/// i > -0.06  (ângulo < ~93°)   → 3 base
/// i > -0.48  (ângulo < ~119°)  → 2 sombra
/// senão                        → 1 sombra profunda
/// ```
///
/// A faixa da base começa ligeiramente além de 90°, então superfícies "de perfil" para a luz
/// ainda ficam na cor base. Uma normal nula vira `(0, 0, 0)` via `normalize_or_zero`, dá `i = 0`
/// e cai na base.
pub fn shade_index(n: Vec3) -> usize {
    let i = n.normalize_or_zero().dot(light_dir());
    if i > 0.80 {
        5
    } else if i > 0.42 {
        4
    } else if i > -0.06 {
        3
    } else if i > -0.48 {
        2
    } else {
        1
    }
}

/// Uma superfície de desenho RGBA: uma camada de uma parte do corpo ou o canvas final.
///
/// Guarda `w × h` pixels em ordem de linhas (*row-major*): o pixel `(x, y)` fica no índice
/// `y * w + x`. Desenhar partes em camadas separadas permite contornar cada uma
/// (`sel_outline`) antes de compor (`over`), como camadas de um editor de imagem. Todas as
/// escritas passam por `set`, que ignora coordenadas fora da tela, então as primitivas podem
/// desenhar formas que vazam da borda sem testes extras.
#[derive(Clone)]
pub struct Layer {
    /// Largura em pixels de sprite.
    pub w: i32,
    /// Altura em pixels de sprite.
    pub h: i32,
    /// Pixels em ordem de linhas, `w * h` elementos; começam todos `CLEAR`.
    pub px: Vec<Px>,
}

impl Layer {
    /// Cria uma camada `w × h` totalmente transparente (aloca `w * h * 4` bytes).
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            w,
            h,
            px: vec![CLEAR; (w * h) as usize],
        }
    }

    /// `true` se `(x, y)` está dentro da camada (coordenadas inteiras de pixel).
    #[inline]
    pub fn inside(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h
    }

    /// Lê o pixel `(x, y)`; fora dos limites devolve `CLEAR` em vez de entrar em pânico.
    #[inline]
    pub fn get(&self, x: i32, y: i32) -> Px {
        if self.inside(x, y) {
            self.px[(y * self.w + x) as usize]
        } else {
            CLEAR
        }
    }

    /// `true` se o pixel tem alguma tinta (alfa > 0). Usado como "máscara" da forma já pintada.
    #[inline]
    pub fn opaque(&self, x: i32, y: i32) -> bool {
        self.get(x, y)[3] > 0
    }

    /// Pinta o pixel `(x, y)` com `c`, misturando quando `c` é semitransparente.
    ///
    /// * Fora dos limites: não faz nada.
    /// * `c` opaco, ou destino vazio: substitui.
    /// * `c` semitransparente sobre tinta: `mix(destino, c, alfa_de_c)` no RGB, e o alfa
    ///   resultante é o maior dos dois. É uma aproximação simples do operador "over" (o exato
    ///   seria `a_s + a_d * (1 - a_s)`), suficiente porque quase tudo aqui é opaco.
    /// * `c` com alfa 0 sobre tinta: não faz nada.
    #[inline]
    pub fn set(&mut self, x: i32, y: i32, c: Px) {
        if self.inside(x, y) {
            let i = (y * self.w + x) as usize;
            if c[3] == 255 || self.px[i][3] == 0 {
                self.px[i] = c;
            } else if c[3] > 0 {
                let a = c[3] as f32 / 255.0;
                let mut m = mix(self.px[i], c, a);
                m[3] = self.px[i][3].max(c[3]);
                self.px[i] = m;
            }
        }
    }

    /// Pinta um pixel só onde a camada já tem tinta (detalhes *dentro* de uma forma).
    ///
    /// Funciona como uma máscara de recorte: costuras, olhos, botões e frisos usam `paint` para
    /// nunca vazar para fora da silhueta já desenhada.
    #[inline]
    pub fn paint(&mut self, x: i32, y: i32, c: Px) {
        if self.opaque(x, y) {
            self.set(x, y, c);
        }
    }

    /// Linha horizontal de `x0` a `x1` (inclusive, em qualquer ordem) na linha `y`.
    pub fn hline(&mut self, x0: i32, x1: i32, y: i32, c: Px) {
        for x in x0.min(x1)..=x0.max(x1) {
            self.set(x, y, c);
        }
    }

    /// Linha de 1 pixel de `a` a `b` pelo algoritmo de Bresenham (só aritmética inteira).
    ///
    /// Os extremos são arredondados para baixo (`floor`) para coordenadas de pixel. O algoritmo
    /// mantém um erro acumulado `err` que mede o quanto o pixel atual se afasta da reta ideal e
    /// decide, a cada passo, se avança em `x`, em `y` ou nos dois:
    ///
    /// ```text
    /// dx = |x1 - x0|,  dy = -|y1 - y0|,  err = dx + dy
    /// repete: pinta (x0, y0); para no ponto final
    ///         e2 = 2 * err
    ///         se e2 >= dy: err += dy; x0 += sx    (passo horizontal)
    ///         se e2 <= dx: err += dx; y0 += sy    (passo vertical)
    /// ```
    ///
    /// Funciona em todos os octantes e pinta `max(|Δx|, |Δy|) + 1` pixels: O(comprimento).
    pub fn line(&mut self, a: Vec2, b: Vec2, c: Px) {
        let (mut x0, mut y0) = (a.x.floor() as i32, a.y.floor() as i32);
        let (x1, y1) = (b.x.floor() as i32, b.y.floor() as i32);
        let dx = (x1 - x0).abs();
        // `dy` negativo por convenção: assim um único `err` serve para os dois eixos.
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.set(x0, y0, c);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    /// Elipsoide sombreado: o "burro de carga" para cabeças, corpos, tufos de lã e frutas.
    ///
    /// `c` é o centro e `r` os semi-eixos `(rx, ry)`, ambos em pixels de sprite. Atalho para
    /// `ellipsoid_tilt` sem inclinação.
    pub fn ellipsoid(&mut self, c: Vec2, r: Vec2, ramp: &Ramp) {
        self.ellipsoid_tilt(c, r, ramp, Vec3::ZERO);
    }

    /// Elipsoide com normais entortadas por `bias` (topo mais achatado, barriga mais redonda).
    ///
    /// Para cada pixel do retângulo envolvente (com 1 pixel de folga):
    ///
    /// ```text
    /// d  = ((px - cx) / rx, (py - cy) / ry)    posição normalizada; |d| <= 1 é dentro da elipse
    /// r² = d.x² + d.y²
    /// n  = (d.x, d.y, sqrt(1 - r²)) + bias      normal de um hemisfério voltado para a câmera
    /// cor = ramp.lit(n)
    /// ```
    ///
    /// No centro `n = (0, 0, 1)` (de frente para a câmera: `i ≈ 0.52`, tom 4); na borda a normal
    /// fica paralela à tela e o lado esquerdo-superior pega luz enquanto o direito-inferior
    /// escurece.
    /// Somar `bias` desloca a "bossa" de luz: `(0, -0.9, 0.2)` faz uma aba de chapéu iluminada de
    /// cima, `(0, 0, 0.25)` deixa o rosto mais chapado de frente. Raios abaixo de 0,3 px são
    /// tratados como 0,3 para evitar divisão por quase zero. Custo: O(rx · ry) pixels.
    pub fn ellipsoid_tilt(&mut self, c: Vec2, r: Vec2, ramp: &Ramp, bias: Vec3) {
        let (x0, x1) = (
            (c.x - r.x).floor() as i32 - 1,
            (c.x + r.x).ceil() as i32 + 1,
        );
        let (y0, y1) = (
            (c.y - r.y).floor() as i32 - 1,
            (c.y + r.y).ceil() as i32 + 1,
        );
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = Vec2::new(
                    (x as f32 + 0.5 - c.x) / r.x.max(0.3),
                    (y as f32 + 0.5 - c.y) / r.y.max(0.3),
                );
                let r2 = d.length_squared();
                if r2 <= 1.0 {
                    let n = Vec3::new(d.x, d.y, (1.0 - r2).sqrt()) + bias;
                    self.set(x, y, ramp.lit(n));
                }
            }
        }
    }

    /// Cápsula sombreada de raio constante `r` (px) entre `a` e `b`: membros, cabos, caules.
    pub fn capsule(&mut self, a: Vec2, b: Vec2, r: f32, ramp: &Ramp) {
        self.capsule2(a, b, r, r, ramp);
    }

    /// Cápsula que afina de raio `ra` em `a` até `rb` em `b` (em pixels): um "tubo" com pontas
    /// arredondadas, sombreado como um cilindro.
    ///
    /// Para cada pixel `p`, acha o ponto mais próximo `q` no segmento `ab` (projeção ortogonal
    /// limitada às pontas) e trata a distância `p - q` como posição sobre uma esfera de raio
    /// interpolado:
    ///
    /// ```text
    /// t  = clamp(((p - a) · ab) / |ab|², 0, 1)     parâmetro do ponto mais próximo (0 = a, 1 = b)
    /// q  = a + ab * t
    /// r  = ra + (rb - ra) * t                       raio afinando ao longo do eixo
    /// d  = (p - q) / r;   dentro se |d|² <= 1
    /// n  = (d.x, d.y, sqrt(1 - |d|²))
    /// ```
    ///
    /// Com `t` limitado, as pontas viram meias-esferas. Custo: O(área do retângulo envolvente).
    pub fn capsule2(&mut self, a: Vec2, b: Vec2, ra: f32, rb: f32, ramp: &Ramp) {
        let rmax = ra.max(rb);
        let (x0, x1) = (
            (a.x.min(b.x) - rmax).floor() as i32 - 1,
            (a.x.max(b.x) + rmax).ceil() as i32 + 1,
        );
        let (y0, y1) = (
            (a.y.min(b.y) - rmax).floor() as i32 - 1,
            (a.y.max(b.y) + rmax).ceil() as i32 + 1,
        );
        let ab = b - a;
        // Comprimento² do eixo, com piso para uma cápsula degenerada (a == b) virar um círculo.
        let len2 = ab.length_squared().max(1e-4);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
                let q = a + ab * t;
                let r = ra + (rb - ra) * t;
                let d = (p - q) / r.max(0.3);
                let r2 = d.length_squared();
                if r2 <= 1.0 {
                    self.set(x, y, ramp.lit(Vec3::new(d.x, d.y, (1.0 - r2).sqrt())));
                }
            }
        }
    }

    /// Bloco retangular alinhado aos eixos, com cantos arredondados, sombreado como um cilindro
    /// vertical (troncos, barris, botas, cascos, regador).
    ///
    /// `(x0, y0)`–`(x1, y1)` são os cantos em pixels e `round` o raio dos cantos (0 = cantos
    /// vivos). A normal varia só na horizontal, como num cilindro de pé, mais um chanfro de
    /// 1,5 px em cima e embaixo:
    ///
    /// ```text
    /// dx     = (px - centro_x) / meia_largura          -1 (borda esq.) .. 1 (borda dir.)
    /// top    = quanto o pixel está dentro dos 1,5 px de cima (0..1)
    /// bottom = idem para os 1,5 px de baixo
    /// n      = (dx, -0.8*top + 0.7*bottom, sqrt(1 - dx²))
    /// ```
    ///
    /// O chanfro de cima inclina a normal para cima (`y` negativo), então a borda superior pega
    /// luz; o de baixo a inclina para baixo e escurece. Os cantos são recortados pela distância
    /// ao centro do arco (`cxr² + cyr² > round²`).
    pub fn cylinder(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, round: f32, ramp: &Ramp) {
        let cx = (x0 + x1) * 0.5;
        let hw = (x1 - x0) * 0.5;
        for y in y0.floor() as i32..y1.ceil() as i32 {
            for x in x0.floor() as i32..x1.ceil() as i32 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                if px < x0 || px > x1 || py < y0 || py > y1 {
                    continue;
                }
                // Cantos arredondados: `cxr`/`cyr` são quanto o centro do pixel avança além da
                // faixa reta (0 no miolo); fora do círculo de raio `round`, o pixel é descartado.
                let cxr = (px - (x0 + round))
                    .min(0.0)
                    .abs()
                    .max((px - (x1 - round)).max(0.0));
                let cyr = (py - (y0 + round))
                    .min(0.0)
                    .abs()
                    .max((py - (y1 - round)).max(0.0));
                if round > 0.0 && cxr * cxr + cyr * cyr > round * round {
                    continue;
                }
                let dx = ((px - cx) / hw.max(0.5)).clamp(-1.0, 1.0);
                let top = ((y0 + 1.5 - py) / 1.5).clamp(0.0, 1.0);
                let bottom = ((py - (y1 - 1.5)) / 1.5).clamp(0.0, 1.0);
                let n = Vec3::new(
                    dx,
                    -top * 0.8 + bottom * 0.7,
                    (1.0 - dx * dx).max(0.0).sqrt(),
                );
                self.set(x, y, ramp.lit(n));
            }
        }
    }

    /// Preenche um polígono (convexo ou côncavo) com uma cor chapada, pela regra par-ímpar.
    ///
    /// Algoritmo de varredura por linhas (*scanline*):
    ///
    /// ```text
    /// para cada linha y entre o menor e o maior y dos vértices:
    ///     sy = y + 0.5                                  (centro da linha de pixels)
    ///     xs = interseções de cada aresta (a, b) com a reta horizontal sy
    ///          (aresta conta se a.y <= sy < b.y, ou ao contrário: meio-aberto, para um
    ///           vértice compartilhado por duas arestas não ser contado duas vezes)
    ///     ordena xs; pinta os pixels entre xs[0]–xs[1], xs[2]–xs[3], ...
    /// ```
    ///
    /// Pintar entre pares alternados é a regra par-ímpar: um ponto está dentro se uma semirreta a
    /// partir dele cruza a borda um número ímpar de vezes. Um pixel `x` entra no trecho se o seu
    /// centro `x + 0.5` está em `[xa, xb]`, daí `ceil(xa - 0.5)` e `floor(xb - 0.5)`. Menos de
    /// três vértices não formam área e são ignorados. Aloca um `Vec` pequeno por chamada.
    pub fn poly(&mut self, pts: &[Vec2], col: Px) {
        if pts.len() < 3 {
            return;
        }
        let y0 = pts.iter().map(|p| p.y).fold(f32::MAX, f32::min).floor() as i32;
        let y1 = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max).ceil() as i32;
        // Interseções da linha atual com as arestas (reaproveitado entre linhas).
        let mut xs: Vec<f32> = Vec::with_capacity(8);
        for y in y0..=y1 {
            let sy = y as f32 + 0.5;
            xs.clear();
            for i in 0..pts.len() {
                let a = pts[i];
                // A aresta que fecha o polígono liga o último vértice ao primeiro.
                let b = pts[(i + 1) % pts.len()];
                if (a.y <= sy && b.y > sy) || (b.y <= sy && a.y > sy) {
                    // Interpolação linear do x da aresta na altura sy.
                    xs.push(a.x + (sy - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            for pair in xs.chunks(2) {
                if pair.len() == 2 {
                    let xa = (pair[0] - 0.5).ceil() as i32;
                    let xb = (pair[1] - 0.5).floor() as i32;
                    for x in xa..=xb {
                        self.set(x, y, col);
                    }
                }
            }
        }
    }

    /// Contorno cuja cor acompanha a tinta vizinha (*selective outline*, "sel-out"): mais escuro
    /// e frio no lado da sombra, mais suave no lado iluminado.
    ///
    /// Em vez de uma borda preta uniforme, cada pixel transparente que encosta (vizinhança de 4)
    /// na forma recebe uma cor derivada do pixel vizinho:
    ///
    /// ```text
    /// cor = mix(vizinho * 0.55, dark, k)     k = 0.42 no lado da luz, 0.72 no lado da sombra
    /// ```
    ///
    /// `dark` é normalmente o tom `outline()` da rampa da parte. Um pixel de contorno conta como
    /// "lado da luz" se tem tinta à sua direita ou abaixo, ou seja, se está acima/à esquerda da
    /// forma, de onde vem a luz (`light_dir`). Com vários vizinhos pintados, vale o último
    /// encontrado na ordem direita, esquerda, baixo, cima.
    ///
    /// O contorno cresce 1 pixel para fora da silhueta. A leitura usa uma cópia (`snapshot`) do
    /// estado anterior para que os pixels de contorno recém-pintados não gerem contorno de si
    /// mesmos. Custo: O(w · h) por camada e uma cópia do buffer por chamada.
    pub fn sel_outline(&mut self, dark: Px) {
        let snapshot = self.px.clone();
        let w = self.w;
        let h = self.h;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if snapshot[i][3] > 0 {
                    continue;
                }
                let mut found: Option<Px> = None;
                let mut lit_side = false;
                // Vizinhança de 4 (sem diagonais): o contorno fica com 1 pixel e cantos "limpos".
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let p = snapshot[(ny * w + nx) as usize];
                    if p[3] > 0 {
                        found = Some(p);
                        // Tinta à direita/abaixo: este pixel de contorno está do lado iluminado
                        // (alto à esquerda) da forma.
                        lit_side |= dx > 0 || dy > 0;
                    }
                }
                if let Some(p) = found {
                    let k = if lit_side { 0.42 } else { 0.72 };
                    self.px[i] = mix(scale(p, 0.55), dark, k);
                }
            }
        }
    }

    /// Compõe `src` por cima de `self` (alfa reto), pixel a pixel.
    ///
    /// Mesma regra de mistura de `set`: opaco substitui, semitransparente mistura pelo alfa da
    /// origem e o alfa final é o maior dos dois. As duas camadas devem ter o mesmo tamanho (o
    /// `zip` simplesmente para no menor buffer). É assim que as partes do corpo, já contornadas,
    /// são empilhadas de trás para a frente no canvas final. Custo: O(w · h).
    pub fn over(&mut self, src: &Layer) {
        for (d, s) in self.px.iter_mut().zip(src.px.iter()) {
            if s[3] == 0 {
                continue;
            }
            if s[3] == 255 || d[3] == 0 {
                *d = *s;
            } else {
                let a = s[3] as f32 / 255.0;
                let mut m = mix(*d, *s, a);
                m[3] = d[3].max(s[3]);
                *d = m;
            }
        }
    }

    /// Exporta os pixels como bytes RGBA8 em ordem de linhas, prontos para virar textura.
    ///
    /// É a ponte para o Bevy: o resultado vai para `materials::make_pixel_art_image`, que cria
    /// um `Image` `Rgba8UnormSrgb` com amostragem *nearest* (sem suavizar os pixels). Pixels
    /// totalmente transparentes saem como `[0, 0, 0, 0]`, descartando o RGB que tivessem, então
    /// a textura não guarda cor "fantasma" nos texels invisíveis. Aloca um `Vec` de
    /// `w * h * 4` bytes.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            if p[3] == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                out.extend_from_slice(p);
            }
        }
        out
    }

    /// Número de pixels com alguma tinta; só nos testes, para checar que um sprite não saiu vazio.
    #[cfg(test)]
    pub fn opaque_count(&self) -> usize {
        self.px.iter().filter(|p| p[3] > 0).count()
    }
}

/// Hash inteiro determinístico por pixel, para ruído de textura (fios de palha, lã, terra).
///
/// Mesma entrada `(x, y, seed)` ⇒ mesma saída em qualquer máquina e execução: não há estado nem
/// gerador aleatório, então os sprites saem idênticos sempre (e os testes podem contar pixels).
///
/// ```text
/// h = x * 374761393  XOR  y * 668265263  XOR  seed * 2246822519    (multiplicação com estouro)
/// h = (h XOR (h >> 13)) * 1274126177
/// resultado = h XOR (h >> 16)
/// ```
///
/// Multiplicar por constantes ímpares grandes espalha os bits da entrada (374 761 393,
/// 668 265 263 e 2 246 822 519 são primos do xxHash32); os `XOR` com deslocamento misturam os
/// bits altos de volta nos baixos (*avalanche*), para que vizinhos `(x, x + 1)` deem valores sem
/// relação visível. O uso típico é `noise(x, y, seed) % N == 0` → "1 pixel em N" recebe um
/// detalhe; dividir `x`/`y` antes (`noise(x / 2, y / 2, ..)`) faz o detalhe em blocos 2×2.
pub fn noise(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// Codificador PNG mínimo (blocos deflate *stored*, sem compressão) para exportar folhas de sprite
/// de revisão (`--sprite-sheet`).
///
/// Evita uma dependência de biblioteca de imagem só para depuração. O arquivo gerado é válido,
/// mas não comprimido (~ `w * h * 4` bytes). Estrutura:
///
/// ```text
/// assinatura 89 50 4E 47 0D 0A 1A 0A
/// IHDR: largura, altura (big-endian), profundidade 8, tipo de cor 6 (RGBA), compressão 0,
///       filtro 0, entrelaçamento 0
/// IDAT: fluxo zlib = cabeçalho 78 01
///       + blocos deflate "stored" de até 65 535 bytes: [BFINAL] [LEN u16 LE] [!LEN u16 LE] dados
///       + Adler-32 (big-endian) dos dados brutos
///       dados brutos = para cada linha: byte de filtro 0 ("None") + w*4 bytes RGBA
/// IEND: vazio
/// cada chunk = comprimento (u32 BE) + tipo + dados + CRC-32 de (tipo + dados)
/// ```
///
/// `rgba` deve ter `w * h * 4` bytes (do contrário o fatiamento entra em pânico).
pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    // CRC-32 (polinômio refletido 0xEDB88320, o do PNG/zip), bit a bit, sem tabela: simples e
    // suficiente para uma ferramenta de depuração.
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    // Acrescenta um chunk PNG: comprimento dos dados, tipo de 4 letras, dados e CRC do tipo+dados.
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = Vec::with_capacity(4 + data.len());
        body.extend_from_slice(kind);
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    // Dados brutos do PNG: cada linha começa com o byte de filtro 0 ("None", sem predição).
    let mut raw = Vec::with_capacity((w * h * 4 + h) as usize);
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    // Cabeçalho zlib: 0x78 = deflate com janela de 32 KiB; 0x01 = flags com o checksum do
    // cabeçalho correto (0x7801 é múltiplo de 31, como o formato exige).
    let mut z = vec![0x78, 0x01];
    // Adler-32: `a` = 1 + soma dos bytes, `b` = soma dos `a` sucessivos, ambos módulo 65 521 (o
    // maior primo abaixo de 2^16).
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in &raw {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut chunks = raw.chunks(65_535).peekable();
    while let Some(block) = chunks.next() {
        // Cabeçalho do bloco: bit 0 = BFINAL (1 só no último), bits 1–2 = BTYPE 00 ("stored").
        // Blocos stored são alinhados em byte, então os 5 bits restantes são só preenchimento.
        z.push(if chunks.peek().is_none() { 1 } else { 0 });
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        // NLEN = complemento de um de LEN, para o decodificador validar o tamanho.
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    // Assinatura fixa do PNG (o 0x89 e o par CR LF / LF detectam transferências corrompidas).
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    // Profundidade 8 bits, tipo de cor 6 (RGBA), compressão 0, filtro 0, sem entrelaçamento.
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Testes do canvas: ordem de brilho das rampas e estrutura do PNG.
#[cfg(test)]
mod tests {
    use super::*;

    /// Em cores variadas (inclusive branco e quase preto), cada tom da rampa não é mais claro que o
    /// seguinte (com tolerância de 30 na luminância 3R+6G+B).
    #[test]
    fn ramps_get_darker_towards_the_outline_and_lighter_towards_the_highlight() {
        for hex in [0x3B6EC2, 0xD94848, 0xE8C15A, 0x9BA4B5, 0xFFFFFF, 0x202020] {
            let r = Ramp::new(hex);
            let lum = |p: Px| p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32;
            for i in 0..5 {
                assert!(
                    lum(r.0[i]) <= lum(r.0[i + 1]) + 30,
                    "{hex:06X}: tone {i} brighter than {}",
                    i + 1
                );
            }
        }
    }

    /// O PNG gerado começa com a assinatura "PNG" e contém o chunk final `IEND`.
    #[test]
    fn png_has_signature_and_chunks() {
        let png = encode_png(2, 2, &[255; 16]);
        assert_eq!(&png[1..4], b"PNG");
        assert!(png.windows(4).any(|w| w == b"IEND"));
    }
}

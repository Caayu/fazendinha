//! Animais da fazenda vistos de lado (com um toque de 3/4 de cima): vacas, ovelhas e galinhas.
//!
//! Cada animal é montado com volumes sombreados, como os humanoides (`canvas.rs`), em camadas
//! contornadas e compostas de trás para a frente: pernas e cauda do lado de lá → corpo → pernas
//! do lado de cá → cabeça → detalhes (olho, narinas, sino). A arte é escrita olhando para a
//! esquerda; para olhar para a direita, as *posições* são espelhadas (`M`) e cada volume é
//! sombreado de novo no lugar espelhado, então a luz principal continua vindo do alto à esquerda
//! (a exceção é o corpo da vaca: ver `draw_cow`).
//!
//! Diferente do humanoide, não há esqueleto nem IK: cada comportamento (`Act`) é uma tabela de
//! poucos quadros convertida em parâmetros (`Phase`) — respiração, passo, cabeça baixa,
//! cauda, orelha, piscada, pulinho. Comportamentos: parado (respira, abana a cauda, mexe a
//! orelha, pisca), andar, pastar/bicar (cabeça baixa, mastigando) e uma reação feliz.
//!
//! Chamado por `actors.rs` (`animal_material`), que guarda cada quadro como um `Image` próprio
//! em cache, e por `export_sheets`. Ordem de leitura: `Species`/`Act` → `phase` → `render` →
//! `leg` → `draw_cow` / `draw_sheep` / `draw_chicken`.

use bevy::math::{Vec2, Vec3};

use super::canvas::{mix, noise, rgb, Layer, Ramp};

/// Espécie de animal com sprite procedural.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Species {
    /// Galinha (célula menor, 32 × 30).
    Chicken,
    /// Vaca (64 × 48; manchas variam por animal).
    Cow,
    /// Ovelha (64 × 48; com ou sem lã).
    Sheep,
}

/// Comportamento animado de um animal (o "clipe" dos animais).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    /// Parado: respira, abana a cauda, mexe a orelha e pisca (4 quadros).
    Idle,
    /// Andando (4 quadros).
    Walk,
    /// Vacas e ovelhas pastam, galinhas bicam o chão (4 quadros).
    Graze,
    /// Reação feliz depois de carinho ou comida: pulinho com olhos sorrindo (2 quadros).
    React,
}

impl Act {
    /// Todos os comportamentos, na ordem usada pelas folhas de revisão e pelos testes.
    pub const ALL: [Act; 4] = [Act::Idle, Act::Walk, Act::Graze, Act::React];

    /// Número de quadros do comportamento.
    pub fn frames(self) -> u8 {
        match self {
            Act::React => 2,
            _ => 4,
        }
    }
}

impl Species {
    /// Tamanho do canvas `(largura, altura)` em pixels; os pés ficam na última linha.
    pub fn cell(self) -> (i32, i32) {
        match self {
            Species::Chicken => (32, 30),
            _ => (64, 48),
        }
    }
}

/// Ruído de valor (*value noise*) suave em 0..1, usado nas manchas da vaca.
///
/// Diferente de `noise` (um hash por pixel, "chiado"), este ruído é contínuo: sorteia um valor
/// pseudoaleatório em cada ponto inteiro da grade e interpola entre os quatro cantos da célula
/// que contém `(x, y)`, com a curva *smoothstep* `s(t) = 3t² - 2t³` para esconder as emendas:
///
/// ```text
/// h(a, b) = (noise(a, b, seed) & 0xFFFF) / 65535          valor do canto em 0..1
/// cima  = lerp(h(xi, yi),     h(xi+1, yi),     s(fx))
/// baixo = lerp(h(xi, yi+1),   h(xi+1, yi+1),   s(fx))
/// valor = lerp(cima, baixo, s(fy))
/// ```
///
/// Escalar a entrada (`x / 6.5`) controla o tamanho das manchas: uma célula da grade vira 6,5 px.
/// Um limiar (`> 0.62`) transforma o campo contínuo em manchas de bordas orgânicas.
fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let h = |a: i32, b: i32| (noise(a, b, seed) & 0xFFFF) as f32 / 65_535.0;
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let top = h(xi, yi) + (h(xi + 1, yi) - h(xi, yi)) * s(fx);
    let bot = h(xi, yi + 1) + (h(xi + 1, yi + 1) - h(xi, yi + 1)) * s(fx);
    top + (bot - top) * s(fy)
}

/// Auxiliar de espelhamento: a arte é escrita olhando para a esquerda; com `right` as posições
/// são espelhadas horizontalmente (`x → w - x`), mas não as normais.
///
/// Todas as coordenadas dos desenhos passam por `v`/`x`, então o mesmo código serve as duas
/// orientações. Como os volumes são sombreados depois de posicionados, a luz continua vindo da
/// esquerda.
#[derive(Clone, Copy)]
struct M {
    /// `true` = animal olhando para a direita (espelha as posições).
    right: bool,
    /// Largura do canvas em px (o eixo de espelhamento é `w / 2`).
    w: f32,
}

impl M {
    /// Ponto de autoria `(x, y)` → ponto no canvas, espelhado se necessário (`y` não muda).
    fn v(&self, x: f32, y: f32) -> Vec2 {
        Vec2::new(if self.right { self.w - x } else { x }, y)
    }
    /// Só a coordenada `x`, espelhada se necessário.
    fn x(&self, x: f32) -> f32 {
        if self.right {
            self.w - x
        } else {
            x
        }
    }
}

/// Parâmetros de animação de um quadro, derivados de `(Act, quadro)` por `phase`.
///
/// Valores em pixels de sprite (positivo = para cima/para a frente, salvo indicação) ou pesos
/// 0..1; cada espécie interpreta do seu jeito.
struct Phase {
    /// Sobe-desce do corpo ao andar (px; somado ao `y`, então + desce).
    bob: f32,
    /// Respiração, -1..1: infla o raio vertical do corpo.
    breath: f32,
    /// Balanço de cada perna (frente-perto, frente-longe, trás-perto, trás-longe), px para a
    /// frente.
    legs: [f32; 4],
    /// Quanto cada pata sobe do chão (px), na mesma ordem de `legs`.
    lift: [f32; 4],
    /// 0 = cabeça erguida, 1 = focinho no chão.
    head_down: f32,
    /// Quadro de mastigar: o focinho desce ~0,5 px (alterna quadro a quadro ao pastar).
    chew: bool,
    /// Posição da cauda (-1..1 aprox.; desloca a ponta).
    tail: f32,
    /// Orelha levantada (0 ou 1): o "mexer de orelha".
    ear: f32,
    /// Olhos fechados neste quadro.
    blink: bool,
    /// Olhos sorrindo e cabeça um pouco erguida (reação feliz).
    happy: bool,
    /// Altura do pulinho de alegria (px; subtraído do `y`, então + sobe).
    hop: f32,
    /// Asa levantada da galinha (0..1).
    wing: f32,
}

/// Converte `(comportamento, quadro)` nos parâmetros de pose do animal.
///
/// * `Idle`: `breath = sin(quadro · π/2)` faz uma respiração completa nos 4 quadros (0, 1, 0,
///   -1); cauda numa tabela fixa; orelha mexe no quadro 2; pisca no quadro 3.
/// * `Walk`: pares diagonais (frente-perto com trás-longe, frente-longe com trás-perto) andam
///   juntos, como num trote; cada pata sobe enquanto avança (`max(cos, 0)`); o corpo sobe-desce
///   com `|sin|` (dois picos por ciclo).
/// * `Graze`: cabeça baixa (0,7 no 1º quadro, depois 1), mastiga em quadros alternados.
/// * `React`: pulinho de 2 px e asa aberta no 1º quadro; no 2º, 0,5 px e asa a 0,4; olhos
///   felizes e cauda balançando de um lado para o outro.
fn phase(act: Act, frame: u8) -> Phase {
    let f = frame as f32;
    let mut p = Phase {
        bob: 0.0,
        breath: 0.0,
        legs: [0.0; 4],
        lift: [0.0; 4],
        head_down: 0.0,
        chew: false,
        tail: 0.0,
        ear: 0.0,
        blink: false,
        happy: false,
        hop: 0.0,
        wing: 0.0,
    };
    match act {
        Act::Idle => {
            let b = (f * std::f32::consts::FRAC_PI_2).sin();
            p.breath = b;
            p.tail = [0.0, 1.0, 0.4, -0.6][frame as usize % 4];
            p.ear = if frame == 2 { 1.0 } else { 0.0 };
            p.blink = frame == 3;
        }
        Act::Walk => {
            // Um ciclo de passada em 4 quadros: a = 0, π/2, π, 3π/2.
            let a = f * std::f32::consts::FRAC_PI_2;
            let s = a.sin();
            let c = a.cos();
            // Pares diagonais se movem juntos (padrão de trote, usado aqui como andar).
            p.legs = [2.6 * s, -2.6 * s, -2.6 * s, 2.6 * s];
            p.lift = [
                c.max(0.0) * 1.6,
                (-c).max(0.0) * 1.6,
                (-c).max(0.0) * 1.6,
                c.max(0.0) * 1.6,
            ];
            p.bob = 0.8 * s.abs() - 0.4;
            p.tail = 0.6 * c;
            p.wing = 0.3 * s.abs();
        }
        Act::Graze => {
            p.head_down = if frame == 0 { 0.7 } else { 1.0 };
            p.chew = frame % 2 == 1;
            p.tail = [0.2, 0.8, -0.3, 0.5][frame as usize % 4];
            p.ear = if frame == 3 { 1.0 } else { 0.0 };
        }
        Act::React => {
            p.happy = true;
            p.hop = if frame == 0 { 2.0 } else { 0.5 };
            p.tail = if frame == 0 { 1.2 } else { -1.0 };
            p.wing = if frame == 0 { 1.0 } else { 0.4 };
            p.breath = 0.8;
        }
    }
    p
}

/// Desenha um quadro de animal: RGBA no tamanho `species.cell()`, pés na última linha.
///
/// * `frame`: 0..`act.frames()`;
/// * `right`: olhando para a direita (posições espelhadas);
/// * `wool`: só para ovelhas, com lã (`true`) ou tosquiada;
/// * `variant`: muda um pouco a pelagem de cada vaca (cor e posição das manchas).
///
/// Função pura; `actors.rs` guarda o resultado em cache por combinação de parâmetros.
pub fn render(
    species: Species,
    act: Act,
    frame: u8,
    right: bool,
    wool: bool,
    variant: u8,
) -> Layer {
    let (w, h) = species.cell();
    let mut l = Layer::new(w, h);
    let m = M { right, w: w as f32 };
    let ph = phase(act, frame);
    match species {
        Species::Cow => draw_cow(&mut l, m, &ph, h as f32, variant),
        Species::Sheep => draw_sheep(&mut l, m, &ph, h as f32, wool),
        Species::Chicken => draw_chicken(&mut l, m, &ph, h as f32),
    }
    l
}

/// Contorna `src` com o tom de contorno de `ramp` e a compõe sobre `dst` (consome `src`).
fn outline_into(dst: &mut Layer, mut src: Layer, ramp: &Ramp) {
    src.sel_outline(ramp.outline());
    dst.over(&src);
}

/// Perna de quadrúpede com casco; as pernas do lado de lá (`far`) ficam mais altas e mais finas.
///
/// Parâmetros em px de autoria (antes do espelhamento): `x` coluna do topo da perna, `top`
/// linha onde ela sai do corpo, `ground` linha do chão, `swing` avanço do pé, `lift` quanto o pé
/// sobe, `r` raio da perna.
///
/// Geometria: pé em `x - swing` (a arte olha para a esquerda, então "para a frente" é `-x`);
/// joelho na metade da altura, recuado para 40% do balanço; coxa e canela como cápsulas
/// afinando; casco = `cylinder` de cantos arredondados. Na visão 3/4, o lado de lá fica 1,6 px
/// mais alto na tela (mais longe da câmera) e 10% mais fino; quem chama também escurece a rampa.
#[allow(clippy::too_many_arguments)]
fn leg(
    l: &mut Layer,
    m: M,
    x: f32,
    top: f32,
    ground: f32,
    swing: f32,
    lift: f32,
    far: bool,
    ramp: &Ramp,
    hoof: &Ramp,
    r: f32,
) {
    let up = if far { 1.6 } else { 0.0 };
    let foot = Vec2::new(x - swing, ground - 0.6 - up - lift);
    let knee = Vec2::new(x - swing * 0.4 + 0.4, (top + foot.y) * 0.5);
    let r_used = if far { r * 0.9 } else { r };
    l.capsule2(m.v(x, top), m.v(knee.x, knee.y), r_used + 0.4, r_used, ramp);
    l.capsule2(
        m.v(knee.x, knee.y),
        m.v(foot.x, foot.y - 1.6),
        r_used,
        r_used * 0.85,
        ramp,
    );
    // Casco.
    let hx = m.x(foot.x);
    l.cylinder(
        hx - r_used,
        foot.y - 2.2,
        hx + r_used,
        foot.y + 0.6,
        0.6,
        hoof,
    );
}

/// Rampa escurecida para partes do lado de lá: cada tom 1..5 vai 42% em direção ao tom mais
/// escuro anterior (mesma ideia de `humanoid::darker`, que usa 45%).
fn darker(r: &Ramp) -> Ramp {
    let mut out = *r;
    for i in 1..6 {
        out.0[i] = mix(r.0[i], r.0[i - 1], 0.42);
    }
    out
}

/// Olho de 2 × 2 px no ponto de autoria `(x, y)`: aberto (com brilho branco do lado da frente),
/// fechado (traço na linha de baixo) ou feliz (arco "∩").
///
/// Pintado com `set` direto na camada final, depois do contorno da cabeça.
fn eye(l: &mut Layer, m: M, x: f32, y: f32, blink: bool, happy: bool) {
    let dark = rgb(0x231A22);
    let (xi, yi) = (m.x(x).floor() as i32, y.floor() as i32);
    if blink {
        l.set(xi, yi + 1, dark);
        l.set(xi + 1, yi + 1, dark);
    } else if happy {
        l.set(xi, yi, dark);
        l.set(xi + 1, yi, dark);
        l.set(xi - 1, yi + 1, dark);
        l.set(xi + 2, yi + 1, dark);
    } else {
        l.set(xi, yi, dark);
        l.set(xi + 1, yi, dark);
        l.set(xi, yi + 1, dark);
        l.set(xi + 1, yi + 1, dark);
        // Brilho no pixel do lado da frente (a esquerda quando olha para a esquerda).
        l.set(xi + if m.right { 1 } else { 0 }, yi, rgb(0xFFFFFF));
    }
}

/// Desenha a vaca: pelagem branca com manchas, úbere rosado, chifres, focinho e sino.
///
/// Camadas: pernas do lado de lá e cauda → corpo com manchas e úbere → pernas do lado de cá →
/// pescoço e cabeça (abaixada ao pastar: `head_down` desce a cabeça até 13 px) → narinas, olho e,
/// com a cabeça erguida, sino e coleira.
///
/// O corpo é um elipsoide desenhado à mão, pixel a pixel, para escolher a rampa de cada pixel
/// com `vnoise` (> 0,62 = mancha) em coordenadas *locais* do corpo: assim as manchas acompanham
/// o corpo quando ele sobe e desce. A cor das manchas (marrom, quase preto ou ruivo) e a semente
/// do ruído mudam com `variant`. Esse laço espelha só a posição (`m.x`) e calcula a normal a
/// partir da coordenada de autoria, então, olhando para a direita, o sombreamento do corpo também
/// sai espelhado (luz vindo da direita), diferente das outras partes.
fn draw_cow(l: &mut Layer, m: M, p: &Phase, h: f32, variant: u8) {
    let ground = h;
    let white = Ramp::new(0xF3EEE4);
    let patch = Ramp::new([0x7A4B33, 0x3A3238, 0xA8683E][variant as usize % 3]);
    let pink = Ramp::new(0xF2A9A6);
    let hoof = Ramp::new(0x4A3A3A);
    let horn = Ramp::new(0xEDE0C4);
    // Deslocamento vertical do corpo (px, + desce): passo menos pulinho.
    let bob = p.bob - p.hop;
    let body_c = Vec2::new(34.0, 30.0 + bob);
    let body_r = Vec2::new(16.5, 10.2 + p.breath * 0.35);
    let legs_top = body_c.y + 4.5;

    // Pernas do lado de lá e a cauda, atrás do corpo.
    let mut back = Layer::new(l.w, l.h);
    // Branco escurecido para as pernas do lado de lá (profundidade).
    let wd = darker(&white);
    leg(
        &mut back, m, 22.0, legs_top, ground, p.legs[1], p.lift[1], true, &wd, &hoof, 2.3,
    );
    leg(
        &mut back, m, 45.0, legs_top, ground, p.legs[3], p.lift[3], true, &wd, &hoof, 2.4,
    );
    // Cauda: cápsula fina da anca para baixo, a ponta balança com `tail` e termina num tufo
    // na cor das manchas.
    let tail_root = Vec2::new(50.0, body_c.y - 5.0);
    let tail_end = Vec2::new(53.0 + p.tail * 1.8, body_c.y + 9.0);
    back.capsule2(
        m.v(tail_root.x, tail_root.y),
        m.v(tail_end.x, tail_end.y),
        1.1,
        0.8,
        &white,
    );
    back.ellipsoid(
        m.v(tail_end.x, tail_end.y + 1.6),
        Vec2::new(1.6, 2.2),
        &patch,
    );
    outline_into(l, back, &white);

    // Corpo com manchas presas a ele (ruído em coordenadas locais do corpo).
    let mut body = Layer::new(l.w, l.h);
    // Semente do ruído por variante: cada vaca tem um desenho de manchas diferente.
    let seed = 11 + variant as u32 * 7;
    for y in (body_c.y - body_r.y - 1.0) as i32..=(body_c.y + body_r.y + 1.0) as i32 {
        for xx in (body_c.x - body_r.x - 1.0) as i32..=(body_c.x + body_r.x + 1.0) as i32 {
            let d = Vec2::new(
                (xx as f32 + 0.5 - body_c.x) / body_r.x,
                (y as f32 + 0.5 - body_c.y) / body_r.y,
            );
            let r2 = d.length_squared();
            if r2 > 1.0 {
                continue;
            }
            // Lombo um pouco achatado, barriga mais redonda.
            let n = Vec3::new(d.x, d.y * 0.9 - 0.08, (1.0 - r2).sqrt());
            let local = Vec2::new(xx as f32 + 0.5 - body_c.x, y as f32 + 0.5 - body_c.y);
            // Manchas de ~6,5 × 5 px de grade; os +3/+1 só deslocam a região amostrada.
            let spot = vnoise(local.x / 6.5 + 3.0, local.y / 5.0 + 1.0, seed) > 0.62;
            let ramp = if spot { &patch } else { &white };
            let x = m.x(xx as f32 + 0.5).floor() as i32;
            body.set(x, y, ramp.lit(n));
        }
    }
    // Úbere.
    body.ellipsoid(
        m.v(42.0, body_c.y + body_r.y - 0.8),
        Vec2::new(3.4, 2.2),
        &pink,
    );
    outline_into(l, body, &white);

    // Pernas do lado de cá.
    let mut front = Layer::new(l.w, l.h);
    leg(
        &mut front, m, 24.0, legs_top, ground, p.legs[0], p.lift[0], false, &white, &hoof, 2.6,
    );
    leg(
        &mut front, m, 46.5, legs_top, ground, p.legs[2], p.lift[2], false, &white, &hoof, 2.7,
    );
    outline_into(l, front, &white);

    // Pescoço e cabeça (abaixada ao pastar).
    let mut head = Layer::new(l.w, l.h);
    let down = p.head_down;
    // Centro da cabeça: desce 13 px com o focinho no chão e sobe 1,5 px na reação feliz.
    let hc = Vec2::new(
        13.5 - down * 1.5,
        body_c.y - 5.5 + down * 13.0 - if p.happy { 1.5 } else { 0.0 },
    );
    head.capsule2(
        m.v(25.0, body_c.y - 3.0),
        m.v(hc.x + 3.0, hc.y + 1.0),
        5.2,
        4.2,
        &white,
    );
    // Chifre e orelha atrás do crânio.
    head.capsule2(
        m.v(hc.x + 2.0, hc.y - 4.5),
        m.v(hc.x + 4.0 + down, hc.y - 8.0),
        1.1,
        0.6,
        &horn,
    );
    let ear_y = hc.y - 2.5 - p.ear * 1.2;
    head.ellipsoid(m.v(hc.x + 6.5, ear_y), Vec2::new(3.0, 1.5), &patch);
    head.ellipsoid(m.v(hc.x, hc.y), Vec2::new(6.6, 6.0), &white);
    // Mancha do topete e focinho (o focinho desce 0,6 px nos quadros de mastigar).
    head.ellipsoid(m.v(hc.x + 1.5, hc.y - 3.8), Vec2::new(3.6, 2.0), &patch);
    let mz = Vec2::new(hc.x - 4.0, hc.y + 3.2 + if p.chew { 0.6 } else { 0.0 });
    head.ellipsoid(m.v(mz.x, mz.y), Vec2::new(4.4, 3.4), &pink);
    // Chifre da frente, por cima do crânio.
    head.capsule(
        m.v(hc.x + 2.0, hc.y - 4.6),
        m.v(hc.x + 2.6, hc.y - 7.0),
        0.9,
        &horn,
    );
    outline_into(l, head, &white);
    // Narinas, olho, sino. Com a cabeça bem baixa (> 0,8) os olhos ficam fechados.
    let nx = m.x(mz.x - 2.4).floor() as i32;
    l.set(nx, mz.y as i32, pink.deep());
    l.set(nx, mz.y as i32 + 1, pink.deep());
    eye(l, m, hc.x - 1.2, hc.y - 1.6, p.blink || down > 0.8, p.happy);
    // Sino e coleira só com a cabeça erguida (`head_down < 0.5`).
    if down < 0.5 {
        let bell = Ramp::new(0xE8B83E);
        let bc = Vec2::new(22.0, body_c.y + 1.8);
        l.ellipsoid(m.v(bc.x, bc.y), Vec2::new(1.9, 2.1), &bell);
        let collar = Ramp::new(0xC8423A);
        l.line(m.v(19.5, bc.y - 3.0), m.v(23.0, bc.y - 1.4), collar.base());
    }
}

/// Desenha a ovelha: corpo de lã (ou tosquiado), cara e patas escuras, topete de lã.
///
/// Com lã, o corpo é uma "nuvem de cachos": um elipsoide central mais 14 tufos em volta da borda
/// (ângulos `i/14 · 2π`, raio 3,6 a 4,6 px escolhido por hash), cada um sombreado como um
/// elipsoide próprio, o que dá o contorno ondulado; depois uma textura de cachos escurece "1 em
/// 7" blocos de 2 × 2 px. Tosquiada, o corpo é menor e liso, com pontinhos claros de lã curta.
///
/// Atenção: o elipsoide central (com e sem lã) usa `body_c` direto, sem passar por `m.v`, então
/// não é espelhado quando a ovelha olha para a direita: fica em `x = 34`, enquanto tufos, pernas
/// e cabeça espelhados se organizam em torno de `x = 64 - 34 = 30`.
fn draw_sheep(l: &mut Layer, m: M, p: &Phase, h: f32, wool: bool) {
    let ground = h;
    let fleece = Ramp::new(0xF4EFE4);
    let shorn = Ramp::new(0xEAD8C6);
    let face = Ramp::new(0x5E4A44);
    let legr = Ramp::new(0x4A3A38);
    let bob = p.bob - p.hop;
    let body_c = Vec2::new(34.0, 31.5 + bob);
    // Sem lã o corpo encolhe (14,5 × 10 → 12 × 7,4 px); a respiração infla o raio vertical.
    let body_r = if wool {
        Vec2::new(14.5, 10.0 + p.breath * 0.4)
    } else {
        Vec2::new(12.0, 7.4 + p.breath * 0.3)
    };
    let legs_top = body_c.y + 4.0;

    // Pernas do lado de lá e o rabinho.
    let mut back = Layer::new(l.w, l.h);
    leg(
        &mut back,
        m,
        25.0,
        legs_top,
        ground,
        p.legs[1],
        p.lift[1],
        true,
        &darker(&legr),
        &legr,
        1.5,
    );
    leg(
        &mut back,
        m,
        43.0,
        legs_top,
        ground,
        p.legs[3],
        p.lift[3],
        true,
        &darker(&legr),
        &legr,
        1.5,
    );
    back.ellipsoid(
        m.v(48.5 + p.tail, body_c.y - 4.0),
        Vec2::new(2.4, 2.0),
        if wool { &fleece } else { &shorn },
    );
    outline_into(l, back, &legr);

    let mut body = Layer::new(l.w, l.h);
    if wool {
        // Uma nuvem de cachos: um miolo mais tufos em volta da borda, cada um sombreado
        // sozinho.
        body.ellipsoid(body_c, body_r - Vec2::splat(1.0), &fleece);
        for i in 0..14 {
            let a = i as f32 / 14.0 * std::f32::consts::TAU;
            // Ponto na elipse interna (raios reduzidos) onde fica o centro do tufo.
            let rim = Vec2::new(a.cos() * (body_r.x - 3.0), a.sin() * (body_r.y - 2.6));
            // Raio do tufo: 3,6, 4,1 ou 4,6 px, sorteado (de forma determinística) pelo hash.
            let r = 3.6 + (noise(i, 3, 5) % 3) as f32 * 0.5;
            body.ellipsoid(
                m.v(body_c.x + rim.x, body_c.y + rim.y),
                Vec2::new(r, r * 0.92),
                &fleece,
            );
        }
        // Textura de cachos: blocos 2×2 (x/2, y/2) escurecidos, 1 em 7.
        for y in 0..body.h {
            for x in 0..body.w {
                if body.opaque(x, y) && noise(x / 2, y / 2, 9).is_multiple_of(7) {
                    let c = body.get(x, y);
                    body.set(x, y, mix(c, fleece.shadow(), 0.5));
                }
            }
        }
    } else {
        body.ellipsoid_tilt(body_c, body_r, &shorn, Vec3::new(0.0, -0.05, 0.0));
        // Pontinhos de lã curta: 1 pixel claro em 9.
        for y in 0..body.h {
            for x in 0..body.w {
                if body.opaque(x, y) && noise(x, y, 4).is_multiple_of(9) {
                    body.set(x, y, shorn.light());
                }
            }
        }
    }
    outline_into(l, body, &fleece);

    // Pernas do lado de cá.
    let mut front = Layer::new(l.w, l.h);
    leg(
        &mut front, m, 26.5, legs_top, ground, p.legs[0], p.lift[0], false, &legr, &legr, 1.7,
    );
    leg(
        &mut front, m, 44.5, legs_top, ground, p.legs[2], p.lift[2], false, &legr, &legr, 1.7,
    );
    outline_into(l, front, &legr);

    // Pescoço e cabeça escuros (descem 13 px ao pastar).
    let mut head = Layer::new(l.w, l.h);
    let down = p.head_down;
    let hc = Vec2::new(
        17.0 - down * 2.0,
        body_c.y - 6.5 + down * 13.0 - if p.happy { 1.5 } else { 0.0 },
    );
    head.capsule2(
        m.v(23.0, body_c.y - 3.0),
        m.v(hc.x + 2.0, hc.y + 0.5),
        2.6,
        2.2,
        &face,
    );
    // Orelhas espetadas para o lado, que se mexem.
    head.capsule2(
        m.v(hc.x + 3.0, hc.y - 2.2),
        m.v(hc.x + 7.5, hc.y - 1.0 - p.ear * 1.6),
        1.3,
        1.0,
        &face,
    );
    head.ellipsoid_tilt(
        m.v(hc.x, hc.y),
        Vec2::new(4.2, 4.8),
        &face,
        Vec3::new(0.0, 0.0, 0.1),
    );
    head.ellipsoid(
        m.v(hc.x - 2.4, hc.y + 2.4 + if p.chew { 0.5 } else { 0.0 }),
        Vec2::new(2.6, 2.2),
        &face,
    );
    outline_into(l, head, &face);
    if wool {
        // Topete de lã.
        let mut top = Layer::new(l.w, l.h);
        top.ellipsoid(m.v(hc.x + 1.0, hc.y - 4.4), Vec2::new(3.4, 2.4), &fleece);
        outline_into(l, top, &fleece);
    }
    // Olho de 1 px de largura sobre a cara escura: um pixel claro (o branco) sobre um pixel
    // escuro (a pupila); feliz = dois pixels claros (arco); fechado = só a linha de baixo.
    let ey = hc.y - 1.0;
    let ex = m.x(hc.x - 1.8).floor() as i32;
    let dark = rgb(0x1A1418);
    if p.blink || down > 0.8 {
        l.set(ex, ey as i32 + 1, dark);
    } else if p.happy {
        l.set(ex, ey as i32, rgb(0xF4E8D8));
        l.set(ex + 1, ey as i32, rgb(0xF4E8D8));
    } else {
        l.set(ex, ey as i32, rgb(0xF4E8D8));
        l.set(ex, ey as i32 + 1, dark);
    }
    if !p.happy {
        // Rubor rosado semitransparente na bochecha.
        let blush = [236, 120, 132, 140];
        l.set(ex, ey as i32 + 3, blush);
    }
}

/// Desenha a galinha (canvas 32 × 30): pernas finas, corpo e cauda de penas, asa, cabeça com
/// crista, barbela e bico.
///
/// As pernas são linhas de 1 px (base + sombra ao lado) com os dedos numa linha horizontal; não
/// recebem contorno (a camada `back` é composta sem `sel_outline`). A asa sobe com `wing` (bater
/// de asas) e ganha três pixels de sombra em diagonal como penas. Ao bicar, a cabeça desce 11 px e
/// avança 3 px. O bico é um triângulo chapado (`poly`).
///
/// Atenção: o elipsoide do corpo usa `body_c` direto, sem `m.v`, então não é espelhado quando a
/// galinha olha para a direita: fica em `x = 17` em vez de `32 - 17 = 15`, 2 px fora do lugar em
/// relação à cauda, à asa e à cabeça espelhadas.
fn draw_chicken(l: &mut Layer, m: M, p: &Phase, h: f32) {
    let ground = h;
    let feather = Ramp::new(0xF8F4EA);
    let comb = Ramp::new(0xE0483E);
    let beak = Ramp::new(0xF0B33A);
    let legs = Ramp::new(0xE89A3A);
    // A galinha balança menos que os quadrúpedes ao andar (60% do `bob`).
    let bob = p.bob * 0.6 - p.hop;
    let down = p.head_down;
    let body_c = Vec2::new(17.0, 18.5 + bob + down * 0.8);

    // Pernas com três dedos.
    let mut back = Layer::new(l.w, l.h);
    for (i, lx) in [(1usize, 18.6f32), (0usize, 15.6f32)] {
        let swing = p.legs[i] * 0.6;
        let foot = Vec2::new(lx - swing, ground - 1.0 - p.lift[i] * 0.6);
        back.line(m.v(lx, body_c.y + 4.0), m.v(foot.x, foot.y), legs.base());
        back.line(
            m.v(lx + 0.6, body_c.y + 4.0),
            m.v(foot.x + 0.6, foot.y),
            legs.shadow(),
        );
        back.hline(
            m.x(foot.x - 2.0).floor() as i32,
            m.x(foot.x + 1.0).floor() as i32,
            foot.y as i32 + 1,
            legs.base(),
        );
    }
    l.over(&back);

    let mut body = Layer::new(l.w, l.h);
    // Penas da cauda abrem para cima e para trás (duas cápsulas afinando).
    let tail_tip = Vec2::new(26.0 + p.tail * 0.8, body_c.y - 8.0 - down * 2.0);
    body.capsule2(
        m.v(22.0, body_c.y - 2.0),
        m.v(tail_tip.x, tail_tip.y),
        3.0,
        1.4,
        &feather,
    );
    body.capsule2(
        m.v(21.0, body_c.y - 1.0),
        m.v(tail_tip.x + 1.5, tail_tip.y + 3.0),
        2.4,
        1.0,
        &feather,
    );
    body.ellipsoid_tilt(
        body_c,
        Vec2::new(7.6, 6.2),
        &feather,
        Vec3::new(0.0, -0.1, 0.0),
    );
    // Asa, erguida ao bater.
    let wing_c = Vec2::new(19.0, body_c.y - 0.5 - p.wing * 2.4);
    body.ellipsoid_tilt(
        m.v(wing_c.x, wing_c.y),
        Vec2::new(4.6, 3.2 + p.wing * 0.8),
        &feather,
        Vec3::new(0.2, 0.3, -0.2),
    );
    for k in 0..3 {
        let y = wing_c.y + 1.0 + k as f32;
        body.paint(
            m.x(wing_c.x + 1.0 + k as f32).floor() as i32,
            y as i32,
            feather.shadow(),
        );
    }
    outline_into(l, body, &feather);

    // Cabeça: desce até o chão para bicar.
    let mut head = Layer::new(l.w, l.h);
    let hc = Vec2::new(
        10.0 - down * 3.0,
        11.0 + down * 11.0 + bob - if p.happy { 1.0 } else { 0.0 },
    );
    head.capsule2(
        m.v(14.0, body_c.y - 3.0),
        m.v(hc.x + 1.0, hc.y + 1.0),
        3.0,
        2.6,
        &feather,
    );
    head.ellipsoid(m.v(hc.x, hc.y), Vec2::new(3.8, 3.6), &feather);
    // Crista: três calombos; barbela embaixo do bico.
    for (ox, r) in [(-1.6f32, 1.3f32), (0.2, 1.6), (2.0, 1.3)] {
        head.ellipsoid(m.v(hc.x + ox, hc.y - 3.6 - r * 0.4), Vec2::new(r, r), &comb);
    }
    head.ellipsoid(m.v(hc.x - 2.0, hc.y + 3.0), Vec2::new(1.2, 1.6), &comb);
    outline_into(l, head, &feather);
    // Bico: triângulo apontando para a frente, com um pixel de sombra embaixo.
    let bx = hc.x - 3.6;
    let by = hc.y + 0.2;
    l.poly(
        &[
            m.v(bx + 0.6, by - 1.2),
            m.v(bx + 0.6, by + 1.4),
            m.v(bx - 2.4, by + 0.4),
        ],
        beak.base(),
    );
    l.set(
        m.x(bx - 1.0).floor() as i32,
        (by + 1.0) as i32,
        beak.shadow(),
    );
    eye(l, m, hc.x - 1.2, hc.y - 1.0, p.blink, p.happy);
}

/// Testes dos animais: todo quadro desenha um corpo de verdade.
#[cfg(test)]
mod tests {
    use super::*;

    /// Toda espécie, comportamento, quadro e orientação produz um sprite com área mínima
    /// (> 120 px opacos na galinha, > 450 nos quadrúpedes).
    #[test]
    fn every_animal_frame_has_a_body() {
        for sp in [Species::Chicken, Species::Cow, Species::Sheep] {
            for act in Act::ALL {
                for f in 0..act.frames() {
                    for right in [false, true] {
                        let l = render(sp, act, f, right, true, 0);
                        let min = if sp == Species::Chicken { 120 } else { 450 };
                        assert!(l.opaque_count() > min, "{sp:?} {act:?} {f}");
                    }
                }
            }
        }
    }
}

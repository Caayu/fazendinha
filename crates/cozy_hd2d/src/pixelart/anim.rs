//! Clipes de animação do humanoide em camadas (fazendeiro e aldeões).
//!
//! ## Como um quadro de animação nasce
//!
//! Não existe folha de sprites desenhada à mão. Cada clipe é uma **função contínua** de um tempo
//! normalizado `u` (0..1 numa ação, ou a fase de um laço) que devolve uma `Pose`: um pequeno
//! esqueleto 3D (posição das mãos, dos pés, inclinação do tronco, expressão do rosto, pose da
//! ferramenta). Uma tabela curta de quadros (`Clip::frames`) amostra essa função em momentos
//! escolhidos a dedo e diz quanto tempo cada quadro fica na tela (*hold*), do jeito que
//! animadores de pixel art cronometram poses-chave: antecipação longa, um quadro de borrão
//! (*smear*), impacto segurado e recuperação suavizada.
//!
//! ```text
//! (Clip, quadro, direção, Extra) ──pose()──► Pose ──humanoid::render──► Layer (RGBA 64×78)
//!                                   │
//!                                   └─ u = frames()[quadro].0 ; sample(clip, u, ..)
//! ```
//!
//! O renderizador guarda em cache cada quadro já desenhado (`PlayerAnim::pixels` em
//! `animator.rs`, `npc_material` em `actors.rs`), então o custo de desenhar é pago uma vez por
//! combinação de clipe/quadro/direção/`Extra`.
//!
//! ## Unidades e convenções
//!
//! * As posições da `Pose` estão no **referencial local do personagem**, em pixels de sprite:
//!   `x` = direita do personagem, `y` = para cima, `z` = para a frente; origem no chão entre os
//!   pés. A projeção para cada uma das 4 direções é feita depois, em `humanoid.rs`.
//! * Ângulos de ferramenta são escritos em graus e convertidos com `deg`.
//! * Curvas de tempo: `seg(u, a, b)` recorta um trecho de 0..1, e `smooth`/`ease_in`/`ease_out`
//!   dão aceleração; produtos como `smooth(seg(u, 0, 0.28)) * (1 - seg(u, 0.3, 0.46))` formam
//!   "envelopes" que sobem e depois descem.
//!
//! ## Quem usa
//!
//! `animator.rs` escolhe o clipe do jogador a partir dos eventos da simulação, usa `frame_at` /
//! `frame_at_phase` para o quadro e `impact_time` para sincronizar partículas e o momento em que
//! a ação "acontece" na tela; `actors.rs` faz o mesmo (só `Idle`/`Walk`) para os aldeões.
//!
//! Ordem de leitura sugerida: `Clip::frames` → `frame_at` → `pose` → `sample` (comece por
//! `Idle`, `Walk` e o golpe de enxada) → `sagittal` → `fishing`.

use bevy::math::Vec3;

use super::humanoid::{Eyes, Mouth, Pose, ToolKind, ToolPose};

/// Um clipe de animação do humanoide: qual movimento está sendo tocado.
///
/// É `Hash`/`Eq` porque entra na chave de cache dos quadros já desenhados (`FrameKey` em
/// `animator.rs`, `npc_mats` em `actors.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clip {
    /// Parado, respirando (laço de 4 quadros, 2,2 s).
    Idle,
    /// Andando (laço de 8 quadros, sincronizado com o contador de passos da simulação).
    Walk,
    /// Golpe vertical de enxada (arar o solo).
    Hoe,
    /// Golpe de machado (cortar galhos e tocos).
    Axe,
    /// Golpe de picareta (quebrar pedras).
    Pickaxe,
    /// Golpe horizontal de foice, da direita para a esquerda (capim e mato).
    Scythe,
    /// Regar: ergue e inclina o regador, que despeja água.
    Water,
    /// Semear: agacha e sacode o saquinho de sementes perto do solo.
    Plant,
    /// Colher: agacha, puxa a planta e ergue o item acima da cabeça.
    Harvest,
    /// Estender a mão à frente (portas, compras e outras interações genéricas).
    Interact,
    /// Afagar um animal.
    Care,
    /// Tosquiar uma ovelha com a tesoura.
    Shear,
    /// Ordenhar uma vaca, com o balde no chão.
    Milk,
    /// Comer: leva a mão à boca e mastiga.
    Eat,
    /// Lançar a linha de pesca.
    Cast,
    /// Esperando o peixe morder (laço lento).
    FishWait,
    /// Peixe mordeu: trancos curtos na vara (laço rápido).
    FishBite,
    /// Recolhendo a linha: a mão esquerda gira a carretilha (laço).
    FishReel,
    /// Mostrar o peixe pescado acima da cabeça.
    Catch,
}

impl Clip {
    /// Todos os clipes, para os testes percorrerem cada um em cada direção.
    #[cfg(test)]
    pub const ALL: [Clip; 19] = [
        Clip::Idle,
        Clip::Walk,
        Clip::Hoe,
        Clip::Axe,
        Clip::Pickaxe,
        Clip::Scythe,
        Clip::Water,
        Clip::Plant,
        Clip::Harvest,
        Clip::Interact,
        Clip::Care,
        Clip::Shear,
        Clip::Milk,
        Clip::Eat,
        Clip::Cast,
        Clip::FishWait,
        Clip::FishBite,
        Clip::FishReel,
        Clip::Catch,
    ];

    /// `true` para clipes em laço (repetem); os demais tocam uma vez e param no último quadro.
    ///
    /// Os laços são os estados que duram enquanto a simulação estiver neles (parado, andando,
    /// esperando/fisgando/recolhendo o peixe).
    pub fn looping(self) -> bool {
        matches!(
            self,
            Clip::Idle | Clip::Walk | Clip::FishWait | Clip::FishBite | Clip::FishReel
        )
    }

    /// Tabela de quadros do clipe: um par `(u, hold)` por quadro.
    ///
    /// * `u` (0..1): o instante da curva contínua (`sample`) que o quadro mostra. Os valores não
    ///   precisam ser uniformes: é assim que se "escolhe a dedo" as poses-chave.
    /// * `hold`: segundos reais que o quadro fica na tela. A soma dos holds é a duração do clipe
    ///   (`duration`).
    ///
    /// Os laços usam `u` uniforme e terminam antes de 1.0 (1.0 seria igual a 0.0 e o quadro
    /// repetiria). Os golpes seguem o roteiro "pronto, erguer, antecipação segurada, borrão,
    /// IMPACTO segurado, assentar, recuperar ×2": o quadro de borrão dura só 0,035 s (cerca de
    /// 2 quadros a 60 Hz), e a antecipação e o impacto ficam mais tempo para o olho registrá-los.
    pub fn frames(self) -> &'static [(f32, f32)] {
        match self {
            Clip::Idle => &[(0.0, 0.55), (0.25, 0.55), (0.5, 0.55), (0.75, 0.55)],
            Clip::Walk => &[
                (0.0, 0.062),
                (0.125, 0.062),
                (0.25, 0.062),
                (0.375, 0.062),
                (0.5, 0.062),
                (0.625, 0.062),
                (0.75, 0.062),
                (0.875, 0.062),
            ],
            // pronto, erguer, antecipação segurada, borrão, IMPACTO segurado, assentar,
            // recuperar ×2
            Clip::Hoe | Clip::Axe | Clip::Pickaxe => &[
                (0.0, 0.035),
                (0.15, 0.05),
                (0.28, 0.09),
                (0.39, 0.035),
                (0.48, 0.085),
                (0.58, 0.06),
                (0.78, 0.05),
                (1.0, 0.04),
            ],
            Clip::Scythe => &[
                (0.0, 0.035),
                (0.16, 0.05),
                (0.3, 0.08),
                (0.41, 0.035),
                (0.5, 0.07),
                (0.62, 0.06),
                (0.8, 0.05),
                (1.0, 0.04),
            ],
            Clip::Water => &[
                (0.0, 0.04),
                (0.15, 0.05),
                (0.3, 0.06),
                (0.44, 0.1),
                (0.6, 0.1),
                (0.74, 0.08),
                (0.88, 0.05),
                (1.0, 0.04),
            ],
            Clip::Plant => &[
                (0.0, 0.04),
                (0.18, 0.06),
                (0.34, 0.08),
                (0.46, 0.07),
                (0.58, 0.07),
                (0.78, 0.06),
                (1.0, 0.04),
            ],
            Clip::Harvest => &[
                (0.0, 0.04),
                (0.16, 0.05),
                (0.3, 0.08),
                (0.38, 0.05),
                (0.47, 0.06),
                (0.56, 0.16),
                (0.74, 0.16),
                (0.88, 0.07),
                (1.0, 0.05),
            ],
            Clip::Interact => &[
                (0.0, 0.04),
                (0.3, 0.06),
                (0.55, 0.1),
                (0.8, 0.06),
                (1.0, 0.04),
            ],
            Clip::Care | Clip::Shear | Clip::Milk => &[
                (0.0, 0.05),
                (0.2, 0.07),
                (0.36, 0.09),
                (0.52, 0.09),
                (0.68, 0.09),
                (0.84, 0.07),
                (1.0, 0.05),
            ],
            Clip::Eat => &[
                (0.0, 0.05),
                (0.2, 0.08),
                (0.38, 0.12),
                (0.52, 0.12),
                (0.66, 0.12),
                (0.8, 0.1),
                (1.0, 0.06),
            ],
            Clip::Cast => &[
                (0.0, 0.04),
                (0.18, 0.06),
                (0.34, 0.12),
                (0.44, 0.035),
                (0.52, 0.07),
                (0.7, 0.08),
                (1.0, 0.06),
            ],
            Clip::FishWait => &[(0.0, 0.7), (0.5, 0.7)],
            Clip::FishBite => &[(0.0, 0.09), (0.5, 0.09)],
            Clip::FishReel => &[(0.0, 0.08), (0.25, 0.08), (0.5, 0.08), (0.75, 0.08)],
            Clip::Catch => &[(0.0, 0.05), (0.2, 0.06), (0.4, 0.3), (0.7, 0.3), (1.0, 0.1)],
        }
    }

    /// Segundos desde o início do clipe até o quadro em que a ação "acontece" (a terra vira, a
    /// madeira racha, a água sai).
    ///
    /// É a soma dos holds dos quadros anteriores ao quadro de impacto (índice fixo por clipe).
    /// `animator.rs` usa esse tempo para soltar partículas e para segurar a atualização visual do
    /// mundo (solo, plantas, obstáculos; `ImpactGate`) até o golpe chegar. Clipes sem impacto
    /// (laços, `Eat`, `Catch`) devolvem 0. O teste
    /// `tool_impact_lands_after_a_visible_anticipation` exige 0,15..0,3 s nos golpes.
    pub fn impact_time(self) -> f32 {
        // Índice do quadro de impacto na tabela de `frames`.
        let idx = match self {
            Clip::Hoe | Clip::Axe | Clip::Pickaxe => 4,
            Clip::Scythe => 4,
            Clip::Water => 3,
            Clip::Plant => 3,
            Clip::Harvest => 3,
            Clip::Interact => 2,
            Clip::Care | Clip::Shear | Clip::Milk => 2,
            Clip::Cast => 3,
            _ => 0,
        };
        self.frames()[..idx].iter().map(|f| f.1).sum()
    }

    /// Duração total do clipe em segundos (soma dos holds de todos os quadros).
    pub fn duration(self) -> f32 {
        self.frames().iter().map(|f| f.1).sum()
    }

    /// Índice do quadro a mostrar `t` segundos depois do início do clipe.
    ///
    /// Laços dão a volta com `rem_euclid` (sempre positivo, mesmo para `t` negativo); clipes de
    /// uma vez são presos logo antes do fim e ficam no último quadro. Depois percorre a tabela
    /// subtraindo os holds até `t` cair dentro de um quadro: O(número de quadros), no máximo 9.
    pub fn frame_at(self, t: f32) -> u8 {
        let frames = self.frames();
        let total = self.duration();
        let mut t = if self.looping() {
            t.rem_euclid(total)
        } else {
            t.min(total - 1e-4)
        };
        for (i, f) in frames.iter().enumerate() {
            if t < f.1 {
                return i as u8;
            }
            t -= f.1;
        }
        (frames.len() - 1) as u8
    }

    /// Índice do quadro de um clipe em laço a partir de uma fase 0..1, ignorando os holds.
    ///
    /// O andar segue o contador de passos da simulação (`walk_anim`), não o relógio: assim os pés
    /// acompanham a distância percorrida e não "patinam" quando a velocidade muda. A fase é
    /// reduzida a 0..1 e dividida igualmente entre os quadros (`fase * n`, preso em `n - 1`).
    pub fn frame_at_phase(self, phase: f32) -> u8 {
        let n = self.frames().len();
        ((phase.rem_euclid(1.0) * n as f32) as usize).min(n - 1) as u8
    }
}

/// O que o personagem segura e como aparece, além do clipe em si.
///
/// Faz parte da chave de cache dos quadros (por isso `Hash`/`Eq`): mudar o nível da ferramenta
/// gera um quadro novo com o metal de outra cor. `Default` = nível 0 (tratado como 1, ferro) e
/// olhos abertos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Extra {
    /// Nível da ferramenta (1..5: ferro, cobre, prata, ouro, mithril), que escolhe a cor do metal
    /// (`tools::tier_ramp`); 0 é tratado como 1.
    pub tier: u8,
    /// Piscada: troca olhos abertos por fechados neste quadro (só afeta `Eyes::Open`).
    pub blink: bool,
}

/// Interpolação linear entre `a` e `b` (`t = 0` → `a`, `t = 1` → `b`).
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
/// Interpolação linear entre dois pontos 3D (ex.: posição da mão entre duas poses-chave).
fn lerp3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}
/// Recorta o trecho `a..b` do tempo `u` e o reescala para 0..1 (0 antes de `a`, 1 depois de `b`).
///
/// É o bloco básico de toda a coreografia: `seg(u, 0.28, 0.48)` vale 0 até `u = 0.28`, sobe
/// linearmente e fica em 1 a partir de `u = 0.48`.
fn seg(u: f32, a: f32, b: f32) -> f32 {
    ((u - a) / (b - a)).clamp(0.0, 1.0)
}
/// Suavização quadrática que começa devagar e acelera (`t²`): golpes que ganham velocidade.
fn ease_in(t: f32) -> f32 {
    t * t
}
/// Suavização quadrática que começa rápida e freia (`1 - (1 - t)²`): recuperações e assentamentos.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t) * (1.0 - t)
}
/// *Smoothstep* `3t² - 2t³`: sai e chega devagar (derivada zero nas duas pontas).
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}
/// Graus → radianos (os ângulos da coreografia são escritos em graus por legibilidade).
fn deg(a: f32) -> f32 {
    a.to_radians()
}

/// Eixo e lâmina de uma ferramenta girada no plano sagital do personagem (o plano vertical
/// frente-trás).
///
/// `theta` (radianos) mede a partir de "reto para a frente" (0), subindo por cima da cabeça
/// (π/2 = vertical, além disso inclina para trás) ou descendo para o chão (negativo).
/// `lateral` empurra a ferramenta erguida para a direita (sobre o ombro direito); como usa
/// `max(sin θ, 0)`, só age acima da horizontal.
///
/// ```text
/// eixo   = normalize(lateral * max(sin θ, 0), sin θ, cos θ)   (do punho para a cabeça)
/// lâmina = (0, -cos θ, sin θ)  girado 90° do eixo no plano y-z
/// lâmina -= eixo * (lâmina · eixo)    (Gram-Schmidt: tira a parte paralela ao eixo,
///                                      necessário porque o termo lateral entorta o eixo)
/// ```
///
/// Devolve `(eixo, lâmina)`, ambos unitários (a lâmina pode ser zero num caso degenerado).
fn sagittal(theta: f32, lateral: f32) -> (Vec3, Vec3) {
    let axis = Vec3::new(lateral * theta.sin().max(0.0), theta.sin(), theta.cos()).normalize();
    let mut edge = Vec3::new(0.0, -theta.cos(), theta.sin());
    edge -= axis * edge.dot(axis);
    (axis, edge.normalize_or_zero())
}

/// Monta uma `ToolPose` com os campos opcionais no padrão (sem borrão, sem despejar, vara reta).
fn tool(kind: ToolKind, grip: Vec3, axis: Vec3, edge: Vec3, tier: u8) -> ToolPose {
    ToolPose {
        kind,
        grip,
        axis,
        edge,
        smear_from: None,
        tier,
        pouring: false,
        bend: 0.0,
    }
}

/// Pose do quadro `frame` do clipe `clip`, olhando para `dir` (0 baixo, 1 cima, 2 esquerda,
/// 3 direita).
///
/// Ponto de entrada usado por `render_humanoid`: lê o `u` do quadro na tabela (índices além do
/// fim usam o último quadro), avalia a curva contínua (`sample`) e aplica a piscada de `extra`.
pub fn pose(clip: Clip, frame: u8, dir: u8, extra: Extra) -> Pose {
    let frames = clip.frames();
    let u = frames[(frame as usize).min(frames.len() - 1)].0;
    let mut p = sample(clip, u, dir, extra);
    if extra.blink && matches!(p.eyes, Eyes::Open) {
        p.eyes = Eyes::Closed;
    }
    p
}

/// As curvas contínuas de cada clipe: a `Pose` no instante `u` (0..1).
///
/// Parte da pose de repouso (`Pose::rest`) e sobrescreve só o que o clipe anima. Os números são
/// posições em pixels de sprite no referencial local (x direita, y cima, z frente) e ângulos em
/// graus; mãos são alvos de IK (o braço é resolvido depois em `humanoid::solve`). Padrões
/// recorrentes:
///
/// * pesos de fase: `smooth(seg(u, a, b)) * (1 - seg(u, c, d))` sobe em `a..b` e desce em `c..d`;
/// * ondas: `sin(u * TAU)` para respiração e passos, `sin(seg(..) * TAU * 2)` para dois ciclos
///   dentro de um trecho;
/// * *squash & stretch*: `squash > 0` achata o tronco no impacto, `< 0` estica na antecipação;
/// * *follow-through*: `hair_lag` faz cabelo e chapéu atrasarem em relação ao corpo.
///
/// Nenhum efeito colateral; sem alocação.
pub fn sample(clip: Clip, u: f32, dir: u8, extra: Extra) -> Pose {
    let mut p = Pose::rest(dir);
    let tier = extra.tier.max(1);
    match clip {
        Clip::Idle => {
            // Respiração lenta: o peito sobe, os ombros levantam, as mãos flutuam. `b` faz um
            // ciclo completo de seno ao longo do laço (-1..1).
            let b = (u * std::f32::consts::TAU).sin();
            p.squash = -0.22 * b;
            p.bob = 0.0;
            p.hand_r.y += 0.35 * b;
            p.hand_l.y += 0.35 * b;
            p.hair_lag = -0.25 * b;
            p.head.y = 0.15 * b;
            p.sway = 0.2 * b;
        }
        Clip::Walk => {
            // Um ciclo completo de passada (dois passos) por laço: `a` vai de 0 a 2π.
            let a = u * std::f32::consts::TAU;
            let (s, c) = (a.sin(), a.cos());
            // Amplitude do passo em pixels: maior de perfil, onde o movimento frente-trás aparece
            // na horizontal da tela; de frente/costas ele quase só muda a altura do pé.
            let stride = if dir >= 2 { 4.0 } else { 3.0 };
            // Pés em oposição de fase (`±s` na frente-trás); cada pé sobe até 2 px enquanto
            // avança (`max(c, 0)` só é positivo em meio ciclo).
            p.foot_r = Vec3::new(2.5, (c.max(0.0)) * 2.0, stride * s);
            p.foot_l = Vec3::new(-2.5, ((-c).max(0.0)) * 2.0, -stride * s);
            // Corpo mais alto quando os pés se cruzam e mais baixo no contato com o chão; `c²` tem
            // dois picos por ciclo, um por passo.
            p.bob = 0.9 * c * c - 0.5;
            p.squash = 0.18 * (0.5 - c * c);
            p.lean = 0.7;
            // Braços balançam em oposição às pernas (mão direita vai para a frente com o pé
            // esquerdo).
            p.hand_r = Vec3::new(6.2, 14.4 + 0.7 * s.abs(), 0.9 - 3.2 * s);
            p.hand_l = Vec3::new(-6.2, 14.4 + 0.7 * s.abs(), 0.9 + 3.2 * s);
            // Cabelo e chapéu seguem o sobe-desce com um quarto de passo de atraso
            // (follow-through): `sin(2a)` tem a mesma frequência de `c²`, deslocada.
            p.hair_lag = -(2.0 * a).sin() * 0.7;
            p.head = Vec3::new(0.0, -0.15 * c * c, 0.0);
            p.sway = s * 0.8;
        }
        Clip::Hoe | Clip::Axe | Clip::Pickaxe => {
            let kind = match clip {
                Clip::Hoe => ToolKind::Hoe,
                Clip::Axe => ToolKind::Axe,
                _ => ToolKind::Pickaxe,
            };
            // Ângulo do cabo (graus) no alto da antecipação e no impacto: abaixo de zero a cabeça
            // da ferramenta entra no chão à frente. A picareta sobe e desce mais; o machado bate
            // mais alto (num tronco, não no solo).
            let (raise, strike) = match kind {
                ToolKind::Hoe => (118.0, -42.0),
                ToolKind::Axe => (112.0, -20.0),
                _ => (126.0, -50.0),
            };
            // Pose de prontidão: cabo 12° acima da horizontal, mão à frente da cintura.
            let ready_th = 12.0;
            // Três posições-chave da mão direita (px, referencial local): pronta, erguida sobre
            // o ombro direito e embaixo no impacto, à frente do corpo.
            let ready = Vec3::new(1.5, 16.0, 4.0);
            let high = Vec3::new(6.6, 31.2, -1.6);
            let low = Vec3::new(1.0, 12.0, 7.2);
            // Quatro fases: antecipação (0–0,28), golpe (0,28–0,48), recuo (0,48–0,58) e volta.
            let (th, grip, smear) = if u <= 0.28 {
                let t = smooth(seg(u, 0.0, 0.28));
                (lerp(ready_th, raise, t), lerp3(ready, high, t), None)
            } else if u <= 0.48 {
                // O golpe acelera (ease-in) e deixa um borrão no quadro intermediário: o rastro vai
                // do eixo erguido até o eixo atual.
                let t = ease_in(seg(u, 0.28, 0.48));
                let th = lerp(raise, strike, t);
                let s = if u > 0.3 && u < 0.47 {
                    Some(sagittal(deg(raise), 0.45).0)
                } else {
                    None
                };
                (th, lerp3(high, low, t), s)
            } else if u <= 0.58 {
                // Ricochete do impacto: o cabo sobe 5° e volta (meia onda de seno).
                let t = seg(u, 0.48, 0.58);
                (strike + 5.0 * (t * std::f32::consts::PI).sin(), low, None)
            } else {
                let t = ease_out(seg(u, 0.58, 1.0));
                (lerp(strike, ready_th, t), lerp3(low, ready, t), None)
            };
            let (axis, edge) = sagittal(deg(th), 0.45);
            let mut t = tool(kind, grip, axis, edge, tier);
            t.smear_from = smear;
            p.tool = Some(t);
            // A mão direita é o próprio punho da ferramenta; a esquerda segura 4,2 px mais para
            // baixo no cabo. Assim os braços seguem a ferramenta (IK) em vez do contrário.
            p.hand_r = grip;
            p.hand_l = grip - axis * 4.2;
            // Corpo: sobe e estica na antecipação, desce e achata no impacto. `up` e `hit` são
            // pesos 0..1 de cada fase.
            let up = smooth(seg(u, 0.0, 0.28)) * (1.0 - seg(u, 0.30, 0.46));
            let hit = seg(u, 0.38, 0.48) * (1.0 - smooth(seg(u, 0.56, 1.0)));
            p.lean = -1.1 * up + 2.4 * hit + 0.3;
            p.squash = -0.55 * up + 0.75 * hit * (1.0 - 0.6 * seg(u, 0.48, 0.58));
            p.crouch = 0.08 + 0.36 * hit;
            p.bob = 0.6 * up;
            p.head = Vec3::new(0.0, 0.4 * up - 0.7 * hit, -0.3 * up + 0.5 * hit);
            p.hair_lag = -1.2 * up + 1.8 * seg(u, 0.44, 0.52) * (1.0 - seg(u, 0.58, 0.8));
            p.foot_r = Vec3::new(2.8, 0.0, 1.6 * hit);
            p.foot_l = Vec3::new(-2.8, 0.0, -1.2 * hit);
            p.eyes = if (0.15..0.47).contains(&u) {
                Eyes::Focus
            } else if (0.47..0.62).contains(&u) {
                Eyes::Wide
            } else {
                Eyes::Open
            };
            p.mouth = if (0.44..0.66).contains(&u) {
                Mouth::Effort
            } else if u > 0.12 {
                Mouth::Neutral
            } else {
                Mouth::Smile
            };
        }
        Clip::Scythe => {
            // A foice varre na horizontal: `phi` é o ângulo no plano do chão, 0° = lado direito
            // do personagem, 90° = à frente, 180° = lado esquerdo (ver `scythe_axis`). Pronta a
            // 60°, recolhida à direita (8°) e termina à esquerda (168°).
            let ready_a = 60.0f32;
            let wind = 8.0f32;
            let end = 168.0f32;
            let (phi, smear) = if u <= 0.3 {
                (lerp(ready_a, wind, smooth(seg(u, 0.0, 0.3))), None)
            } else if u <= 0.5 {
                let t = ease_in(seg(u, 0.3, 0.5));
                (
                    lerp(wind, end, t),
                    if u > 0.32 && u < 0.49 {
                        Some(scythe_axis(deg(wind)))
                    } else {
                        None
                    },
                )
            } else if u <= 0.62 {
                (end + 6.0 * seg(u, 0.5, 0.62), None)
            } else {
                (lerp(end + 6.0, ready_a, ease_out(seg(u, 0.62, 1.0))), None)
            };
            let a = deg(phi);
            let axis = scythe_axis(a);
            // Lâmina = tangente do arco de varredura (derivada de (cos, 0, sin)): aponta para onde
            // a foice está indo.
            let edge = Vec3::new(-a.sin(), 0.0, a.cos());
            // A mão descreve um arco pequeno na altura da cintura acompanhando a varredura.
            let grip = Vec3::new(1.5 + 1.5 * a.cos(), 13.8, 3.2 + 1.0 * a.sin());
            let mut t = tool(ToolKind::Scythe, grip, axis, edge, tier);
            t.smear_from = smear;
            p.tool = Some(t);
            p.hand_r = grip;
            p.hand_l = grip - axis * 3.6;
            let wind_k = smooth(seg(u, 0.0, 0.3)) * (1.0 - seg(u, 0.32, 0.5));
            let cut = seg(u, 0.4, 0.5) * (1.0 - smooth(seg(u, 0.62, 1.0)));
            p.lean = 0.4 + 1.3 * cut - 0.4 * wind_k;
            p.crouch = 0.12 + 0.25 * cut + 0.1 * wind_k;
            p.squash = 0.4 * cut - 0.25 * wind_k;
            p.head = Vec3::new(0.9 * wind_k - 0.9 * cut, -0.4 * cut, 0.3 * cut);
            p.hair_lag = 1.0 * cut;
            p.sway = 1.0 * wind_k - 1.0 * cut;
            p.foot_r = Vec3::new(3.0, 0.0, 1.0);
            p.foot_l = Vec3::new(-2.8, 0.0, -1.0);
            p.eyes = if u > 0.12 && u < 0.62 {
                Eyes::Focus
            } else {
                Eyes::Open
            };
            p.mouth = if (0.42..0.64).contains(&u) {
                Mouth::Effort
            } else {
                Mouth::Neutral
            };
        }
        Clip::Water => {
            // Pesos: `lift` ergue o regador à frente; `tilt_k` o inclina até 52°.
            let lift = smooth(seg(u, 0.0, 0.22)) * (1.0 - smooth(seg(u, 0.82, 1.0)));
            let tilt_k = smooth(seg(u, 0.18, 0.34)) * (1.0 - smooth(seg(u, 0.74, 0.9)));
            // Tremor de ±3° enquanto despeja: `sin(40u)` faz ~6 ciclos ao longo de u = 0..1, dos
            // quais ~2 caem no trecho 0,36–0,72 em que o tremor age.
            let wobble = (u * 40.0).sin() * 3.0 * seg(u, 0.36, 0.72);
            let tilt = deg(52.0 * tilt_k + wobble);
            let grip = lerp3(Vec3::new(6.4, 14.0, 1.2), Vec3::new(4.8, 19.5, 6.2), lift);
            // Direção do bico: para a frente e um pouco para a direita, descendo conforme inclina.
            let edge = Vec3::new(0.42, -tilt.sin() * 0.95, tilt.cos()).normalize();
            let mut t = tool(ToolKind::Can, grip, Vec3::Y, edge, tier);
            t.pouring = tilt_k > 0.6;
            p.tool = Some(t);
            p.hand_r = grip;
            p.hand_l = lerp3(Pose::rest(dir).hand_l, Vec3::new(-3.4, 15.2, 4.2), lift);
            p.lean = 1.2 * lift;
            p.crouch = 0.12 * tilt_k;
            p.head = Vec3::new(0.3, -0.6 * tilt_k, 0.4 * tilt_k);
            p.eyes = if tilt_k > 0.5 {
                Eyes::Focus
            } else {
                Eyes::Open
            };
            p.mouth = Mouth::Smile;
        }
        Clip::Plant => {
            // `bend`: peso do agachamento; `shake`: duas sacudidas do saquinho (dois ciclos de
            // seno no trecho 0,32–0,64), com entrada e saída suaves.
            let bend = smooth(seg(u, 0.0, 0.32)) * (1.0 - smooth(seg(u, 0.66, 1.0)));
            let shake = (seg(u, 0.32, 0.64) * std::f32::consts::TAU * 2.0).sin()
                * (1.0 - seg(u, 0.6, 0.7))
                * seg(u, 0.3, 0.36);
            // Ajoelha o bastante para a mão do saquinho chegar logo acima do solo (um braço
            // esticado além do comprimento deixaria o saquinho flutuando sob a mão).
            let reach = Vec3::new(2.8 + 1.3 * shake, 10.6 + 0.6 * shake.abs(), 6.2);
            let grip = lerp3(Pose::rest(dir).hand_r, reach, bend);
            p.tool = Some(tool(ToolKind::Pouch, grip, Vec3::Y, Vec3::Z, tier));
            p.hand_r = grip;
            p.hand_l = lerp3(Pose::rest(dir).hand_l, Vec3::new(-4.6, 12.0, 4.6), bend);
            p.crouch = 0.95 * bend;
            p.lean = 3.0 * bend;
            p.head = Vec3::new(0.0, -0.9 * bend, 0.7 * bend);
            p.foot_r = Vec3::new(2.8, 0.0, 1.8 * bend);
            p.eyes = if bend > 0.6 { Eyes::Focus } else { Eyes::Open };
            p.mouth = Mouth::Smile;
        }
        Clip::Harvest => {
            // Quatro fases: abaixar até a planta, puxar, erguer acima da cabeça, voltar.
            let down = smooth(seg(u, 0.0, 0.3));
            let pull = seg(u, 0.3, 0.38);
            let rise = smooth(seg(u, 0.38, 0.56));
            let back = smooth(seg(u, 0.86, 1.0));
            // Posições-chave da mão direita: no chão, no puxão e acima da cabeça (onde
            // `shown_item_anchor` posiciona o item colhido).
            let ground = Vec3::new(2.0, 4.8, 6.6);
            let tug = Vec3::new(1.8, 11.0, 5.0);
            let over = Vec3::new(3.4, 36.5, 1.6);
            let hr = if u < 0.3 {
                lerp3(Pose::rest(dir).hand_r, ground, down)
            } else if u < 0.38 {
                lerp3(ground, tug, ease_out(pull))
            } else {
                lerp3(lerp3(tug, over, rise), Pose::rest(dir).hand_r, back)
            };
            p.hand_r = hr;
            // Mão esquerda espelhada (x invertido): as duas mãos seguram a planta juntas.
            p.hand_l = Vec3::new(-hr.x, hr.y, hr.z);
            p.crouch = (0.85 * down) * (1.0 - pull) + 0.25 * pull * (1.0 - rise);
            p.lean =
                3.0 * down * (1.0 - pull) + 1.0 * pull * (1.0 - rise) - 0.6 * rise * (1.0 - back);
            p.squash = -0.5 * pull * (1.0 - rise) + 0.2 * down * (1.0 - pull);
            p.bob = 0.8 * rise * (1.0 - seg(u, 0.56, 0.7)) + 0.2 * rise * (1.0 - back);
            p.head = Vec3::new(
                0.0,
                -down * (1.0 - pull) + 0.6 * rise * (1.0 - back),
                0.7 * down * (1.0 - pull),
            );
            p.hair_lag = -rise * (1.0 - seg(u, 0.56, 0.7)) + 0.8 * pull;
            p.eyes = if (0.47..0.9).contains(&u) {
                Eyes::Happy
            } else if u > 0.1 && u < 0.4 {
                Eyes::Focus
            } else {
                Eyes::Open
            };
            p.mouth = if (0.47..0.9).contains(&u) {
                Mouth::Open
            } else if (0.3..0.4).contains(&u) {
                Mouth::Effort
            } else {
                Mouth::Smile
            };
        }
        Clip::Interact => {
            // Alcance: `sin` de um quarto de onda é um ease-out (rápido no início, freia no fim).
            let r = (seg(u, 0.0, 0.55) * std::f32::consts::PI * 0.5).sin()
                * (1.0 - smooth(seg(u, 0.6, 1.0)));
            p.hand_r = lerp3(Pose::rest(dir).hand_r, Vec3::new(3.2, 18.0, 8.4), r);
            p.lean = 1.0 * r;
            p.head = Vec3::new(0.0, 0.0, 0.4 * r);
        }
        Clip::Care | Clip::Shear | Clip::Milk => {
            // `k`: peso de "estar junto do animal"; `stroke`: dois ciclos de vaivém (afago,
            // tesourada ou ordenha) no trecho 0,2–0,84.
            let k = smooth(seg(u, 0.0, 0.2)) * (1.0 - smooth(seg(u, 0.84, 1.0)));
            let stroke = (seg(u, 0.2, 0.84) * std::f32::consts::TAU * 2.0).sin();
            // Alvo da mão direita: baixo para ordenhar (sob a vaca), na altura da lã para
            // tosquiar, na altura do lombo para afagar.
            let target = match clip {
                Clip::Milk => Vec3::new(2.4, 6.5 + 1.0 * stroke.abs(), 6.2),
                Clip::Shear => Vec3::new(2.6 + 1.2 * stroke, 12.8, 6.6),
                _ => Vec3::new(1.4 + 1.8 * stroke, 10.4, 7.2),
            };
            let grip = lerp3(Pose::rest(dir).hand_r, target, k);
            p.hand_r = grip;
            p.hand_l = lerp3(
                Pose::rest(dir).hand_l,
                Vec3::new(
                    -3.0,
                    9.6 + if clip == Clip::Milk {
                        1.0 * (1.0 - stroke.abs())
                    } else {
                        0.0
                    },
                    6.6,
                ),
                k * 0.8,
            );
            p.crouch = (match clip {
                Clip::Milk => 0.75,
                Clip::Shear => 0.55,
                _ => 0.38,
            }) * k;
            p.lean = 1.8 * k;
            p.head = Vec3::new(0.0, -0.6 * k, 0.5 * k);
            // A tesoura fica na mão; o balde da ordenha fica no chão à frente (seu `grip` é a alça,
            // não a mão), por isso o teste de "ferramenta na mão" abre exceção para ele.
            p.tool = match clip {
                Clip::Shear => Some(tool(
                    ToolKind::Shears,
                    grip,
                    Vec3::new(-0.3, 0.2, 1.0).normalize(),
                    Vec3::X,
                    tier,
                )),
                Clip::Milk => Some(tool(
                    ToolKind::Bucket,
                    Vec3::new(0.0, 2.6 * k + 1.0, 6.0),
                    Vec3::Y,
                    Vec3::Z,
                    tier,
                )),
                _ => None,
            };
            p.eyes = if k > 0.5 { Eyes::Happy } else { Eyes::Open };
            p.mouth = Mouth::Smile;
        }
        Clip::Eat => {
            let k = smooth(seg(u, 0.0, 0.22)) * (1.0 - smooth(seg(u, 0.8, 1.0)));
            p.hand_r = lerp3(Pose::rest(dir).hand_r, Vec3::new(1.4, 28.6, 4.8), k);
            p.head = Vec3::new(0.0, -0.3 * k, 0.2 * k);
            // Mastigar: alterna boca a cada 1/14 de clipe a partir de u = 0,3 (par/ímpar da parte
            // inteira).
            let chew = ((u - 0.3) * 14.0).max(0.0) as i32 % 2 == 0;
            p.eyes = if k > 0.5 { Eyes::Happy } else { Eyes::Open };
            p.mouth = if k > 0.5 && u > 0.3 && u < 0.8 {
                if chew {
                    Mouth::Chew
                } else {
                    Mouth::Smile
                }
            } else {
                Mouth::Open
            };
            p.squash = 0.15 * k;
        }
        Clip::Cast | Clip::FishWait | Clip::FishBite | Clip::FishReel | Clip::Catch => {
            fishing(&mut p, clip, u, dir, tier)
        }
    }
    p
}

/// Eixo do cabo da foice para o ângulo de varredura `a` (radianos) no plano do chão.
///
/// O cabo aponta para baixo (`y = -0.6`) e gira em torno do corpo: `a = 0` → lado direito
/// (`+x`), `π/2` → à frente (`+z`), `π` → lado esquerdo. O fator 0,72 equilibra a parte
/// horizontal com a vertical antes de normalizar.
fn scythe_axis(a: f32) -> Vec3 {
    Vec3::new(a.cos() * 0.72, -0.6, a.sin() * 0.72).normalize()
}

/// Pose dos cinco clipes de pesca (`Cast`, `FishWait`, `FishBite`, `FishReel`, `Catch`).
///
/// A vara fica na mão direita com a esquerda na cortiça; sua ponta (`tools::rod_tip`) alimenta a
/// linha 3D desenhada por `actors.rs`. Primeiro escolhe ângulo da vara (graus, plano sagital),
/// punho, curvatura (`bend`, 0 reta .. 1 muito puxada) e borrão por clipe; depois ajusta corpo e
/// rosto. Altera `p` no lugar.
fn fishing(p: &mut Pose, clip: Clip, u: f32, dir: u8, tier: u8) {
    // Punho de descanso da vara: à frente do peito.
    let rest_grip = Vec3::new(2.6, 16.8, 5.6);
    let (th, grip, bend, smear) = match clip {
        // Lançamento: ergue a 122° (acima da cabeça, um pouco para trás), chicoteia até 14° com
        // borrão e assenta em 28°.
        Clip::Cast => {
            if u <= 0.34 {
                let t = smooth(seg(u, 0.0, 0.34));
                (
                    lerp(30.0, 122.0, t),
                    lerp3(rest_grip, Vec3::new(3.2, 30.0, -1.0), t),
                    0.0,
                    None,
                )
            } else if u <= 0.52 {
                let t = ease_in(seg(u, 0.34, 0.52));
                let s = if u > 0.36 && u < 0.5 {
                    Some(sagittal(deg(122.0), 0.18).0)
                } else {
                    None
                };
                (
                    lerp(122.0, 14.0, t),
                    lerp3(Vec3::new(3.2, 30.0, -1.0), Vec3::new(2.4, 18.5, 7.0), t),
                    0.3 * t,
                    s,
                )
            } else {
                let t = ease_out(seg(u, 0.52, 1.0));
                (
                    lerp(14.0, 28.0, t),
                    lerp3(Vec3::new(2.4, 18.5, 7.0), rest_grip, t),
                    0.3 * (1.0 - t),
                    None,
                )
            }
        }
        // Espera: a vara oscila ±1,5° com a respiração, quase reta.
        Clip::FishWait => {
            let b = (u * std::f32::consts::TAU).sin();
            (28.0 + 1.5 * b, rest_grip + Vec3::Y * 0.3 * b, 0.05, None)
        }
        // Fisgada: dois quadros alternando tranco (vara mais alta e mais curvada) e alívio.
        Clip::FishBite => {
            let j = if u < 0.5 { 1.0 } else { 0.0 };
            (
                36.0 + 4.0 * j,
                rest_grip + Vec3::new(0.0, 0.6 * j, -0.6 * j),
                0.55 + 0.3 * j,
                None,
            )
        }
        // Recolhendo: ângulo e curvatura oscilam fora de fase (seno e cosseno) enquanto puxa.
        Clip::FishReel => {
            let a = u * std::f32::consts::TAU;
            (
                40.0 + 4.0 * a.sin(),
                rest_grip + Vec3::new(0.0, 1.0, -1.0),
                0.55 + 0.3 * a.cos(),
                None,
            )
        }
        // `Catch`: ergue a vara a 78° enquanto a mão esquerda mostra o peixe.
        _ => {
            let t = smooth(seg(u, 0.0, 0.4)) * (1.0 - smooth(seg(u, 0.75, 1.0)));
            (
                lerp(30.0, 78.0, t),
                lerp3(rest_grip, Vec3::new(4.4, 26.0, 2.0), t),
                0.2 * t,
                None,
            )
        }
    };
    let (axis, edge) = sagittal(deg(th), 0.18);
    let mut t = tool(ToolKind::Rod, grip, axis, edge, tier);
    t.bend = bend;
    t.smear_from = smear;
    p.tool = Some(t);
    p.hand_r = grip;
    // Mão esquerda 3,4 px abaixo no cabo (na cortiça), salvo quando o clipe a ocupa abaixo.
    p.hand_l = grip - axis * 3.4;
    match clip {
        Clip::FishReel => {
            // A mão esquerda gira a manivela da carretilha em círculos de raio 1,2 px.
            let a = u * std::f32::consts::TAU;
            p.hand_l =
                grip + axis * 0.8 + Vec3::new(-1.6 + 1.2 * a.cos(), -1.4 + 1.2 * a.sin(), 0.0);
            p.lean = -1.2;
            p.crouch = 0.18;
            p.eyes = Eyes::Focus;
            p.mouth = Mouth::Effort;
            p.squash = 0.2;
        }
        Clip::FishBite => {
            p.lean = -0.9;
            p.eyes = Eyes::Wide;
            p.mouth = Mouth::Open;
            p.hair_lag = if u < 0.5 { -0.8 } else { 0.4 };
        }
        Clip::Catch => {
            let t = smooth(seg(u, 0.0, 0.4)) * (1.0 - smooth(seg(u, 0.75, 1.0)));
            p.hand_l = lerp3(Pose::rest(dir).hand_l, Vec3::new(-3.4, 36.5, 1.6), t);
            p.bob = 0.6 * t;
            p.eyes = if t > 0.4 { Eyes::Happy } else { Eyes::Open };
            p.mouth = if t > 0.4 { Mouth::Open } else { Mouth::Smile };
            p.lean = -0.5 * t;
        }
        Clip::Cast => {
            let up = smooth(seg(u, 0.0, 0.34)) * (1.0 - seg(u, 0.36, 0.5));
            let snap = seg(u, 0.42, 0.52) * (1.0 - smooth(seg(u, 0.6, 1.0)));
            p.lean = -1.2 * up + 1.8 * snap;
            p.squash = -0.4 * up + 0.4 * snap;
            p.hair_lag = 1.2 * snap - 0.6 * up;
            p.eyes = if up > 0.3 { Eyes::Focus } else { Eyes::Open };
            p.mouth = if snap > 0.3 {
                Mouth::Open
            } else {
                Mouth::Neutral
            };
        }
        _ => {
            p.eyes = Eyes::Open;
            p.mouth = Mouth::Smile;
        }
    }
}

/// Onde fica o item erguido acima da cabeça (pixels de sprite, referencial local), nos quadros que
/// mostram um.
///
/// Só `Harvest` (de `u` 0,47 a 0,9) e `Catch` (de 0,2 a 0,8) mostram item; nos demais quadros,
/// ou para um quadro inexistente, devolve `None`. A altura 41,5 px fica 5 px acima das mãos
/// erguidas (36,5). `animator.rs` projeta esse ponto com `humanoid::project` e posiciona ali um
/// ícone 3D separado do sprite do personagem.
pub fn shown_item_anchor(clip: Clip, frame: u8) -> Option<Vec3> {
    let u = clip.frames().get(frame as usize)?.0;
    match clip {
        Clip::Harvest if (0.47..0.9).contains(&u) => Some(Vec3::new(0.0, 41.5, 1.6)),
        Clip::Catch if (0.2..0.8).contains(&u) => Some(Vec3::new(-3.4, 41.5, 1.6)),
        _ => None,
    }
}

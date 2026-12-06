//! Sprite humanoide em camadas ("boneco de papel"): o fazendeiro e todos os aldeões.
//!
//! ## Esqueleto 3D, projeção 2D
//!
//! Uma `Pose` (vinda de `anim.rs`) é um pequeno esqueleto 3D no referencial do próprio personagem:
//! `x` = direita do personagem, `y` = para cima, `z` = para a frente, em pixels de sprite, com a
//! origem no chão entre os pés. Cada direção (`dir`: 0 baixo/de frente para a câmera, 1 cima/de
//! costas, 2 esquerda, 3 direita, a mesma convenção de `Game::pdir`) apenas *projeta* o mesmo
//! esqueleto (`View::p`), então uma única animação serve as quatro vistas. Braços e pernas são
//! resolvidos com IK de dois ossos (`ik`); as ferramentas são cabos 3D projetados do mesmo
//! jeito, então um golpe é uma rotação real dos braços e da ferramenta, não a troca de um
//! desenho por outro.
//!
//! ## Camadas
//!
//! Desenhadas de trás para a frente pela profundidade em direção à câmera:
//!
//! ```text
//! braço/ferramenta atrás do corpo → pernas (a de trás primeiro) → saia → tronco → avental
//! → cabeça e cabelo (+ rosto) → chapéu → ferramenta/braço à frente do corpo
//! ```
//!
//! Cada camada recebe o seu próprio contorno seletivo (`Layer::sel_outline`), por isso o braço da
//! frente se destaca sobre o tronco e as mãos sobre o cabo. Detalhes sem volume (rosto, botões,
//! alças, lenço) são pintados direto no canvas, depois do contorno da parte.
//!
//! ## Célula do sprite
//!
//! `CELL_W × CELL_H` = 64 × 78 px. As 64 linhas de cima ficam em pé, com o chão na linha
//! `FEET_Y` = 63; as 14 de baixo ("avental") ficam deitadas no chão à frente do personagem (o
//! quad dobrado de `actors::layered_sprite_quad`), para que uma ferramenta possa atingir o tile
//! da frente na vista frontal. No mundo 3D cada pixel de sprite mede `PXN` = 0,032 unidade de
//! mundo (constante de `animator.rs`).
//!
//! ## Fluxo e ordem de leitura
//!
//! `anim::pose` → `Pose` → `render` (→ `solve`, que usa `ik` → funções `draw_*`) → `Layer`.
//! Leia `View`, `ik` e `solve` primeiro, depois `render`, e só então as funções `draw_*` (tronco,
//! cabeça, cabelo, rosto e chapéu são as mais longas). O resultado vira textura em `animator.rs`
//! (jogador) e `actors.rs` (aldeões), sempre com cache por quadro.

use bevy::math::{Vec2, Vec3};

use super::canvas::{mix, noise, rgb, scale, Layer, Px, Ramp};

/// Largura da célula do sprite, em pixels.
pub const CELL_W: i32 = 64;
/// Altura da célula: as 64 linhas de cima ficam em pé sobre os pés; as últimas 14 ("avental")
/// ficam deitadas no chão à frente do personagem, para que uma ferramenta possa atingir o tile
/// da frente na vista frontal.
pub const CELL_H: i32 = 78;
/// Linha do sprite onde fica o chão (`y` cresce para baixo): a altura 0 do esqueleto cai aqui.
pub const FEET_Y: f32 = 63.0;
/// Coluna do eixo vertical do personagem (centro horizontal da célula de 64 px).
pub const CX: f32 = 32.0;

// Medidas do corpo em pixels de sprite, no repouso. Alturas a partir do chão (`_U` = "up").
// Aumentar os ossos deixa braços/pernas mais compridos e o alcance da IK maior.
/// Altura do quadril acima do chão no repouso (px).
const HIP_U: f32 = 13.5;
/// Altura da linha dos ombros/peito acima do chão no repouso (px).
const SHOULDER_U: f32 = 24.5;
/// Altura do centro da cabeça acima do chão no repouso (px).
const HEAD_U: f32 = 32.5;
/// Comprimento da coxa (quadril → joelho), px.
const THIGH: f32 = 6.6;
/// Comprimento da canela (joelho → tornozelo), px.
const SHIN: f32 = 6.4;
/// Comprimento do braço (ombro → cotovelo), px.
const UPPER_ARM: f32 = 5.6;
/// Comprimento do antebraço (cotovelo → mão), px.
const FOREARM: f32 = 5.4;

/// Estilo de cabelo: muda a franja, as mechas laterais e o volume fora do crânio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HairStyle {
    /// Curto e despenteado (o fazendeiro); três tufos no topo quando sem chapéu.
    Tousled,
    /// Chanel na altura do queixo com franja reta.
    Bob,
    /// Rabo de cavalo alto.
    Ponytail,
    /// Comprido, caindo pelas costas.
    Long,
    /// Curto e arrumado, repartido de lado.
    Neat,
    /// Ralo nas laterais, topo careca (idosos).
    Balding,
    /// Rabo baixo na nuca (o viajante).
    LowTail,
}

/// Chapéu, desenhado numa camada própria por cima da cabeça.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hat {
    /// Sem chapéu (sobrancelhas aparecem).
    None,
    /// Chapéu de palha de aba larga com fita (o fazendeiro).
    Straw,
    /// Boné de trabalho com viseira.
    Cap,
}

/// Peça de baixo da roupa: decide a cor de cada faixa do tronco e se há saia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bottom {
    /// Macacão jeans: peitilho, alças e botões de latão.
    Overalls,
    /// Calça com cinto e fivela.
    Pants,
    /// Saia; as pernas viram meia-calça clara.
    Skirt,
    /// Vestido: o tronco inteiro na cor de `bottom_color`, mais saia.
    Dress,
}

/// Aparência completa de um personagem: cores (`0xRRGGBB`), silhueta e acessórios.
///
/// É o único dado que distingue o fazendeiro de cada aldeão; o desenho é o mesmo código para
/// todos. As cores viram rampas (`Ramp`) em `Palette::of`.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// Cor da pele.
    pub skin: u32,
    /// Cor do cabelo (também a das sobrancelhas, no tom `deep`).
    pub hair: u32,
    /// Cor dos olhos (pupila/íris, 2 px de largura na vista frontal).
    pub eyes: u32,
    /// Corte de cabelo.
    pub hair_style: HairStyle,
    /// Tipo de chapéu.
    pub hat: Hat,
    /// Cor do chapéu (copa e aba, ou copa do boné).
    pub hat_color: u32,
    /// Cor da fita do chapéu; também pinta a viseira do boné e o elástico do rabo de cavalo.
    pub hat_band: u32,
    /// Cor da camisa (tronco e mangas).
    pub shirt: u32,
    /// Mangas arregaçadas: antebraço à mostra, com a dobra perto do cotovelo.
    pub rolled_sleeves: bool,
    /// Peça de baixo.
    pub bottom: Bottom,
    /// Cor da peça de baixo (macacão, calça, saia ou vestido).
    pub bottom_color: u32,
    /// Avental por cima do tronco e da saia, se houver (não aparece de costas).
    pub apron: Option<u32>,
    /// Cor das botas.
    pub boots: u32,
    /// Lenço amarrado no pescoço, se houver.
    pub scarf: Option<u32>,
    /// Barba, se houver (substitui a boca desenhada).
    pub beard: Option<u32>,
    /// Cílios: um pixel extra ao lado de cada olho aberto.
    pub lashes: bool,
    /// Multiplicador da largura dos ombros e do tronco na vista frontal (1.0 = fazendeiro).
    pub build: f32,
    /// Altura extra em pixels (adultos mais altos, jovens mais baixos). Distribuída 45% nas
    /// pernas, 35% no tronco e 20% no pescoço/cabeça (`solve`).
    pub height: f32,
    /// Óculos redondos.
    pub glasses: bool,
    /// Alça de bolsa transversal no peito, se houver (cor da alça).
    pub bag_strap: Option<u32>,
}

impl Look {
    /// O fazendeiro de Vale Verde: chapéu de palha com fita vermelha, cabelo castanho, camisa
    /// creme de mangas arregaçadas, macacão jeans com botões de latão, lenço mostarda e botas de
    /// couro.
    pub fn farmer() -> Self {
        Self {
            skin: 0xF6C9A4,
            hair: 0x6B3F24,
            eyes: 0x2E2438,
            hair_style: HairStyle::Tousled,
            hat: Hat::Straw,
            hat_color: 0xE9C46A,
            hat_band: 0xC8423A,
            shirt: 0xF1E4CC,
            rolled_sleeves: true,
            bottom: Bottom::Overalls,
            bottom_color: 0x3F6FB5,
            apron: None,
            boots: 0x7A4A2A,
            scarf: Some(0xE9A93A),
            beard: None,
            lashes: false,
            build: 1.0,
            height: 0.0,
            glasses: false,
            bag_strap: None,
        }
    }
}

/// Expressão dos olhos, escolhida pelo clipe a cada quadro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Eyes {
    /// Abertos (com ponto de brilho branco).
    Open,
    /// Fechados (piscada): uma linha de 2 px.
    Closed,
    /// Concentração (semicerrados; as sobrancelhas descem).
    Focus,
    /// Surpresa ou pico de esforço (1 px mais altos; sobrancelhas sobem).
    Wide,
    /// Felizes: arcos virados para cima ("^^").
    Happy,
}

/// Expressão da boca (não desenhada quando o personagem tem barba).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mouth {
    /// Sorriso: arco de 3 px.
    Smile,
    /// Neutra: traço de 2 px.
    Neutral,
    /// Aberta (alegria, surpresa).
    Open,
    /// Esforço com dentes cerrados (um pixel branco no meio).
    Effort,
    /// Mastigando: desenhada como `Open`; o clipe `Eat` alterna com `Smile`.
    Chew,
}

/// Tipo de ferramenta ou objeto que o personagem segura (desenhado em `tools::draw_tool`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolKind {
    /// Enxada.
    Hoe,
    /// Machado.
    Axe,
    /// Picareta.
    Pickaxe,
    /// Foice.
    Scythe,
    /// Regador.
    Can,
    /// Vara de pesca.
    Rod,
    /// Saquinho de sementes.
    Pouch,
    /// Tesoura de tosquia.
    Shears,
    /// Balde de leite (fica no chão, não na mão).
    Bucket,
}

/// Pose 3D de uma ferramenta no referencial local do personagem (px; x direita, y cima,
/// z frente).
///
/// A ferramenta é descrita por um ponto (o punho) e duas direções: o cabo (`axis`) e a lâmina
/// (`edge`). `tools.rs` monta a geometria a partir disso e a projeta com a mesma `View` do
/// corpo, então o cabo sempre termina nas mãos.
#[derive(Clone, Copy, Debug)]
pub struct ToolPose {
    /// Qual ferramenta.
    pub kind: ToolKind,
    /// Onde a mão direita segura o cabo (referencial local, px). O clipe põe `hand_r` aqui.
    pub grip: Vec3,
    /// Vetor unitário do punho em direção à cabeça da ferramenta.
    pub axis: Vec3,
    /// Vetor unitário da lâmina / do bico (perpendicular ao eixo).
    pub edge: Vec3,
    /// Eixo de um instante atrás: desenha um borrão de movimento entre os dois (só golpes
    /// rápidos, no quadro intermediário).
    pub smear_from: Option<Vec3>,
    /// Nível do metal (enxada, machado, picareta, foice, regador): cor via `tools::tier_ramp`.
    pub tier: u8,
    /// Regador: a água está saindo.
    pub pouring: bool,
    /// Vara de pesca: curvatura da ponta (0 reta, 1 puxão forte; a ponta desce até `6 * bend` px).
    pub bend: f32,
}

/// Pose de um quadro: o "esqueleto de controle" que os clipes animam e `render` desenha.
///
/// Mãos e pés são *alvos* (onde se quer que fiquem); `solve` calcula cotovelos e joelhos por IK
/// e limita o alcance ao comprimento dos ossos. Posições em pixels de sprite no referencial
/// local (x direita do personagem, y cima, z frente).
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// Direção para onde o personagem olha: 0 baixo (de frente para a câmera), 1 cima (de
    /// costas), 2 esquerda, 3 direita. Só os 2 bits baixos importam (`dir & 3`).
    pub dir: u8,
    /// Corpo inteiro para cima/baixo (px, + para cima): o sobe-desce do passo.
    pub bob: f32,
    /// Flexão dos joelhos, 0..1 (o quadril desce até 4,6 px e avança 0,6 px).
    pub crouch: f32,
    /// Ombros para a frente (+) ou para trás (-), em px.
    pub lean: f32,
    /// Achatamento (+) / estiramento (-) do tronco e da cabeça, cerca de ±1 (limitado a -1..1).
    pub squash: f32,
    /// Deslocamento extra da cabeça (x lateral, y cima, z frente), px.
    pub head: Vec3,
    /// Alvo da mão direita (px, referencial local).
    pub hand_r: Vec3,
    /// Alvo da mão esquerda (px, referencial local).
    pub hand_l: Vec3,
    /// Alvo do pé direito no chão (px; `y` > 0 levanta o pé).
    pub foot_r: Vec3,
    /// Alvo do pé esquerdo no chão (px; `y` > 0 levanta o pé).
    pub foot_l: Vec3,
    /// Ferramenta em uso, se houver.
    pub tool: Option<ToolPose>,
    /// Expressão dos olhos.
    pub eyes: Eyes,
    /// Expressão da boca.
    pub mouth: Mouth,
    /// Atraso de cabelo e chapéu (*follow-through*), px; + atrasa para baixo.
    pub hair_lag: f32,
    /// Balanço de saia e rabo de cavalo (-1..1).
    pub sway: f32,
}

impl Pose {
    /// Pose de repouso olhando para `dir`: em pé, braços soltos ao lado do corpo, olhos abertos e
    /// sorriso. Todo clipe parte daqui e muda só o que anima.
    pub fn rest(dir: u8) -> Self {
        Self {
            dir,
            bob: 0.0,
            crouch: 0.0,
            lean: 0.0,
            squash: 0.0,
            head: Vec3::ZERO,
            hand_r: Vec3::new(6.6, 14.2, 0.8),
            hand_l: Vec3::new(-6.6, 14.2, 0.8),
            foot_r: Vec3::new(2.6, 0.0, 0.0),
            foot_l: Vec3::new(-2.6, 0.0, 0.0),
            tool: None,
            eyes: Eyes::Open,
            mouth: Mouth::Smile,
            hair_lag: 0.0,
            sway: 0.0,
        }
    }
}

/// Projeção do referencial do personagem na tela para uma direção.
///
/// É uma projeção ortográfica "3/4 de cima" bem simples: a altura `y` sobe na tela, e o eixo que
/// aponta para a câmera desce um pouco na tela (meio pixel por pixel na vista frontal/de costas,
/// 0,22 de perfil), imitando a câmera inclinada do HD-2D.
#[derive(Clone, Copy)]
struct View {
    /// Direção (0 baixo, 1 cima, 2 esquerda, 3 direita), já com `& 3`.
    dir: u8,
    /// Coluna do eixo do personagem na célula (`CX`).
    cx: f32,
}

impl View {
    /// Projeta um ponto local `v` (px) em coordenadas de sprite (px; `y` para baixo).
    ///
    /// ```text
    /// dir 0 (de frente): tela = (cx - x, FEET_Y - y + 0.5 z)  direita do personagem fica à
    ///                                                         esquerda da tela; frente desce
    /// dir 1 (de costas): tela = (cx + x, FEET_Y - y - 0.5 z)  frente sobe (afasta da câmera)
    /// dir 3 (direita):   tela = (cx + z, FEET_Y - y + 0.22 x) frente vai para a direita; o lado
    ///                                                         direito (para a câmera) desce
    /// dir 2 (esquerda):  tela = (cx - z, FEET_Y - y - 0.22 x) espelho da anterior
    /// ```
    fn p(&self, v: Vec3) -> Vec2 {
        match self.dir {
            0 => Vec2::new(self.cx - v.x, FEET_Y - v.y + v.z * 0.5),
            1 => Vec2::new(self.cx + v.x, FEET_Y - v.y - v.z * 0.5),
            3 => Vec2::new(self.cx + v.z, FEET_Y - v.y + v.x * 0.22),
            _ => Vec2::new(self.cx - v.z, FEET_Y - v.y - v.x * 0.22),
        }
    }

    /// Distância em direção à câmera (px; positivo = à frente do corpo, negativo = atrás).
    ///
    /// Decide a ordem de pintura (o que fica atrás do tronco) e quais membros escurecer.
    fn depth(&self, v: Vec3) -> f32 {
        match self.dir {
            0 => v.z,
            1 => -v.z,
            3 => v.x,
            _ => -v.x,
        }
    }

    /// `true` nas vistas de perfil (esquerda/direita).
    fn side(&self) -> bool {
        self.dir >= 2
    }

    /// +1 quando o personagem olha para a direita da tela, -1 para a esquerda.
    ///
    /// Só tem sentido de perfil; nas vistas frontal/de costas vale +1 e o código que o usa
    /// testa `side()` antes. Multiplicar um deslocamento por `facing()` espelha detalhes (nariz,
    /// bico do boné, ponta da bota) sem duplicar o desenho.
    fn facing(&self) -> f32 {
        if self.dir == 2 {
            -1.0
        } else {
            1.0
        }
    }
}

/// Projeta um ponto do referencial do personagem em pixels de sprite para a direção `dir`.
///
/// Versão pública de `View::p`, usada por `animator.rs` para saber onde, no sprite, ficam a ponta
/// da vara (início da linha de pesca 3D) e o item erguido acima da cabeça.
pub fn project(dir: u8, v: Vec3) -> Vec2 {
    View {
        dir: dir & 3,
        cx: CX,
    }
    .p(v)
}

/// IK de dois ossos: posição da junta (cotovelo/joelho) entre `root` e `target`, para ossos de
/// comprimento `l1` e `l2`, dobrando em direção a `pole`.
///
/// Devolve `(junta, ponta)`; a ponta é o alvo, ou o ponto mais distante alcançável na direção do
/// alvo quando ele está longe demais (alcance = 99,5% de `l1 + l2`: o membro nunca fica
/// totalmente reto e sempre sobra uma leve dobra para o lado do polo).
///
/// Algoritmo (lei dos cossenos):
///
/// ```text
/// d     = |alvo - raiz|  (limitado ao alcance);  dir = (alvo - raiz) / d
/// cos a = (l1² + d² - l2²) / (2 · l1 · d)      ângulo na raiz entre o osso 1 e a reta raiz→alvo
/// perp  = componente de `pole` perpendicular a dir, normalizada  (de que lado o membro dobra)
/// junta = raiz + dir · (l1 cos a) + perp · (l1 sin a)
/// ```
///
/// Se `pole` for paralelo a `dir`, usa `Z` como polo de reserva. Custo constante.
fn ik(root: Vec3, target: Vec3, l1: f32, l2: f32, pole: Vec3) -> (Vec3, Vec3) {
    let to = target - root;
    let mut d = to.length();
    let reach = (l1 + l2) * 0.995;
    // Direção raiz→alvo; com o alvo em cima da raiz, assume "para baixo".
    let dir = if d > 1e-4 { to / d } else { Vec3::NEG_Y };
    let end = if d > reach {
        d = reach;
        root + dir * reach
    } else {
        target
    };
    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d.max(1e-3))).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).sqrt();
    // Gram-Schmidt: tira de `pole` a parte paralela à reta raiz→alvo.
    let mut perp = pole - dir * pole.dot(dir);
    if perp.length_squared() < 1e-5 {
        perp = Vec3::Z - dir * dir.z;
    }
    let perp = perp.normalize_or_zero();
    (root + dir * (l1 * cos_a) + perp * (l1 * sin_a), end)
}

/// As cores de um `Look` já convertidas em rampas, calculadas uma vez por quadro desenhado.
struct Palette {
    /// Pele (rosto, pescoço, mãos, orelhas, antebraços arregaçados).
    skin: Ramp,
    /// Cabelo (o tom `deep` também pinta as sobrancelhas).
    hair: Ramp,
    /// Camisa (tronco e mangas).
    shirt: Ramp,
    /// Peça de baixo (macacão, calça, saia, vestido).
    bottom: Ramp,
    /// Botas.
    boots: Ramp,
    /// Chapéu.
    hat: Ramp,
    /// Fita do chapéu / viseira do boné.
    band: Ramp,
    /// Lenço do pescoço, se houver.
    scarf: Option<Ramp>,
    /// Avental, se houver.
    apron: Option<Ramp>,
    /// Barba, se houver.
    beard: Option<Ramp>,
    /// Cor dos olhos (um tom só, sem rampa).
    eyes: Px,
}

impl Palette {
    /// Converte cada cor do `Look` numa `Ramp` de seis tons (cálculo HSL; sem alocação).
    fn of(look: &Look) -> Self {
        Self {
            skin: Ramp::new(look.skin),
            hair: Ramp::new(look.hair),
            shirt: Ramp::new(look.shirt),
            bottom: Ramp::new(look.bottom_color),
            boots: Ramp::new(look.boots),
            hat: Ramp::new(look.hat_color),
            band: Ramp::new(look.hat_band),
            scarf: look.scarf.map(Ramp::new),
            apron: look.apron.map(Ramp::new),
            beard: look.beard.map(Ramp::new),
            eyes: rgb(look.eyes),
        }
    }
}

/// Esqueleto resolvido de um quadro: posição de cada junta (referencial local, px).
///
/// Produzido por `solve` a partir da `Pose` e do `Look`; as funções `draw_*` só projetam estes
/// pontos e desenham volumes entre eles.
struct Skeleton {
    /// Centro do quadril.
    hip: Vec3,
    /// Articulação do quadril direito (3 px à direita do centro).
    hip_r: Vec3,
    /// Articulação do quadril esquerdo.
    hip_l: Vec3,
    /// Centro do peito, na altura dos ombros.
    chest: Vec3,
    /// Ombro direito.
    sh_r: Vec3,
    /// Ombro esquerdo.
    sh_l: Vec3,
    /// Base do pescoço.
    neck: Vec3,
    /// Centro da cabeça.
    head: Vec3,
    /// Joelho direito (IK).
    knee_r: Vec3,
    /// Joelho esquerdo (IK).
    knee_l: Vec3,
    /// Pé direito (no chão, ou erguido pela pose).
    foot_r: Vec3,
    /// Pé esquerdo.
    foot_l: Vec3,
    /// Cotovelo direito (IK).
    elbow_r: Vec3,
    /// Cotovelo esquerdo (IK).
    elbow_l: Vec3,
    /// Mão direita: o alvo da pose ou o mais perto dele que o braço alcança.
    hand_r: Vec3,
    /// Mão esquerda.
    hand_l: Vec3,
}

/// Resolve o esqueleto de um quadro: tronco por fórmulas diretas, braços e pernas por IK.
///
/// ```text
/// quadril = HIP_U + 45% da altura extra - 4.6·crouch + bob - 0.5·squash   (y)
///           0.15·lean + 0.6·crouch                                        (z: avança ao agachar)
/// peito   = quadril + (0, SHOULDER_U - HIP_U + 35% altura - 0.9·squash, lean)
/// ombros  = peito ± (6·build, -0.6, 0)
/// cabeça  = peito + (0, HEAD_U - SHOULDER_U + 20% altura - 0.6·squash, 0.25·lean) + pose.head
/// joelhos = ik(quadril ± 3, pé + 1.2 de tornozelo, coxa·escala, canela·escala, polo à frente)
/// cotovelos = ik(ombro, mão, UPPER_ARM, FOREARM, polo atrás, para fora e um pouco abaixo)
/// ```
///
/// `squash` positivo encurta o tronco e baixa a cabeça (achatamento no impacto); negativo
/// estica. As pernas são escaladas pela altura extra (`leg_scale`) para quadris mais altos
/// continuarem alcançando o chão. Os pés miram 1,2 px acima do alvo (o tornozelo) e o resultado
/// é baixado de volta.
fn solve(pose: &Pose, look: &Look) -> Skeleton {
    let crouch = pose.crouch.clamp(0.0, 1.0);
    let squash = pose.squash.clamp(-1.0, 1.0);
    let hip = Vec3::new(
        0.0,
        HIP_U + look.height * 0.45 - crouch * 4.6 + pose.bob - squash * 0.5,
        pose.lean * 0.15 + crouch * 0.6,
    );
    let torso_len = SHOULDER_U - HIP_U + look.height * 0.35 - squash * 0.9;
    let chest = hip + Vec3::new(0.0, torso_len, pose.lean);
    // Meia distância entre os ombros (px).
    let sw = 6.0 * look.build;
    let sh_r = chest + Vec3::new(sw, -0.6, 0.0);
    let sh_l = chest + Vec3::new(-sw, -0.6, 0.0);
    let neck = chest + Vec3::new(0.0, 1.6, pose.lean * 0.1);
    let head = chest
        + Vec3::new(
            0.0,
            HEAD_U - SHOULDER_U + look.height * 0.2 - squash * 0.6,
            pose.lean * 0.25,
        )
        + pose.head;
    let hip_r = hip + Vec3::new(3.0, 0.0, 0.0);
    let hip_l = hip + Vec3::new(-3.0, 0.0, 0.0);
    // Joelhos dobram para a frente, com uma leve abertura para fora (±0,15 em x).
    let knee_pole = Vec3::new(0.0, 0.0, 1.0);
    let leg_scale = (HIP_U + look.height * 0.45) / HIP_U;
    let (knee_r, foot_r) = ik(
        hip_r,
        pose.foot_r + Vec3::Y * 1.2,
        THIGH * leg_scale,
        SHIN * leg_scale,
        knee_pole + Vec3::X * 0.15,
    );
    let (knee_l, foot_l) = ik(
        hip_l,
        pose.foot_l + Vec3::Y * 1.2,
        THIGH * leg_scale,
        SHIN * leg_scale,
        knee_pole - Vec3::X * 0.15,
    );
    // Cotovelos dobram para trás e para fora.
    let (elbow_r, hand_r) = ik(
        sh_r,
        pose.hand_r,
        UPPER_ARM,
        FOREARM,
        Vec3::new(0.7, -0.3, -1.0),
    );
    let (elbow_l, hand_l) = ik(
        sh_l,
        pose.hand_l,
        UPPER_ARM,
        FOREARM,
        Vec3::new(-0.7, -0.3, -1.0),
    );
    Skeleton {
        hip,
        hip_r,
        hip_l,
        chest,
        sh_r,
        sh_l,
        neck,
        head,
        knee_r,
        knee_l,
        foot_r: foot_r - Vec3::Y * 1.2,
        foot_l: foot_l - Vec3::Y * 1.2,
        elbow_r,
        elbow_l,
        hand_r,
        hand_l,
    }
}

/// Desenha um quadro completo: RGBA `CELL_W` × `CELL_H`, com os pés na linha `FEET_Y`.
///
/// Algoritmo:
///
/// 1. monta a vista (`View`), a paleta e o esqueleto (`solve`);
/// 2. mede a profundidade de cada braço (ponto médio cotovelo–mão) e da ferramenta (9 px
///    ao longo do cabo); o que está mais de 1,2 px atrás do corpo vai para a lista `back`, o
///    resto para `front`, e cada lista é ordenada de trás para a frente (algoritmo do pintor);
/// 3. desenha `back`, as duas pernas (a mais distante primeiro), saia, tronco + detalhes,
///    avental, cabeça + rosto, chapéu (com a sombra da aba no rosto) e por fim `front`.
///
/// Cada parte é desenhada numa `Layer` nova, contornada e composta no canvas (`over`). Custo: até
/// 11 camadas 64 × 78 (canvas, 3 partes móveis, 2 pernas, saia, tronco, avental, cabeça,
/// chapéu) alocadas e varridas por quadro; por isso os chamadores guardam o resultado em cache.
/// Função pura (sem efeitos colaterais).
pub fn render(look: &Look, pose: &Pose) -> Layer {
    let view = View {
        dir: pose.dir & 3,
        cx: CX,
    };
    let pal = Palette::of(look);
    let sk = solve(pose, look);
    let mut canvas = Layer::new(CELL_W, CELL_H);

    // Partes na frente / atrás do tronco: a profundidade de um braço é a do ponto médio do
    // antebraço; a da ferramenta, a de um ponto 9 px ao longo do cabo.
    let arm_depth = |e: Vec3, h: Vec3| view.depth((e + h) * 0.5);
    let r_depth = arm_depth(sk.elbow_r, sk.hand_r);
    let l_depth = arm_depth(sk.elbow_l, sk.hand_l);
    let tool_depth = pose.tool.map(|t| view.depth(t.grip + t.axis * 9.0));

    let mut back: Vec<(f32, Part)> = Vec::new();
    let mut front: Vec<(f32, Part)> = Vec::new();
    let mut place = |d: f32, p: Part| {
        if d < -1.2 {
            back.push((d, p))
        } else {
            front.push((d, p))
        }
    };
    place(r_depth, Part::ArmR);
    place(l_depth, Part::ArmL);
    if let Some(d) = tool_depth {
        // As mãos sempre se fecham sobre o cabo: a ferramenta vai logo atrás do braço que a
        // segura (nunca na frente dele).
        place(d.min(r_depth + 0.01) - 0.02, Part::Tool);
    }
    back.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    front.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());

    for (_, part) in &back {
        draw_part(&mut canvas, *part, look, &pal, pose, &sk, view);
    }
    // Pernas: a mais distante da câmera primeiro, para a mais próxima cobri-la.
    let (far, near) = if view.depth(sk.hip_r) >= view.depth(sk.hip_l) {
        (false, true)
    } else {
        (true, false)
    };
    for right in [far, near] {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_leg(&mut l, look, &pal, &sk, view, right, pose);
        l.sel_outline(pal.boots.outline());
        canvas.over(&l);
    }
    if matches!(look.bottom, Bottom::Skirt | Bottom::Dress) {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_skirt(&mut l, look, &pal, &sk, view, pose);
        l.sel_outline(pal.bottom.outline());
        canvas.over(&l);
    }
    {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_torso(&mut l, look, &pal, &sk, view);
        l.sel_outline(pal.shirt.outline());
        canvas.over(&l);
        draw_torso_details(&mut canvas, look, &pal, &sk, view);
    }
    // O avental só existe na frente do corpo: não aparece de costas.
    if let (Some(ar), true) = (&pal.apron, view.dir != 1) {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_apron(&mut l, ar, &sk, view);
        l.sel_outline(ar.outline());
        canvas.over(&l);
    }
    {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_head(&mut l, look, &pal, &sk, view, pose);
        // Cabeça, orelhas e cabelo compartilham um contorno no tom do cabelo.
        l.sel_outline(pal.hair.outline());
        canvas.over(&l);
        // Olhos, boca e bochechas são pixels soltos pintados sobre o rosto já contornado.
        draw_face(&mut canvas, look, &pal, &sk, view, pose);
    }
    if look.hat != Hat::None {
        let mut l = Layer::new(CELL_W, CELL_H);
        draw_hat(&mut l, look, &pal, &sk, view, pose);
        l.sel_outline(pal.hat.outline());
        // Sombra da aba no rosto, logo abaixo do chapéu (calculada antes de compor o chapéu).
        shade_under_hat(&mut canvas, &l, &pal);
        canvas.over(&l);
    }
    for (_, part) in &front {
        draw_part(&mut canvas, *part, look, &pal, pose, &sk, view);
    }
    canvas
}

/// Partes cuja ordem de pintura muda com a pose (podem ficar atrás ou na frente do tronco).
#[derive(Clone, Copy, Debug)]
enum Part {
    /// Braço direito.
    ArmR,
    /// Braço esquerdo.
    ArmL,
    /// Ferramenta em uso (com o borrão de movimento, se houver).
    Tool,
}

/// Desenha uma parte móvel numa camada própria, contorna e compõe sobre o canvas.
///
/// Braços usam o contorno da camisa; a ferramenta usa um contorno escuro neutro (`0x2A1D26`). O
/// borrão de movimento é pintado direto no canvas, antes (atrás) da ferramenta.
fn draw_part(
    canvas: &mut Layer,
    part: Part,
    look: &Look,
    pal: &Palette,
    pose: &Pose,
    sk: &Skeleton,
    view: View,
) {
    let mut l = Layer::new(CELL_W, CELL_H);
    match part {
        Part::ArmR | Part::ArmL => {
            let right = matches!(part, Part::ArmR);
            draw_arm(&mut l, look, pal, sk, view, right);
            l.sel_outline(pal.shirt.outline());
        }
        Part::Tool => {
            if let Some(t) = pose.tool {
                if let Some(smear_from) = t.smear_from {
                    draw_smear(canvas, view, &t, smear_from);
                }
                super::tools::draw_tool(
                    &mut l,
                    &t,
                    &|v| view.p(v),
                    &|v| view.depth(v),
                    view.side(),
                );
                l.sel_outline(rgb(0x2A1D26));
            }
        }
    }
    canvas.over(&l);
}

/// Borrão de movimento (*smear*) de um golpe rápido: um leque claro e semitransparente no arco
/// que a cabeça da ferramenta percorreu.
///
/// Interpola 14 eixos entre `from` (o eixo de um instante atrás) e o eixo atual, normalizando
/// cada um (aproximação barata de uma interpolação esférica). Para cada eixo desenha um traço
/// radial na altura da cabeça da ferramenta (de `reach - 2` a `reach + 2.5` px do punho). O alfa
/// cresce de 40 (início do arco, mais apagado) a 190 (perto da ferramenta), num branco azulado.
fn draw_smear(canvas: &mut Layer, view: View, t: &ToolPose, from: Vec3) {
    let reach = super::tools::head_distance(t.kind);
    for i in 0..14 {
        // k: 0 no eixo antigo, 1 no eixo atual.
        let k = i as f32 / 13.0;
        let axis = from.lerp(t.axis, k).normalize_or_zero();
        let a = view.p(t.grip + axis * (reach - 2.0));
        let b = view.p(t.grip + axis * (reach + 2.5));
        let alpha = (40.0 + 150.0 * k) as u8;
        let col = [246, 250, 255, alpha];
        canvas.line(a, b, col);
    }
}

/// Desenha uma perna (`right` escolhe qual): coxa e canela como cápsulas afinando, mais a bota.
///
/// A perna mais de 0,5 px atrás do corpo é escurecida (`darker`), o que dá profundidade sem
/// mudar a luz. Com saia ou vestido as pernas viram meia-calça (pele misturada 55% com
/// off-white). A bota é um `cylinder` arredondado com a ponta 1,6 px para a frente de perfil, uma
/// linha de sola (`deep`) e um friso claro no cano. `pose` não é usado.
fn draw_leg(
    l: &mut Layer,
    look: &Look,
    pal: &Palette,
    sk: &Skeleton,
    view: View,
    right: bool,
    pose: &Pose,
) {
    let (hip, knee, foot) = if right {
        (sk.hip_r, sk.knee_r, sk.foot_r)
    } else {
        (sk.hip_l, sk.knee_l, sk.foot_l)
    };
    let dim = view.depth(hip) < -0.5;
    let pants = if matches!(look.bottom, Bottom::Skirt | Bottom::Dress) {
        Ramp::from_px(mix(rgb(look.skin), rgb(0xF4F0EA), 0.55))
    } else {
        pal.bottom
    };
    let pants = if dim { darker(&pants) } else { pants };
    // A canela termina 2 px acima do pé, onde começa o cano da bota.
    let (h2, k2, f2) = (view.p(hip), view.p(knee), view.p(foot + Vec3::Y * 2.0));
    l.capsule2(h2, k2, 2.6, 2.3, &pants);
    l.capsule2(k2, f2, 2.3, 2.0, &pants);
    // Bota: um bloco arredondado com a ponta virada para a frente.
    let boots = if dim { darker(&pal.boots) } else { pal.boots };
    let fp = view.p(foot);
    // De perfil a bota fica mais comprida (3,6 px de meia largura) e a ponta avança 1,6 px para o
    // lado em que o personagem olha.
    let toe = if view.side() {
        view.facing() * 1.6
    } else {
        0.0
    };
    let w = if view.side() { 3.6 } else { 2.6 };
    l.cylinder(
        fp.x - w + toe.min(0.0),
        fp.y - 3.6,
        fp.x + w + toe.max(0.0),
        fp.y + 0.2,
        1.4,
        &boots,
    );
    // Sola e friso do cano da bota.
    for x in (fp.x - w + toe.min(0.0)).ceil() as i32..(fp.x + w + toe.max(0.0)).floor() as i32 {
        l.paint(x, (fp.y - 0.3).floor() as i32, boots.deep());
    }
    let cuff = (fp.y - 3.8).floor() as i32;
    for x in (fp.x - w + 0.6).ceil() as i32..(fp.x + w - 0.4).floor() as i32 {
        l.paint(x, cuff, boots.light());
    }
    let _ = pose;
}

/// Meia largura do tronco (px) na altura relativa `t` (0 = quadril, 1 = ombros).
///
/// Perfil linear por partes: do quadril à cintura em `t` 0..0,45 e da cintura ao peito em
/// 0,45..1. Larguras (quadril, cintura, peito) = (5,0; 4,9; 6,1) de frente e (3,7; 3,5; 4,1) de
/// perfil. Acima de `t = 0,86` tira até 1,6 px para arredondar os ombros. `build` só alarga a
/// vista frontal/de costas (de perfil se vê a espessura do corpo, não a largura dos ombros).
fn torso_half(t: f32, look: &Look, side: bool) -> f32 {
    let (hips, waist, chest) = if side {
        (3.7, 3.5, 4.1)
    } else {
        (5.0, 4.9, 6.1)
    };
    let b = if side { 1.0 } else { look.build };
    let w = if t < 0.45 {
        hips + (waist - hips) * (t / 0.45)
    } else {
        waist + (chest - waist) * ((t - 0.45) / 0.55)
    };
    // Ombros arredondados.
    let shoulder_round = if t > 0.86 {
        (t - 0.86) / 0.14 * 1.6
    } else {
        0.0
    };
    (w - shoulder_round) * b
}

/// Desenha o tronco linha a linha, como um cilindro deformado, escolhendo o tecido de cada pixel.
///
/// Para cada linha entre o peito (1 px acima) e o quadril (2 px abaixo):
///
/// ```text
/// t   = altura relativa (0 quadril .. 1 ombros)
/// cx  = centro, interpolado do quadril ao peito (a inclinação `lean` desloca o peito)
/// hw  = torso_half(t);  dx = (px - cx) / hw   (-1..1 ao longo da largura)
/// n   = (dx, ny, sqrt(1 - dx²))   ny < 0 no alto (ombros pegam luz), > 0 na base
/// ```
///
/// Tecido: com macacão, abaixo de 30% da altura é jeans em volta toda; de 30% a 62% (topo do
/// peitilho) só a face da frente, e na vista frontal só os 70% centrais (o peitilho é mais
/// estreito que o tronco). Vestido é todo na cor de baixo; calça/saia pintam só a faixa
/// abaixo de 16% (o cós). O resto é camisa.
fn draw_torso(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View) {
    let side = view.side();
    let bottom_y = view.p(sk.hip).y + 2.0;
    let top_y = view.p(sk.chest).y - 1.0;
    let hip_x = view.p(sk.hip).x;
    let chest_x = view.p(sk.chest).x;
    let overalls = look.bottom == Bottom::Overalls;
    let dress = look.bottom == Bottom::Dress;
    // Altura relativa do topo do peitilho do macacão.
    let bib_top = 0.62;
    for y in top_y.floor() as i32..=bottom_y.ceil() as i32 {
        let py = y as f32 + 0.5;
        let t = ((bottom_y - py) / (bottom_y - top_y)).clamp(0.0, 1.0);
        let cx = hip_x + (chest_x - hip_x) * t;
        let hw = torso_half(t, look, side);
        for x in (cx - hw - 1.0).floor() as i32..=(cx + hw + 1.0).ceil() as i32 {
            let px = x as f32 + 0.5;
            let dx = (px - cx) / hw;
            if dx.abs() > 1.0 {
                continue;
            }
            let ny = if t > 0.9 {
                -(t - 0.9) * 6.0
            } else if t < 0.08 {
                0.4
            } else {
                0.0
            };
            let n = Vec3::new(dx, ny, (1.0 - dx * dx).max(0.0).sqrt());
            // Que tecido cobre este pixel? De perfil, a "frente" é a metade do lado para onde o
            // personagem olha (com 0,25 de folga).
            let front_face = match view.dir {
                0 => true,
                1 => false,
                _ => dx * view.facing() > -0.25,
            };
            let under_bib = overalls
                && t < bib_top
                && (front_face || t < 0.30)
                && (side || dx.abs() < 0.70 || t < 0.30);
            let ramp = if dress || under_bib || (!overalls && t < 0.16) {
                &pal.bottom
            } else {
                &pal.shirt
            };
            l.set(x, y, ramp.lit(n));
        }
    }
}

/// Pinta os detalhes chapados da roupa direto no canvas, depois do contorno do tronco.
///
/// Usa a mesma geometria de `draw_torso`; `at(t)` devolve o ponto da linha central do tronco na
/// altura relativa `t` (0 quadril, 1 ombros). Desenha:
///
/// * macacão: de frente, alças do peitilho aos ombros (com uma linha de sombra), botões de
///   latão, bolso do peitilho e pesponto do cós; de costas, alças cruzadas em X; de perfil,
///   uma alça e um botão;
/// * calça: cinto com fivela (de frente) ou um pixel de fivela de lado;
/// * lenço: nó triangular sob o queixo (formato muda por direção);
/// * alça de bolsa: diagonal do ombro ao quadril oposto (exceto de costas).
///
/// A maior parte usa `paint`, que só pinta sobre tinta já existente.
fn draw_torso_details(c: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View) {
    let side = view.side();
    let bottom_y = view.p(sk.hip).y + 2.0;
    let top_y = view.p(sk.chest).y - 1.0;
    let h = bottom_y - top_y;
    let hip_x = view.p(sk.hip).x;
    let chest_x = view.p(sk.chest).x;
    let at = |t: f32| (hip_x + (chest_x - hip_x) * t, bottom_y - h * t);
    // Latão dos botões e fivelas.
    let gold = Ramp::new(0xE7B847);
    match look.bottom {
        Bottom::Overalls => {
            // Topo do peitilho, de onde partem as alças.
            let (bx, by) = at(0.62);
            if view.dir == 0 {
                // Alças do peitilho até os ombros, botões de latão, bolso do peitilho.
                for s in [-1.0f32, 1.0] {
                    let top = at(0.97);
                    let a = Vec2::new(bx + s * 3.0, by);
                    let b = Vec2::new(top.0 + s * 3.6, top.1);
                    c.line(a, b, pal.bottom.base());
                    c.line(
                        a + Vec2::new(s, 0.0),
                        b + Vec2::new(s, 0.0),
                        pal.bottom.shadow(),
                    );
                    c.paint(
                        (bx + s * 3.0).floor() as i32,
                        by.floor() as i32,
                        gold.light(),
                    );
                    c.paint(
                        (bx + s * 3.0).floor() as i32,
                        by.floor() as i32 + 1,
                        gold.shadow(),
                    );
                }
                // Bolso: borda de cima de 4 px e dois cantinhos descendo (um "U" invertido).
                let (px, py) = at(0.44);
                for x in (px - 2.0) as i32..=(px + 1.0) as i32 {
                    c.paint(x, py as i32, pal.bottom.deep());
                }
                c.paint((px - 2.0) as i32, py as i32 + 1, pal.bottom.deep());
                c.paint((px + 1.0) as i32, py as i32 + 1, pal.bottom.deep());
                // Pesponto do cós na cintura: um pixel claro sim, um não.
                let (wx, wy) = at(0.16);
                for x in (wx - 4.0) as i32..=(wx + 4.0) as i32 {
                    if x % 2 == 0 {
                        c.paint(x, wy as i32, pal.bottom.light());
                    }
                }
            } else if view.dir == 1 {
                // Alças cruzando nas costas.
                let top = at(0.97);
                for s in [-1.0f32, 1.0] {
                    c.line(
                        Vec2::new(bx - s * 2.5, by + 1.0),
                        Vec2::new(top.0 + s * 3.8, top.1),
                        pal.bottom.base(),
                    );
                }
                c.paint(bx as i32, (by - 0.5) as i32, pal.bottom.shadow());
            } else {
                let top = at(0.97);
                let f = view.facing();
                c.line(
                    Vec2::new(bx + f * 1.6, by),
                    Vec2::new(top.0 - f * 0.4, top.1),
                    pal.bottom.base(),
                );
                c.paint((bx + f * 2.0) as i32, by as i32, gold.light());
            }
        }
        Bottom::Pants => {
            let (wx, wy) = at(0.15);
            let belt = Ramp::new(0x5A3A26);
            let hw = torso_half(0.15, look, side);
            for x in (wx - hw) as i32..=(wx + hw) as i32 {
                c.paint(x, wy as i32, belt.base());
            }
            if view.dir == 0 {
                c.paint(wx as i32, wy as i32, gold.light());
            } else if side {
                c.paint(
                    (wx + view.facing() * (hw - 1.0)) as i32,
                    wy as i32,
                    gold.base(),
                );
            }
        }
        _ => {}
    }
    if let Some(sr) = &pal.scarf {
        // Nó do lenço sob o queixo.
        let (nx, ny) = at(0.98);
        if view.dir == 0 {
            c.poly(
                &[
                    Vec2::new(nx - 3.5, ny - 0.5),
                    Vec2::new(nx + 3.5, ny - 0.5),
                    Vec2::new(nx, ny + 3.5),
                ],
                sr.base(),
            );
            c.line(
                Vec2::new(nx - 3.0, ny - 0.5),
                Vec2::new(nx + 2.0, ny - 0.5),
                sr.light(),
            );
            c.set(nx as i32, (ny + 2.5) as i32, sr.shadow());
        } else if view.dir == 1 {
            c.hline((nx - 3.5) as i32, (nx + 3.5) as i32, ny as i32, sr.base());
            c.poly(
                &[
                    Vec2::new(nx - 2.0, ny),
                    Vec2::new(nx + 2.0, ny),
                    Vec2::new(nx, ny + 2.5),
                ],
                sr.shadow(),
            );
        } else {
            let f = view.facing();
            c.poly(
                &[
                    Vec2::new(nx - f * 2.5, ny - 0.5),
                    Vec2::new(nx + f * 3.5, ny - 0.5),
                    Vec2::new(nx + f * 2.0, ny + 3.0),
                ],
                sr.base(),
            );
        }
    }
    if let (Some(col), true) = (look.bag_strap, view.dir != 1) {
        let s = Ramp::new(col);
        let a = at(0.98);
        let b = at(0.18);
        let f = if side { view.facing() } else { 1.0 };
        c.line(
            Vec2::new(a.0 - 4.5 * f, a.1),
            Vec2::new(b.0 + 4.0 * f, b.1),
            s.base(),
        );
    }
}

/// Desenha a saia (ou a parte de baixo do vestido) como um trapézio sombreado que balança.
///
/// Vai de 1 px acima do quadril até a barra, 7,5 px abaixo (1,5 px mais curta com o
/// agachamento máximo). A meia largura abre linearmente com a altura relativa `t` (de frente
/// 5,0 → 7,8 px; de perfil 4,2 → 6,4 px) e `sway` desloca a barra para o lado (proporcional a
/// `t`, então a cintura fica parada). Pregas: `sin((x - cx) * 1.3) * 0.35 * t` entorta a normal
/// em `x`, criando faixas verticais claras e escuras a cada ~4,8 px (2π / 1,3) que se acentuam
/// perto da barra. O teste do tipo de roupa repete o que `render` já checa.
fn draw_skirt(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, pose: &Pose) {
    let side = view.side();
    let hip = view.p(sk.hip);
    if matches!(look.bottom, Bottom::Skirt | Bottom::Dress) {
        let top = hip.y - 1.0;
        let hem = hip.y + 7.5 + pose.crouch * -1.5;
        let sway = pose.sway * 1.2;
        for y in top.floor() as i32..=hem.ceil() as i32 {
            let t = ((y as f32 + 0.5 - top) / (hem - top)).clamp(0.0, 1.0);
            let hw = if side { 4.2 + t * 2.2 } else { 5.0 + t * 2.8 };
            let cx = hip.x + sway * t;
            for x in (cx - hw).floor() as i32..=(cx + hw).ceil() as i32 {
                let dx = (x as f32 + 0.5 - cx) / hw;
                if dx.abs() > 1.0 {
                    continue;
                }
                // Pregas suaves.
                let pleat = ((x as f32 - cx) * 1.3).sin() * 0.35 * t;
                let n = Vec3::new(dx + pleat, 0.15, (1.0 - dx * dx).max(0.0).sqrt());
                l.set(x, y, pal.bottom.lit(n));
            }
        }
    }
}

/// Avental ou jardineira por cima da frente do tronco e da saia (o chamador o omite de costas).
///
/// Vai de 2,5 px abaixo do peito até 6,5 px abaixo do quadril. De frente: peitilho com meia
/// largura 3 px até 42% da altura, depois a saia do avental abrindo de 4,4 px. De perfil: uma
/// faixa estreita deslocada 2,6 px para o lado da frente. A normal é quase chapada
/// (`(0.7 dx, 0.1, 1)`): tecido plano encostado no corpo. De frente, acrescenta a linha do laço
/// na cintura e um bolso perto da barra.
fn draw_apron(l: &mut Layer, ar: &Ramp, sk: &Skeleton, view: View) {
    let side = view.side();
    let hip = view.p(sk.hip);
    let top = view.p(sk.chest).y + 2.5;
    let hem = hip.y + 6.5;
    let cx = if side {
        hip.x + view.facing() * 2.6
    } else {
        hip.x
    };
    for y in top as i32..=hem as i32 {
        let t = (y as f32 - top) / (hem - top);
        // Peitilho mais estreito que a saia do avental.
        let hw = if side {
            1.8 + t * 0.6
        } else if t < 0.42 {
            3.0
        } else {
            4.4 + (t - 0.42) * 1.6
        };
        for x in (cx - hw).round() as i32..=(cx + hw).round() as i32 {
            let dx = (x as f32 + 0.5 - cx) / (hw + 0.5);
            l.set(x, y, ar.lit(Vec3::new(dx * 0.7, 0.1, 1.0)));
        }
    }
    if !side {
        // Laço na cintura e um bolso.
        let wy = (top + (hem - top) * 0.42) as i32;
        for x in (cx - 4.4) as i32..=(cx + 4.4) as i32 {
            l.paint(x, wy, ar.shadow());
        }
        let py = (hem - 3.0) as i32;
        for x in (cx - 2.0) as i32..=(cx + 2.0) as i32 {
            l.paint(x, py, ar.shadow());
        }
        l.paint((cx - 2.0) as i32, py + 1, ar.shadow());
        l.paint((cx + 2.0) as i32, py + 1, ar.shadow());
    }
}

/// Desenha um braço (`right` escolhe qual): manga, antebraço, punho da manga e mão.
///
/// Braço superior = cápsula na cor da camisa (raio 2,4 → 2,1 px); antebraço = cápsula de pele
/// (mangas arregaçadas) ou de camisa (2,0 → 1,8 px). O punho é uma cápsula curtinha mais grossa
/// (2,2 px): a dobra da manga a 12% do antebraço quando arregaçada, ou o punho da camisa a 82%.
/// A mão é um elipsoide de pele com um pixel de sombra marcando os nós dos dedos. Braços mais de
/// 1,2 px atrás do corpo ficam mais escuros (`darker`).
fn draw_arm(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, right: bool) {
    let (sh, el, hand) = if right {
        (sk.sh_r, sk.elbow_r, sk.hand_r)
    } else {
        (sk.sh_l, sk.elbow_l, sk.hand_l)
    };
    let dim = view.depth((el + hand) * 0.5) < -1.2;
    let shirt = if dim { darker(&pal.shirt) } else { pal.shirt };
    let skin = if dim { darker(&pal.skin) } else { pal.skin };
    let (s2, e2, h2) = (view.p(sh), view.p(el), view.p(hand));
    l.capsule2(s2, e2, 2.4, 2.1, &shirt);
    let fore = if look.rolled_sleeves { &skin } else { &shirt };
    let cuff_at = if look.rolled_sleeves {
        e2 + (h2 - e2) * 0.12
    } else {
        e2 + (h2 - e2) * 0.82
    };
    l.capsule2(e2, h2, 2.0, 1.8, fore);
    // Dobra da manga arregaçada ou punho da manga.
    l.capsule(
        cuff_at,
        cuff_at + (h2 - e2).normalize_or_zero() * 0.6,
        2.2,
        &shirt,
    );
    l.ellipsoid(h2 + Vec2::new(0.0, 0.3), Vec2::new(2.1, 2.0), &skin);
    // Linha dos nós dos dedos.
    l.paint(
        h2.x.floor() as i32,
        (h2.y + 1.3).floor() as i32,
        skin.shadow(),
    );
}

/// Versão mais escura de uma rampa, para membros atrás do corpo.
///
/// Cada tom de 1 a 5 é misturado 45% em direção ao tom imediatamente mais escuro, o que desloca
/// a rampa inteira "meio degrau" para a sombra; o contorno (tom 0) não muda.
fn darker(r: &Ramp) -> Ramp {
    let mut out = *r;
    for i in 1..6 {
        out.0[i] = mix(r.0[i], r.0[i - 1], 0.45);
    }
    out
}

/// Volume da cabeça, pescoço, orelhas, cabelo e barba (o rosto é pintado depois, no canvas).
///
/// A cabeça é grande em relação ao corpo (raio ~7 px num personagem de ~40 px de altura, uma
/// proporção estilizada, "chibi"). Ela é um elipsoide de pele com `bias` `z` de 0,25,
/// que deixa a frente mais chapada; um pouco mais larga de frente (7,3 px) que de perfil (6,9).
/// De perfil aparece uma orelha um pouco atrás do centro; de frente, duas, exceto com cabelo
/// comprido ou chanel, que as cobre.
fn draw_head(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, pose: &Pose) {
    let c = view.p(sk.head);
    let side = view.side();
    let f = view.facing();
    // Semi-eixos da cabeça (px).
    let r = Vec2::new(if side { 6.9 } else { 7.3 }, 6.9);
    // Pescoço.
    let nk = view.p(sk.neck);
    l.capsule(
        nk + Vec2::new(0.0, 1.0),
        Vec2::new(c.x, c.y + 4.0),
        2.2,
        &pal.skin,
    );
    // Volume do rosto (mais chapado na frente).
    l.ellipsoid_tilt(c, r, &pal.skin, Vec3::new(0.0, 0.0, 0.25));
    // Orelhas.
    if side {
        l.ellipsoid(
            Vec2::new(c.x - f * 1.2, c.y + 0.8),
            Vec2::new(1.4, 1.9),
            &pal.skin,
        );
    } else if !matches!(look.hair_style, HairStyle::Long | HairStyle::Bob) {
        for s in [-1.0f32, 1.0] {
            l.ellipsoid(
                Vec2::new(c.x + s * 7.0, c.y + 1.0),
                Vec2::new(1.3, 1.7),
                &pal.skin,
            );
        }
    }
    draw_hair(l, look, pal, c, r, view, pose);
    if let Some(br) = &pal.beard {
        // Barba: um elipsoide na parte de baixo do rosto (de frente) ou na frente do queixo (de
        // perfil); de costas não aparece.
        let by = c.y + 3.0;
        if view.dir == 0 {
            l.ellipsoid(Vec2::new(c.x, by + 1.2), Vec2::new(5.2, 3.4), br);
            // Fresta da boca.
            l.hline(
                c.x as i32 - 1,
                c.x as i32,
                (by + 0.6) as i32,
                pal.skin.shadow(),
            );
        } else if side {
            l.ellipsoid(Vec2::new(c.x + f * 2.2, by + 1.0), Vec2::new(3.6, 3.0), br);
        }
    }
}

/// Desenha o cabelo sobre a cabeça: a "capa" sobre o crânio e o volume extra de cada estilo.
///
/// `c` e `r` são o centro e os semi-eixos da cabeça já projetados (px de sprite).
///
/// 1. **Capa**: um elipsoide um pouco maior que o crânio (+0,9 / +0,6 px), levemente recuado
///    de perfil e subindo/descendo com `hair_lag`. Um pixel dentro dele é cabelo conforme a
///    vista:
///    * de frente: acima da linha da franja (`fringe_front`, por coluna) ou nas mechas das
///      têmporas (`side_lock`);
///    * de costas: tudo até 4,5 px abaixo do centro (a nuca);
///    * de perfil: a metade de trás (`fx < -0.6`, com `fx` positivo rumo ao rosto) ou acima da
///      franja de perfil (`fringe_side`).
///
///    O careca (`Balding`) tira a coroa. A textura de fios escurece "1 em 9" pixels por hash
///    (`noise(x, y / 2, ..)`, então os fios têm 2 px de altura).
/// 2. **Volume por estilo**: tufos (`Tousled`, só sem chapéu ou de costas), rabo de cavalo com
///    elástico (`Ponytail`), rabo baixo (`LowTail`), cortina comprida com ondas (`Long`) ou
///    mechas laterais (`Bob`).
///
/// Custo: varre um retângulo de cerca de 25 × 28 px por quadro.
fn draw_hair(l: &mut Layer, look: &Look, pal: &Palette, c: Vec2, r: Vec2, view: View, pose: &Pose) {
    let hr = &pal.hair;
    let lag = pose.hair_lag;
    let side = view.side();
    let f = view.facing();
    let hat = look.hat != Hat::None;
    // Volume do cabelo um pouco maior que o crânio, sombreado como um elipsoide próprio.
    let hc = Vec2::new(
        c.x - if side { f * 0.8 } else { 0.0 },
        c.y - 0.9 + lag * 0.2,
    );
    let hrad = Vec2::new(r.x + 0.9, r.y + 0.6);
    let x0 = (hc.x - hrad.x - 4.0).floor() as i32;
    let x1 = (hc.x + hrad.x + 4.0).ceil() as i32;
    let y0 = (hc.y - hrad.y - 1.0).floor() as i32;
    let y1 = (hc.y + hrad.y + 12.0).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let d = (p - hc) / hrad;
            let in_skull = d.length_squared() <= 1.0;
            let dy = p.y - c.y; // relativo ao centro do rosto (+ para baixo)
            let dx = p.x - c.x;
            let covered = match view.dir {
                0 => {
                    // Linha da franja na testa, mechas laterais sobre as têmporas.
                    let fringe = fringe_front(look.hair_style, dx) - 1.0;
                    let temple = dx.abs() > r.x - 1.6 && dy < 2.0 + side_lock(look.hair_style);
                    in_skull && (dy < fringe || temple)
                }
                1 => in_skull && dy < 4.5,
                _ => {
                    // Perfil: cabelo na metade de trás e no topo, franja na frente.
                    let fx = dx * f; // + em direção ao rosto
                    let back = fx < -0.6 && dy < 4.0 + side_lock(look.hair_style);
                    let top = dy < fringe_side(look.hair_style, fx) - 1.0;
                    in_skull && (back || top)
                }
            };
            // O careca não tem cabelo na coroa (topo central da cabeça).
            if covered && !(look.hair_style == HairStyle::Balding && dy < -3.2 && dx.abs() < 4.0) {
                let n = Vec3::new(d.x, d.y, (1.0 - d.length_squared().min(1.0)).sqrt());
                let mut col = hr.lit(n);
                // Textura de fios: alguns fios mais escuros, 1 em 9 pixels.
                if noise(x, y / 2, 7).is_multiple_of(9) {
                    col = hr.shadow();
                }
                l.set(x, y, col);
            }
        }
    }
    // Volume específico de cada estilo, fora do crânio.
    match look.hair_style {
        // Três tufos no topo; com chapéu ficam escondidos (exceto de costas, abaixo da aba).
        HairStyle::Tousled if !hat || view.dir == 1 => {
            for (ox, oy, rx) in [(-4.0, -6.0, 2.2), (0.5, -7.0, 2.6), (4.2, -5.6, 2.0)] {
                l.ellipsoid(
                    Vec2::new(hc.x + ox, hc.y + oy + 0.8),
                    Vec2::new(rx, 1.8),
                    hr,
                );
            }
        }
        // Rabo de cavalo: cápsula afinando do alto da cabeça para baixo, balançando com `sway`
        // e `hair_lag`; o elástico usa a cor `hat_band`.
        HairStyle::Ponytail => {
            let swing = pose.sway * 1.5 + lag * 0.4;
            let (a, b) = match view.dir {
                0 => (
                    Vec2::new(c.x + 4.5, c.y - 3.0),
                    Vec2::new(c.x + 6.5 + swing, c.y + 6.0),
                ),
                1 => (Vec2::new(c.x, c.y - 4.0), Vec2::new(c.x + swing, c.y + 7.5)),
                _ => (
                    Vec2::new(c.x - f * 5.0, c.y - 3.5),
                    Vec2::new(c.x - f * (8.0 + swing.abs()), c.y + 5.0 + lag),
                ),
            };
            l.capsule2(a, b, 2.6, 1.4, hr);
            if view.dir != 0 {
                let band = Ramp::new(look.hat_band);
                l.ellipsoid(a + (b - a) * 0.12, Vec2::new(1.6, 1.4), &band);
            }
        }
        // Rabo baixo na nuca: invisível de frente.
        HairStyle::LowTail => {
            if view.dir != 0 {
                let (a, b) = if view.dir == 1 {
                    (
                        Vec2::new(c.x, c.y + 3.0),
                        Vec2::new(c.x + pose.sway, c.y + 9.0),
                    )
                } else {
                    (
                        Vec2::new(c.x - f * 5.5, c.y + 3.0),
                        Vec2::new(c.x - f * 6.5, c.y + 8.5 + lag),
                    )
                };
                l.capsule2(a, b, 1.8, 1.2, hr);
            }
        }
        HairStyle::Long => {
            // Cabelo caindo até as escápulas: um retângulo sombreado como cilindro, com ondas
            // diagonais (`sin(0.9 y + x)` perturba a normal).
            let (x0, x1) = match view.dir {
                0 => (c.x - r.x - 0.8, c.x + r.x + 0.8),
                1 => (c.x - r.x - 0.5, c.x + r.x + 0.5),
                _ => {
                    let back = c.x - f * (r.x - 0.5);
                    (back.min(c.x - f * 1.0), back.max(c.x - f * 1.0))
                }
            };
            let top = c.y + 1.0;
            let bottom = c.y + 10.0 + lag * 0.5;
            for y in top as i32..=bottom as i32 {
                for x in x0 as i32..=x1 as i32 {
                    if view.dir == 0 && (x as f32 - c.x).abs() < r.x - 1.2 {
                        continue; // o rosto fica descoberto
                    }
                    let dx = ((x as f32 + 0.5 - (x0 + x1) * 0.5) / ((x1 - x0) * 0.5 + 0.5))
                        .clamp(-1.0, 1.0);
                    let wave = (y as f32 * 0.9 + x as f32).sin() * 0.2;
                    l.set(x, y, hr.lit(Vec3::new(dx + wave, 0.25, 0.8)));
                }
            }
        }
        // Chanel: uma mecha vertical de cada lado até o queixo (de perfil, só a de trás).
        HairStyle::Bob => {
            let bottom = c.y + 4.5;
            for s in [-1.0f32, 1.0] {
                if view.dir == 0 || view.dir == 1 || s * f < 0.0 {
                    let x = if side { c.x - f * 4.0 } else { c.x + s * 6.6 };
                    l.capsule2(
                        Vec2::new(x, c.y - 2.0),
                        Vec2::new(x + s * 0.4, bottom),
                        2.2,
                        2.0,
                        hr,
                    );
                }
            }
        }
        _ => {}
    }
}

/// Posição vertical da borda de baixo da franja, por coluna, na vista frontal (px relativos ao
/// centro do rosto; negativo = acima do centro).
///
/// `dx` é a distância horizontal ao centro (-8..8 px), mapeada em 16 colunas `i`. `Tousled` e
/// `Ponytail` usam tabelas feitas à mão (a franja "picotada" é desenho, não fórmula); `Neat` é
/// uma rampa (risca de lado); o padrão é uma onda suave `sin(0.9 dx)`.
fn fringe_front(style: HairStyle, dx: f32) -> f32 {
    // Índice da coluna 0..15 (presa às pontas para colunas fora da cabeça).
    let i = (dx + 8.0).floor() as i32;
    match style {
        HairStyle::Tousled => [
            -1.6, -1.6, -2.0, -1.0, -1.8, -2.6, -1.2, -2.0, -2.4, -1.4, -2.2, -1.8, -2.6, -1.6,
            -1.8, -1.6,
        ][i.clamp(0, 15) as usize],
        HairStyle::Bob => -1.0,
        HairStyle::Neat => -2.6 + (dx + 3.0).max(0.0) * 0.12,
        HairStyle::Balding => -3.0,
        HairStyle::Ponytail => [
            -2.0, -2.0, -2.2, -1.6, -1.2, -1.8, -2.6, -3.0, -3.0, -2.6, -2.2, -1.6, -1.4, -1.8,
            -2.0, -2.0,
        ][i.clamp(0, 15) as usize],
        _ => -2.2 + (dx * 0.9).sin() * 0.5,
    }
}

/// Borda de baixo do cabelo no topo da cabeça, na vista de perfil (px relativos ao centro do
/// rosto; negativo = acima).
///
/// `fx` é a distância horizontal ao centro, positiva em direção ao rosto: a franja sobe conforme
/// avança para a testa (`-0.32 fx`, ou `-0.25 fx` no chanel) e ganha uma ondulação
/// `0.4 sin(1.7 fx)` nos estilos genéricos.
fn fringe_side(style: HairStyle, fx: f32) -> f32 {
    match style {
        HairStyle::Bob => -0.8 - fx.max(0.0) * 0.25,
        HairStyle::Balding => -3.0,
        _ => -1.8 - fx.max(0.0) * 0.32 + (fx * 1.7).sin() * 0.4,
    }
}

/// Quantos px a mais o cabelo desce nas têmporas (de frente) e atrás da orelha (de perfil).
fn side_lock(style: HairStyle) -> f32 {
    match style {
        HairStyle::Bob | HairStyle::Long => 3.5,
        HairStyle::Ponytail => 1.0,
        HairStyle::Balding => 0.5,
        _ => 0.0,
    }
}

/// Pinta o rosto pixel a pixel sobre a cabeça já contornada: olhos, sobrancelhas, bochechas,
/// nariz, boca e óculos (de costas não há rosto).
///
/// Na escala do sprite um olho tem 2 × 3 px, então cada expressão é um pequeno desenho fixo em
/// vez de geometria. Quase tudo usa `paint` (só pinta sobre pele/cabelo já desenhados), exceto o
/// nariz de perfil, que usa `set` para sair 1 px para fora da silhueta.
///
/// * De frente: dois olhos (colunas `h.x - 3.6` e `h.x + 1.6`), sobrancelhas só sem chapéu (ou
///   no careca), dois pixels de rubor semitransparente por bochecha, um pixel de nariz e a boca
///   da expressão (se não houver barba).
/// * De perfil: um olho perto da frente do rosto, rubor, nariz saliente e boca na frente.
fn draw_face(c: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, pose: &Pose) {
    if view.dir == 1 {
        return;
    }
    let h = view.p(sk.head);
    // Linha de cima dos olhos: 0,9 px abaixo do centro da cabeça.
    let eye_y = (h.y + 0.9).floor() as i32;
    let white = rgb(0xFFFFFF);
    let eye = pal.eyes;
    let brow = pal.hair.deep();
    // Rubor rosado com alfa 150: mistura com a pele em vez de cobri-la.
    let blush = [236, 120, 132, 150];
    let mouth_col = rgb(0x8A3B3E);
    // Desenha um olho com o canto superior esquerdo na coluna `x`. Recebe o canvas como
    // parâmetro (em vez de capturá-lo) para não segurar um empréstimo mutável de `c`.
    // Aberto: bloco 2×3 (2×4 se arregalado) com a 2ª coluna um pouco mais clara e um ponto de
    // brilho branco no alto à esquerda; Focus: 2×2 embaixo (semicerrado); fechado: traço de
    // 2 px; feliz: arco "∩".
    let eye_px = |c: &mut Layer, x: i32, eyes: Eyes| match eyes {
        Eyes::Open | Eyes::Wide => {
            let tall = if eyes == Eyes::Wide { 4 } else { 3 };
            for dy in 0..tall {
                c.paint(x, eye_y - (tall - 3) + dy, eye);
                c.paint(
                    x + 1,
                    eye_y - (tall - 3) + dy,
                    if dy == 0 {
                        eye
                    } else {
                        mix(eye, rgb(look.eyes | 0x303030), 0.3)
                    },
                );
            }
            c.paint(x, eye_y - (tall - 3), white);
            if look.lashes {
                c.paint(x - 1, eye_y, eye);
            }
        }
        Eyes::Focus => {
            c.paint(x, eye_y + 1, eye);
            c.paint(x + 1, eye_y + 1, eye);
            c.paint(x, eye_y + 2, eye);
            c.paint(x + 1, eye_y + 2, eye);
        }
        Eyes::Closed => {
            c.paint(x, eye_y + 2, eye);
            c.paint(x + 1, eye_y + 2, eye);
        }
        Eyes::Happy => {
            c.paint(x, eye_y + 1, eye);
            c.paint(x + 1, eye_y + 1, eye);
            c.paint(x - 1, eye_y + 2, eye);
            c.paint(x + 2, eye_y + 2, eye);
        }
    };
    if view.dir == 0 {
        let lx = (h.x - 3.6).floor() as i32;
        let rx = (h.x + 1.6).floor() as i32;
        eye_px(c, lx, pose.eyes);
        eye_px(c, rx, pose.eyes);
        // Linha das sobrancelhas: 2 px acima dos olhos; desce até os olhos na concentração e
        // sobe mais 1 px quando arregalados.
        let by = eye_y
            - if pose.eyes == Eyes::Focus { 0 } else { 2 }
            - if pose.eyes == Eyes::Wide { 1 } else { 0 };
        if look.hat == Hat::None || look.hair_style == HairStyle::Balding {
            for (x0, x1) in [(lx - 1, lx + 1), (rx, rx + 2)] {
                for x in x0..=x1 {
                    c.paint(x, by, brow);
                }
            }
        }
        // Bochechas e nariz.
        c.paint(lx - 1, eye_y + 3, blush);
        c.paint(lx, eye_y + 3, blush);
        c.paint(rx + 1, eye_y + 3, blush);
        c.paint(rx + 2, eye_y + 3, blush);
        c.paint(h.x.floor() as i32, eye_y + 3, pal.skin.shadow());
        if look.glasses {
            // Aros: seis pixels em volta de cada olho (laterais, topo e base).
            let g = rgb(0x3A3440);
            for x0 in [lx - 1, rx - 1] {
                c.paint(x0, eye_y, g);
                c.paint(x0 + 3, eye_y, g);
                c.paint(x0 + 1, eye_y - 1, g);
                c.paint(x0 + 2, eye_y - 1, g);
                c.paint(x0 + 1, eye_y + 3, g);
                c.paint(x0 + 2, eye_y + 3, g);
            }
        }
        if pal.beard.is_none() {
            // Boca 5 px abaixo da linha dos olhos, centrada.
            let my = eye_y + 5;
            let mx = h.x.floor() as i32;
            match pose.mouth {
                Mouth::Smile => {
                    c.paint(mx - 1, my, mouth_col);
                    c.paint(mx, my + 1, mouth_col);
                    c.paint(mx + 1, my, mouth_col);
                }
                Mouth::Neutral => {
                    c.paint(mx - 1, my, mouth_col);
                    c.paint(mx, my, mouth_col);
                }
                Mouth::Open | Mouth::Chew => {
                    c.paint(mx - 1, my, mouth_col);
                    c.paint(mx, my, mouth_col);
                    c.paint(mx - 1, my + 1, rgb(0x5A2028));
                    c.paint(mx, my + 1, rgb(0xC85A60));
                }
                Mouth::Effort => {
                    c.paint(mx - 1, my, mouth_col);
                    c.paint(mx, my, white);
                    c.paint(mx + 1, my, mouth_col);
                }
            }
        }
    } else {
        let f = view.facing();
        // Coluna do olho de perfil, 3,4 px para a frente; o `- 1` ao olhar para a esquerda
        // compensa o `floor` e mantém o olho simétrico nas duas direções.
        let ex = (h.x + f * 3.4).floor() as i32 - if f < 0.0 { 1 } else { 0 };
        match pose.eyes {
            Eyes::Open | Eyes::Wide => {
                for dy in 0..3 {
                    c.paint(ex, eye_y + dy, eye);
                }
                c.paint(ex, eye_y, white);
            }
            Eyes::Focus => {
                c.paint(ex, eye_y + 1, eye);
                c.paint(ex, eye_y + 2, eye);
            }
            Eyes::Closed => c.paint(ex, eye_y + 2, eye),
            Eyes::Happy => {
                c.paint(ex, eye_y + 1, eye);
                c.paint(ex + f as i32, eye_y + 2, eye);
            }
        }
        c.paint(ex - f as i32, eye_y + 3, blush);
        // Nariz saliente além do perfil (7,2 px > raio de 6,9: fica fora da cabeça, por isso
        // `set`), boca na frente do rosto.
        let nose_x = (h.x + f * 7.2).floor() as i32;
        c.set(nose_x, eye_y + 2, pal.skin.base());
        c.set(nose_x, eye_y + 3, pal.skin.shadow());
        if pal.beard.is_none() {
            let mx = (h.x + f * 5.6).floor() as i32;
            c.paint(mx, eye_y + 5, mouth_col);
            if matches!(pose.mouth, Mouth::Open | Mouth::Chew | Mouth::Effort) {
                c.paint(mx, eye_y + 6, rgb(0x5A2028));
            }
        }
        if look.glasses {
            let g = rgb(0x3A3440);
            c.paint(ex - f as i32, eye_y, g);
            c.paint(ex + f as i32, eye_y, g);
            c.paint(ex - 2 * f as i32, eye_y, g);
        }
    }
}

/// Desenha o chapéu numa camada própria (o chamador contorna e compõe).
///
/// * **Palha**: aba = elipsoide achatado com normais inclinadas para cima (um disco visto de
///   cima, iluminado por cima), copa = elipsoide menor por cima; trama da palha por dois padrões
///   diagonais de pixels (`(x + 2y) mod 4` clareia, `(3x + y) mod 7` escurece); fita de 2 px
///   sombreada como cilindro na base da copa; de frente, uma linha de sombra na borda da aba
///   (o lado de baixo aparecendo).
/// * **Boné**: copa, faixa escura, viseira para o lado em que o personagem olha (nenhuma de
///   costas) e botão no topo.
///
/// O chapéu acompanha o atraso do cabelo, mas só 60% dele (`hair_lag * 0.6`).
fn draw_hat(l: &mut Layer, look: &Look, pal: &Palette, sk: &Skeleton, view: View, pose: &Pose) {
    let h = view.p(sk.head);
    let side = view.side();
    let f = view.facing();
    let lag = pose.hair_lag * 0.6;
    match look.hat {
        Hat::Straw => {
            // Centro e semi-eixos da aba (px): mais larga e mais "aberta" de frente.
            let brim_c = Vec2::new(h.x + if side { f * 0.6 } else { 0.0 }, h.y - 4.4 + lag);
            let brim_r = if side {
                Vec2::new(10.8, 2.4)
            } else {
                Vec2::new(11.6, 3.4)
            };
            // Aba: disco achatado iluminado de cima; o lado de baixo aparece na borda da frente.
            l.ellipsoid_tilt(brim_c, brim_r, &pal.hat, Vec3::new(0.0, -0.9, 0.2));
            let crown_c = Vec2::new(brim_c.x - if side { f * 0.6 } else { 0.0 }, brim_c.y - 3.2);
            l.ellipsoid(crown_c, Vec2::new(6.4, 4.4), &pal.hat);
            // Palha trançada: pixels claros e escuros alternados em duas grades diagonais.
            for y in (brim_c.y - 8.0) as i32..=(brim_c.y + brim_r.y) as i32 {
                for x in (brim_c.x - brim_r.x) as i32..=(brim_c.x + brim_r.x) as i32 {
                    let p = l.get(x, y);
                    if p[3] == 0 {
                        continue;
                    }
                    if (x + y * 2).rem_euclid(4) == 0 {
                        l.set(x, y, mix(p, pal.hat.hi(), 0.45));
                    } else if (x * 3 + y).rem_euclid(7) == 0 {
                        l.set(x, y, mix(p, pal.hat.shadow(), 0.6));
                    }
                }
            }
            // Fita (vermelha no fazendeiro) em volta da base da copa.
            let by = crown_c.y + 2.2;
            for y in by as i32..=(by + 1.0) as i32 {
                for x in (crown_c.x - 6.2) as i32..=(crown_c.x + 6.2) as i32 {
                    let dx = (x as f32 + 0.5 - crown_c.x) / 6.4;
                    if dx.abs() <= 1.0 {
                        l.set(
                            x,
                            y,
                            pal.band.lit(Vec3::new(dx, 0.0, (1.0 - dx * dx).sqrt())),
                        );
                    }
                }
            }
            // Borda da frente da aba: uma linha no tom de sombra (o lado de baixo da aba).
            if !side {
                let ry = (brim_c.y + brim_r.y - 0.5) as i32;
                for x in (brim_c.x - brim_r.x + 3.0) as i32..=(brim_c.x + brim_r.x - 3.0) as i32 {
                    l.paint(x, ry, pal.hat.shadow());
                }
            }
        }
        Hat::Cap => {
            let crown_c = Vec2::new(h.x, h.y - 4.0 + lag);
            l.ellipsoid(crown_c, Vec2::new(7.6, 4.6), &pal.hat);
            let band_y = crown_c.y + 3.0;
            for x in (crown_c.x - 7.4) as i32..=(crown_c.x + 7.4) as i32 {
                l.set(x, band_y as i32, pal.hat.shadow());
            }
            // Viseira para o lado em que o personagem olha.
            match view.dir {
                0 => l.ellipsoid_tilt(
                    Vec2::new(crown_c.x, band_y + 1.2),
                    Vec2::new(6.0, 1.8),
                    &pal.band,
                    Vec3::new(0.0, -0.6, 0.3),
                ),
                1 => {}
                _ => l.capsule2(
                    Vec2::new(crown_c.x + f * 4.0, band_y + 0.5),
                    Vec2::new(crown_c.x + f * 9.0, band_y + 1.0),
                    1.4,
                    1.0,
                    &pal.band,
                ),
            }
            // Botão no topo da copa.
            l.ellipsoid(
                Vec2::new(crown_c.x, crown_c.y - 4.0),
                Vec2::new(1.0, 0.8),
                &pal.band,
            );
        }
        Hat::None => {}
    }
}

/// Escurece os pixels do canvas logo abaixo da aba do chapéu: uma sombra projetada de 2 px.
///
/// Para cada pixel *não* coberto pelo chapéu que tenha chapéu 1 ou 2 px acima:
///
/// * tons claros de pele (base, luz, brilho) viram a sombra da pele;
/// * tons de sombra da pele (sombra, sombra profunda) ficam como estão;
/// * qualquer outra cor (cabelo, olhos, orelha contornada...) é multiplicada por 0,86.
///
/// Recebe a camada do chapéu já contornada e roda antes de compô-la, então a sombra vem do
/// contorno também. Custo: O(w · h) do canvas.
fn shade_under_hat(canvas: &mut Layer, hat: &Layer, pal: &Palette) {
    let skin = pal.skin;
    let w = canvas.w;
    for y in 1..canvas.h {
        for x in 0..w {
            if hat.opaque(x, y) {
                continue;
            }
            let above = hat.opaque(x, y - 1) || (y >= 2 && hat.opaque(x, y - 2));
            if !above {
                continue;
            }
            let p = canvas.get(x, y);
            if p[3] == 0 {
                continue;
            }
            // Pele clara vira sombra de pele; as demais cores (fora as sombras de pele)
            // escurecem 14%.
            if p == skin.base() || p == skin.light() || p == skin.hi() {
                canvas.set(x, y, skin.shadow());
            } else if p != skin.shadow() && p != skin.deep() {
                canvas.set(x, y, scale(p, 0.86));
            }
        }
    }
}

/// Testes do humanoide: a IK nunca deixa a ferramenta escapar da mão.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixelart::{anim::pose, Clip, Extra};

    /// Todo clipe que segura uma ferramenta a mantém na mão direita *resolvida pela IK* (menos de
    /// 0,75 px do punho), em todo quadro, direção e nível: o braço nunca "solta" o cabo nem precisa
    /// esticar além do comprimento. O balde da ordenha é a exceção: fica no chão.
    #[test]
    fn tools_stay_in_the_hand_in_every_frame_and_direction() {
        let clips = [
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
        let mut worst = (0.0f32, String::new());
        let mut held = 0;
        for clip in clips {
            for f in 0..clip.frames().len() as u8 {
                for dir in 0..4 {
                    for tier in [1, 5] {
                        let p = pose(clip, f, dir, Extra { tier, blink: false });
                        let Some(tool) = p.tool else { continue };
                        if tool.kind == ToolKind::Bucket {
                            // O balde de leite fica no chão sob o úbere enquanto as duas mãos
                            // ordenham.
                            assert!(
                                tool.grip.y <= 4.0,
                                "{clip:?} frame {f}: the pail should stand on the ground"
                            );
                            continue;
                        }
                        held += 1;
                        let sk = solve(&p, &Look::farmer());
                        let gap = (sk.hand_r - tool.grip).length();
                        if gap > worst.0 {
                            worst = (gap, format!("{clip:?} frame {f} dir {dir} tier {tier}"));
                        }
                    }
                }
            }
        }
        assert!(
            held > 200,
            "tool clips should hold their tool ({held} poses)"
        );
        assert!(
            worst.0 < 0.75,
            "the hand is {:.2}px from the grip at {}",
            worst.0,
            worst.1
        );
    }
}

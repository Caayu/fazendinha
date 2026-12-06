//! Controlador de iluminação dia/noite do HD-2D: sol, luz ambiente, cor do céu, luzes noturnas,
//! materiais emissivos e *color grading*.
//!
//! Direção de arte do Vale Verde (seguida à risca):
//! - luz ambiente abundante, azulada e fria, tingida pelo céu (nunca marrom e barrenta, nunca
//!   sombras escuras "medievais");
//! - amanhecer delicadamente rosado, meio-dia luminoso, entardecer pêssego suave, noite azul,
//!   tranquila e legível;
//! - janelas e lanternas âmbar e aconchegantes que acendem sozinhas no fim da tarde e à noite;
//! - zero filtro sépia, zero vinheta, zero névoa permanente, zero profundidade de campo agressiva.
//!
//! **Como funciona.** A hora do jogo (`Game::minutes`) indexa uma tabela de 8 *keyframes*
//! (`KEYFRAMES`), cada um com a cor e a força do sol, a direção da luz, a luz ambiente, a cor do
//! céu e alguns parâmetros de efeito. `sample_keyframe` interpola entre os dois keyframes
//! vizinhos com *smoothstep*. `update_lighting` aplica o resultado, ajustado por clima e pelo tipo
//! de cena (`LightingKind`: exterior, interior, mina), ao sol (`DirectionalLight`), à luz ambiente
//! global, à cor de fundo (`ClearColor`, que faz o papel de céu: não há névoa nem skybox), às
//! luzes pontuais noturnas e a alguns materiais compartilhados. Por cima, `grade` calcula um
//! color grading leve (temperatura e saturação) por hora, estação e chuva (decisão D-25).
//!
//! Onde fica: apresentação (ECS). Lê `SimResource` (hora, clima, estação) e `ActiveScene`;
//! nunca altera a simulação. `spawn_lighting` é chamada no `Startup` (por `setup_materials`, em
//! `main.rs`) e `update_lighting` roda a cada quadro no grupo de apresentação do `Update`.
//!
//! Ordem de leitura sugerida: `TimeKeyframe` → `KEYFRAMES` → `sample_keyframe` →
//! `update_lighting` → `grade`.

use bevy::{
    light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap},
    prelude::*,
    render::view::ColorGrading,
};

use crate::{
    materials::{GraphicsProfile, SharedMaterials, TerrainMaterial, WaterMaterial},
    scene::{ActiveScene, LightingKind},
    sim::SimResource,
};
use fazendinha_wasm::types::{Season, Weather};

/// Marca a entidade do sol (a única `DirectionalLight` da cena).
///
/// Componente-marcador: não guarda dados, só serve para filtrar consultas
/// (`Query<..., With<SunLight>>`), como uma *tag* no Unity.
#[derive(Component)]
pub struct SunLight;

/// Luz pontual que só acende ao anoitecer (lampiões, janelas, tochas).
///
/// Adicionado pelos construtores de cena (`scene/mod.rs`) às `PointLight`s marcadas como
/// "só à noite"; `update_lighting` escala a intensidade delas pela força das lâmpadas.
#[derive(Component)]
pub struct CozyNightPointLight {
    /// Intensidade com a luz totalmente acesa, na unidade da `PointLight` do Bevy (lúmens).
    pub max_intensity: f32,
}

/// Um instante da curva de iluminação do dia (um *keyframe*).
///
/// Cores em RGB no espaço sRGB (0..1 por canal), como em `Color::srgb`.
#[derive(Clone, Copy, Debug)]
struct TimeKeyframe {
    /// Hora do keyframe em minutos desde 00:00 (`0..1440`).
    minutes: f32,
    /// Cor da luz do sol (ou da lua, à noite).
    sun_color: Vec3,
    /// Iluminância do sol em lux (13 200 ao meio-dia, ~1 500 à noite).
    sun_illuminance: f32,
    /// Direção em que a luz viaja, do sol para o chão (normalizada depois).
    ///
    /// `x < 0` de manhã: a luz vai para oeste, então o sol está a leste; `x > 0` à tarde. `z < 0`
    /// em todos: a luz vai para o norte, o sol fica do lado sul (o da câmera) e as sombras caem
    /// "para trás" dos objetos na tela. `y` mais negativo = sol mais alto.
    sun_dir: Vec3,
    /// Cor da luz ambiente (a luz "do céu" que chega de todas as direções).
    ambient_color: Vec3,
    /// Brilho da luz ambiente (multiplicador do `GlobalAmbientLight`; o Bevy o trata em cd/m²).
    ambient_brightness: f32,
    /// Cor de fundo (o "céu" atrás da cena).
    clear_color: Vec3,
    /// Quanto as janelas brilham, 0..1. Também serve como "fator de noite" em todo o módulo.
    window_glow: f32,
    /// Força das manchas de sol entre nuvens no terreno (`dapple_strength` do shader), 0..1.
    dapple: f32,
    /// Intensidade do brilho do sol na água (`sparkle_intensity` do shader da água), 0..1.
    sparkle: f32,
}

/// A curva do dia: 8 keyframes em ordem crescente de hora.
///
/// Entre o último (20:00) e a meia-noite, `sample_keyframe` interpola de volta para o primeiro
/// (00:00), fechando o ciclo de 24 h. Para mudar a "cara" de um horário, mexa no keyframe mais
/// próximo dele. Três keyframes coincidem com atalhos de desenvolvedor (F5 = 06:15,
/// F6 = 12:30, F7 = 17:45; ver `sim::dev_shortcuts`).
const KEYFRAMES: [TimeKeyframe; 8] = [
    // 00:00 — noite azul de estrelas, tranquila e legível.
    TimeKeyframe {
        minutes: 0.0,
        sun_color: Vec3::new(0.56, 0.68, 0.95),
        sun_illuminance: 1_550.0,
        sun_dir: Vec3::new(-0.32, -0.78, -0.52),
        ambient_color: Vec3::new(0.46, 0.60, 0.88),
        ambient_brightness: 420.0,
        clear_color: Vec3::new(0.08, 0.13, 0.24),
        window_glow: 1.0,
        dapple: 0.10,
        sparkle: 0.18,
    },
    // 05:00 — antes do amanhecer, lilás-pervinca frio.
    TimeKeyframe {
        minutes: 300.0,
        sun_color: Vec3::new(0.72, 0.74, 0.96),
        sun_illuminance: 2_200.0,
        sun_dir: Vec3::new(-0.55, -0.56, -0.46),
        ambient_color: Vec3::new(0.56, 0.66, 0.90),
        ambient_brightness: 480.0,
        clear_color: Vec3::new(0.22, 0.28, 0.45),
        window_glow: 0.85,
        dapple: 0.22,
        sparkle: 0.25,
    },
    // 06:15 — amanhecer delicadamente rosado.
    TimeKeyframe {
        minutes: 375.0,
        sun_color: Vec3::new(1.00, 0.80, 0.83),
        sun_illuminance: 7_400.0,
        sun_dir: Vec3::new(-0.66, -0.52, -0.42),
        ambient_color: Vec3::new(0.74, 0.80, 0.96),
        ambient_brightness: 720.0,
        clear_color: Vec3::new(0.72, 0.66, 0.78),
        window_glow: 0.30,
        dapple: 0.55,
        sparkle: 0.50,
    },
    // 09:00 — manhã fresca e nítida.
    TimeKeyframe {
        minutes: 540.0,
        sun_color: Vec3::new(1.00, 0.97, 0.92),
        sun_illuminance: 11_200.0,
        sun_dir: Vec3::new(-0.46, -0.78, -0.44),
        ambient_color: Vec3::new(0.72, 0.85, 1.00),
        ambient_brightness: 880.0,
        clear_color: Vec3::new(0.56, 0.79, 0.96),
        window_glow: 0.0,
        dapple: 0.82,
        sparkle: 0.72,
    },
    // 12:30 — meio-dia luminoso e natural (sol mais alto: `y = -0,90`).
    TimeKeyframe {
        minutes: 750.0,
        sun_color: Vec3::new(1.00, 0.985, 0.95),
        sun_illuminance: 13_200.0,
        sun_dir: Vec3::new(-0.24, -0.90, -0.38),
        ambient_color: Vec3::new(0.70, 0.85, 1.00),
        ambient_brightness: 960.0,
        clear_color: Vec3::new(0.52, 0.78, 0.97),
        window_glow: 0.0,
        dapple: 0.90,
        sparkle: 0.85,
    },
    // 16:00 — sol quente da tarde com preenchimento frio do céu azul (o sol passou para oeste:
    // `x > 0`).
    TimeKeyframe {
        minutes: 960.0,
        sun_color: Vec3::new(1.00, 0.94, 0.86),
        sun_illuminance: 10_600.0,
        sun_dir: Vec3::new(0.42, -0.74, -0.44),
        ambient_color: Vec3::new(0.70, 0.83, 0.99),
        ambient_brightness: 840.0,
        clear_color: Vec3::new(0.58, 0.78, 0.94),
        window_glow: 0.0,
        dapple: 0.78,
        sparkle: 0.75,
    },
    // 17:45 — entardecer com tons suaves de pêssego; as janelas começam a acender.
    TimeKeyframe {
        minutes: 1065.0,
        sun_color: Vec3::new(1.00, 0.76, 0.63),
        sun_illuminance: 7_200.0,
        sun_dir: Vec3::new(0.68, -0.50, -0.44),
        ambient_color: Vec3::new(0.68, 0.76, 0.96),
        ambient_brightness: 690.0,
        clear_color: Vec3::new(0.84, 0.66, 0.64),
        window_glow: 0.62,
        dapple: 0.48,
        sparkle: 0.62,
    },
    // 20:00 — crepúsculo azul e janelas acesas (noite azulada, tranquila e legível).
    TimeKeyframe {
        minutes: 1200.0,
        sun_color: Vec3::new(0.58, 0.70, 0.96),
        sun_illuminance: 1_750.0,
        sun_dir: Vec3::new(0.36, -0.76, -0.52),
        ambient_color: Vec3::new(0.48, 0.62, 0.90),
        ambient_brightness: 440.0,
        clear_color: Vec3::new(0.10, 0.16, 0.30),
        window_glow: 1.0,
        dapple: 0.12,
        sparkle: 0.22,
    },
];

/// Amostra a curva do dia em `minutes` (minutos de jogo; qualquer valor, é tomado módulo 1440).
///
/// O relógio do jogo vai de 360 (06:00) a 1560 (02:00 do dia seguinte); `rem_euclid(1440.0)`
/// leva 1440–1560 para 0–120, a madrugada.
///
/// Algoritmo (O(8) por chamada, uma vez por quadro):
///
/// ```text
/// m = minutes mod 1440
/// acha o par (a, b) de keyframes vizinhos com a.minutes <= m <= b.minutes
///   (depois do último keyframe, b é o primeiro, tratado como 1440)
/// t = (m - a.minutes) / (b.minutes - a.minutes)      ∈ [0, 1]
/// s = t² · (3 - 2t)                                   (smoothstep)
/// cada campo = a + (b - a) · s
/// ```
///
/// Por que *smoothstep* e não interpolação linear: a derivada de `s` é `6t(1 - t)`, zero nas
/// duas pontas. Assim a velocidade de mudança da luz cai a zero ao chegar em cada keyframe e
/// recomeça suavemente: não há "quina" visível na passagem de um trecho para o outro (com
/// `lerp` puro, a luz mudaria de ritmo de repente em cada keyframe).
///
/// Detalhes: as cores são interpoladas nos valores sRGB guardados (não em RGB linear); a
/// direção do sol é interpolada linearmente e renormalizada (*nlerp*, uma aproximação barata
/// da interpolação esférica, boa para ângulos pequenos entre keyframes). `span.max(1.0)` evita
/// divisão por zero. O `KEYFRAMES[4]` (meio-dia) final só é alcançado se nenhum trecho servir,
/// o que na prática só acontece com `minutes` NaN.
fn sample_keyframe(minutes: f32) -> TimeKeyframe {
    let m = minutes.rem_euclid(1440.0);
    let len = KEYFRAMES.len();
    for i in 0..len {
        let a = KEYFRAMES[i];
        let b = KEYFRAMES[(i + 1) % len];
        // O trecho final (20:00 → 00:00) termina em 1440, não em 0.
        let b_min = if i + 1 == len { 1440.0 } else { b.minutes };
        if m >= a.minutes && m <= b_min {
            let span = (b_min - a.minutes).max(1.0);
            let t = ((m - a.minutes) / span).clamp(0.0, 1.0);
            // Smoothstep: transições sedosas, sem mudança brusca de ritmo nos keyframes.
            let s = t * t * (3.0 - 2.0 * t);
            return TimeKeyframe {
                minutes: m,
                sun_color: a.sun_color.lerp(b.sun_color, s),
                sun_illuminance: a.sun_illuminance + (b.sun_illuminance - a.sun_illuminance) * s,
                sun_dir: a.sun_dir.lerp(b.sun_dir, s).normalize_or_zero(),
                ambient_color: a.ambient_color.lerp(b.ambient_color, s),
                ambient_brightness: a.ambient_brightness
                    + (b.ambient_brightness - a.ambient_brightness) * s,
                clear_color: a.clear_color.lerp(b.clear_color, s),
                window_glow: a.window_glow + (b.window_glow - a.window_glow) * s,
                dapple: a.dapple + (b.dapple - a.dapple) * s,
                sparkle: a.sparkle + (b.sparkle - a.sparkle) * s,
            };
        }
    }
    KEYFRAMES[4]
}

/// Configuração das cascatas de sombra do sol para o perfil gráfico.
///
/// *Cascaded shadow maps*: a profundidade vista pela câmera é dividida em faixas, cada uma com
/// o seu mapa de sombra; a faixa mais próxima ganha mais resolução por unidade de mundo. As
/// distâncias são em unidades de mundo a partir da câmera, que fica a 40 unidades do ponto
/// focado (`actors::CAMERA_DIST`), então o chão visível cai dentro desta faixa:
///
/// * `num_cascades`: 3 no desktop, 2 na web (`GraphicsProfile::shadow_cascades`);
/// * `minimum_distance: 16`: mais perto que isso não há sombra (não há nada tão perto da
///   câmera na prática), o que concentra a resolução onde a cena está;
/// * `maximum_distance: 58`: mais longe que isso não há sombra;
/// * `first_cascade_far_bound: 39`: onde termina a primeira cascata;
/// * `overlap_proportion: 0.2`: 20% de sobreposição entre cascatas, para a troca não aparecer.
pub fn build_cascade_config(profile: GraphicsProfile) -> bevy::light::CascadeShadowConfig {
    CascadeShadowConfigBuilder {
        num_cascades: profile.shadow_cascades(),
        minimum_distance: 16.0,
        maximum_distance: 58.0,
        first_cascade_far_bound: 39.0,
        overlap_proportion: 0.2,
    }
    .build()
}

/// Cria a iluminação inicial: recursos de sombra, luz ambiente, cor do céu e a entidade do sol.
///
/// Chamada uma vez no `Startup` por `setup_materials` (`main.rs`), recebendo os `Commands`
/// dele. Os valores iniciais são os do meio-dia; `update_lighting` os substitui já no primeiro
/// quadro. Efeitos colaterais (aplicados quando os `Commands` rodam):
///
/// * `DirectionalLightShadowMap`: resolução, em texels, de cada mapa de sombra (2048 no
///   desktop, 1024 na web);
/// * `GlobalAmbientLight` e `ClearColor` (o céu);
/// * uma entidade com `SunLight`, `DirectionalLight` com sombras, a configuração de cascatas e
///   um `Transform` cuja rotação aponta a luz. Para uma luz direcional só a rotação importa.
///
/// `shadow_depth_bias` e `shadow_normal_bias` empurram a comparação de profundidade um pouco
/// para longe da superfície, evitando o "acne" de sombra (listras de uma superfície sombreando a
/// si mesma); valores altos demais descolam a sombra do objeto.
pub fn spawn_lighting(commands: &mut Commands, profile: GraphicsProfile) {
    commands.insert_resource(DirectionalLightShadowMap {
        size: profile.shadow_map_size(),
    });
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.70, 0.85, 1.00),
        brightness: 920.0,
        affects_lightmapped_meshes: true,
    });
    commands.insert_resource(ClearColor(Color::srgb(0.52, 0.78, 0.97)));

    commands.spawn((
        SunLight,
        DirectionalLight {
            color: Color::srgb(1.0, 0.985, 0.95),
            illuminance: 13_000.0,
            shadow_maps_enabled: true,
            shadow_depth_bias: 0.015,
            shadow_normal_bias: 0.55,
            ..Default::default()
        },
        build_cascade_config(profile),
        Transform::from_xyz(0.0, 25.0, 0.0).looking_to(Vec3::new(-0.24, -0.90, -0.38), Vec3::Y),
    ));
}

/// Últimos valores enviados aos materiais compartilhados: eles só são alterados quando esta
/// chave muda.
///
/// Alterar um material via `Assets::get_mut` marca o asset como modificado e o Bevy o prepara
/// de novo para a GPU; fazer isso a cada quadro seria desperdício. Por isso a iluminação
/// quantiza o estado numa chave e só toca nos materiais quando a chave muda.
#[derive(Resource, Default)]
pub struct LightingState {
    /// `(tipo de cena, minutos de jogo / 2 truncado, chuva, contador de trocas de cena)`.
    ///
    /// O segundo termo muda a cada 2 minutos de jogo (≈ 0,29 s reais, a 7 minutos de jogo por
    /// segundo); o último força a atualização logo depois de cada troca de cena, cujos
    /// materiais de terreno podem ser novos.
    material_key: Option<(u8, i32, u8, usize)>,
}

/// Converte um `Vec3` de componentes sRGB (0..1) em `Color`.
fn rgb(v: Vec3) -> Color {
    Color::srgb(v.x, v.y, v.z)
}

/// Aplica a iluminação do quadro: dia/noite, clima e perfil da cena (exterior, interior, mina).
///
/// Sistema de `Update`, no grupo de apresentação da cadeia (depois de `manage_scene`, para já
/// ver as luzes e materiais da cena nova). Parâmetros do Bevy usados: `Res`/`ResMut` para
/// recursos; `Query<(&mut DirectionalLight, &mut Transform), With<SunLight>>` para "o
/// componente de luz e o transform das entidades que também têm `SunLight`" (o filtro `With`
/// restringe sem dar acesso ao componente); `ResMut<Assets<T>>` para alterar materiais.
///
/// Algoritmo:
///
/// ```text
/// 1. kf = sample_keyframe(hora); com chuva ao ar livre, puxa as cores para um cinza-azulado
///    e reduz sol (×0,55), manchas de sol (×0,3) e brilho da água (×0,4)
/// 2. night = kf.window_glow (0 de dia, 1 à noite); aplica o color grading de `grade`
/// 3. escolhe sol/ambiente/céu pelo tipo de cena (interiores e mina usam valores próprios)
/// 4. atualiza o sol (cor, lux, sombras, direção)
/// 5. atualiza luz ambiente e céu
/// 6. escala as luzes noturnas pelo fator `lamp`
/// 7. se a chave quantizada mudou: atualiza janelas, lanternas, terreno e água
/// ```
///
/// Detecção de mudança: no Bevy, escrever num componente através de `Mut`/`ResMut` o marca como
/// "alterado", o que pode disparar trabalho em outros sistemas. Por isso o color grading, o
/// `Transform` do sol, a flag de sombras e as intensidades das luzes só são escritos quando o
/// valor novo difere do atual. Luz ambiente e céu são escritos todo quadro (barato).
#[allow(clippy::too_many_arguments)]
pub fn update_lighting(
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    profile: Res<GraphicsProfile>,
    mut state: ResMut<LightingState>,
    mut sun_q: Query<(&mut DirectionalLight, &mut Transform), With<SunLight>>,
    mut night_lights: Query<(&mut PointLight, &CozyNightPointLight)>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear_color: ResMut<ClearColor>,
    shared: Res<SharedMaterials>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut terrain_mats: ResMut<Assets<TerrainMaterial>>,
    mut water_mats: ResMut<Assets<WaterMaterial>>,
    mut grading_q: Query<&mut ColorGrading>,
) {
    let game = &sim.game;
    // Antes da primeira cena existir, usa o perfil de exterior.
    let kind = active.lighting.unwrap_or(LightingKind::Outdoor);
    let mut kf = sample_keyframe(game.minutes);
    let rain = game.weather == Weather::Rainy && kind == LightingKind::Outdoor;
    if rain {
        // Nublado, mas ainda aconchegante e legível: sol mais fraco, céu cinza-azulado mais
        // frio. `lerp(c, k)` aproxima a cor de `c` em uma fração `k`.
        kf.sun_illuminance *= 0.55;
        kf.sun_color = kf.sun_color.lerp(Vec3::new(0.80, 0.86, 0.95), 0.5);
        kf.ambient_color = kf.ambient_color.lerp(Vec3::new(0.72, 0.78, 0.88), 0.45);
        kf.clear_color = kf.clear_color.lerp(Vec3::new(0.52, 0.58, 0.66), 0.55);
        kf.dapple *= 0.3;
        kf.sparkle *= 0.4;
    }
    // Fator de noite, 0 (dia pleno) a 1 (noite), reaproveitado do brilho das janelas.
    let night = kf.window_glow;
    let want = grade(kind, game.minutes, night, game.season, rain);
    for mut g in &mut grading_q {
        if *g != want {
            *g = want.clone();
        }
    }

    // Lux do sol, cor do sol, sombras ligadas, cor e brilho do ambiente, cor do céu.
    let (sun_lux, sun_col, sun_shadows, amb_col, amb_bright, clear) = match kind {
        LightingKind::Outdoor => (
            kf.sun_illuminance,
            kf.sun_color,
            true,
            kf.ambient_color,
            kf.ambient_brightness,
            kf.clear_color,
        ),
        LightingKind::Interior => {
            // Luz do dia suave pelas janelas durante o dia, luz quente de lampião à noite:
            // sol de 3000 lux (dia) a 400 lux (noite), sem sombras; ambiente quente que puxa
            // para lilás à noite; o "céu" é um marrom escuro (o que fica fora do cômodo).
            let day = 1.0 - night;
            (
                2_600.0 * day + 400.0,
                Vec3::new(1.0, 0.95, 0.86),
                false,
                Vec3::new(1.0, 0.90, 0.78).lerp(Vec3::new(0.86, 0.80, 0.92), night * 0.4),
                620.0 + 180.0 * day,
                Vec3::new(0.10, 0.08, 0.07),
            )
        }
        // Luz de trabalho neutra e razoavelmente forte, para cada bioma manter a própria paleta
        // (musgo, âmbar, azul, violeta); tochas e a lanterna acrescentam as poças de luz quente.
        LightingKind::Mine => (
            1_300.0,
            Vec3::new(1.0, 0.94, 0.86),
            false,
            Vec3::new(0.88, 0.88, 0.92),
            540.0,
            Vec3::new(0.02, 0.02, 0.03),
        ),
    };

    if let Ok((mut light, mut tf)) = sun_q.single_mut() {
        light.color = rgb(sun_col);
        light.illuminance = sun_lux;
        // Perfis sem cascatas nunca ligam sombras.
        let shadows = sun_shadows && profile.shadow_cascades() > 0;
        if light.shadow_maps_enabled != shadows {
            light.shadow_maps_enabled = shadows;
        }
        // Ao ar livre a direção vem da curva; em interiores e na mina (ou se a direção degenerou
        // em zero), uma direção fixa vinda de cima.
        let dir = if kind == LightingKind::Outdoor && kf.sun_dir.length_squared() > 0.001 {
            kf.sun_dir
        } else {
            Vec3::new(-0.3, -0.9, -0.3).normalize()
        };
        // `looking_to(dir, Y)` gira a entidade para que a sua frente (-Z local, para onde uma
        // luz direcional ilumina) aponte em `dir`. A posição não afeta uma luz direcional.
        let want = Transform::from_xyz(22.0, 25.0, 16.0).looking_to(dir, Vec3::Y);
        if *tf != want {
            *tf = want;
        }
    }
    ambient.color = rgb(amb_col);
    ambient.brightness = amb_bright;
    clear_color.0 = rgb(clear);

    // As lâmpadas seguem o anoitecer ao ar livre e em interiores (que ficam com 35% mesmo de
    // dia); as luzes da mina estão sempre acesas. `lamp` vai de 0 a 1.
    let lamp = match kind {
        LightingKind::Outdoor => night,
        LightingKind::Interior => 0.35 + night * 0.65,
        LightingKind::Mine => 1.0,
    };
    for (mut pt, cfg) in &mut night_lights {
        let want = cfg.max_intensity * lamp;
        // Tolerância de 1 lúmen para não marcar a luz como alterada por diferenças ínfimas.
        if (pt.intensity - want).abs() > 1.0 {
            pt.intensity = want;
        }
    }

    // Materiais compartilhados: só quando o estado quantizado muda (nada de reenviar materiais
    // para a GPU a cada quadro).
    let key = (
        kind as u8,
        (game.minutes / 2.0) as i32,
        rain as u8,
        active.transitions as usize,
    );
    if state.material_key == Some(key) {
        return;
    }
    state.material_key = Some(key);
    if let Some(mut m) = std_mats.get_mut(&shared.window_glow) {
        // Janelas vistas de fora: azul-claro (reflexo do céu) de dia, âmbar à noite. O emissivo
        // (luz própria, em RGB linear, somada à cor iluminada) cresce com o brilho e tem a
        // proporção 1 : 0,68 : 0,28, um laranja quente.
        let glow = if kind == LightingKind::Outdoor {
            night
        } else {
            lamp
        };
        let c = Vec3::new(0.58, 0.78, 0.94).lerp(Vec3::new(1.00, 0.84, 0.54), glow);
        m.base_color = rgb(c);
        let e = glow * 4.2;
        m.emissive = LinearRgba::rgb(e, e * 0.68, e * 0.28);
    }
    if let Some(mut m) = std_mats.get_mut(&shared.lantern_glow) {
        // Lanternas: um brilho mínimo de 0,25 mesmo de dia, até 5,45 com as lâmpadas acesas.
        let e = 0.25 + lamp * 5.2;
        m.emissive = LinearRgba::rgb(e, e * 0.72, e * 0.30);
    }
    if let Some(mut m) = std_mats.get_mut(&shared.window_indoor) {
        // Janelas vistas de dentro: céu claro de dia, azul profundo à noite.
        let day = 1.0 - night;
        let c = Vec3::new(0.16, 0.20, 0.36).lerp(Vec3::new(0.86, 0.95, 1.0), day);
        m.base_color = rgb(c);
        m.emissive = LinearRgba::rgb(0.25 + 1.15 * day, 0.30 + 1.30 * day, 0.55 + 1.25 * day);
    }
    // Todos os `TerrainMaterial` existentes, inclusive os das cenas guardadas no cache.
    for (_, m) in terrain_mats.iter_mut() {
        m.extension.params.dapple_strength = kf.dapple;
        m.extension.params.sun_warmth = 1.0 - night * 0.5;
    }
    if let Some(mut w) = water_mats.get_mut(&shared.water) {
        w.extension.params.sparkle_intensity = kf.sparkle;
    }
}

/// Color grading suave por cima dos keyframes: horas douradas mais quentes, noite fria e um
/// pouco mais calma, a temperatura de cada estação e um dia de chuva mais apagado e frio.
///
/// Os valores ficam pequenos de propósito (sem sépia, sem pretos esmagados); as cores continuam
/// legíveis o tempo todo. `minutes` em minutos de jogo; `night` é o fator de noite 0..1.
///
/// Matemática da "hora dourada": duas funções-tenda (triângulos) e o máximo entre elas.
///
/// ```text
/// manhã = max(0, 1 - |m - 390| / 70)     pico 1 às 06:30, zero às 05:20 e às 07:40
/// tarde = max(0, 1 - |m - 1080| / 80)    pico 1 às 18:00, zero às 16:40 e às 19:20
/// golden = max(manhã, tarde)
/// ```
///
/// Ao ar livre: `temperature += 0,045 · golden` (positivo esquenta o balanço de branco),
/// `post_saturation` (saturação aplicada depois do tonemapping) ganha `0,04 · golden` e perde
/// `0,05 · night`; cada estação soma um pequeno desvio de temperatura/saturação (inverno mais
/// frio e menos saturado, outono mais quente); chuva esfria, tira saturação e contraste.
/// Interiores ficam levemente quentes; a mina, um pouco mais saturada e contrastada. À noite as
/// sombras sobem um pouco (`shadows.lift`) para o escuro continuar legível.
fn grade(kind: LightingKind, minutes: f32, night: f32, season: Season, rain: bool) -> ColorGrading {
    let mut g = ColorGrading::default();
    let m = minutes.rem_euclid(1440.0);
    // Horas douradas com pico perto das 06:30 e das 18:00 (ver a fórmula acima).
    let golden = (1.0 - ((m - 390.0) / 70.0).abs())
        .max(0.0)
        .max((1.0 - ((m - 1080.0) / 80.0).abs()).max(0.0));
    // Valores de partida: temperatura neutra, saturação +5%, contraste dos meios-tons +3%.
    let (mut temp, mut sat, mut contrast) = (0.0f32, 1.05f32, 1.03f32);
    match kind {
        LightingKind::Outdoor => {
            // A paleta da noite já é azul nos keyframes: aqui só se acalma a saturação.
            temp += golden * 0.045;
            sat += golden * 0.04 - night * 0.05;
            // (desvio de temperatura, desvio de saturação) da estação.
            let (st, ss) = match season {
                Season::Primavera => (0.0, 0.02),
                Season::Verao => (0.008, 0.03),
                Season::Outono => (0.015, 0.0),
                Season::Inverno => (-0.015, -0.06),
            };
            temp += st;
            sat += ss;
            if rain {
                temp -= 0.012;
                sat -= 0.12;
                contrast -= 0.03;
            }
        }
        LightingKind::Interior => {
            temp += 0.012 + night * 0.01;
        }
        LightingKind::Mine => {
            sat += 0.03;
            contrast += 0.02;
        }
    }
    g.global.temperature = temp;
    g.global.post_saturation = sat;
    g.midtones.contrast = contrast;
    // Levanta um pouco as sombras à noite para o escuro continuar legível.
    g.shadows.lift = night * 0.008;
    g
}

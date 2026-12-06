//! Partículas de estação e de clima em volta da câmera: pétalas caindo na primavera, penugem de
//! dente-de-leão subindo nos dias de verão, folhas rodopiando no outono, flocos no inverno e
//! respingos de chuva no chão.
//!
//! Técnica: um *pool* fixo de entidades é criado uma vez (`setup_ambience`, no `Startup`) e,
//! a cada quadro, `update_ambience` recalcula a posição de cada uma **analiticamente** (uma
//! fórmula do tempo `t` e de uma semente por entidade), sem criar nem destruir entidades e sem
//! alocar memória. As posições são ancoradas no mundo e "dobradas" (`wrap`) numa janela em volta
//! do foco da câmera: quando o jogador anda, as partículas não deslizam junto com ele; as que
//! saem por uma borda reaparecem pela borda oposta.
//!
//! Onde fica: apresentação pura (ECS). Lê `SimResource` (estação, clima, hora) e a cena ativa,
//! mas nunca altera a simulação. Só há partículas em cenas de iluminação `Outdoor`.

use bevy::{light::NotShadowCaster, prelude::*, render::render_resource::Face};
use fazendinha_wasm::types::{Season, Weather};

use crate::{
    actors::MainCamera,
    materials::GraphicsProfile,
    scene::{ActiveScene, LightingKind},
    sim::SimResource,
};

/// Marca uma entidade do pool de partículas ambientes e guarda o seu índice.
///
/// É um `Component`: um dado anexado a uma entidade (como um componente de um GameObject no
/// Unity, mas sem comportamento próprio; quem age são os sistemas que consultam o componente).
#[derive(Component)]
pub struct Mote {
    /// Índice no pool, `0..pool`. Define a semente da animação e se a entidade está ativa no
    /// modo atual (só os índices `< Mode::count` aparecem).
    slot: usize,
}

/// Qual efeito ambiente está ativo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    /// Nenhuma partícula (interiores, mina, noite de verão).
    None,
    /// Pétalas rosadas caindo (primavera).
    Petals,
    /// Penugem branca subindo devagar (dias de verão).
    Fluff,
    /// Folhas alaranjadas caindo e girando (outono).
    Leaves,
    /// Flocos de neve caindo (inverno).
    Snow,
    /// Anéis de respingo crescendo no chão (chuva, em qualquer estação).
    Splashes,
}

impl Mode {
    /// Quantas entradas do pool este modo usa (as demais ficam ocultas), limitado ao tamanho
    /// `pool`. No perfil web o pool tem 70 entidades, então neve (90) e chuva (110) usam 70.
    fn count(self, pool: usize) -> usize {
        let n = match self {
            Mode::None => 0,
            Mode::Petals => 46,
            Mode::Fluff => 30,
            Mode::Leaves => 64,
            Mode::Snow => 90,
            Mode::Splashes => 110,
        };
        n.min(pool)
    }
}

/// Malhas e materiais compartilhados por todo o pool, criados uma vez em `setup_ambience`.
///
/// Guardar `Handle`s num `Resource` permite trocar a aparência de uma partícula só trocando o
/// `Handle` do componente (`Mesh3d`/`MeshMaterial3d`), sem criar assets novos.
#[derive(Resource)]
pub struct AmbienceAssets {
    /// Folha em losango no plano `XZ` (≈ 0,1 × 0,155 unidade de mundo).
    leaf: Handle<Mesh>,
    /// Pétala, o mesmo losango em tamanho menor.
    petal: Handle<Mesh>,
    /// Esfera pequena (raio 0,05) usada para neve e penugem.
    flake: Handle<Mesh>,
    /// Anel (raio interno 0,11, externo 0,15) deitado no chão, para respingos.
    ring: Handle<Mesh>,
    /// Três tons de folha de outono (laranja, vermelho, amarelo); escolhidos por `slot % 3`.
    leaf_mats: [Handle<StandardMaterial>; 3],
    /// Dois tons de pétala (rosa e quase branco); escolhidos por `slot % 2`.
    petal_mats: [Handle<StandardMaterial>; 2],
    /// Penugem translúcida e sem iluminação (`unlit`).
    fluff_mat: Handle<StandardMaterial>,
    /// Neve branca com um leve brilho próprio (emissivo) para ler bem à noite.
    snow_mat: Handle<StandardMaterial>,
    /// Respingo azulado translúcido e sem iluminação.
    splash_mat: Handle<StandardMaterial>,
    /// Número de entidades no pool (70 no perfil web, 110 no desktop).
    pool: usize,
}

/// Lembra o último modo aplicado, para só trocar malhas/materiais quando o modo muda.
#[derive(Resource, Default)]
pub struct AmbienceState {
    /// `None` antes do primeiro quadro (força a primeira troca).
    mode: Option<Mode>,
}

/// Pseudoaleatório determinístico em `[0, 1)` a partir de um número.
///
/// É o clássico "hash de seno" de shaders: `fract(sin(n · 12,9898) · 43758,547)`. O seno
/// multiplicado por um número grande faz pequenas mudanças em `n` virarem mudanças enormes na
/// parte fracionária, o que parece ruído. `fract` em Rust preserva o sinal (pode dar `-0,3`),
/// por isso o `abs`. Não é um RNG de qualidade, mas é barato, sem estado e repetível: a mesma
/// semente dá sempre o mesmo resultado, quadro após quadro.
fn hash(n: f32) -> f32 {
    ((n * 12.9898).sin() * 43_758.547).fract().abs()
}

/// Dobra a coordenada de mundo `v` para dentro de uma janela de largura `span` centrada em
/// `centre` (tudo em unidades de mundo):
///
/// ```text
/// wrap(v) = centre + ((v - centre + span/2) mod span) - span/2
///         ∈ [centre - span/2, centre + span/2)
/// ```
///
/// `rem_euclid` é o módulo sempre não negativo. Como o resultado só depende de `v` módulo
/// `span`, uma partícula fica parada no mundo enquanto a janela anda com a câmera; quando sai
/// por um lado da janela, reaparece no lado oposto.
fn wrap(v: f32, centre: f32, span: f32) -> f32 {
    centre + (v - centre + span * 0.5).rem_euclid(span) - span * 0.5
}

/// Cria as malhas e materiais das partículas e o pool de entidades ocultas.
///
/// Sistema de `Startup` (roda uma vez, na cadeia de inicialização de `main.rs`). `Assets<Mesh>`
/// e `Assets<StandardMaterial>` são as coleções de assets do Bevy: `add` guarda o valor e
/// devolve um `Handle`. Cada entidade nasce com a malha de folha, `Visibility::Hidden` e
/// `NotShadowCaster` (partículas não projetam sombra: o passe de sombra fica mais barato e não
/// aparecem sombras piscando). Insere o recurso `AmbienceAssets` via `Commands` (aplicado no fim
/// do sistema). O tamanho do pool depende do perfil gráfico (`GraphicsProfile`).
pub fn setup_ambience(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    profile: Res<GraphicsProfile>,
) {
    let leaf_mesh = {
        // Uma folha pontuda (losango) deitada no plano XZ: 4 vértices, 2 triângulos. A ordem
        // dos índices (0,2,1) e (0,3,2) faz a face apontar para +Y (anti-horário visto de cima),
        // e a normal declarada também é +Y.
        let mut m = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        );
        let p = vec![
            [0.0, 0.0, -0.085],
            [0.05, 0.0, 0.0],
            [0.0, 0.0, 0.07],
            [-0.05, 0.0, 0.0],
        ];
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4]);
        m.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]],
        );
        m.insert_indices(bevy::mesh::Indices::U32(vec![0, 2, 1, 0, 3, 2]));
        m
    };
    let petal_mesh = {
        // Mesmo losango da folha, menor e mais arredondado.
        let mut m = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        );
        let p = vec![
            [0.0, 0.0, -0.045],
            [0.035, 0.0, 0.0],
            [0.0, 0.0, 0.04],
            [-0.035, 0.0, 0.0],
        ];
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4]);
        m.insert_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]],
        );
        m.insert_indices(bevy::mesh::Indices::U32(vec![0, 2, 1, 0, 3, 2]));
        m
    };
    let leaf = meshes.add(leaf_mesh);
    let petal = meshes.add(petal_mesh);
    // Icosfera de 1 subdivisão: poucas faces, suficiente para um ponto de neve.
    let flake = meshes.add(Sphere::new(0.05).mesh().ico(1).unwrap());
    // `Annulus` nasce no plano XY olhando para +Z; girar -90° em X o deita no chão com a face
    // para +Y: (x, y, z) → (x, z, -y).
    let ring = meshes.add(
        Mesh::from(Annulus::new(0.11, 0.15))
            .rotated_by(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
    );
    // Material visível dos dois lados (folhas e pétalas giram e mostram o verso).
    let two_sided = |c: Color| StandardMaterial {
        base_color: c,
        double_sided: true,
        cull_mode: None,
        perceptual_roughness: 0.8,
        ..Default::default()
    };
    let leaf_mats = [
        mats.add(two_sided(Color::srgb(0.88, 0.42, 0.14))),
        mats.add(two_sided(Color::srgb(0.78, 0.22, 0.12))),
        mats.add(two_sided(Color::srgb(0.95, 0.70, 0.22))),
    ];
    let petal_mats = [
        mats.add(two_sided(Color::srgb(1.0, 0.78, 0.86))),
        mats.add(two_sided(Color::srgb(1.0, 0.92, 0.95))),
    ];
    let fluff_mat = mats.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 0.96, 0.85),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..Default::default()
    });
    let snow_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.97, 0.98, 1.0),
        emissive: LinearRgba::rgb(0.25, 0.27, 0.32),
        ..Default::default()
    });
    let splash_mat = mats.add(StandardMaterial {
        base_color: Color::srgba(0.86, 0.93, 1.0, 0.55),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: Some(Face::Back),
        ..Default::default()
    });
    let pool = if *profile == GraphicsProfile::Web {
        70
    } else {
        110
    };
    for slot in 0..pool {
        commands.spawn((
            Name::new("AmbientMote"),
            Mote { slot },
            Mesh3d(leaf.clone()),
            MeshMaterial3d(leaf_mats[0].clone()),
            NotShadowCaster,
            Transform::IDENTITY,
            Visibility::Hidden,
        ));
    }
    commands.insert_resource(AmbienceAssets {
        leaf,
        petal,
        flake,
        ring,
        leaf_mats,
        petal_mats,
        fluff_mat,
        snow_mat,
        splash_mat,
        pool,
    });
}

/// Escolhe o efeito ambiente a partir da cena, do clima, da estação e da hora.
///
/// Regras, em ordem: fora de cena `Outdoor` → nada; chuva → respingos (em qualquer estação);
/// primavera → pétalas; verão → penugem só de dia (06:00 a 18:30, `360..1110` minutos de jogo,
/// com a hora tomada módulo 1440); outono → folhas; inverno → neve.
fn pick_mode(sim: &SimResource, active: &ActiveScene) -> Mode {
    if active.lighting != Some(LightingKind::Outdoor) {
        return Mode::None;
    }
    let g = &sim.game;
    if g.weather == Weather::Rainy {
        return Mode::Splashes;
    }
    let day = (360.0..1110.0).contains(&g.minutes.rem_euclid(1440.0));
    match g.season {
        Season::Primavera => Mode::Petals,
        Season::Verao if day => Mode::Fluff,
        Season::Verao => Mode::None,
        Season::Outono => Mode::Leaves,
        Season::Inverno => Mode::Snow,
    }
}

/// Anima o pool de partículas: escolhe o modo, troca malhas quando ele muda e posiciona cada
/// entidade ativa por uma fórmula fechada do tempo.
///
/// Sistema de `Update`, na cadeia de apresentação (depois da câmera e da iluminação). Usa uma
/// `Query`, a forma de um sistema percorrer entidades que têm certos componentes: aqui, todas
/// as que têm `Mote`, com acesso mutável a `Transform`, `Visibility`, malha e material.
/// `Option<Res<AmbienceAssets>>` deixa o sistema rodar mesmo se o recurso ainda não existir.
///
/// Custo: O(pool) por quadro (no máximo 110 entidades), sem alocação. Malha e material só são
/// trocados no quadro em que o modo muda; `Visibility` só é escrita quando muda, para não
/// marcar o componente como alterado à toa (detecção de mudança do Bevy).
///
/// Animação de cada partícula (todas as distâncias em unidades de mundo, tempo em segundos):
///
/// ```text
/// seed  = slot · 0,618034 + 0,37        (razão áurea: espalha as sementes sem repetir padrão)
/// cyc   = t / period + hash(seed)        (cada partícula começa numa fase diferente)
/// n     = floor(cyc)   (número do ciclo)   phase = cyc - n ∈ [0, 1)
/// base  = (hash(seed·3,1 + n·1,7), hash(seed·5,3 + n·2,3)) · 200   (ponto novo a cada ciclo)
/// pos   = wrap(base + deriva + balanço, foco da câmera, janela)
/// ```
///
/// * Folhas, pétalas, neve: caem de `top` até o chão nos primeiros 92% do ciclo
///   (`fall = min(phase, 0,92) / 0,92`, `y = top · (1 - fall)`), derivando para leste
///   `drift · fall · period · 0,3` e balançando com senos de amplitude `sway`. Folhas e pétalas
///   ficam "pousadas" nos últimos 8% e encolhem até 10% do tamanho; a neve não gira.
/// * Penugem: sobe de `y = 0,4` a `3,0` ao longo do ciclo de 12 s, com entrada e saída suaves
///   na escala (`fade` é um trapézio que sobe no primeiro sexto do ciclo e desce no último).
/// * Respingos: ciclo curto (0,55–0,85 s); o anel cresce de 0,35 a ≈ 1,33 em 70% do ciclo e
///   some (escala zero) no resto. A escala em `Z` é 0,8 da de `X`, um anel levemente achatado.
#[allow(clippy::type_complexity)]
pub fn update_ambience(
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    assets: Option<Res<AmbienceAssets>>,
    mut state: ResMut<AmbienceState>,
    time: Res<Time>,
    cam_q: Query<&MainCamera>,
    mut q: Query<(
        &Mote,
        &mut Transform,
        &mut Visibility,
        &mut Mesh3d,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let Some(assets) = assets else { return };
    let mode = pick_mode(&sim, &active);
    // Verdadeiro só no quadro em que o modo muda: é quando malhas e materiais são trocados.
    let changed = state.mode != Some(mode);
    state.mode = Some(mode);
    let active_n = mode.count(assets.pool);
    // Ponto do chão para onde a câmera olha (unidades de mundo).
    let focus = cam_q.single().map(|c| c.focus).unwrap_or(Vec3::ZERO);
    // Segundos reais desde o início do app: o "relógio" de todas as fórmulas.
    let t = time.elapsed_secs();
    // Janela de chão visível em volta do foco no zoom padrão: `span_x` (leste–oeste) e `span_z`
    // (norte–sul), deslocada `back` unidades para o norte. Com a câmera inclinada, cada unidade
    // de profundidade no chão ocupa menos altura na tela do que uma unidade de largura.
    let (span_x, span_z, back) = (28.0, 24.0, -2.0);
    for (m, mut tf, mut vis, mut mesh, mut mat) in &mut q {
        let i = m.slot;
        if i >= active_n {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        }
        if changed {
            let (me, ma) = match mode {
                Mode::Leaves => (assets.leaf.clone(), assets.leaf_mats[i % 3].clone()),
                Mode::Petals => (assets.petal.clone(), assets.petal_mats[i % 2].clone()),
                Mode::Fluff => (assets.flake.clone(), assets.fluff_mat.clone()),
                Mode::Snow => (assets.flake.clone(), assets.snow_mat.clone()),
                Mode::Splashes => (assets.ring.clone(), assets.splash_mat.clone()),
                // Inalcançável na prática: com `Mode::None`, `active_n` é 0 e todos os
                // índices já saíram pelo `continue` acima.
                Mode::None => continue,
            };
            mesh.0 = me;
            mat.0 = ma;
        }
        if *vis != Visibility::Visible {
            *vis = Visibility::Visible;
        }
        let seed = i as f32 * 0.618_034 + 0.37;
        match mode {
            Mode::Leaves | Mode::Petals | Mode::Snow => {
                // period: segundos por queda; top: altura inicial; drift: deriva para leste;
                // sway: amplitude do balanço lateral (todas em unidades de mundo).
                let (period, top, drift, sway) = match mode {
                    Mode::Leaves => (7.5, 6.5, 1.6, 0.55),
                    Mode::Petals => (9.0, 6.0, 2.2, 0.35),
                    _ => (10.0, 7.5, 0.9, 0.25),
                };
                let cyc = t / period + hash(seed);
                let n = cyc.floor();
                let phase = cyc - n;
                // Um ponto novo a cada ciclo, para o padrão nunca se repetir de forma visível.
                let bx = hash(seed * 3.1 + n * 1.7) * 200.0;
                let bz = hash(seed * 5.3 + n * 2.3) * 200.0;
                // 0 no topo, 1 ao tocar o chão (alcançado em 92% do ciclo).
                let fall = phase.min(0.92) / 0.92;
                let x = bx + drift * fall * period * 0.3 + (t * 1.3 + seed * 6.0).sin() * sway;
                let z = bz + (t * 0.9 + seed * 4.0).cos() * sway * 0.6;
                // Nunca abaixo de 0,02, para não afundar no chão.
                let y = (top * (1.0 - fall)).max(0.02);
                tf.translation =
                    Vec3::new(wrap(x, focus.x, span_x), y, wrap(z, focus.z + back, span_z));
                if mode == Mode::Snow {
                    tf.rotation = Quat::IDENTITY;
                    tf.scale = Vec3::splat(0.8 + hash(seed * 7.0) * 0.6);
                } else if phase >= 0.92 {
                    // Pousada no chão por um instante antes da próxima queda: escala vai de 1,5
                    // a 0,15 ao longo dos últimos 8% do ciclo.
                    tf.rotation = Quat::from_rotation_y(seed * 9.0);
                    tf.scale = Vec3::splat(1.5 * (1.0 - (phase - 0.92) / 0.08 * 0.9));
                } else {
                    // Rodopio: ângulos de Euler oscilando com velocidades diferentes por
                    // partícula (1,8 a 3,2 rad/s).
                    let spin = t * (1.8 + hash(seed) * 1.4) + seed * 10.0;
                    tf.rotation = Quat::from_euler(
                        EulerRot::XYZ,
                        spin.sin() * 1.1,
                        spin * 0.6,
                        (spin * 0.8).cos() * 0.9,
                    );
                    tf.scale = Vec3::splat(if mode == Mode::Leaves { 1.6 } else { 1.45 });
                }
            }
            Mode::Fluff => {
                let period = 12.0;
                let cyc = t / period + hash(seed);
                let n = cyc.floor();
                let phase = cyc - n;
                let bx = hash(seed * 3.1 + n * 1.7) * 200.0;
                let bz = hash(seed * 5.3 + n * 2.3) * 200.0;
                // Anda 3 unidades para leste por ciclo, com balanço pequeno.
                let x = bx + phase * 3.0 + (t * 0.7 + seed * 5.0).sin() * 0.4;
                let z = bz + (t * 0.5 + seed).cos() * 0.3;
                // Sobe de 0,4 a 3,0 unidades, com uma ondulação vertical de ±0,15.
                let y = 0.4 + phase * 2.6 + (t * 1.1 + seed * 3.0).sin() * 0.15;
                tf.translation =
                    Vec3::new(wrap(x, focus.x, span_x), y, wrap(z, focus.z + back, span_z));
                // Trapézio 0 → 1 → 0: entra no primeiro sexto do ciclo e sai no último.
                let fade = (phase * 6.0).min(1.0) * ((1.0 - phase) * 6.0).min(1.0);
                tf.scale = Vec3::splat(0.55 * fade.max(0.01));
                tf.rotation = Quat::IDENTITY;
            }
            Mode::Splashes => {
                // Cada gota tem o seu período, entre 0,55 e 0,85 s.
                let period = 0.55 + hash(seed * 2.0) * 0.3;
                let cyc = t / period + hash(seed);
                let n = cyc.floor();
                let phase = cyc - n;
                let x = hash(seed * 3.1 + n * 1.7) * 200.0;
                let z = hash(seed * 5.3 + n * 2.3) * 200.0;
                // Janela 20% menor que a das partículas que caem; logo acima do chão (0,035).
                tf.translation = Vec3::new(
                    wrap(x, focus.x, span_x * 0.8),
                    0.035,
                    wrap(z, focus.z + back, span_z * 0.8),
                );
                tf.rotation = Quat::IDENTITY;
                let grow = 0.35 + phase * 1.4;
                tf.scale = if phase < 0.7 {
                    Vec3::new(grow, 1.0, grow * 0.8)
                } else {
                    Vec3::ZERO
                };
            }
            Mode::None => {}
        }
    }
}

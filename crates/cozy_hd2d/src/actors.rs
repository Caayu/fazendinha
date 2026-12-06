//! Tudo o que se mexe ou muda durante o jogo no app HD-2D: a câmera que segue o jogador, o
//! jogador (com a silhueta vista através de prédios e árvores), NPCs, animais, culturas e
//! obstáculos do campo, estruturas e decorações colocadas, ovos do galinheiro, props da mina, a
//! grama dentro do mapa, a textura de splat do terreno, a retícula de tile, a pesca e a chuva.
//!
//! # Onde fica na arquitetura
//!
//! O projeto tem três camadas: o núcleo de simulação em `src/` (crate `fazendinha_wasm`, a fonte
//! da verdade), o frontend 2D em `web/` + `src/render` e este app HD-2D em Bevy
//! (`crates/cozy_hd2d`). A arquitetura do app é híbrida: o estado do jogo é um `Game` comum
//! (Rust puro, sem ECS) guardado no `Resource` `SimResource`, e o ECS do Bevy cuida só da
//! apresentação. Os sistemas deste módulo **leem** o `Game` e mantêm as entidades 3D coerentes
//! com ele; nunca escrevem na simulação.
//!
//! `scene` constrói a parte estática de cada mapa (terreno, prédios, árvores) uma vez por troca de
//! cena e a destrói na próxima troca (tudo que tem o marcador `SceneEntity`); este módulo cuida da
//! camada dinâmica por cima dela.
//!
//! # Conceitos de Bevy usados aqui
//!
//! * `Component`: dado anexado a uma entidade. Marcadores sem campos (`PlayerSprite`, `Bobber`)
//!   servem para encontrar entidades em consultas, como uma "tag" no Unity.
//! * `Resource`: dado global único (`SpriteAssets`, `DynamicSync`), lido com `Res<T>` e escrito
//!   com `ResMut<T>` nos parâmetros de um sistema.
//! * Sistema: função comum cujos parâmetros o Bevy injeta (`Res`, `ResMut`, `Query`, `Commands`,
//!   `Time`). `main.rs` os registra em `Startup` (uma vez) ou `Update` (todo quadro).
//! * `Query<D, F>`: itera as entidades que têm os componentes `D` e passam nos filtros `F`
//!   (`With<T>`, `Without<T>`, `Or<...>`). Dois `Query` do mesmo sistema que pedem `&mut T` do
//!   mesmo componente precisam ser provadamente disjuntos, daí os `Without<...>` cruzados.
//! * `Commands`: fila de criação e remoção de entidades aplicada depois do sistema. Por isso os
//!   sistemas que criam entidades na primeira execução retornam em seguida: o `Query` só as vê
//!   no quadro seguinte.
//! * `Handle<T>`/`Assets<T>`: malhas, imagens e materiais vivem em `Assets<T>`; as entidades
//!   guardam só o `Handle`, uma referência leve.
//! * Detecção de mudança: acessar um componente por `&mut` e escrever nele o marca como
//!   alterado, e o Bevy reenvia o dado ao renderizador. Por isso o código compara antes de
//!   escrever (`if mat.0 != want { mat.0 = want; }`).
//!
//! # Padrão de atualização incremental (assinaturas)
//!
//! Reconstruir malhas todo quadro seria caro. Cada `sync_*` que gera geometria resume o dado de
//! origem numa **assinatura** de 64 bits (hash FNV-1a, ver `fnv`) e compara com a do quadro
//! anterior, guardada em `DynamicSync`:
//!
//! ```text
//! sig = FNV(dados relevantes do Game)
//! se a cena acabou de trocar ou sig != sig_guardada:
//!     destrói as entidades antigas, reconstrói a malha, cria as novas, guarda sig
//! senão:
//!     nada a fazer neste quadro
//! ```
//!
//! O custo fixo por quadro é calcular o hash (linear no número de tiles ou itens); a
//! reconstrução só acontece quando algo mudou. `sync_plots` usa uma variante por item (compara
//! cada canteiro com uma cópia) e `sync_meadow` uma variante por bloco (uma assinatura por bloco
//! de 8 x 8 tiles). Uma colisão de hash faria uma mudança passar despercebida até a próxima; com
//! 64 bits isso é improvável.
//!
//! # `ImpactGate`
//!
//! Mudanças causadas por ferramentas (solo arado, rocha quebrada, ovo recolhido, grama cortada)
//! aparecem no quadro de impacto da animação, não no clique: enquanto `ImpactGate::closed` for
//! verdadeiro, os sistemas afetados não atualizam. A simulação já mudou; a tela espera o golpe.
//!
//! # Ordem de execução
//!
//! `setup_actors` roda em `Startup`, depois de `main::setup_materials`. No `Update`, `main.rs`
//! encadeia (`.chain()`, ordem fixa) `scene::manage_scene` → `sync_player`,
//! `animator::animate_player`, `sync_reticle`, `sync_npcs`, `sync_animals`, `sync_plots`,
//! `sync_splat`, `sync_placed`, `sync_coop_eggs`, `sync_mine_props`, `sync_meadow`,
//! `sync_critters`, `sync_fishing`, `sync_weather` → `update_camera` e a iluminação.
//!
//! # Ordem sugerida de leitura
//!
//! 1. componentes e recursos (`MainCamera` até `DynamicSync`);
//! 2. `setup_actors`, o que é criado uma vez;
//! 3. câmera: `camera_transform`, `clamp_focus`, `update_camera`;
//! 4. `sync_player` e `ray_hits_box` (oclusão);
//! 5. atores com cache de quadros: `sync_npcs`, `sync_animals`;
//! 6. o padrão de assinaturas: `fnv`, `sync_splat`, `sync_placed`, `sync_coop_eggs`,
//!    `sync_mine_props`, `sync_meadow`, e a variante por canteiro `sync_plots`;
//! 7. efeitos: `sync_critters`, `sync_fishing`, `sync_weather`.

use std::collections::HashMap;

use bevy::{
    asset::uuid_handle,
    camera::{OrthographicProjection, Projection, ScalingMode},
    light::NotShadowCaster,
    prelude::*,
};
use fazendinha_wasm::tiles::{self, obstacle};
use fazendinha_wasm::{
    mine::{MINE_H, MINE_W},
    npcs::{NPCS, NPC_COUNT},
    types::{AnimalKind, CropKind, FarmPlot, FishingMode, MapId, Season, Weather, CROP_COUNT},
    world::{Game, FARM_W, INDOOR_W},
};

use crate::{
    animator::{FishLine, ImpactGate, PlayerAnim, FISH_LINE_SEGMENTS, PXN},
    coords::{animal_feet, sim_to_world},
    materials::{
        build_splat_bytes, make_pixel_art_image, GraphicsProfile, SharedMaterials, WindExtension,
        WindMaterial, WindParams, XrayExtension, XrayMaterial,
    },
    meshes::{
        build_contact_shadow_disc, build_folded_sprite_quad, build_grounded_sprite_quad,
        build_tile_selector_mesh, hash2, MeshBuilder,
    },
    pixelart::{
        self,
        creatures::{self, Act, Species},
        crops::{render_crop, render_obstacle, CROP_H, CROP_W, OBST_H, OBST_W},
        looks::npc_look,
        Clip, Extra, Look, CELL_H, CELL_W,
    },
    scene::{
        ground::HeightField,
        kit::{self, c, Kit, WHITE},
        mine::{mine_palette, push_mine_prop},
        ActiveScene, Batches, LightingKind, OccluderGroup, SceneEntity, SceneMat,
    },
    sim::{Hover, SimResource, UiState},
};

/// Malha compartilhada das baforadas de fumaça: icosfera de raio 0,16 unidade de mundo.
///
/// É um handle fixo: `uuid_handle!` cria, em tempo de compilação, um `Handle<Mesh>` identificado
/// por um UUID escrito no código, sem contagem de referências. `setup_actors` insere a malha
/// nesse id com `Assets::insert`, e `scene::spawn_scene` a usa sem precisar receber nenhum
/// `Resource`.
pub const PUFF_MESH: Handle<Mesh> = uuid_handle!("6a1f0c2e-3b44-4d1a-9c5e-11aa00000001");
/// Malha compartilhada das partículas flutuantes (vaga-lumes, pólen, poeira): icosfera de raio
/// 0,045.
pub const MOTE_MESH: Handle<Mesh> = uuid_handle!("6a1f0c2e-3b44-4d1a-9c5e-11aa00000002");
/// Malha compartilhada das gotículas do chafariz: icosfera de raio 0,05.
pub const DROPLET_MESH: Handle<Mesh> = uuid_handle!("6a1f0c2e-3b44-4d1a-9c5e-11aa00000003");

/// Devolve `PUFF_MESH`; usado por `scene::spawn_scene` para a fumaça de chaminés e da forja.
pub fn shared_puff_mesh() -> Handle<Mesh> {
    PUFF_MESH
}
/// Devolve `MOTE_MESH`; usado por `scene::spawn_scene` para as partículas de ambiente.
pub fn shared_mote_mesh() -> Handle<Mesh> {
    MOTE_MESH
}
/// Devolve `DROPLET_MESH`; usado por `scene::spawn_scene` para o jato do chafariz.
pub fn shared_droplet_mesh() -> Handle<Mesh> {
    DROPLET_MESH
}

/// Inclinação da câmera, em graus abaixo da horizontal (0 = vista lateral, 90 = vista de cima).
///
/// Usada por `camera_transform`, `clamp_focus` e `animator` (ícone erguido sobre a cabeça). Os
/// quads de sprite de `meshes` compensam esse ângulo com literais próprios (40° e 34° = 40° − 6°
/// de inclinação do sprite): mudar o valor aqui exige ajustá-los lá.
pub const PITCH_DEG: f32 = 40.0;
/// Distância da câmera ao ponto que ela olha, em unidades de mundo.
///
/// Com projeção ortográfica a distância não muda o tamanho do que se vê; ela só precisa deixar a
/// câmera fora da cena e o cenário dentro de `near..far` (0,1..160).
pub const CAMERA_DIST: f32 = 40.0;

/// Rig da câmera principal: o zoom e o ponto de foco suavizado.
///
/// Escrito por `update_camera` (e pelos modos automatizados `recorder`, `showcase` e `warmup`,
/// que posicionam a câmera); usado como filtro por `sim::update_hover` (picking), `journey` e
/// `ambience`.
#[derive(Component)]
pub struct MainCamera {
    /// Altura visível da tela em unidades de mundo (o zoom): menor = mais perto.
    ///
    /// Começa em 13,5; o teclado a mantém entre 9 e 19. Interiores limitam o valor efetivo a
    /// 12,5 sem alterar este campo.
    pub viewport_height: f32,
    /// Ponto no chão (`Y = 0`) que a câmera enquadra, em unidades de mundo, já suavizado e
    /// limitado por `clamp_focus`. Também é o centro da área de chuva (`sync_weather`).
    pub focus: Vec3,
}

/// Marcador do quad do jogador.
///
/// A imagem desse quad (`SpriteAssets::player_image`) é redesenhada por
/// `animator::animate_player`; `sync_player` só move a entidade.
#[derive(Component)]
pub struct PlayerSprite;

/// Marcador da silhueta azulada do jogador, visível só quando um oclusor o esconde.
#[derive(Component)]
pub struct PlayerSilhouette;

/// Marcador da luz pontual que acompanha o jogador (lanterna na mina e à noite ao ar livre).
#[derive(Component)]
pub struct PlayerLantern;

/// Retícula de tile no chão. Há duas entidades: a normal (amarela) e a de fora de alcance
/// (vermelha).
#[derive(Component)]
pub struct Reticle {
    /// `true` na variante vermelha, mostrada quando o alvo do cursor está fora de alcance.
    blocked: bool,
}

/// Sprite de um NPC.
#[derive(Component)]
pub struct NpcSprite {
    /// Índice do NPC em `game.npcs` e em `NPCS` (0..`NPC_COUNT`).
    id: usize,
}

/// Coração flutuante sobre um NPC romanceável com 2 corações ou mais de amizade.
#[derive(Component)]
pub struct NpcHeart {
    /// Índice do NPC em `game.npcs` e em `NPCS`.
    id: usize,
}

/// Sprite de um animal da fazenda.
#[derive(Component)]
pub struct AnimalSprite {
    /// Índice do animal em `game.animals`. `pub(crate)` porque `journey` também lê.
    pub(crate) index: usize,
}

/// Coração de carinho sobre um animal, visível enquanto ele reage (`emote_timer > 0`).
#[derive(Component)]
pub struct AnimalEmote {
    /// Índice do animal em `game.animals`.
    index: usize,
}

/// Borboleta ou pardal do cenário.
#[derive(Component)]
pub struct CritterSprite {
    /// Índice em `game.critters` (array fixo de 14 bichinhos).
    index: usize,
}

/// Marcador da boia de pesca.
#[derive(Component)]
pub struct Bobber;

/// Marcador do "!" que salta sobre a boia quando o peixe morde.
#[derive(Component)]
pub struct BiteAlert;

/// Uma gota de chuva do pool fixo de `sync_weather`.
#[derive(Component)]
pub struct RainDrop {
    /// Semente fixa da gota (`i · 0,618...`), que define posição e fase da queda.
    seed: f32,
}

/// Material original de uma entidade de prédio enquanto ela está translúcida (o jogador está
/// atrás dela).
///
/// `sync_player` insere o componente ao trocar o material por `painted_ghost` e o remove ao
/// restaurar o handle guardado aqui.
#[derive(Component)]
pub struct Ghosted(Handle<StandardMaterial>);

/// Chave do cache de quadros de animal: espécie, comportamento, quadro, virado para a direita,
/// com lã, variante de pelagem.
type AnimalFrameKey = (Species, Act, u8, bool, bool, u8);

/// Malhas e materiais de sprites criados em `setup_actors`, mais os caches de quadros
/// renderizados sob demanda.
///
/// Os quadros de pixel art são desenhados na CPU (`pixelart`) e viram `Image` +
/// `StandardMaterial`; os caches evitam redesenhar o mesmo quadro. Eles só crescem (nunca são
/// esvaziados), limitados pelo número de combinações de chave que o jogo usa.
#[derive(Resource)]
pub struct SpriteAssets {
    /// Imagem do quadro atual do jogador (`CELL_W` x `CELL_H` pixels).
    ///
    /// `animator::animate_player` reescreve os pixels dela; o material do jogador e o da
    /// silhueta apontam para a mesma imagem, então ambos acompanham a animação.
    pub(crate) player_image: Handle<Image>,
    /// Material por tipo de cultura (`CROP_COUNT` = 12) e estágio (0 broto .. 3 pronta), todos com
    /// vento. Indexado por `crop_stage`.
    crop_mats: Vec<[Handle<WindMaterial>; 4]>,
    /// Sprites de obstáculos do campo por estação (`Season as usize`) e tipo (`obstacle::*`; o
    /// índice 0, `NONE`, fica vazio).
    ///
    /// Os macios (erva daninha, flor silvestre, capim alto) ficam aqui, com vento; para cada par
    /// estação/tipo só um dos dois arrays tem `Some`.
    obstacle_wind: [[Option<Handle<WindMaterial>>; 8]; 4],
    /// Os obstáculos rígidos (pedra, galho, rocha de minério, ovo), sem vento.
    obstacle_rigid: [[Option<Handle<StandardMaterial>>; 8]; 4],
    /// Quadros de animal, renderizados no primeiro uso por `animal_material`.
    animal_mats: HashMap<AnimalFrameKey, Handle<StandardMaterial>>,
    /// Quads por espécie, na ordem de `Species` (galinha, vaca, ovelha).
    animal_meshes: [Handle<Mesh>; 3],
    /// Quadros de NPC por `(id, clipe, quadro, direção)`, renderizados no primeiro uso por
    /// `npc_material`.
    npc_mats: HashMap<(usize, Clip, u8, u8), Handle<StandardMaterial>>,
    /// Aparência (`Look`) de cada NPC, calculada uma vez.
    npc_looks: Vec<Look>,
    /// Quad em pé das culturas (`CROP_W` x `CROP_H` pixels, `PXN` unidades por pixel).
    crop_mesh: Handle<Mesh>,
    /// Quad em pé dos obstáculos (`OBST_W` x `OBST_H` pixels).
    obstacle_mesh: Handle<Mesh>,
    /// Quad dobrado dos humanoides, o mesmo formato do jogador (`layered_sprite_quad`).
    npc_mesh: Handle<Mesh>,
    /// Disco de sombra de contato com raios 0,25 (X) e 0,15 (Z), para NPCs e animais.
    small_shadow: Handle<Mesh>,
    /// Coração de pixel art 3D: quatro retângulos no plano XY, voltados para +Z (a câmera).
    heart_mesh: Handle<Mesh>,
    /// Material rosa autoiluminado dos corações e do "!" da pesca.
    heart_mat: Handle<StandardMaterial>,
    /// Duas asas planas horizontais.
    butterfly_mesh: Handle<Mesh>,
    /// Pardal: lóbulos de corpo e cabeça com cores por vértice.
    bird_mesh: Handle<Mesh>,
    /// Cores das borboletas (rosa, amarela, azul, lilás) e branco para o pardal, cuja cor vem dos
    /// vértices.
    critter_mats: [Handle<StandardMaterial>; 5],
    /// Material azulado, translúcido e sem iluminação das gotas de chuva.
    rain_mat: Handle<StandardMaterial>,
}

/// Memória do que já foi desenhado nas camadas dinâmicas da cena ativa: assinaturas, cópias do
/// estado anterior e as entidades criadas, para que cada `sync_*` só reconstrua o que mudou.
///
/// `Default` dá o estado "nada desenhado ainda" (assinaturas 0, listas vazias). Registrado em
/// `main.rs` e reinserido por `setup_actors`.
#[derive(Resource, Default)]
pub struct DynamicSync {
    /// Cópia de `game.farm_plots` como desenhados da última vez (comparada em `sync_plots`).
    plots: Vec<FarmPlot>,
    /// Entidade do sprite de cada canteiro (cultura ou obstáculo), `None` se vazio. Mesmo índice
    /// de `farm_plots` (`ty · FARM_W + tx`).
    plot_entities: Vec<Option<Entity>>,
    /// `false` força `sync_plots` a redesenhar todos os canteiros (início, troca de cena ou de
    /// estação).
    plots_ready: bool,
    /// Estação com que os obstáculos foram desenhados (a aparência deles muda por estação).
    plots_season: Option<Season>,
    /// Assinatura do que alimenta a textura de splat (`sync_splat`).
    splat_sig: u64,
    /// Assinatura das estruturas e decorações colocadas (`sync_placed`).
    placed_sig: u64,
    /// Entidades de malha criadas por `sync_placed`.
    placed_entities: Vec<Entity>,
    /// Luzes pontuais dos abajures criadas por `sync_placed`.
    placed_lights: Vec<Entity>,
    /// Assinatura dos ovos nos ninhos (`sync_coop_eggs`).
    eggs_sig: u64,
    /// Entidades de malha dos ovos.
    eggs_entities: Vec<Entity>,
    /// Assinatura dos props do andar atual da mina (`sync_mine_props`).
    mine_sig: u64,
    /// Entidades de malha dos props da mina.
    mine_entities: Vec<Entity>,
    /// Por bloco de grama `(cx, cy)` (em blocos de `CHUNK` tiles): assinatura e entidade atual.
    /// Um bloco ausente ainda precisa ser construído.
    meadow_sigs: HashMap<(i32, i32), (u64, Entity)>,
    /// Quantos animais havia quando as entidades foram criadas; se mudar (compra), todas são
    /// recriadas.
    animal_count: usize,
    /// Lã e reação de carinho de cada animal como estão na tela: congeladas enquanto o impacto de
    /// uma ação ainda não chegou, para que tosquia e carinho apareçam no quadro de impacto do
    /// clipe.
    animal_shown: Vec<(bool, bool)>,
    /// Contador de reconstruções dos props da mina, incrementado em `sync_mine_props`. Nenhum
    /// outro código o lê hoje.
    pub rebuilds: u32,
}

/// Cria, uma vez na inicialização, a câmera, o jogador e os assets de sprites compartilhados.
///
/// Sistema de `Startup`, encadeado depois de `main::setup_materials` (que insere
/// `SharedMaterials`). Os parâmetros são injetados pelo Bevy: `Commands` é a fila de criação de
/// entidades; `ResMut<Assets<T>>` são os armazéns onde malhas, imagens e materiais são
/// registrados (cada `add` devolve um `Handle`); `Res<T>` dá leitura a um recurso.
///
/// Efeitos:
///
/// * insere as três malhas fixas (`PUFF_MESH`, `MOTE_MESH`, `DROPLET_MESH`);
/// * cria a câmera ortográfica `MainCamera` (MSAA 4x; `ColorGrading` ajustado depois pela
///   iluminação) já enquadrando o jogador;
/// * cria o sprite do jogador com a sombra de contato como entidade filha, a silhueta raio-X
///   (oculta) e a lanterna (apagada);
/// * cria as duas retículas (ocultas);
/// * pré-renderiza os sprites de culturas (12 tipos x 4 estágios) e de obstáculos (4 estações x
///   7 tipos), monta as malhas de coração, borboleta e pardal e insere os recursos
///   `SpriteAssets` e `DynamicSync`.
///
/// NPCs, animais, bichinhos, boia e chuva não são criados aqui: cada `sync_*` cria as suas
/// entidades na primeira execução.
#[allow(clippy::too_many_arguments)]
pub fn setup_actors(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut wind_mats: ResMut<Assets<WindMaterial>>,
    mut xray_mats: ResMut<Assets<XrayMaterial>>,
    shared: Res<SharedMaterials>,
    sim: Res<SimResource>,
) {
    // Icosferas com uma subdivisão (poucos triângulos): partículas pequenas não precisam de mais.
    // `unwrap` não falha para esses parâmetros; o `Result` do `insert` é descartado.
    let _ = meshes.insert(&PUFF_MESH, Sphere::new(0.16).mesh().ico(1).unwrap());
    let _ = meshes.insert(&MOTE_MESH, Sphere::new(0.045).mesh().ico(1).unwrap());
    let _ = meshes.insert(&DROPLET_MESH, Sphere::new(0.05).mesh().ico(1).unwrap());
    let game = &sim.game;

    // Câmera. Projeção ortográfica: sem perspectiva, o tamanho na tela não depende da distância
    // (o visual de diorama do HD-2D). `FixedVertical` fixa a altura visível em 13,5 unidades de
    // mundo; a largura acompanha a proporção da janela. `update_camera` reescreve esse valor a
    // cada quadro.
    let focus = sim_to_world(game.px, game.py);
    commands.spawn((
        Name::new("Hd2dCamera"),
        MainCamera {
            viewport_height: 13.5,
            focus,
        },
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            near: 0.1,
            far: 160.0,
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 13.5,
            },
            ..OrthographicProjection::default_3d()
        }),
        Msaa::Sample4,
        camera_transform(focus),
        // Ajustado por hora do dia, estação e clima em `lighting::update_lighting`.
        bevy::render::view::ColorGrading::default(),
    ));

    // Sprite do jogador com sombra de contato, e a silhueta desenhada através dos oclusores.
    // Este primeiro quadro (parado, olhando para `game.pdir`) só faz a imagem existir; depois
    // `animator::animate_player` reescreve os pixels dela.
    let first = pixelart::render_humanoid(
        &Look::farmer(),
        Clip::Idle,
        0,
        game.pdir & 3,
        Extra::default(),
    );
    let player_image = images.add(make_pixel_art_image(
        CELL_W as u32,
        CELL_H as u32,
        first.bytes(),
    ));
    let player_mat = std_mats.add(sprite_material(player_image.clone()));
    // Sprites em camadas: 64 px em pé mais uma aba de 14 px dobrada no chão à frente.
    let quad = meshes.add(layered_sprite_quad());
    let shadow = meshes.add(build_contact_shadow_disc(0.30, 0.18));
    // `with_children`: a sombra vira entidade filha e herda o `Transform` do jogador; o dela é
    // relativo (0,005 acima do chão, 0,08 para o norte, atrás dos pés). `NotShadowCaster`: o
    // quad não projeta sombra do sol (a sombra é o disco).
    commands
        .spawn((
            Name::new("Player"),
            PlayerSprite,
            Mesh3d(quad.clone()),
            MeshMaterial3d(player_mat.clone()),
            NotShadowCaster,
            Transform::IDENTITY,
        ))
        .with_children(|p| {
            p.spawn((
                Mesh3d(shadow),
                MeshMaterial3d(shared.shadow_disc.clone()),
                NotShadowCaster,
                Transform::from_xyz(0.0, 0.005, -0.08),
            ));
        });
    // A silhueta usa a mesma imagem do jogador (mesmo alfa, logo o mesmo contorno), tingida de
    // azul a 55% de opacidade e sem iluminação; o `XrayMaterial` ignora a profundidade, então
    // ela aparece por cima dos oclusores. Compartilha o quad do jogador.
    let silhouette_mat = xray_mats.add(XrayMaterial {
        base: StandardMaterial {
            base_color: Color::srgba(0.62, 0.82, 1.0, 0.55),
            base_color_texture: Some(player_image.clone()),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..Default::default()
        },
        extension: XrayExtension {},
    });
    commands.spawn((
        Name::new("PlayerSilhouette"),
        PlayerSilhouette,
        Mesh3d(quad),
        MeshMaterial3d(silhouette_mat),
        NotShadowCaster,
        Transform::IDENTITY,
        Visibility::Hidden,
    ));
    // Lanterna: luz quente com alcance de 7 unidades e sem mapa de sombras; nasce apagada
    // (`intensity` 0) e `sync_player` a acende na mina e à noite.
    commands.spawn((
        Name::new("PlayerLantern"),
        PlayerLantern,
        PointLight {
            color: Color::srgb(1.0, 0.82, 0.56),
            intensity: 0.0,
            range: 7.0,
            radius: 0.2,
            shadow_maps_enabled: false,
            ..Default::default()
        },
        Transform::IDENTITY,
    ));

    // Retículas: a normal e a de fora de alcance, com a mesma malha (quatro cantos em "L").
    let selector = meshes.add(build_tile_selector_mesh());
    commands.spawn((
        Name::new("Reticle"),
        Reticle { blocked: false },
        Mesh3d(selector.clone()),
        MeshMaterial3d(shared.tile_selector.clone()),
        NotShadowCaster,
        Transform::IDENTITY,
        Visibility::Hidden,
    ));
    commands.spawn((
        Name::new("ReticleBlocked"),
        Reticle { blocked: true },
        Mesh3d(selector),
        MeshMaterial3d(shared.tile_blocked.clone()),
        NotShadowCaster,
        Transform::IDENTITY,
        Visibility::Hidden,
    ));

    // Culturas (12 tipos x 4 estágios) e obstáculos do campo, balançando ao vento onde são
    // macios. O broto (estágio 0) quase não balança (0,015); plantas maiores, 0,045.
    let mut crop_mats = Vec::with_capacity(CROP_COUNT);
    for kind in 0..CROP_COUNT {
        // `std::array::from_fn` monta o array `[_; 4]` chamando o closure com cada índice.
        let stages = std::array::from_fn(|stage| {
            let layer = render_crop(kind as u8, stage as u8);
            let img = images.add(make_pixel_art_image(
                CROP_W as u32,
                CROP_H as u32,
                layer.bytes(),
            ));
            wind_mats.add(wind_sprite(img, if stage == 0 { 0.015 } else { 0.045 }))
        });
        crop_mats.push(stages);
    }
    let mut obstacle_wind: [[Option<Handle<WindMaterial>>; 8]; 4] = Default::default();
    let mut obstacle_rigid: [[Option<Handle<StandardMaterial>>; 8]; 4] = Default::default();
    for season in [
        Season::Primavera,
        Season::Verao,
        Season::Outono,
        Season::Inverno,
    ] {
        let si = season as usize;
        // Tipos 1..=7 (`obstacle::WEED` .. `obstacle::EGG`); o índice 0 (`NONE`) fica vazio.
        for obs in 1..=7u8 {
            let layer = render_obstacle(obs, season);
            let img = images.add(make_pixel_art_image(
                OBST_W as u32,
                OBST_H as u32,
                layer.bytes(),
            ));
            if matches!(
                obs,
                obstacle::WEED | obstacle::WILDFLOWER | obstacle::TALL_GRASS
            ) {
                // Hastes de inverno ficam duras de geada: quase não balançam.
                obstacle_wind[si][obs as usize] = Some(wind_mats.add(wind_sprite(
                    img,
                    if season == Season::Inverno {
                        0.015
                    } else {
                        0.05
                    },
                )));
            } else {
                obstacle_rigid[si][obs as usize] = Some(std_mats.add(sprite_material(img)));
            }
        }
    }
    // Coração (também usado no "!" da pesca): rosa, sem iluminação e com emissão.
    let heart_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.42, 0.56),
        emissive: LinearRgba::rgb(0.9, 0.2, 0.35),
        unlit: true,
        ..Default::default()
    });
    // Coração de pixel art com quatro retângulos `(x, y, largura, altura)` em unidades de mundo,
    // no plano XY e voltados para +Z: dois lóbulos em cima, faixa larga no meio, ponta embaixo.
    let mut heart = MeshBuilder::default();
    for (x, y, w, h) in [
        (-0.09f32, 0.07f32, 0.09f32, 0.07f32),
        (0.0, 0.07, 0.09, 0.07),
        (-0.07, 0.0, 0.14, 0.07),
        (-0.035, -0.06, 0.07, 0.06),
    ] {
        heart.push_quad_with_normal(
            Vec3::new(x, y, 0.0),
            Vec3::new(x + w, y, 0.0),
            Vec3::new(x + w, y + h, 0.0),
            Vec3::new(x, y + h, 0.0),
            Vec3::Z,
            WHITE,
        );
    }
    // Borboleta: duas asas horizontais (plano XZ, normal +Y) que se encontram em x = 0.
    let mut butterfly = MeshBuilder::default();
    butterfly.push_quad_with_normal(
        Vec3::new(-0.09, 0.0, -0.05),
        Vec3::new(0.0, 0.0, -0.05),
        Vec3::new(0.0, 0.0, 0.05),
        Vec3::new(-0.09, 0.0, 0.05),
        Vec3::Y,
        WHITE,
    );
    butterfly.push_quad_with_normal(
        Vec3::new(0.0, 0.0, -0.05),
        Vec3::new(0.09, 0.0, -0.05),
        Vec3::new(0.09, 0.0, 0.05),
        Vec3::new(0.0, 0.0, 0.05),
        Vec3::Y,
        WHITE,
    );
    // Pardal: corpo e cabeça (à frente, em +X) como lóbulos elipsoides em três tons de marrom.
    let mut bird = MeshBuilder::default();
    bird.push_foliage_lobe(
        Vec3::new(0.0, 0.08, 0.0),
        Vec3::new(0.09, 0.07, 0.07),
        3,
        6,
        c(0.36, 0.26, 0.18),
        c(0.52, 0.38, 0.26),
        c(0.62, 0.48, 0.34),
        1.0,
    );
    bird.push_foliage_lobe(
        Vec3::new(0.08, 0.14, 0.0),
        Vec3::new(0.05, 0.05, 0.05),
        3,
        6,
        c(0.36, 0.26, 0.18),
        c(0.52, 0.38, 0.26),
        c(0.62, 0.48, 0.34),
        2.0,
    );
    // Índices 0..3: cores das borboletas (escolhidas em `sync_critters`); 4: branco para o
    // pardal, que já traz a cor nos vértices.
    let critter_mats = std::array::from_fn(|i| {
        let col = [
            Color::srgb(1.0, 0.46, 0.63),
            Color::srgb(1.0, 0.83, 0.28),
            Color::srgb(0.44, 0.78, 1.0),
            Color::srgb(0.77, 0.55, 1.0),
            Color::WHITE,
        ][i];
        std_mats.add(StandardMaterial {
            base_color: col,
            cull_mode: None,
            perceptual_roughness: 0.7,
            ..Default::default()
        })
    });
    let rain_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgba(0.78, 0.86, 1.0, 0.45),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..Default::default()
    });

    commands.insert_resource(SpriteAssets {
        player_image,
        crop_mats,
        obstacle_wind,
        obstacle_rigid,
        animal_mats: HashMap::new(),
        // Na ordem de `Species`, porque o acesso é `animal_meshes[sp as usize]`.
        animal_meshes: [Species::Chicken, Species::Cow, Species::Sheep].map(|sp| {
            let (w, h) = sp.cell();
            meshes.add(build_grounded_sprite_quad(w as f32 * PXN, h as f32 * PXN))
        }),
        npc_mats: HashMap::new(),
        npc_looks: (0..NPC_COUNT).map(npc_look).collect(),
        crop_mesh: meshes.add(build_grounded_sprite_quad(
            CROP_W as f32 * PXN,
            CROP_H as f32 * PXN,
        )),
        obstacle_mesh: meshes.add(build_grounded_sprite_quad(
            OBST_W as f32 * PXN,
            OBST_H as f32 * PXN,
        )),
        npc_mesh: meshes.add(layered_sprite_quad()),
        small_shadow: meshes.add(build_contact_shadow_disc(0.25, 0.15)),
        heart_mesh: meshes.add(heart.into_mesh()),
        heart_mat,
        butterfly_mesh: meshes.add(butterfly.into_mesh()),
        bird_mesh: meshes.add(bird.into_mesh()),
        critter_mats,
        rain_mat,
    });
    commands.insert_resource(DynamicSync::default());
}

/// Quad dos sprites humanoides em camadas (`CELL_W` x `CELL_H` = 64 x 78 pixels, pés na linha
/// 63).
///
/// As 64 linhas de cima ficam em pé (com a leve inclinação e a compensação de altura descritas em
/// `meshes::build_folded_sprite_quad`) e as 14 de baixo deitam no chão à frente do personagem,
/// para que uma ferramenta que acerta o tile da frente apareça sobre ele em vez de afundar no
/// terreno. Cada pixel mede `PXN` unidades de mundo. Usado pelo jogador, pela silhueta e pelos
/// NPCs.
///
/// Os sprites não giram para encarar a câmera (não são billboards dinâmicos): como a câmera
/// nunca gira, um quad fixo voltado para o sul (+Z) já fica sempre de frente para ela.
pub fn layered_sprite_quad() -> Mesh {
    // Linhas de pixel da parte em pé (0..=63, até a linha dos pés).
    let upright = 64.0;
    build_folded_sprite_quad(
        CELL_W as f32 * PXN,
        upright * PXN,
        (CELL_H as f32 - upright) * PXN,
    )
}

/// Material padrão de um sprite de pixel art: textura com recorte por alfa e sem culling.
///
/// * `AlphaMode::Mask(0.5)`: cada pixel é opaco (alfa >= 0,5) ou descartado. Escreve
///   profundidade e dispensa ordenação, ao contrário de `Blend`, e mantém as bordas nítidas.
/// * `cull_mode: None`: desenha as duas faces do quad.
/// * rugosidade alta e refletância baixa: aparência fosca, sem brilho especular forte.
///
/// Usado pelo jogador, NPCs, animais e obstáculos rígidos.
fn sprite_material(img: Handle<Image>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(img),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 0.85,
        reflectance: 0.12,
        cull_mode: None,
        ..Default::default()
    }
}

/// Material de sprite que balança ao vento, para culturas e mato macio.
///
/// Igual a `sprite_material`, mas com a extensão de vento (`wind_foliage.wesl`). `strength` é a
/// amplitude do balanço em unidades de mundo no topo do sprite (ver `WindParams`): 0,015 quase
/// parado, 0,05 bem solto. `anchor_y` 0,05 prende a base do quad no chão e `height_scale` 0,95 é
/// a altura em que a curvatura chega a 1.
fn wind_sprite(img: Handle<Image>, strength: f32) -> WindMaterial {
    WindMaterial {
        base: StandardMaterial {
            base_color_texture: Some(img),
            alpha_mode: AlphaMode::Mask(0.5),
            perceptual_roughness: 0.80,
            reflectance: 0.16,
            cull_mode: None,
            ..Default::default()
        },
        extension: WindExtension {
            wind: WindParams {
                strength,
                speed: 2.1,
                anchor_y: 0.05,
                height_scale: 0.95,
            },
        },
    }
}

/// Posição e orientação da câmera para um ponto de foco no chão.
///
/// A câmera nunca gira: fica ao sul do alvo (+Z) e acima dele, olhando para o norte e para baixo
/// com a inclinação `PITCH_DEG`. O alvo é o foco erguido 0,45 unidade.
///
/// ```text
/// alvo    = foco + (0, 0,45, 0)
/// posição = alvo + (0, D·sen(p), D·cos(p))     D = CAMERA_DIST, p = PITCH_DEG em radianos
/// rotação = looking_at(alvo, +Y)               (eixo -Z local aponta para o alvo, +Y para cima)
/// ```
///
/// Chamada por `setup_actors` e, a cada quadro, por `update_camera`.
pub fn camera_transform(focus: Vec3) -> Transform {
    let pitch = PITCH_DEG.to_radians();
    let target = focus + Vec3::Y * 0.45;
    Transform::from_translation(
        target + Vec3::new(0.0, CAMERA_DIST * pitch.sin(), CAMERA_DIST * pitch.cos()),
    )
    .looking_at(target, Vec3::Y)
}

/// Onde a câmera pode olhar: o retângulo jogável mais uma margem de cenário; mapas menores que a
/// tela (interiores) ficam centralizados.
///
/// Parâmetros em unidades de mundo: `focus` é o foco desejado; `size` é `(largura, profundidade)`
/// do mapa; `viewport_h` é a altura visível; `aspect` é largura/altura da janela; `indoor`
/// (interiores e mina) usa margem menor. Devolve o foco limitado, no chão (`Y = 0`).
///
/// ```text
/// meia_largura      = viewport_h · aspect / 2
/// meia_profundidade = (viewport_h / 2) / sen(pitch)
/// por eixo:  lo = meia - margem_lo,   hi = comprimento - meia + margem_hi
///            se lo > hi (mapa menor que a tela): foco = comprimento / 2
///            senão: foco = clamp(foco, lo, hi)
/// ```
///
/// Por que dividir por `sen(pitch)`: o eixo X aparece na tela sem distorção, mas o chão está
/// inclinado em relação ao plano da tela. Um trecho de chão de comprimento `L` ao longo de Z
/// ocupa `L · sen(pitch)` na vertical da tela, então meia tela de altura cobre
/// `(viewport_h / 2) / sen(pitch)` de chão.
///
/// A margem é 1,5 unidade ao ar livre e 0,6 em interiores. Em Z a meia-profundidade entra com
/// 90% e o lado norte ganha 1 unidade extra de margem: a câmera olha para o norte, então o fundo
/// da cena mostra mais cenário do que a frente.
pub fn clamp_focus(focus: Vec3, size: Vec2, viewport_h: f32, aspect: f32, indoor: bool) -> Vec3 {
    let half_w = viewport_h * aspect * 0.5;
    let half_d = viewport_h * 0.5 / PITCH_DEG.to_radians().sin();
    let margin = if indoor { 0.6 } else { 1.5 };
    // Limita um eixo: `v` é o foco, `half` a meia extensão visível, `len` o tamanho do mapa e
    // `lo_pad`/`hi_pad` quanto a vista pode passar da borda inicial/final.
    let axis = |v: f32, half: f32, len: f32, lo_pad: f32, hi_pad: f32| {
        let lo = half - lo_pad;
        let hi = len - half + hi_pad;
        if lo > hi {
            len * 0.5
        } else {
            v.clamp(lo, hi)
        }
    };
    // A câmera olha para o norte, então o lado distante (norte) mostra mais cenário que o
    // próximo.
    Vec3::new(
        axis(focus.x, half_w, size.x, margin, margin),
        0.0,
        axis(focus.z, half_d * 0.9, size.y, margin + 1.0, margin),
    )
}

/// Segue o jogador com suavização, aplica o zoom e posiciona a câmera; salta direto ao destino
/// em trocas de cena. Zoom com `+`/`-` (ou `Z`/`X`).
///
/// Sistema de `Update`, depois dos `sync_*` (assim enquadra a posição já atualizada do jogador).
///
/// Algoritmo, por quadro:
///
/// 1. `dt` = duração do quadro em segundos, limitada a 0,1 (um travamento não vira um salto);
/// 2. se a UI aceita teclas do mundo, o zoom muda `viewport_height` a 7,5 unidades por segundo,
///    entre 9 e 19; em interiores a altura efetiva é limitada a 12,5;
/// 3. grava a altura na projeção (`ScalingMode::FixedVertical`);
/// 4. foco desejado = posição do jogador limitada por `clamp_focus`;
/// 5. se a cena acabou de trocar, ou o desejado está a mais de 30 unidades (teleporte), pula
///    direto para ele; senão aproxima com suavização exponencial;
/// 6. recalcula o `Transform` com `camera_transform`.
///
/// Suavização exponencial independente da taxa de quadros:
///
/// ```text
/// a    = 1 - e^(-10·dt)
/// foco = lerp(foco, desejado, a)        // foco + (desejado - foco) · a
/// ```
///
/// A distância restante cai como `e^(-10·t)`: depois de 0,1 s sobra ~37%, depois de 0,3 s ~5%.
/// Dois quadros de `dt` dão o mesmo resultado que um quadro de `2·dt`. Um `lerp` com fator fixo
/// (por exemplo 0,1 por quadro) seguiria mais depressa a 144 Hz do que a 30 Hz.
///
/// `Query::single_mut` devolve `Err` se não houver exatamente uma câmera; aí o sistema não faz
/// nada.
pub fn update_camera(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    sim: Res<SimResource>,
    ui: Res<UiState>,
    active: Res<ActiveScene>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut cam_q: Query<(&mut Transform, &mut Projection, &mut MainCamera)>,
) {
    let Ok((mut tf, mut proj, mut rig)) = cam_q.single_mut() else {
        return;
    };
    let dt = time.delta_secs().min(0.1);
    if ui.accepts_world_keys() {
        // Variação da altura visível neste quadro, em unidades de mundo (negativa aproxima).
        let zoom = if keys.pressed(KeyCode::Equal)
            || keys.pressed(KeyCode::NumpadAdd)
            || keys.pressed(KeyCode::KeyZ)
        {
            -7.5 * dt
        } else if keys.pressed(KeyCode::Minus)
            || keys.pressed(KeyCode::NumpadSubtract)
            || keys.pressed(KeyCode::KeyX)
        {
            7.5 * dt
        } else {
            0.0
        };
        if zoom != 0.0 {
            rig.viewport_height = (rig.viewport_height + zoom).clamp(9.0, 19.0);
        }
    }
    // "Interior" aqui inclui a mina (tudo que não é `Outdoor`): margem menor em `clamp_focus`.
    // O teto de zoom de 12,5 vale só para `Interior` (casas e lojas).
    let indoor = active.lighting != Some(LightingKind::Outdoor);
    let target_h = if indoor && active.lighting == Some(LightingKind::Interior) {
        rig.viewport_height.min(12.5)
    } else {
        rig.viewport_height
    };
    if let Projection::Orthographic(ref mut ortho) = *proj {
        ortho.scaling_mode = ScalingMode::FixedVertical {
            viewport_height: target_h,
        };
    }
    // Proporção largura/altura da janela (16:9 se não houver janela primária).
    let aspect = windows
        .single()
        .map(|w| w.width() / w.height().max(1.0))
        .unwrap_or(16.0 / 9.0);
    let player = sim_to_world(sim.game.px, sim.game.py);
    let desired = clamp_focus(player, active.size, target_h, aspect, indoor);
    if active.just_changed || rig.focus.distance(desired) > 30.0 {
        rig.focus = desired;
    } else {
        // Fração do caminho percorrida neste quadro (ver a fórmula na documentação acima).
        let a = 1.0 - (-10.0 * dt).exp();
        rig.focus = rig.focus.lerp(desired, a);
    }
    *tf = camera_transform(rig.focus);
}

/// Posiciona o jogador, detecta oclusão (silhueta e prédios translúcidos) e controla a lanterna.
///
/// Sistema de `Update`, o primeiro da cadeia de atores. O quadro de animação é desenhado logo
/// depois por `animator::animate_player`; aqui só se move o quad.
///
/// Oclusão: de três pontos do corpo (0,35, 0,9 e 1,45 unidade acima dos pés) sai um raio em
/// direção à câmera (`GlobalTransform::back()`, o oposto da direção em que ela olha), testado
/// contra cada caixa `Occluder` da cena ativa com `ray_hits_box`. Custo: até 3 testes por
/// oclusor por quadro. Se algum raio acerta:
///
/// * a silhueta (`PlayerSilhouette`) fica visível;
/// * cada entidade com `OccluderGroup` de um grupo atingido fica translúcida: se usa
///   `StandardMaterial`, o handle original vai para o componente `Ghosted` e o material vira
///   `painted_ghost`; quando o jogador sai de trás, o original volta e `Ghosted` é removido.
///   Entidades do grupo com outro tipo de material (por exemplo copas com `WindMaterial`) são
///   apenas ocultadas.
///
/// Lanterna: 1,6 unidade acima e 0,5 ao sul do jogador; `intensity` (lúmens) 26 000 na mina,
/// 5 000 ao ar livre fora de 06:15..18:15 (375..1095 minutos de jogo), zero no resto.
///
/// Vários `Query` pedem `&mut Transform` ou `&mut Visibility`; os `Without<...>` provam ao Bevy
/// que nenhuma entidade aparece em dois deles, o que permite os empréstimos mutáveis
/// simultâneos.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_player(
    sim: Res<SimResource>,
    sprites: Res<SpriteAssets>,
    active: Res<ActiveScene>,
    shared: Res<SharedMaterials>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    cam_q: Query<&GlobalTransform, With<MainCamera>>,
    mut player_q: Query<
        &mut Transform,
        (
            With<PlayerSprite>,
            Without<PlayerSilhouette>,
            Without<PlayerLantern>,
        ),
    >,
    mut sil_q: Query<
        (&mut Transform, &mut Visibility),
        (With<PlayerSilhouette>, Without<PlayerLantern>),
    >,
    mut lantern_q: Query<(&mut Transform, &mut PointLight), With<PlayerLantern>>,
    mut ghost_q: Query<
        (
            Entity,
            &OccluderGroup,
            Option<&mut MeshMaterial3d<StandardMaterial>>,
            Option<&Ghosted>,
            &mut Visibility,
        ),
        Without<PlayerSilhouette>,
    >,
    mut commands: Commands,
) {
    let game = &sim.game;
    // Pés: 4 pixels da simulação ao sul de `(px, py)`; 0,01 acima do chão para o quad não
    // disputar profundidade com o terreno.
    let feet = sim_to_world(game.px, game.py + 4.0);
    let pos = feet + Vec3::new(0.0, 0.01, 0.0);
    let Ok(mut tf) = player_q.single_mut() else {
        return;
    };
    tf.translation = pos;
    // `sprites` não é usado; esta linha só evita o aviso de variável sem uso.
    let _ = &sprites;

    // Oclusão: testa pontos do corpo contra cada oclusor ao longo do raio de visão.
    // `groups`: grupos de oclusores atingidos neste quadro (poucos, por isso um `Vec`).
    let mut hidden = false;
    let mut groups: Vec<u16> = Vec::new();
    if let Ok(cam) = cam_q.single() {
        let back = cam.back().as_vec3();
        for occ in &active.occluders {
            for h in [0.35f32, 0.9, 1.45] {
                let origin = pos + Vec3::Y * h;
                if ray_hits_box(origin, back, occ.min, occ.max) {
                    hidden = true;
                    if let Some(g) = occ.group {
                        if !groups.contains(&g) {
                            groups.push(g);
                        }
                    }
                    // Um acerto basta para este oclusor; passa ao próximo.
                    break;
                }
            }
        }
    }
    if let Ok((mut stf, mut vis)) = sil_q.single_mut() {
        // Mesma posição do jogador, um milésimo de unidade ao sul (em direção à câmera).
        stf.translation = pos + Vec3::new(0.0, 0.0, 0.001);
        *vis = if hidden {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    // `std_mats` também não é usado; mesma finalidade do `let _ = &sprites` acima.
    let _ = &mut std_mats;
    for (e, group, mat, ghosted, mut vis) in &mut ghost_q {
        let ghost = groups.contains(&group.0);
        // Máquina de estados por entidade: (tem `StandardMaterial`?, já está `Ghosted`?, deve
        // ficar translúcida?). `insert`/`remove` via `Commands` só valem no fim do sistema, então
        // `Ghosted` aparece na consulta a partir do quadro seguinte.
        match (mat, ghosted, ghost) {
            // Entrou atrás do prédio: guarda o material original e aplica o translúcido.
            (Some(mut m), None, true) => {
                commands.entity(e).insert(Ghosted(m.0.clone()));
                m.0 = shared.painted_ghost.clone();
            }
            // Saiu de trás: restaura o original e remove o marcador.
            (Some(mut m), Some(orig), false) => {
                m.0 = orig.0.clone();
                commands.entity(e).remove::<Ghosted>();
            }
            // Material de outro tipo (vento, por exemplo): só esconde ou volta a herdar a
            // visibilidade do pai.
            (None, _, g) => {
                *vis = if g {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                };
            }
            // Já no estado certo: nada a fazer.
            _ => {}
        }
    }
    if let Ok((mut ltf, mut light)) = lantern_q.single_mut() {
        ltf.translation = pos + Vec3::new(0.0, 1.6, 0.5);
        // Noite = fora de 06:15..18:15 (minutos de jogo; 375 = 06:15, 1095 = 18:15).
        let night = !(375.0..=1095.0).contains(&game.minutes);
        light.intensity = match active.lighting {
            Some(LightingKind::Mine) => 26_000.0,
            Some(LightingKind::Outdoor) if night => 5_000.0,
            _ => 0.0,
        };
    }
}

/// Diz se o raio `origin + t·dir` atravessa a caixa alinhada aos eixos `[min, max]` para algum
/// `t` em `[0,05, 200]` (unidades de mundo, já que `dir` é unitário).
///
/// Algoritmo das "fatias" (slab test, Kay–Kajiya): a caixa é a interseção de três fatias, uma
/// por eixo, e o raio a atravessa se os intervalos de `t` dentro de cada fatia se sobrepõem.
///
/// ```text
/// t0, t1 = 0,05, 200
/// para cada eixo a:
///     se dir[a] ≈ 0: raio paralelo à fatia; se a origem está fora dela, não há interseção
///     senão: ta = (min[a] - o[a]) / dir[a];  tb = (max[a] - o[a]) / dir[a]  (troca se ta > tb)
///            t0 = max(t0, ta);  t1 = min(t1, tb)
///            se t0 > t1: os intervalos não se sobrepõem, não há interseção
/// há interseção
/// ```
///
/// O(1). O início em 0,05 descarta o que está atrás da origem (ou colado nela); o fim em 200 fica
/// bem além da câmera, que está a `CAMERA_DIST` = 40 do alvo.
fn ray_hits_box(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> bool {
    let mut t0 = 0.05f32;
    let mut t1 = 200.0f32;
    for a in 0..3 {
        let (o, d, lo, hi) = (origin[a], dir[a], min[a], max[a]);
        if d.abs() < 1e-6 {
            if o < lo || o > hi {
                return false;
            }
            continue;
        }
        let (mut ta, mut tb) = ((lo - o) / d, (hi - o) / d);
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        t0 = t0.max(ta);
        t1 = t1.min(tb);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Retícula de tile: amarela no tile que a ação vai afetar, vermelha quando o alvo do cursor está
/// fora de alcance. Some em menus, com modal aberto e durante a pesca.
///
/// Sistema de `Update`. Lê `Hover` (calculado por `sim::update_hover`). As duas entidades vão para
/// o canto noroeste do tile `(tx, ty)`, 0,006 acima do chão; a malha de
/// `meshes::build_tile_selector_mesh` já ocupa `[0,03..0,97]` do tile em X e Z. Pulsa ±2,5% de
/// escala em X e Z com `sen(4,5·t)` (período ≈ 1,4 s), com pivô na origem da malha, isto é, no
/// canto do tile, não no centro.
pub fn sync_reticle(
    time: Res<Time>,
    hover: Res<Hover>,
    ui: Res<UiState>,
    sim: Res<SimResource>,
    mut q: Query<(&Reticle, &mut Transform, &mut Visibility)>,
) {
    let show = ui.accepts_world_input()
        && !sim.game.modal_open()
        && sim.game.fishing.mode == FishingMode::Idle;
    let pulse = 1.0 + (time.elapsed_secs() * 4.5).sin() * 0.025;
    for (r, mut tf, mut vis) in &mut q {
        let Some((tx, ty)) = hover.tile else {
            *vis = Visibility::Hidden;
            continue;
        };
        // A normal (`blocked = false`) aparece com o alvo ao alcance; a vermelha, sem alcance.
        let visible = show && r.blocked != hover.in_reach;
        *vis = if visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        tf.translation = Vec3::new(tx as f32, 0.006, ty as f32);
        tf.scale = Vec3::new(pulse, 1.0, pulse);
    }
}

/// Devolve o material do quadro `(clip, frame, dir)` do NPC `id`, renderizando-o no primeiro uso.
///
/// Cache preguiçoso: `HashMap::entry(...).or_insert_with(...)` só executa o desenho em pixel art
/// (`pixelart::render_humanoid`) e cria `Image` + `StandardMaterial` quando a chave ainda não
/// existe; depois é só uma busca na tabela. `dir & 3` garante uma das quatro direções (0 baixo,
/// 1 cima, 2 esquerda, 3 direita). Devolve um clone do handle (só a referência é copiada).
fn npc_material(
    sprites: &mut SpriteAssets,
    images: &mut Assets<Image>,
    std_mats: &mut Assets<StandardMaterial>,
    id: usize,
    clip: Clip,
    frame: u8,
    dir: u8,
) -> Handle<StandardMaterial> {
    // `Look` é `Copy`: o valor copiado é usado dentro do closure abaixo.
    let look = sprites.npc_looks[id];
    sprites
        .npc_mats
        .entry((id, clip, frame, dir))
        .or_insert_with(|| {
            let layer = pixelart::render_humanoid(&look, clip, frame, dir & 3, Extra::default());
            std_mats.add(sprite_material(images.add(make_pixel_art_image(
                CELL_W as u32,
                CELL_H as u32,
                layer.bytes(),
            ))))
        })
        .clone()
}

/// NPCs do mapa atual: posição, visibilidade, quadro de animação e coração de romance (os
/// quadros ficam em cache por direção e quadro).
///
/// Na primeira execução (consulta vazia) cria, para cada um dos `NPC_COUNT` NPCs, o sprite (com
/// a sombra de contato como filha) e o coração, todos ocultos, e retorna: entidades criadas por
/// `Commands` só aparecem nas consultas do quadro seguinte. Nos quadros seguintes:
///
/// * NPC em outro mapa: oculto;
/// * senão: pés 4 pixels da simulação ao sul de `(x, y)`, como o jogador; clipe `Walk` com o
///   quadro tirado do contador de passos da simulação (um ciclo a cada 3,6 unidades de
///   `walk_anim`) ou `Idle` pelo relógio, defasado 0,37 s por NPC para que não respirem em
///   sincronia;
/// * o material só é trocado se o quadro mudou (evita marcar o componente como alterado);
/// * coração: visível para NPC romanceável no mesmo mapa com `points >= 200` (2 corações),
///   2,05 unidades acima dos pés e 0,2 ao norte, oscilando ±0,05 a 2 rad/s.
///
/// Os quadros são criados sob demanda por `npc_material`.
#[allow(clippy::too_many_arguments)]
pub fn sync_npcs(
    mut commands: Commands,
    sim: Res<SimResource>,
    mut sprites: ResMut<SpriteAssets>,
    shared: Res<SharedMaterials>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut npc_q: Query<
        (
            &NpcSprite,
            &mut Transform,
            &mut MeshMaterial3d<StandardMaterial>,
            &mut Visibility,
        ),
        Without<NpcHeart>,
    >,
    mut heart_q: Query<(&NpcHeart, &mut Transform, &mut Visibility), Without<NpcSprite>>,
    time: Res<Time>,
) {
    let game = &sim.game;
    if npc_q.is_empty() {
        for (id, def) in NPCS.iter().enumerate() {
            let mat = npc_material(
                &mut sprites,
                &mut images,
                &mut std_mats,
                id,
                Clip::Idle,
                0,
                0,
            );
            commands
                .spawn((
                    Name::new(format!("Npc_{}", def.name)),
                    NpcSprite { id },
                    Mesh3d(sprites.npc_mesh.clone()),
                    MeshMaterial3d(mat),
                    NotShadowCaster,
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ))
                .with_children(|p| {
                    p.spawn((
                        Mesh3d(sprites.small_shadow.clone()),
                        MeshMaterial3d(shared.shadow_disc.clone()),
                        NotShadowCaster,
                        Transform::from_xyz(0.0, 0.005, -0.06),
                    ));
                });
            commands.spawn((
                NpcHeart { id },
                Mesh3d(sprites.heart_mesh.clone()),
                MeshMaterial3d(sprites.heart_mat.clone()),
                NotShadowCaster,
                Transform::IDENTITY,
                Visibility::Hidden,
            ));
        }
        return;
    }
    for (npc, mut tf, mut mat, mut vis) in &mut npc_q {
        let n = &game.npcs[npc.id];
        if n.map != game.map {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        tf.translation = sim_to_world(n.x, n.y + 4.0) + Vec3::Y * 0.01;
        // Aldeões respiram parados e andam com o ciclo de caminhada compartilhado.
        let (clip, frame) = if n.walk_anim > 0.0 {
            (Clip::Walk, Clip::Walk.frame_at_phase(n.walk_anim / 3.6))
        } else {
            (
                Clip::Idle,
                Clip::Idle.frame_at(time.elapsed_secs() + npc.id as f32 * 0.37),
            )
        };
        let want = npc_material(
            &mut sprites,
            &mut images,
            &mut std_mats,
            npc.id,
            clip,
            frame,
            n.dir,
        );
        // Comparar antes de escrever: a escrita marca o componente como alterado mesmo que o
        // valor seja igual, e o Bevy reprocessaria a entidade à toa.
        if mat.0 != want {
            mat.0 = want;
        }
    }
    let t = time.elapsed_secs();
    for (h, mut tf, mut vis) in &mut heart_q {
        let n = &game.npcs[h.id];
        // 100 pontos de amizade = 1 coração; 200 = 2 corações.
        let show = n.map == game.map && NPCS[h.id].romanceable && n.points >= 200;
        *vis = if show {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if show {
            tf.translation = sim_to_world(n.x, n.y + 4.0)
                + Vec3::new(0.0, 2.05 + (t * 2.0 + h.id as f32).sin() * 0.05, -0.2);
            // Leve inclinação para trás, como a dos sprites.
            tf.rotation = Quat::from_rotation_x(-0.1);
        }
    }
}

/// Animais do mapa atual: entidades acompanham compras (mudança na quantidade) e trocas de mapa;
/// a cada quadro escolhe comportamento e quadro de cada um e mostra o coração de carinho.
///
/// Recriação: se o número de animais mudou ou ainda não há entidades, destrói todas e recria
/// (sprite com sombra filha escalada para a espécie, mais o coração) e retorna; as novas
/// entidades entram em cena no quadro seguinte.
///
/// `ImpactGate`: enquanto está fechado, `DynamicSync::animal_shown` mantém a lã e a reação
/// antigas, para que tosquia e carinho apareçam no quadro de impacto do clipe.
///
/// Escolha do comportamento (`Act`) e do quadro, por animal:
///
/// ```text
/// se reagindo (carinho recente): React, alterna 2 quadros a 4 Hz
/// senão se movendo (|vx| + |vy| > 0,05): Walk, quadro = (anim_phase · 1,25) mod 4
/// senão: o tempo é dividido em fatias de 3,2 s, defasadas por animal (seed = índice · 1,73);
///     hash(fatia, índice) mod 5 < 2  → Graze (40% das fatias), senão Idle
///     Graze: quadro 0 nos primeiros 0,3 s da fatia (abaixa a cabeça), depois 1..3 a
///            6 quadros/s (galinha bicando) ou 2,4 quadros/s (vaca e ovelha pastando)
///     Idle:  quadros 0..3 a 1,6 quadros/s
/// ```
///
/// O hash `fatia · 2654435761` é o hash multiplicativo de Knuth (2654435761 ≈ 2³² / φ, a razão
/// áurea): espalha números consecutivos sem padrão visível. Como depende só do tempo e do índice,
/// a escolha é determinística e não guarda estado. O quadro é então buscado (ou renderizado) em
/// `animal_material`; vacas têm 3 pelagens (`índice mod 3`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_animals(
    mut commands: Commands,
    sim: Res<SimResource>,
    mut sprites: ResMut<SpriteAssets>,
    shared: Res<SharedMaterials>,
    mut dyn_sync: ResMut<DynamicSync>,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    gate: Res<ImpactGate>,
    existing: Query<Entity, Or<(With<AnimalSprite>, With<AnimalEmote>)>>,
    mut animal_q: Query<
        (
            &AnimalSprite,
            &mut Transform,
            &mut MeshMaterial3d<StandardMaterial>,
            &mut Visibility,
        ),
        Without<AnimalEmote>,
    >,
    mut emote_q: Query<(&AnimalEmote, &mut Transform, &mut Visibility), Without<AnimalSprite>>,
) {
    let game = &sim.game;
    // Tipo da simulação (`AnimalKind`) → espécie da pixel art (`Species`).
    let species_of = |k: AnimalKind| match k {
        AnimalKind::Chicken => Species::Chicken,
        AnimalKind::Cow => Species::Cow,
        AnimalKind::Sheep => Species::Sheep,
    };
    // `&&` tem precedência sobre `||`: recria se a quantidade mudou, ou se não há entidades mas
    // há animais.
    if dyn_sync.animal_count != game.animals.len()
        || existing.is_empty() && !game.animals.is_empty()
    {
        for e in &existing {
            commands.entity(e).despawn();
        }
        for (index, animal) in game.animals.iter().enumerate() {
            let sp = species_of(animal.kind);
            let mesh = sprites.animal_meshes[sp as usize].clone();
            let mat = animal_material(
                &mut sprites,
                &mut images,
                &mut std_mats,
                (sp, Act::Idle, 0, false, true, 0),
            );
            // Raios da sombra de contato (X, Z) em unidades de mundo, por tamanho de espécie.
            let (rx, rz) = match sp {
                Species::Chicken => (0.2, 0.12),
                _ => (0.55, 0.24),
            };
            let shadow = sprites.small_shadow.clone();
            // A malha `small_shadow` tem raios 0,25 x 0,15; a escala do filho a leva a `rx` x `rz`.
            commands
                .spawn((
                    Name::new(format!("Animal_{index}")),
                    AnimalSprite { index },
                    Mesh3d(mesh),
                    MeshMaterial3d(mat),
                    NotShadowCaster,
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ))
                .with_children(|p| {
                    p.spawn((
                        Mesh3d(shadow),
                        MeshMaterial3d(shared.shadow_disc.clone()),
                        NotShadowCaster,
                        Transform::from_xyz(0.0, 0.005, -0.04).with_scale(Vec3::new(
                            rx / 0.25,
                            1.0,
                            rz / 0.15,
                        )),
                    ));
                });
            commands.spawn((
                AnimalEmote { index },
                Mesh3d(sprites.heart_mesh.clone()),
                MeshMaterial3d(sprites.heart_mat.clone()),
                NotShadowCaster,
                Transform::IDENTITY,
                Visibility::Hidden,
            ));
        }
        dyn_sync.animal_count = game.animals.len();
        return;
    }
    let t = time.elapsed_secs();
    // `hold`: impacto ainda por vir; lã e reação ficam como estão na tela.
    let hold = gate.closed(t);
    // Novos animais começam com lã e sem reação.
    dyn_sync
        .animal_shown
        .resize(game.animals.len(), (true, false));
    for (i, animal) in game.animals.iter().enumerate() {
        if !hold {
            // Lã: toda não-ovelha conta como "com lã"; a ovelha tem lã quando `wool_days == 0`.
            dyn_sync.animal_shown[i] = (
                animal.kind != AnimalKind::Sheep || animal.wool_days == 0,
                animal.emote_timer > 0.0,
            );
        }
    }
    for (a, mut tf, mut mat, mut vis) in &mut animal_q {
        let Some(animal) = game.animals.get(a.index) else {
            continue;
        };
        let (wool, react) = dyn_sync.animal_shown[a.index];
        if animal.map != game.map {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        tf.translation = animal_feet(animal.x, animal.y) + Vec3::new(0.0, 0.01, 0.0);
        let sp = species_of(animal.kind);
        // Virado para a direita: `dir` 3 (direita) ou andando para leste.
        let right = animal.dir == 3 || animal.vx > 0.05;
        let moving = animal.vx.abs() + animal.vy.abs() > 0.05;
        // Defasagem em segundos, para os animais não mudarem de comportamento juntos.
        let seed = a.index as f32 * 1.73;
        // Comportamento: anda quando se move, pulinho feliz depois de um carinho, senão pasta/bica
        // ou descansa.
        let (act, frame) = if react {
            (Act::React, ((t * 4.0) as u32 % 2) as u8)
        } else if moving {
            (Act::Walk, ((animal.anim_phase * 1.25) as u32 % 4) as u8)
        } else {
            // Fatia de tempo de 3,2 s em que o animal mantém o mesmo comportamento.
            let slot = ((t + seed) / 3.2).floor() as u32;
            let graze = (slot.wrapping_mul(2_654_435_761) ^ (a.index as u32 * 97)) % 5 < 2;
            if graze {
                // Quadros por segundo da animação de pastar/bicar.
                let speed = if sp == Species::Chicken { 6.0 } else { 2.4 };
                let k = ((t + seed) * speed) as u32;
                (
                    Act::Graze,
                    if (t + seed).rem_euclid(3.2) < 0.3 {
                        0
                    } else {
                        (1 + k % 3) as u8
                    },
                )
            } else {
                (Act::Idle, (((t + seed) * 1.6) as u32 % 4) as u8)
            }
        };
        let variant = if sp == Species::Cow {
            (a.index % 3) as u8
        } else {
            0
        };
        let want = animal_material(
            &mut sprites,
            &mut images,
            &mut std_mats,
            (sp, act, frame, right, wool, variant),
        );
        if mat.0 != want {
            mat.0 = want;
        }
    }
    for (e, mut tf, mut vis) in &mut emote_q {
        let Some(animal) = game.animals.get(e.index) else {
            continue;
        };
        let show =
            animal.map == game.map && dyn_sync.animal_shown.get(e.index).is_some_and(|s| s.1);
        *vis = if show {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if show {
            // Altura do coração acima dos pés (unidades de mundo): galinha é baixa.
            let h = if animal.kind == AnimalKind::Chicken {
                1.05
            } else {
                1.65
            };
            tf.translation =
                animal_feet(animal.x, animal.y) + Vec3::new(0.0, h + (t * 5.0).sin() * 0.04, -0.1);
        }
    }
}

/// Devolve o material do quadro de animal `key` (ver `AnimalFrameKey`), renderizando-o no
/// primeiro uso.
///
/// Mesmo cache preguiçoso de `npc_material`: `creatures::render` desenha o quadro em pixel art
/// (tamanho da célula por espécie, `Species::cell`) só quando a chave é nova.
fn animal_material(
    sprites: &mut SpriteAssets,
    images: &mut Assets<Image>,
    std_mats: &mut Assets<StandardMaterial>,
    key: (Species, Act, u8, bool, bool, u8),
) -> Handle<StandardMaterial> {
    sprites
        .animal_mats
        .entry(key)
        .or_insert_with(|| {
            let (sp, act, frame, right, wool, variant) = key;
            let layer = creatures::render(sp, act, frame, right, wool, variant);
            let (w, h) = sp.cell();
            std_mats.add(sprite_material(images.add(make_pixel_art_image(
                w as u32,
                h as u32,
                layer.bytes(),
            ))))
        })
        .clone()
}

/// Estágio visual de uma cultura: 0 recém-plantada, 1 crescendo (menos da metade dos dias de
/// crescimento), 2 da metade em diante, 3 pronta para colher.
///
/// `days_to_grow` vem da definição da cultura (`CropKind::def`); o `max(1)` protege contra uma
/// definição com 0 dias. Canteiro com código de cultura inválido devolve 0. O resultado indexa
/// `SpriteAssets::crop_mats`.
fn crop_stage(plot: &FarmPlot) -> usize {
    let Some(kind) = CropKind::from_u8(plot.crop) else {
        return 0;
    };
    if plot.harvest_ready {
        return 3;
    }
    let need = kind.def().days_to_grow.max(1);
    if plot.days_grown == 0 {
        0
    } else if plot.days_grown * 2 < need {
        1
    } else {
        2
    }
}

/// Culturas e obstáculos do campo da fazenda, reconstruídos por canteiro alterado.
///
/// Variante "por item" do padrão incremental: em vez de um hash, guarda em `DynamicSync::plots` a
/// cópia de cada `FarmPlot` desenhado e compara só os campos que mudam a aparência (tem cultura,
/// tipo, pronta, estágio, obstáculo). Arado e regado não entram: aparecem no splat
/// (`sync_splat`).
///
/// Fluxo:
///
/// 1. espera o `ImpactGate` (a mudança aparece no golpe da ferramenta), exceto logo após uma troca
///    de cena;
/// 2. troca de cena: esquece tudo (as entidades já foram destruídas com a cena, pois têm
///    `SceneEntity`);
/// 3. só age na fazenda, com a cena da fazenda ativa;
/// 4. troca de estação: destrói todos os sprites e redesenha (obstáculos mudam por estação);
/// 5. para cada canteiro diferente da cópia: destrói o sprite antigo e cria o novo, que pode ser
///    cultura (`crop_mats[tipo][estágio]`), obstáculo macio (com vento), obstáculo rígido ou
///    nada.
///
/// Custo: uma comparação por canteiro por quadro (44 x 32 = 1408); spawns só nos que mudaram. O
/// sprite fica no centro do tile em X, a 0,56 em Z (um pouco ao sul do centro) e 0,01 acima do
/// chão.
pub fn sync_plots(
    mut commands: Commands,
    sim: Res<SimResource>,
    sprites: Res<SpriteAssets>,
    active: Res<ActiveScene>,
    mut ds: ResMut<DynamicSync>,
    gate: Res<ImpactGate>,
    time: Res<Time>,
) {
    let game = &sim.game;
    // Culturas e obstáculos mudam no quadro de impacto da ferramenta, não no clique.
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
    if active.just_changed {
        // As entidades da cena (inclusive os sprites dos canteiros) foram destruídas com a cena
        // antiga.
        ds.plots.clear();
        ds.plot_entities.clear();
        ds.plots_ready = false;
    }
    if game.map != MapId::Farm || active.key.map(|k| k.map()) != Some(MapId::Farm) {
        return;
    }
    let n = game.farm_plots.len();
    if ds.plots_season != Some(game.season) {
        // Obstáculos mudam de aparência a cada estação: redesenha todos.
        ds.plots_season = Some(game.season);
        // `take()` tira a entidade do `Option` (deixando `None`) para destruí-la.
        for e in ds.plot_entities.iter_mut().filter_map(|e| e.take()) {
            commands.entity(e).despawn();
        }
        ds.plots_ready = false;
    }
    if !ds.plots_ready {
        ds.plots = vec![FarmPlot::default(); n];
        ds.plot_entities = vec![None; n];
    }
    for idx in 0..n {
        let cur = game.farm_plots[idx];
        let prev = ds.plots[idx];
        let same = cur.has_crop == prev.has_crop
            && cur.crop == prev.crop
            && cur.harvest_ready == prev.harvest_ready
            && crop_stage(&cur) == crop_stage(&prev)
            && cur.obstacle == prev.obstacle;
        // Com `plots_ready` falso a cópia é só um valor padrão: desenha todos.
        if ds.plots_ready && same {
            continue;
        }
        ds.plots[idx] = cur;
        if let Some(e) = ds.plot_entities[idx].take() {
            commands.entity(e).despawn();
        }
        // Índice linear → tile: coluna `idx % FARM_W`, linha `idx / FARM_W`.
        let x = (idx % FARM_W) as f32 + 0.5;
        let z = (idx / FARM_W) as f32 + 0.56;
        let tf = Transform::from_xyz(x, 0.01, z);
        let entity = if cur.has_crop {
            // `min` protege contra um código de cultura fora da tabela.
            let mat = sprites.crop_mats[(cur.crop as usize).min(CROP_COUNT - 1)][crop_stage(&cur)]
                .clone();
            Some(
                commands
                    .spawn((
                        SceneEntity,
                        Mesh3d(sprites.crop_mesh.clone()),
                        MeshMaterial3d(mat),
                        tf,
                    ))
                    .id(),
            )
        } else if (obstacle::WEED..=obstacle::EGG).contains(&cur.obstacle) {
            // Obstáculo válido (1..=7): usa a versão com vento se existir, senão a rígida.
            let o = cur.obstacle as usize;
            let si = game.season as usize;
            if let Some(m) = &sprites.obstacle_wind[si][o] {
                Some(
                    commands
                        .spawn((
                            SceneEntity,
                            Mesh3d(sprites.obstacle_mesh.clone()),
                            MeshMaterial3d(m.clone()),
                            tf,
                        ))
                        .id(),
                )
            } else {
                sprites.obstacle_rigid[si][o].as_ref().map(|m| {
                    commands
                        .spawn((
                            SceneEntity,
                            Mesh3d(sprites.obstacle_mesh.clone()),
                            MeshMaterial3d(m.clone()),
                            tf,
                        ))
                        .id()
                })
            }
        } else {
            None
        };
        ds.plot_entities[idx] = entity;
    }
    ds.plots_ready = true;
}

/// Mistura `v` no hash `h` com um passo de FNV-1a de 64 bits.
///
/// ```text
/// h = (h XOR v) · 0x100000001b3     (multiplicação com estouro: `wrapping_mul`)
/// ```
///
/// `0x100000001b3` é o primo FNV de 64 bits; os chamadores começam de `0xcbf29ce484222325`, a
/// base ("offset basis") do FNV. O FNV-1a original mistura um byte por passo; aqui cada passo
/// mistura um `u64` inteiro, que o chamador já empacotou (índice, tipo e coordenadas em campos de
/// bits com `<<` e `|`). É rápido e basta para detectar mudanças; não é criptográfico.
fn fnv(h: &mut u64, v: u64) {
    *h ^= v;
    *h = h.wrapping_mul(0x100000001b3);
}

/// Mantém a textura de splat do mapa ativo em dia com solo arado/regado e caminhos de pedra.
///
/// O splat (ver `materials::build_splat_bytes`) é uma imagem com um texel por tile que o shader
/// `terrain.wesl` lê para pintar grama, terra, pedra e canteiros. Na fazenda, a assinatura
/// inclui cada canteiro arado ou regado (índice e dois bits) e todas as decorações colocadas,
/// porque o caminho de pedra muda o tile para `DECOR_PATH`. Nos outros mapas a assinatura é só o
/// id do mapa, então a textura é regerada apenas na troca de cena.
///
/// Quando a assinatura muda, regera todos os bytes (O(tiles)) e os grava em `Image::data`.
/// `Assets::get_mut` marca a imagem como modificada e o Bevy reenvia a textura inteira para a
/// GPU. Respeita o `ImpactGate`: o solo muda no golpe da enxada ou do regador, não no clique.
pub fn sync_splat(
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    mut ds: ResMut<DynamicSync>,
    mut images: ResMut<Assets<Image>>,
    gate: Res<ImpactGate>,
    time: Res<Time>,
) {
    let game = &sim.game;
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
    let Some(key) = active.key else { return };
    // A cena ativa ainda é de outro mapa (a troca acontece em `scene::manage_scene`).
    if key.map() != game.map {
        return;
    }
    // Interiores e mina não têm splat.
    let Some(splat) = &active.splat else { return };
    let mut sig = 0xcbf29ce484222325u64 ^ key.map as u64;
    if game.map == MapId::Farm {
        for (i, p) in game.farm_plots.iter().enumerate() {
            if p.tilled || p.watered {
                // Bits: índice do canteiro << 2 | arado << 1 | regado.
                fnv(
                    &mut sig,
                    (i as u64) << 2 | (p.tilled as u64) << 1 | p.watered as u64,
                );
            }
        }
        // Decorações de todos os mapas: mapa, x, y e tipo em bytes separados.
        for d in &game.decorations {
            fnv(
                &mut sig,
                (d.map as u64) << 24 | (d.x as u64) << 16 | (d.y as u64) << 8 | d.kind as u64,
            );
        }
    }
    if active.just_changed || sig != ds.splat_sig {
        ds.splat_sig = sig;
        if let Some(mut img) = images.get_mut(splat) {
            img.data = Some(build_splat_bytes(game, game.map));
        }
    }
}

/// Estruturas (espantalhos, irrigadores) e decorações colocadas na fazenda e na casa.
///
/// Padrão de assinatura: hash de cada estrutura (só na fazenda, com prefixo `1 << 32`), de cada
/// decoração do mapa atual (prefixo `2 << 32`, que separa os dois tipos de item nas mesmas
/// coordenadas) e da estação. Se nada mudou e a cena não trocou, retorna. Senão destrói as
/// entidades e luzes antigas e reconstrói tudo:
///
/// 1. `push_structure` e `push_decoration` acumulam geometria num `Kit` (um `MeshBuilder` por
///    família de material: fosco, polido, autoiluminado, vento...);
/// 2. `Kit::flush` e `Batches::finish` juntam essa geometria em poucas malhas (uma por material),
///    o que reduz chamadas de desenho;
/// 3. `spawn_scene_mesh` cria uma entidade por malha; cada abajur ganha uma `PointLight` quente
///    (7 000 lm, alcance 5 unidades).
///
/// As entidades levam `SceneEntity`, então somem junto com a cena numa troca de mapa.
#[allow(clippy::too_many_arguments)]
pub fn sync_placed(
    mut commands: Commands,
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    shared: Res<SharedMaterials>,
    mut ds: ResMut<DynamicSync>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let game = &sim.game;
    // Só quando a cena ativa já é a do mapa atual (`Option::map` aplica a função se houver chave).
    if active.key.map(|k| k.map()) != Some(game.map) {
        return;
    }
    let mut sig = 0xcbf29ce484222325u64 ^ game.map as u64;
    if game.map == MapId::Farm {
        for s in &game.structures {
            fnv(
                &mut sig,
                1 << 32 | (s.x as u64) << 16 | (s.y as u64) << 8 | s.kind as u64,
            );
        }
    }
    for d in game.decorations.iter().filter(|d| d.map == game.map) {
        fnv(
            &mut sig,
            2 << 32 | (d.x as u64) << 16 | (d.y as u64) << 8 | d.kind as u64,
        );
    }
    fnv(&mut sig, game.season as u64);
    if !active.just_changed && sig == ds.placed_sig {
        return;
    }
    ds.placed_sig = sig;
    // `mem::take` move o `Vec` para fora deixando um vazio no lugar; `append` junta as luzes.
    let mut stale = std::mem::take(&mut ds.placed_entities);
    stale.append(&mut ds.placed_lights);
    for e in stale {
        // `get_entity` falha se a entidade já não existe (destruída com a cena anterior).
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.despawn();
        }
    }
    let mut kit = Kit::default();
    // Posições das luzes dos abajures (unidades de mundo).
    let mut lights = Vec::new();
    if game.map == MapId::Farm {
        for s in &game.structures {
            push_structure(&mut kit, s.kind, s.x as f32, s.y as f32);
        }
    }
    for d in game.decorations.iter().filter(|d| d.map == game.map) {
        if let Some(l) = push_decoration(&mut kit, game, d.kind, d.x as i32, d.y as i32) {
            lights.push(l);
        }
    }
    let mut b = Batches::default();
    // Grupo de oclusão `None`: o que foi colocado nunca fica translúcido.
    kit.flush("Placed", &mut b, &shared, None);
    // `SceneBuild` aqui é só o recipiente das malhas finalizadas; tamanho e iluminação não são
    // usados. O `unwrap` é seguro: o retorno antecipado acima garante uma chave.
    let mut out =
        crate::scene::SceneBuild::new(active.key.unwrap(), Vec2::ZERO, LightingKind::Outdoor);
    b.finish(&mut meshes, &mut out);
    for m in out.meshes {
        let e = spawn_scene_mesh(&mut commands, &m);
        ds.placed_entities.push(e);
    }
    for pos in lights {
        let e = commands
            .spawn((
                SceneEntity,
                PointLight {
                    color: Color::srgb(1.0, 0.8, 0.5),
                    intensity: 7_000.0,
                    range: 5.0,
                    radius: 0.2,
                    ..Default::default()
                },
                Transform::from_translation(pos),
            ))
            .id();
        ds.placed_lights.push(e);
    }
}

/// Cria a entidade de uma `SceneMesh` (malha + material) com o marcador `SceneEntity` e devolve
/// o `Entity`, para que o chamador possa destruí-la depois.
///
/// O `match` existe porque cada tipo de material é um componente diferente
/// (`MeshMaterial3d<StandardMaterial>`, `MeshMaterial3d<WindMaterial>`, ...): o tipo concreto
/// precisa ser conhecido em tempo de compilação. Malhas que não projetam sombra recebem
/// `NotShadowCaster`. Ao contrário de `scene::spawn_scene`, não adiciona `OccluderGroup`.
pub fn spawn_scene_mesh(commands: &mut Commands, m: &crate::scene::SceneMesh) -> Entity {
    let mut e = commands.spawn((
        SceneEntity,
        Name::new(m.name.clone()),
        Mesh3d(m.mesh.clone()),
        Transform::IDENTITY,
    ));
    match &m.mat {
        SceneMat::Std(h) => e.insert(MeshMaterial3d(h.clone())),
        SceneMat::Wind(h) => e.insert(MeshMaterial3d(h.clone())),
        SceneMat::Terrain(h) => e.insert(MeshMaterial3d(h.clone())),
        SceneMat::Water(h) => e.insert(MeshMaterial3d(h.clone())),
    };
    if !m.cast_shadows {
        e.insert(NotShadowCaster);
    }
    e.id()
}

/// Acrescenta ao `kit` a geometria de uma estrutura no tile `(tx, ty)`: espantalho (0),
/// irrigador (1) ou irrigador avançado (2).
///
/// Coordenadas em unidades de mundo a partir do centro do tile `(cx, cz)`. Espantalho: poste,
/// travessa dos braços, camisa, cabeça de palha, chapéu (aba larga e copa cônica) e tufos de palha
/// nas pontas dos braços, estes na camada `canopy` para balançar ao vento. Irrigador: base de
/// pedra, cano e cabeça metálicos (camada `gloss`) e quatro bicos a 90°; o avançado é dourado e
/// tem uma conta ciano autoiluminada (camada `ember`). `c(r, g, b)` converte uma cor sRGB para os
/// valores lineares usados nos vértices.
fn push_structure(kit: &mut Kit, kind: u8, tx: f32, ty: f32) {
    let (cx, cz) = (tx + 0.5, ty + 0.5);
    match kind {
        // Espantalho.
        0 => {
            let wood = c(0.50, 0.34, 0.20);
            // Poste (1,55 de altura) e travessa dos braços (1,10 de largura).
            kit.solid.push_box(
                Vec3::new(cx - 0.05, 0.0, cz - 0.05),
                Vec3::new(cx + 0.05, 1.55, cz + 0.05),
                wood,
            );
            kit.solid.push_box(
                Vec3::new(cx - 0.55, 1.05, cz - 0.04),
                Vec3::new(cx + 0.55, 1.13, cz + 0.04),
                wood,
            );
            // Camisa azul.
            kit.solid.push_box(
                Vec3::new(cx - 0.22, 0.75, cz - 0.12),
                Vec3::new(cx + 0.22, 1.2, cz + 0.12),
                c(0.42, 0.56, 0.78),
            );
            // Cabeça de palha (elipsoide com três tons, de baixo para cima).
            kit.solid.push_foliage_lobe(
                Vec3::new(cx, 1.42, cz),
                Vec3::new(0.17, 0.17, 0.16),
                4,
                8,
                c(0.86, 0.74, 0.46),
                c(0.94, 0.84, 0.56),
                c(0.98, 0.90, 0.66),
                cx,
            );
            // Chapéu: aba (altura 0,06, raio 0,34 → 0,32) e copa cônica (altura 0,22, raio
            // 0,16 → 0,06).
            kit.solid.push_tapered_cylinder(
                Vec3::new(cx, 1.52, cz),
                0.06,
                0.34,
                0.32,
                10,
                c(0.86, 0.64, 0.30),
                c(0.92, 0.72, 0.36),
            );
            kit.solid.push_tapered_cylinder(
                Vec3::new(cx, 1.58, cz),
                0.22,
                0.16,
                0.06,
                10,
                c(0.86, 0.64, 0.30),
                c(0.92, 0.72, 0.36),
            );
            // Tufos de palha nas pontas dos braços, com vento.
            for side in [-1.0f32, 1.0] {
                kit.canopy.push_foliage_lobe(
                    Vec3::new(cx + side * 0.58, 1.09, cz),
                    Vec3::new(0.08, 0.06, 0.06),
                    3,
                    5,
                    c(0.86, 0.74, 0.40),
                    c(0.94, 0.84, 0.50),
                    c(0.98, 0.92, 0.6),
                    cx + side,
                );
            }
        }
        // Irrigador (1) e irrigador avançado (2).
        _ => {
            // Avançado dourado, comum prateado.
            let metal = if kind == 2 {
                c(0.86, 0.72, 0.34)
            } else {
                c(0.62, 0.64, 0.68)
            };
            // Base de pedra, cano (altura 0,34) e cabeça (topo levemente mais claro).
            kit.solid.push_box(
                Vec3::new(cx - 0.2, 0.0, cz - 0.2),
                Vec3::new(cx + 0.2, 0.08, cz + 0.2),
                c(0.50, 0.48, 0.46),
            );
            kit.gloss.push_tapered_cylinder(
                Vec3::new(cx, 0.08, cz),
                0.34,
                0.06,
                0.05,
                8,
                metal,
                metal,
            );
            kit.gloss.push_tapered_cylinder(
                Vec3::new(cx, 0.42, cz),
                0.08,
                0.14,
                0.08,
                8,
                metal,
                shade_lift(metal),
            );
            // Quatro bicos a cada 90° (π/2), começando em 0,4 rad, com 0,16 de alcance.
            for i in 0..4 {
                let a = i as f32 * std::f32::consts::FRAC_PI_2 + 0.4;
                kit.gloss.push_beam(
                    Vec3::new(cx, 0.46, cz),
                    Vec3::new(cx + a.cos() * 0.16, 0.48, cz + a.sin() * 0.16),
                    0.025,
                    metal,
                );
            }
            if kind == 2 {
                kit.ember.push_box(
                    Vec3::new(cx - 0.03, 0.5, cz - 0.03),
                    Vec3::new(cx + 0.03, 0.56, cz + 0.03),
                    c(0.5, 0.9, 1.0),
                );
            }
        }
    }
}

/// Clareia uma cor em 15% (cada canal × 1,15, limitado a 1; o alfa fica igual).
///
/// Usado no topo da cabeça do irrigador.
fn shade_lift(col: [f32; 4]) -> [f32; 4] {
    kit::shade(col, 1.15)
}

/// Acrescenta ao `kit` uma decoração colocada no tile `(tx, ty)`: caminho de pedra (0), cerca
/// (1), tapete (2), mesa (3), vaso de planta (4) ou abajur (5). Para abajures devolve a posição
/// da luz (0,2 acima da cúpula); para os outros, `None`.
///
/// Caminho: quatro lajes com tom variado ±10% por `hash2` (ruído determinístico pela posição:
/// o mesmo tile sempre gera as mesmas lajes). Cerca: consulta as cercas vizinhas a leste e ao sul
/// para decidir se estende as travessas até elas (um auto-tiling simples). `game` só é lido para
/// essa consulta.
fn push_decoration(kit: &mut Kit, game: &Game, kind: u8, tx: i32, ty: i32) -> Option<Vec3> {
    let (x, z) = (tx as f32, ty as f32);
    let (cx, cz) = (x + 0.5, z + 0.5);
    match kind {
        0 => {
            // `(ox, oz, w)`: canto da laje dentro do tile e lado (a profundidade é 90% do lado).
            for (ox, oz, w) in [
                (0.08f32, 0.1f32, 0.4f32),
                (0.52, 0.12, 0.38),
                (0.12, 0.54, 0.36),
                (0.54, 0.56, 0.36),
            ] {
                let k = 0.9 + hash2(x + ox, z + oz) * 0.2;
                kit.solid.push_box(
                    Vec3::new(x + ox, -0.02, z + oz),
                    Vec3::new(x + ox + w, 0.025, z + oz + w * 0.9),
                    kit::shade(c(0.78, 0.74, 0.68), k),
                );
            }
        }
        1 => {
            // Há outra cerca colocada no tile vizinho `(tx + dx, ty + dy)` deste mapa?
            let same = |dx: i32, dy: i32| {
                game.decorations.iter().any(|d| {
                    d.map == game.map
                        && d.kind == 1
                        && d.x as i32 == tx + dx
                        && d.y as i32 == ty + dy
                })
            };
            kit::push_fence(kit, cx, cz, same(1, 0), same(0, 1));
        }
        2 => kit::push_rug(
            kit,
            x,
            z,
            1.0,
            1.0,
            c(0.30, 0.52, 0.68),
            c(0.94, 0.86, 0.62),
        ),
        3 => {
            kit::push_table(kit, cx, cz, Some(c(0.96, 0.94, 0.86)));
        }
        4 => kit::push_potted_plant(kit, cx, cz, true),
        5 => return Some(kit::push_floor_lamp(kit, cx, cz) + Vec3::Y * 0.2),
        _ => {}
    }
    None
}

/// Ovos esperando nos ninhos do galinheiro (mapa `Coop`).
///
/// Padrão de assinatura: índice e tipo (1 comum, 2 dourado) de cada posição ocupada de
/// `game.coop_eggs` (grade `INDOOR_W` x `INDOOR_H` = 16 x 12). Espera o `ImpactGate`. Ao mudar,
/// destrói e reconstrói todos os ovos: elipsoides com o centro 0,12 acima do chão; o dourado na
/// camada `ember` (autoiluminado), o comum na `gloss` (polido).
#[allow(clippy::too_many_arguments)]
pub fn sync_coop_eggs(
    mut commands: Commands,
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    shared: Res<SharedMaterials>,
    mut ds: ResMut<DynamicSync>,
    mut meshes: ResMut<Assets<Mesh>>,
    gate: Res<ImpactGate>,
    time: Res<Time>,
) {
    let game = &sim.game;
    if game.map != MapId::Coop || active.key.map(|k| k.map()) != Some(MapId::Coop) {
        return;
    }
    // Um ovo sai do ninho quando o clipe de pegar chega nele, não no clique.
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
    let mut sig = 0xcbf29ce484222325u64;
    for (i, &e) in game.coop_eggs.iter().enumerate() {
        if e != 0 {
            // Bits: posição << 2 | tipo (1 ou 2 cabe em 2 bits).
            fnv(&mut sig, (i as u64) << 2 | e as u64);
        }
    }
    if !active.just_changed && sig == ds.eggs_sig {
        return;
    }
    ds.eggs_sig = sig;
    for e in ds.eggs_entities.drain(..) {
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.despawn();
        }
    }
    let mut kit = Kit::default();
    for (i, &egg) in game.coop_eggs.iter().enumerate() {
        if egg == 0 {
            continue;
        }
        let (tx, ty) = ((i % INDOOR_W) as f32, (i / INDOOR_W) as f32);
        // Dourado ou creme.
        let col = if egg == 2 {
            c(1.0, 0.84, 0.30)
        } else {
            c(0.98, 0.95, 0.88)
        };
        // Centro do tile em X, um pouco ao sul do centro em Z.
        let p = Vec3::new(tx + 0.5, 0.12, ty + 0.6);
        if egg == 2 {
            kit.ember
                .push_foliage_lobe(p, Vec3::new(0.11, 0.14, 0.11), 5, 8, col, col, WHITE, p.x);
        } else {
            kit.gloss.push_foliage_lobe(
                p,
                Vec3::new(0.11, 0.14, 0.11),
                5,
                8,
                kit::shade(col, 0.85),
                col,
                WHITE,
                p.x,
            );
        }
    }
    let mut b = Batches::default();
    kit.flush("CoopEggs", &mut b, &shared, None);
    let mut out =
        crate::scene::SceneBuild::new(active.key.unwrap(), Vec2::ZERO, LightingKind::Interior);
    b.finish(&mut meshes, &mut out);
    for m in out.meshes {
        let e = spawn_scene_mesh(&mut commands, &m);
        ds.eggs_entities.push(e);
    }
}

/// Rochas, minérios, gemas, cristais, cogumelos, baús e escadas do andar atual da mina.
///
/// Padrão de assinatura: andar, semente do andar e, para cada tile na faixa `ROCK..=MUSHROOM`,
/// índice, tipo e dano (rochas rachadas mudam de aparência). Ao mudar, destrói e reconstrói todos
/// os props com `scene::mine::push_mine_prop` e incrementa `DynamicSync::rebuilds`. O elevador
/// (`LIFT`) entra na assinatura, mas não é desenhado aqui: faz parte da cena estática da mina.
/// Grade de `MINE_W` x `MINE_H` = 36 x 26 tiles, percorrida inteira a cada quadro em que o gate
/// está aberto.
#[allow(clippy::too_many_arguments)]
pub fn sync_mine_props(
    mut commands: Commands,
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    shared: Res<SharedMaterials>,
    mut ds: ResMut<DynamicSync>,
    mut meshes: ResMut<Assets<Mesh>>,
    gate: Res<ImpactGate>,
    time: Res<Time>,
) {
    let game = &sim.game;
    if game.map != MapId::Mine || active.key.map(|k| k.map()) != Some(MapId::Mine) {
        return;
    }
    // Rochas racham e quebram no quadro de impacto da picareta, não no clique.
    if !active.just_changed && gate.closed(time.elapsed_secs()) {
        return;
    }
    // `as` tem precedência sobre `<<`, e `<<` sobre `^`: a semente entra deslocada 20 bits.
    let mut sig = 0xcbf29ce484222325u64 ^ game.mine_floor as u64 ^ (game.mine_seed as u64) << 20;
    for i in 0..MINE_W * MINE_H {
        let t = game.mine_tiles[i];
        if (tiles::ROCK..=tiles::MUSHROOM).contains(&t) {
            // Bits: índice << 16 | tipo << 8 | dano.
            fnv(
                &mut sig,
                (i as u64) << 16 | (t as u64) << 8 | game.mine_damage[i] as u64,
            );
        }
    }
    if !active.just_changed && sig == ds.mine_sig {
        return;
    }
    ds.mine_sig = sig;
    ds.rebuilds += 1;
    // `drain(..)` esvazia o `Vec` devolvendo cada item; `get_entity` ignora as que já sumiram.
    for e in ds.mine_entities.drain(..) {
        if let Ok(mut ec) = commands.get_entity(e) {
            ec.despawn();
        }
    }
    // Paleta do bioma da faixa de andares atual (as mesmas cores do renderizador 2D).
    let pal = mine_palette(game.mine_floor);
    let mut kit = Kit::default();
    for i in 0..MINE_W * MINE_H {
        let t = game.mine_tiles[i];
        if (tiles::ROCK..=tiles::MUSHROOM).contains(&t) && t != tiles::LIFT {
            push_mine_prop(
                &mut kit,
                t,
                (i % MINE_W) as i32,
                (i / MINE_W) as i32,
                game.mine_damage[i],
                &pal,
                game.mine_floor,
            );
        }
    }
    let mut b = Batches::default();
    kit.flush("MineProps", &mut b, &shared, None);
    let mut out =
        crate::scene::SceneBuild::new(active.key.unwrap(), Vec2::ZERO, LightingKind::Mine);
    b.finish(&mut meshes, &mut out);
    for m in out.meshes {
        let e = spawn_scene_mesh(&mut commands, &m);
        ds.mine_entities.push(e);
    }
}

/// Lado do bloco de grama, em tiles (blocos de 8 x 8).
///
/// Maior = menos entidades e assinaturas, mas cada mudança reconstrói mais grama; menor = o
/// contrário.
const CHUNK: i32 = 8;

/// Grama e flores silvestres dentro do mapa, reconstruídas por bloco de 8 x 8 tiles quando tiles
/// ou canteiros mudam, para que nenhuma folha atravesse solo arado, culturas, caminhos ou
/// decorações colocadas.
///
/// Variante "por bloco" do padrão incremental: cada bloco `(cx, cy)` tem uma assinatura FNV da
/// estação e dos seus tiles (na fazenda, também de arado, cultura e obstáculo de cada canteiro).
///
/// Algoritmo, por quadro:
///
/// 1. troca de cena: esquece todos os blocos (as entidades já foram destruídas com a cena);
/// 2. só age em Fazenda, Vila e Montanha, e só se a cena ativa é do mapa atual;
/// 3. para cada bloco: com o `ImpactGate` fechado, pula os blocos já construídos; calcula a
///    assinatura; se igual à guardada, pula; senão destrói a entidade antiga;
/// 4. orçamento: no máximo 12 blocos reconstruídos por quadro. Os excedentes saem do mapa de
///    assinaturas e são tentados de novo no quadro seguinte, o que espalha o custo depois de uma
///    troca de cena;
/// 5. reconstrução: `kit::push_meadow_tile` em cada tile do bloco (pulando canteiros com
///    obstáculo, que têm sprite próprio) numa malha com o material compartilhado
///    `meadow_foliage_wind`, sem sombra. Um bloco vazio vira uma entidade só com `Transform`,
///    para ficar registrado como construído.
///
/// Custo: com o gate aberto, as assinaturas percorrem todos os tiles do mapa a cada quadro; a
/// malha só é refeita nos blocos alterados. O `HeightField` (que a grama consulta) é criado no
/// máximo uma vez por quadro, e só se algum bloco for reconstruído. A densidade vem de
/// `GraphicsProfile::meadow_tufts_per_tile`. A grama fora dos limites do mapa é estática e fica
/// na cena (`scene`).
#[allow(clippy::too_many_arguments)]
pub fn sync_meadow(
    mut commands: Commands,
    sim: Res<SimResource>,
    active: Res<ActiveScene>,
    shared: Res<SharedMaterials>,
    profile: Res<GraphicsProfile>,
    mut ds: ResMut<DynamicSync>,
    mut meshes: ResMut<Assets<Mesh>>,
    gate: Res<ImpactGate>,
    time: Res<Time>,
) {
    let game = &sim.game;
    let Some(key) = active.key else { return };
    if active.just_changed {
        ds.meadow_sigs.clear();
    }
    // Grama cortada ou arrancada pela enxada some no quadro de impacto da ferramenta; blocos
    // ainda em construção depois de uma troca de cena continuam sendo construídos.
    let hold = !active.just_changed && gate.closed(time.elapsed_secs());
    let map = key.map();
    if map != game.map || !matches!(map, MapId::Farm | MapId::Town | MapId::Mountain) {
        return;
    }
    let (w, h) = game.map_dims(map);
    let (w, h) = (w as i32, h as i32);
    // Criado sob demanda (`get_or_insert_with` abaixo): só se algum bloco for reconstruído.
    let mut field: Option<HeightField> = None;
    let tufts = profile.meadow_tufts_per_tile();
    // Blocos reconstruídos neste quadro (orçamento de 12).
    let mut rebuilt = 0;
    // `(h + CHUNK - 1) / CHUNK` é a divisão arredondada para cima: o último bloco pode ser
    // parcial.
    for cy in 0..(h + CHUNK - 1) / CHUNK {
        for cx in 0..(w + CHUNK - 1) / CHUNK {
            if hold && ds.meadow_sigs.contains_key(&(cx, cy)) {
                continue;
            }
            let mut sig = 0xcbf29ce484222325u64 ^ game.season as u64;
            for ty in cy * CHUNK..((cy + 1) * CHUNK).min(h) {
                for tx in cx * CHUNK..((cx + 1) * CHUNK).min(w) {
                    let t = game.get_tile(map, tx, ty) as u64;
                    // Na fazenda, bits do canteiro: arado | tem cultura << 1 | obstáculo << 2.
                    let p = if map == MapId::Farm {
                        let pl = game.farm_plots[(ty * w + tx) as usize];
                        (pl.tilled as u64) | (pl.has_crop as u64) << 1 | (pl.obstacle as u64) << 2
                    } else {
                        0
                    };
                    fnv(&mut sig, t << 8 | p);
                }
            }
            if let Some((old, e)) = ds.meadow_sigs.get(&(cx, cy)) {
                if *old == sig {
                    continue;
                }
                if let Ok(mut ec) = commands.get_entity(*e) {
                    ec.despawn();
                }
            }
            // Espalha as reconstruções por vários quadros depois de uma troca de cena: sem
            // registro no mapa, o bloco volta a ser tentado no próximo quadro.
            if rebuilt >= 12 {
                ds.meadow_sigs.remove(&(cx, cy));
                continue;
            }
            rebuilt += 1;
            let field = field.get_or_insert_with(|| HeightField::new(game, map));
            let mut mb = MeshBuilder::default();
            for ty in cy * CHUNK..((cy + 1) * CHUNK).min(h) {
                for tx in cx * CHUNK..((cx + 1) * CHUNK).min(w) {
                    if map == MapId::Farm
                        && game.farm_plots[(ty * w + tx) as usize].obstacle != obstacle::NONE
                    {
                        continue;
                    }
                    kit::push_meadow_tile(&mut mb, game, map, field, tx, ty, tufts, game.season);
                }
            }
            // Bloco sem grama: entidade vazia, só para ficar registrado (e sumir com a cena).
            let e = if mb.is_empty() {
                commands.spawn((SceneEntity, Transform::IDENTITY)).id()
            } else {
                commands
                    .spawn((
                        SceneEntity,
                        Name::new("MeadowChunk"),
                        Mesh3d(meshes.add(mb.into_mesh())),
                        MeshMaterial3d(shared.meadow_foliage_wind.clone()),
                        NotShadowCaster,
                        Transform::IDENTITY,
                    ))
                    .id()
            };
            ds.meadow_sigs.insert((cx, cy), (sig, e));
        }
    }
}

/// Borboletas e pardais vindos da simulação (`game.critters`, array fixo de 14 bichinhos).
///
/// Na primeira execução cria uma entidade oculta por bichinho e retorna. Depois, a cada quadro:
///
/// * fora do mapa atual: oculto;
/// * borboleta (`kind == 0`): malha de asas; cor escolhida pela cor RGB da simulação (rosa,
///   amarela, azul ou lilás); altura `0,5 + z/16` unidades; o bater de asas escala o eixo Z
///   local entre 25% e 100% com `|sen(14·t + fase)|`; a rotação em Y por `atan2(vx, vy)` faz o
///   eixo +Z local apontar na direção do voo `(vx, vy)`;
/// * pardal: malha de corpo e cabeça, altura `z/16`, virado para +X ou -X conforme o sinal de
///   `vx`.
///
/// `z` é a altura acima do chão em pixels da simulação (16 por unidade de mundo). Malha e
/// material são reescritos todo quadro, mesmo sem mudança, o que marca os componentes como
/// alterados.
pub fn sync_critters(
    mut commands: Commands,
    sim: Res<SimResource>,
    sprites: Res<SpriteAssets>,
    time: Res<Time>,
    mut q: Query<(
        &CritterSprite,
        &mut Transform,
        &mut Visibility,
        &mut Mesh3d,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let game = &sim.game;
    if q.is_empty() {
        for index in 0..game.critters.len() {
            commands.spawn((
                CritterSprite { index },
                Mesh3d(sprites.butterfly_mesh.clone()),
                MeshMaterial3d(sprites.critter_mats[0].clone()),
                NotShadowCaster,
                Transform::IDENTITY,
                Visibility::Hidden,
            ));
        }
        return;
    }
    let t = time.elapsed_secs();
    for (cs, mut tf, mut vis, mut mesh, mut mat) in &mut q {
        let cr = &game.critters[cs.index];
        if cr.map != game.map {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        let base = sim_to_world(cr.x, cr.y);
        if cr.kind == 0 {
            mesh.0 = sprites.butterfly_mesh.clone();
            // Cor da simulação (`0xRRGGBB`, ignorando o byte alto) → índice em `critter_mats`.
            let ci = match cr.color & 0xFFFFFF {
                0xFF75A0 => 0,
                0xFFD447 => 1,
                0x70C8FF => 2,
                _ => 3,
            };
            mat.0 = sprites.critter_mats[ci].clone();
            let flap = (t * 14.0 + cr.phase).sin();
            tf.translation = base + Vec3::Y * (0.5 + cr.z / 16.0);
            tf.scale = Vec3::new(1.0, 1.0, 0.25 + flap.abs() * 0.75);
            tf.rotation = Quat::from_rotation_y(cr.vx.atan2(cr.vy));
        } else {
            mesh.0 = sprites.bird_mesh.clone();
            mat.0 = sprites.critter_mats[4].clone();
            tf.translation = base + Vec3::Y * (cr.z / 16.0);
            tf.scale = Vec3::ONE;
            tf.rotation = Quat::from_rotation_y(if cr.vx >= 0.0 {
                0.0
            } else {
                std::f32::consts::PI
            });
        }
    }
}

/// Boia de pesca, o "!" da mordida e a linha da vara até a boia.
///
/// Na primeira execução cria a boia (esfera vermelha e branca) e o "!" (barra e ponto), ocultos,
/// e retorna. Os segmentos da linha (`animator::FishLine`) são criados por `animator`.
///
/// A cada quadro, com a pesca ativa (`FishingMode` diferente de `Idle`):
///
/// * boia: na posição da simulação, 0,1 abaixo de `Y = 0`, oscilando ±0,02 a 3 rad/s; desce mais
///   0,05 durante o alerta de mordida;
/// * "!": 0,5 acima da boia, quicando com `|sen(8·t)| · 0,1`, só em `BiteAlert`;
/// * linha: curva da ponta da vara (`PlayerAnim::rod_tip`, calculada por
///   `animator::animate_player` mais cedo neste mesmo quadro) até 0,07 acima da boia.
///
/// Curvatura da linha (parábola de "barriga"):
///
/// ```text
/// P(k) = lerp(a, b, k) - Y · sag · 4·k·(1 - k)      k ∈ [0, 1]
/// ```
///
/// `4k(1 - k)` vale 0 nas pontas e 1 no meio, então `sag` é a flecha máxima em unidades de mundo:
/// 0,35 esperando a mordida (linha frouxa), 0,12 no alerta, 0,05 puxando (esticada). Uma corda
/// pendurada formaria uma catenária; para flechas pequenas a parábola é visualmente equivalente
/// e mais simples. Cada um dos `FISH_LINE_SEGMENTS` segmentos é um paralelepípedo de 1 unidade
/// ao longo de Z: vai para o ponto médio entre `P(k0)` e `P(k1)`, gira para a direção
/// `P(k1) - P(k0)` (`looking_to`) e é esticado em Z pelo comprimento, formando uma polilinha.
/// O(segmentos) por quadro.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_fishing(
    mut commands: Commands,
    sim: Res<SimResource>,
    sprites: Res<SpriteAssets>,
    shared: Res<SharedMaterials>,
    time: Res<Time>,
    anim: Res<PlayerAnim>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bob_q: Query<
        (&mut Transform, &mut Visibility),
        (With<Bobber>, Without<BiteAlert>, Without<FishLine>),
    >,
    mut alert_q: Query<
        (&mut Transform, &mut Visibility),
        (With<BiteAlert>, Without<Bobber>, Without<FishLine>),
    >,
    mut line_q: Query<
        (&FishLine, &mut Transform, &mut Visibility),
        (Without<Bobber>, Without<BiteAlert>),
    >,
) {
    if bob_q.is_empty() {
        let mut b = MeshBuilder::default();
        b.push_foliage_lobe(
            Vec3::new(0.0, 0.06, 0.0),
            Vec3::new(0.09, 0.09, 0.09),
            4,
            8,
            c(0.9, 0.2, 0.2),
            c(0.95, 0.3, 0.25),
            WHITE,
            1.0,
        );
        commands.spawn((
            Bobber,
            Mesh3d(meshes.add(b.into_mesh())),
            MeshMaterial3d(shared.painted_gloss.clone()),
            NotShadowCaster,
            Transform::IDENTITY,
            Visibility::Hidden,
        ));
        let mut a = MeshBuilder::default();
        a.push_box(
            Vec3::new(-0.05, 0.12, -0.02),
            Vec3::new(0.05, 0.5, 0.02),
            WHITE,
        );
        a.push_box(
            Vec3::new(-0.05, 0.0, -0.02),
            Vec3::new(0.05, 0.08, 0.02),
            WHITE,
        );
        commands.spawn((
            BiteAlert,
            Mesh3d(meshes.add(a.into_mesh())),
            MeshMaterial3d(sprites.heart_mat.clone()),
            NotShadowCaster,
            Transform::IDENTITY,
            Visibility::Hidden,
        ));
        return;
    }
    let f = &sim.game.fishing;
    let active = f.mode != FishingMode::Idle;
    let t = time.elapsed_secs();
    let pos = sim_to_world(f.bobber_x, f.bobber_y)
        + Vec3::Y
            * (-0.1 + (t * 3.0).sin() * 0.02
                - if f.mode == FishingMode::BiteAlert {
                    0.05
                } else {
                    0.0
                });
    if let Ok((mut tf, mut vis)) = bob_q.single_mut() {
        *vis = if active {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        tf.translation = pos;
    }
    if let Ok((mut tf, mut vis)) = alert_q.single_mut() {
        *vis = if f.mode == FishingMode::BiteAlert {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        tf.translation = pos + Vec3::Y * (0.5 + (t * 8.0).sin().abs() * 0.1);
    }
    // A linha: da ponta da vara até a boia, com barriga quando frouxa e esticada ao puxar.
    // `ends` só existe com a pesca ativa e a vara visível no quadro atual.
    let ends = match (active, anim.rod_tip) {
        (true, Some(tip)) => Some((tip, pos + Vec3::Y * 0.07)),
        _ => None,
    };
    let sag = match f.mode {
        FishingMode::WaitingBite => 0.35,
        FishingMode::BiteAlert => 0.12,
        _ => 0.05,
    };
    for (seg, mut tf, mut vis) in &mut line_q {
        let Some((a, b)) = ends else {
            *vis = Visibility::Hidden;
            continue;
        };
        // Ponto da parábola na fração `k` do caminho (fórmula na documentação acima).
        let point = |k: f32| a.lerp(b, k) - Vec3::Y * (sag * 4.0 * k * (1.0 - k));
        // Frações inicial e final deste segmento (`seg.0` é o índice do segmento).
        let k0 = seg.0 as f32 / FISH_LINE_SEGMENTS as f32;
        let k1 = (seg.0 + 1) as f32 / FISH_LINE_SEGMENTS as f32;
        let (p0, p1) = (point(k0), point(k1));
        let d = p1 - p0;
        let len = d.length();
        if len < 1e-4 {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        *tf = Transform::from_translation((p0 + p1) * 0.5)
            .looking_to(d / len, Vec3::Y)
            .with_scale(Vec3::new(1.0, 1.0, len));
    }
}

/// Chuva: traços de gota em volta do foco da câmera nos dias chuvosos, ao ar livre.
///
/// Na primeira execução cria um pool fixo de gotas (420 no desktop, 220 na web), cada uma um
/// paralelepípedo fino de 0,42 de altura, e retorna. Depois nenhuma gota é criada ou destruída:
/// cada uma recicla a própria posição com uma fase periódica.
///
/// ```text
/// fx, fz = frac(seed · 97,31), frac(seed · 57,17)    posição pseudoaleatória fixa em 0..1
/// fase   = frac(1,6·t + 13·seed)                      vai de 0 a 1 a cada 0,625 s
/// pos    = foco + ((fx - 0,5)·30 - 0,8·fase, 9·(1 - fase), (fz - 0,5)·28)
/// ```
///
/// Ou seja: uma área de 30 x 28 unidades centrada no foco da câmera; cada gota cai de 9 unidades
/// até o chão e deriva 0,8 para oeste (-X) durante a queda. A rotação de 0,12 rad em Z inclina o
/// traço (topo para -X). As sementes `i · 0,618...` (conjugado da razão áurea) espalham bem os
/// valores de `frac`. Sem chuva, ou em interiores e na mina, todas ficam ocultas. O(gotas) por
/// quadro.
#[allow(clippy::too_many_arguments)]
pub fn sync_weather(
    mut commands: Commands,
    sim: Res<SimResource>,
    sprites: Res<SpriteAssets>,
    active: Res<ActiveScene>,
    profile: Res<GraphicsProfile>,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    cam_q: Query<&MainCamera>,
    mut q: Query<(&RainDrop, &mut Transform, &mut Visibility)>,
) {
    if q.is_empty() {
        let mesh = meshes.add(Cuboid::new(0.015, 0.42, 0.015));
        let count = if *profile == GraphicsProfile::Web {
            220
        } else {
            420
        };
        for i in 0..count {
            commands.spawn((
                RainDrop {
                    seed: i as f32 * 0.6180339,
                },
                Mesh3d(mesh.clone()),
                MeshMaterial3d(sprites.rain_mat.clone()),
                NotShadowCaster,
                Transform::IDENTITY,
                Visibility::Hidden,
            ));
        }
        return;
    }
    let raining =
        sim.game.weather == Weather::Rainy && active.lighting == Some(LightingKind::Outdoor);
    let focus = cam_q.single().map(|c| c.focus).unwrap_or(Vec3::ZERO);
    let t = time.elapsed_secs();
    for (d, mut tf, mut vis) in &mut q {
        if !raining {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Visible;
        let fx = (d.seed * 97.31).fract();
        let fz = (d.seed * 57.17).fract();
        let phase = (t * 1.6 + d.seed * 13.0).fract();
        tf.translation = focus
            + Vec3::new(
                (fx - 0.5) * 30.0 - phase * 0.8,
                9.0 * (1.0 - phase),
                (fz - 0.5) * 28.0,
            );
        tf.rotation = Quat::from_rotation_z(0.12);
    }
}

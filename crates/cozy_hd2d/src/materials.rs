//! Materiais do app HD-2D: as extensões de material com shaders WESL próprios (terreno, água,
//! vento, raio-X), os materiais compartilhados da cena, a textura de splat do terreno e os perfis
//! gráficos (`Desktop` x `Web`).
//!
//! # Onde fica na arquitetura
//!
//! O projeto tem três camadas: o núcleo de simulação em `src/` (crate `fazendinha_wasm`, a fonte
//! da verdade), o frontend 2D em `web/` + `src/render` e este app HD-2D em Bevy
//! (`crates/cozy_hd2d`), que só apresenta o estado do `Game`. Este módulo é usado assim:
//!
//! * `CozyMaterialsPlugin` (adicionado em `main.rs`) embute os shaders e registra os tipos de
//!   material;
//! * `main::setup_materials` chama `create_shared_materials` em `Startup` e insere o resultado
//!   como `Resource`;
//! * os construtores de cena (`scene::farm`, `scene::town`, `scene::mountain`) chamam
//!   `create_terrain_material`;
//! * `actors::sync_splat` regrava a textura de splat com `build_splat_bytes` quando o solo muda;
//! * `lighting::update_lighting` ajusta cores, emissão e parâmetros dos materiais ao longo do dia.
//!
//! # Materiais estendidos no Bevy
//!
//! `StandardMaterial` é o material PBR padrão do Bevy (cor base, rugosidade, metalicidade,
//! emissão, transparência). `ExtendedMaterial<StandardMaterial, X>` reaproveita tudo isso e
//! acrescenta uma extensão `X`, que:
//!
//! * declara dados extras para a GPU com `#[derive(AsBindGroup)]`: `#[uniform(N)]` vira um buffer
//!   uniforme no binding `N`, `#[texture(N)]` uma textura e `#[sampler(N)]` o amostrador dela. Os
//!   bindings da extensão ficam no mesmo grupo dos do material base, por isso as extensões usam
//!   índices a partir de 100, longe dos que o `StandardMaterial` ocupa;
//! * troca estágios do shader pelo trait `MaterialExtension` (`fragment_shader`, `vertex_shader`)
//!   ou ajusta o pipeline de GPU (`specialize`).
//!
//! O shader da extensão declara as mesmas structs e os mesmos `@binding(N)` (por exemplo
//! `@binding(100) var<uniform> terrain_params: TerrainParams`) e chama as funções PBR do Bevy
//! (`pbr_input_from_standard_material`, `apply_pbr_lighting`), então o resultado continua
//! recebendo luz, sombras e névoa. É parecido com estender o shader "Lit" do Unity em vez de
//! escrever um do zero.
//!
//! Structs enviadas como uniform derivam `ShaderType` (crate `encase`), que calcula o layout de
//! memória exigido pelo WGSL (alinhamentos de 4, 8 e 16 bytes). A ordem e os tipos dos campos
//! precisam bater com a struct declarada no shader.
//!
//! | Material          | Extensão           | Shader (`assets/shaders/`) | Troca          |
//! |-------------------|--------------------|----------------------------|----------------|
//! | `TerrainMaterial` | `TerrainExtension` | `terrain.wesl`             | fragment       |
//! | `WaterMaterial`   | `WaterExtension`   | `water.wesl`               | fragment       |
//! | `WindMaterial`    | `WindExtension`    | `wind_foliage.wesl`        | vertex         |
//! | `XrayMaterial`    | `XrayExtension`    | nenhum (shaders padrão)    | profundidade   |
//!
//! # Ordem sugerida de leitura
//!
//! 1. `GraphicsProfile`;
//! 2. as quatro extensões, na ordem do arquivo, cada uma com o shader correspondente ao lado;
//! 3. `CozyMaterialsPlugin`;
//! 4. `build_splat_bytes`, `season_grass_tint` e `create_terrain_material`;
//! 5. `SharedMaterials` e `create_shared_materials`.

use bevy::{
    asset::{uuid_handle, RenderAssetUsages},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        MaterialPlugin,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, CompareFunction, Extent3d, RenderPipelineDescriptor, ShaderType,
        SpecializedMeshPipelineError, TextureDimension, TextureFormat,
    },
    shader::ShaderRef,
};
use fazendinha_wasm::tiles;
use fazendinha_wasm::{
    types::{MapId, Season},
    world::{Game, FARM_W},
};

/// Handle fixo do shader do terreno (`assets/shaders/terrain.wesl`).
///
/// `uuid_handle!` cria, em tempo de compilação, um `Handle<Shader>` identificado por um UUID
/// escrito no código. Esse tipo de handle não conta referências nem depende de carregamento:
/// `CozyMaterialsPlugin::build` insere o código do shader nesse id e
/// `TerrainExtension::fragment_shader` aponta para ele. Os três UUIDs só precisam ser distintos.
pub const TERRAIN_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("9f4a21c8-71d2-4b28-8e51-22a1b43e0101");
/// Handle fixo do shader da água (`assets/shaders/water.wesl`), usado por `WaterExtension`.
pub const WATER_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("9f4a21c8-71d2-4b28-8e51-22a1b43e0102");
/// Handle fixo do shader de vento (`assets/shaders/wind_foliage.wesl`), usado por
/// `WindExtension`.
pub const WIND_SHADER_HANDLE: Handle<Shader> = uuid_handle!("9f4a21c8-71d2-4b28-8e51-22a1b43e0103");

/// Perfil gráfico compartilhado entre o executável nativo (Windows) e o navegador (WebGPU).
///
/// É um `Resource` (dado global único do `App`, lido por sistemas com `Res<GraphicsProfile>`)
/// escolhido em `main.rs`: `default_for_platform`, ou `--profile web|desktop` na linha de
/// comando, ou `?profile=desktop` na URL. O perfil `Web` reduz o custo de GPU: mapa de sombras
/// menor, menos cascatas, menos tufos de grama, menos gotas de chuva (`actors::sync_weather`) e
/// menos partículas de ambiente (`ambience`).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicsProfile {
    /// Qualidade cheia; padrão fora do WASM.
    Desktop,
    /// Qualidade reduzida para o navegador; padrão quando o alvo é `wasm32`.
    Web,
}

impl GraphicsProfile {
    /// Perfil padrão da plataforma de compilação: `Web` em `wasm32`, `Desktop` no resto.
    ///
    /// `cfg!(...)` é resolvido em tempo de compilação e vira um `true`/`false` constante; os dois
    /// ramos continuam sendo compilados (ao contrário de `#[cfg]`, que remove código).
    pub fn default_for_platform() -> Self {
        if cfg!(target_arch = "wasm32") {
            Self::Web
        } else {
            Self::Desktop
        }
    }

    /// Nome curto do perfil, mostrado na linha de desempenho do HUD (`ui::hud`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Desktop => "Desktop",
            Self::Web => "Web",
        }
    }

    /// Lado da textura do mapa de sombras do sol, em texels (2048 ou 1024).
    ///
    /// Lido por `lighting::spawn_lighting` (recurso `DirectionalLightShadowMap`). Maior = sombras
    /// mais nítidas, à custa de memória e tempo de GPU (a área cresce com o quadrado do lado).
    pub fn shadow_map_size(self) -> usize {
        match self {
            Self::Desktop => 2048,
            Self::Web => 1024,
        }
    }

    /// Número de cascatas de sombra do sol (3 ou 2).
    ///
    /// Cascatas dividem a distância da câmera em faixas, cada uma com seu próprio mapa de
    /// sombras: perto da câmera, mais detalhe. Lido por `lighting::build_cascade_config`;
    /// `lighting::update_lighting` desliga as sombras do sol se o valor for 0.
    pub fn shadow_cascades(self) -> usize {
        match self {
            Self::Desktop => 3,
            Self::Web => 2,
        }
    }

    /// Tufos de grama por tile na grama dinâmica (4 ou 2), lido por `actors::sync_meadow`.
    ///
    /// Afeta diretamente o número de vértices das malhas de grama.
    pub fn meadow_tufts_per_tile(self) -> u32 {
        match self {
            Self::Desktop => 4,
            Self::Web => 2,
        }
    }
}

/// Parâmetros uniformes do terreno, lidos por `terrain.wesl` como `terrain_params` (binding 100).
///
/// Layout no buffer: `map_size` (8 bytes) e os dois `f32` ocupam os primeiros 16 bytes;
/// `grass_tint` (`vec4`, alinhado a 16) ocupa os 16 seguintes. Total de 32 bytes, sem
/// preenchimento. Criado em `create_terrain_material`; `lighting::update_lighting` reescreve
/// `sun_warmth` e `dapple_strength` em todos os materiais de terreno.
#[derive(Clone, Copy, Debug, Reflect, ShaderType)]
pub struct TerrainParams {
    /// Tamanho do mapa em tiles (= unidades de mundo): `(largura, profundidade)`.
    ///
    /// O shader divide a posição de mundo `xz` por ele para obter a UV do splat, então o texel
    /// `(tx, ty)` cobre exatamente o tile `[tx, tx + 1] x [ty, ty + 1]`.
    pub map_size: Vec2,
    /// "Calor" da luz do sol: 1,0 de dia, até 0,5 à noite (`1 - noite · 0,5`).
    ///
    /// Escrito por `lighting::update_lighting`; a struct de `terrain.wesl` declara o campo, mas o
    /// fragment shader hoje não o lê.
    pub sun_warmth: f32,
    /// Força das manchas de sol de nuvens passando: 0 = nenhuma, 1 = contraste total.
    ///
    /// No shader: `brilho = mix(0,90, 1,08, mancha) · força + (1 - força)`, ou seja, a cor varia
    /// entre 90% e 108% onde a força é 1. Começa em 0,85; a iluminação ajusta pela hora e reduz na
    /// chuva.
    pub dapple_strength: f32,
    /// rgb: multiplicador sazonal da paleta da grama; w: cobertura de neve (0..1).
    ///
    /// Vem de `season_grass_tint`. No shader, `w` é multiplicado por um ruído para formar manchas
    /// de neve; a neve não cobre o solo arado.
    pub grass_tint: Vec4,
}

/// Extensão do terreno: os parâmetros (binding 100), a textura de splat (101) e o amostrador
/// dela (102).
///
/// `Asset` porque o material estendido inteiro vive em `Assets<TerrainMaterial>`; `AsBindGroup`
/// gera, a partir dos atributos, o código que monta o bind group (o conjunto de recursos que o
/// shader enxerga); `Reflect` permite inspeção em tempo de execução. Os números dos atributos
/// precisam ser iguais aos `@binding(...)` de `terrain.wesl`.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct TerrainExtension {
    /// Parâmetros uniformes, enviados num buffer no binding 100.
    #[uniform(100)]
    pub params: TerrainParams,
    /// Textura de splat do mapa (ver `build_splat_bytes`): textura no binding 101 e amostrador no
    /// 102.
    ///
    /// O amostrador (filtro e modo de borda) vem da própria `Image`, configurado em
    /// `create_terrain_material`.
    #[texture(101)]
    #[sampler(102)]
    pub splat_tex: Handle<Image>,
}

impl MaterialExtension for TerrainExtension {
    /// Troca só o fragment shader do `StandardMaterial` pelo de `terrain.wesl`.
    ///
    /// O vertex shader continua o padrão. O fragment monta a entrada PBR do material base e
    /// sobrescreve cor (grama, terra, pedra, canteiros, neve, manchas de sol), rugosidade e
    /// refletância antes de aplicar a iluminação do Bevy.
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(TERRAIN_SHADER_HANDLE)
    }
}

/// Material do chão dos mapas abertos: PBR padrão + extensão do terreno.
pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExtension>;

/// Parâmetros uniformes da água, lidos por `water.wesl` como `water_params` (binding 100).
///
/// Cores em RGB linear (o shader usa só `.rgb`). O shader escolhe entre raso e fundo pela
/// coordenada UV `x` da malha da água, que codifica a distância à margem (0 na margem, 1 no
/// centro).
#[derive(Clone, Copy, Debug, Reflect, ShaderType)]
pub struct WaterParams {
    /// Cor da água rasa, perto da margem.
    pub shallow_color: Vec4,
    /// Cor da água funda, no centro.
    pub deep_color: Vec4,
    /// Cor da faixa de espuma animada junto à margem.
    pub foam_color: Vec4,
    /// Intensidade dos brilhos de sol na superfície (0 = nenhum).
    ///
    /// Começa em 0,85; `lighting::update_lighting` ajusta pela hora e reduz na chuva.
    pub sparkle_intensity: f32,
    /// Preenchimento sem uso: espelha o campo `_pad` da struct WGSL, para que as duas declarações
    /// continuem idênticas campo a campo.
    pub _pad: Vec3,
}

/// Extensão da água: só os parâmetros uniformes (binding 100).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WaterExtension {
    /// Parâmetros uniformes, enviados num buffer no binding 100.
    #[uniform(100)]
    pub params: WaterParams,
}

impl MaterialExtension for WaterExtension {
    /// Troca o fragment shader pelo de `water.wesl`.
    ///
    /// O shader calcula cor, espuma, brilhos e uma normal ondulada (duas camadas de ruído que
    /// deslizam com o tempo) e sobrescreve rugosidade (0,14) e refletância (0,62). Do material
    /// base valem principalmente o modo de alfa e as flags.
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(WATER_SHADER_HANDLE)
    }
}

/// Material da água: PBR padrão + extensão da água.
pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>;

/// Parâmetros uniformes do vento, lidos por `wind_foliage.wesl` como `wind` (binding 100).
///
/// O vertex shader desloca cada vértice na horizontal, mais no alto do que na base:
///
/// ```text
/// h      = clamp((y_local - anchor_y) / max(height_scale, 0,05), 0, 1,5)
/// curva  = h²                               (base parada, topo mexe mais)
/// t      = tempo · speed
/// fase   = 0,65·X + 0,45·Z                  (posição de mundo: a rajada "viaja" pelo mapa)
/// rajada = 0,7·sen(t + fase) + 0,3·sen(2,1·t + 1,7·fase)
/// X     += rajada · strength · curva
/// Z     += cos(0,85·t + fase) · strength · 0,42 · curva
/// ```
///
/// `y_local` é a altura no espaço da malha: nos sprites é a altura dentro do quad; nas malhas
/// agrupadas da cena (com `Transform::IDENTITY`) coincide com a altura de mundo.
#[derive(Clone, Copy, Debug, Reflect, ShaderType)]
pub struct WindParams {
    /// Amplitude do deslocamento, em unidades de mundo, onde `curva = 1`.
    pub strength: f32,
    /// Multiplicador do tempo: maior = balanço mais rápido.
    pub speed: f32,
    /// Altura local abaixo da qual nada se move (raízes, troncos, a base do sprite).
    pub anchor_y: f32,
    /// Distância acima de `anchor_y` em que a curvatura chega a 1; acima disso continua crescendo
    /// até `h = 1,5` (curva 2,25).
    pub height_scale: f32,
}

/// Extensão de vento: só os parâmetros uniformes (binding 100).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WindExtension {
    /// Parâmetros uniformes, enviados num buffer no binding 100.
    #[uniform(100)]
    pub wind: WindParams,
}

impl MaterialExtension for WindExtension {
    /// Troca só o vertex shader pelo de `wind_foliage.wesl`; o fragment continua o PBR padrão.
    ///
    /// `prepass_vertex_shader` não é sobrescrito, então passes que usam o prepass (como o mapa
    /// de sombras) enxergam a malha sem o balanço.
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(WIND_SHADER_HANDLE)
    }
}

/// Material da vegetação que balança: PBR padrão + extensão de vento.
pub type WindMaterial = ExtendedMaterial<StandardMaterial, WindExtension>;

/// Desenha por cima de tudo (sem teste nem escrita de profundidade): usado só na silhueta do
/// jogador enquanto um prédio ou árvore o esconde.
///
/// Não tem dados nem shader próprio (a struct vazia gera um bind group sem entradas); a única
/// mudança é o estado de profundidade do pipeline, feita em `specialize`. Quem cria o material é
/// `actors::setup_actors`.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct XrayExtension {}

impl MaterialExtension for XrayExtension {
    /// Ajusta o pipeline: o teste de profundidade sempre passa e nada é escrito no buffer de
    /// profundidade.
    ///
    /// O Bevy chama `specialize` ao montar (e guardar em cache) o pipeline de GPU de cada
    /// combinação malha + material. `CompareFunction::Always` deixa cada fragmento passar mesmo
    /// atrás de paredes; `depth_write_enabled = false` evita que a silhueta esconda o que for
    /// desenhado depois. O descritor só tem estado de profundidade se o passe usa um buffer de
    /// profundidade, daí o `if let`. Os demais parâmetros não são usados.
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_compare = Some(CompareFunction::Always);
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// Material da silhueta raio-X: PBR padrão (aqui usado sem iluminação) + extensão raio-X.
pub type XrayMaterial = ExtendedMaterial<StandardMaterial, XrayExtension>;

/// Handles dos materiais compartilhados pela cena inteira, para que as entidades reaproveitem os
/// mesmos materiais em vez de criar um por objeto.
///
/// Um `Handle<T>` é uma referência leve a um asset guardado em `Assets<T>`; clonar o handle não
/// copia o material. Entidades com o mesmo material (e a mesma malha) podem ser agrupadas pelo
/// Bevy em menos chamadas de desenho, e alterar um material compartilhado muda todos os objetos
/// que o usam de uma vez (por exemplo `window_glow` ao anoitecer, em `lighting::update_lighting`).
///
/// Criado em `Startup` por `create_shared_materials` e inserido como `Resource` por
/// `main::setup_materials`. Os materiais `painted*` são brancos e recebem a cor dos vértices
/// (`Mesh::ATTRIBUTE_COLOR`, que o `StandardMaterial` multiplica pela cor base); os demais têm
/// cor própria.
#[derive(Resource, Clone)]
pub struct SharedMaterials {
    /// Água de lagos e rios.
    pub water: Handle<WaterMaterial>,
    /// Copas de árvores e arbustos: balanço amplo e lento a partir de 1,15 de altura (troncos
    /// parados).
    pub tree_canopy_wind: Handle<WindMaterial>,
    /// Grama e flores: balanço curto e rápido desde o chão, sem culling (folhas visíveis dos dois
    /// lados). Usado pela grama dinâmica de `actors::sync_meadow` e pela grama fora do mapa.
    pub meadow_foliage_wind: Handle<WindMaterial>,
    /// Reboco creme das paredes das construções da fazenda.
    pub plaster_cream: Handle<StandardMaterial>,
    /// Madeira escura (nogueira): vigas e troncos de árvores.
    pub timber_walnut: Handle<StandardMaterial>,
    /// Madeira clara (carvalho).
    pub timber_oak: Handle<StandardMaterial>,
    /// Telhado de terracota (estilo 0 da casa e os demais telhados da fazenda).
    pub roof_terracotta: Handle<StandardMaterial>,
    /// Paredes vermelhas do celeiro.
    pub barn_red: Handle<StandardMaterial>,
    /// Paredes verde-sálvia do galinheiro.
    pub coop_sage: Handle<StandardMaterial>,
    /// Pedra das construções da fazenda.
    pub stone_warm: Handle<StandardMaterial>,
    /// Tijolo das chaminés.
    pub brick_chimney: Handle<StandardMaterial>,
    /// Ferro escuro, parcialmente metálico (`metallic` 0,65).
    pub iron_dark: Handle<StandardMaterial>,
    /// Vidro das janelas vistas de fora: azulado de dia, aceso em tom quente à noite
    /// (`lighting::update_lighting` ajusta cor e emissão).
    pub window_glow: Handle<StandardMaterial>,
    /// Vidro de lampiões: sempre um pouco aceso, forte à noite (ajustado pela iluminação).
    pub lantern_glow: Handle<StandardMaterial>,
    /// Sombra de contato sob personagens e animais: azul-escuro translúcido, sem iluminação.
    pub shadow_disc: Handle<StandardMaterial>,
    /// Retícula amarela do tile alvo (`actors::sync_reticle`).
    pub tile_selector: Handle<StandardMaterial>,
    /// Baforadas de fumaça das chaminés e da forja.
    pub smoke_puff: Handle<StandardMaterial>,
    /// Partículas flutuantes de `scene::spawn_scene`: vaga-lumes à noite, pólen de dia, poeira em
    /// interiores (`scene::animate_scene_fx` troca cor e emissão quando o modo muda).
    pub firefly_glow: Handle<StandardMaterial>,
    /// Superfícies foscas coloridas por vértice (a maioria dos props, interiores, fachadas da
    /// vila).
    pub painted: Handle<StandardMaterial>,
    /// Superfícies polidas coloridas por vértice (vidro, verniz, acabamentos de metal).
    pub painted_gloss: Handle<StandardMaterial>,
    /// Substituto translúcido (26% de opacidade) de um prédio que esconde o jogador enquanto ele
    /// passa atrás (`actors::sync_player`).
    pub painted_ghost: Handle<StandardMaterial>,
    /// Telhado azul (estilo 1 da casa).
    pub roof_blue: Handle<StandardMaterial>,
    /// Telhado rosado (estilo 2 da casa).
    pub roof_rose: Handle<StandardMaterial>,
    /// Brilho quente autoiluminado de lâmpadas, brasas da forja e cristais (colorido por
    /// vértice).
    pub ember_glow: Handle<StandardMaterial>,
    /// Marcador no chão quando o alvo do clique está fora de alcance (retícula vermelha).
    pub tile_blocked: Handle<StandardMaterial>,
    /// Gotículas do chafariz.
    pub droplet: Handle<StandardMaterial>,
    /// Vidraças vistas de dentro (céu claro de dia, céu noturno depois do anoitecer).
    pub window_indoor: Handle<StandardMaterial>,
}

/// Plugin que embute os shaders WESL e registra os quatro tipos de material estendido.
///
/// Um `Plugin` do Bevy agrupa configuração do `App` (recursos, sistemas, outros plugins) para ser
/// instalada de uma vez; este é adicionado em `main.rs` junto dos plugins padrão.
pub struct CozyMaterialsPlugin;

impl Plugin for CozyMaterialsPlugin {
    /// Insere o código dos três shaders em `Assets<Shader>` sob os handles fixos e adiciona um
    /// `MaterialPlugin` por tipo de material.
    ///
    /// `include_str!` copia o arquivo `.wesl` para dentro do binário em tempo de compilação: não
    /// há leitura de arquivo durante a execução (a alternativa, `ShaderRef::Path`, carregaria o
    /// arquivo pelo `AssetServer`). O segundo argumento de `Shader::from_wesl` é o caminho que
    /// identifica o shader. O `Result` de `insert` é descartado.
    ///
    /// `MaterialPlugin::<M>` registra o asset `M` e prepara os pipelines de renderização e a
    /// extração dos materiais para o mundo de render; sem ele, um `MeshMaterial3d<M>` não seria
    /// desenhado.
    fn build(&self, app: &mut App) {
        // Bloco próprio: o empréstimo mutável de `Assets<Shader>` (tirado de `app.world_mut()`)
        // termina no `}` e libera `app` para o `add_plugins` abaixo.
        {
            let mut shaders = app.world_mut().resource_mut::<Assets<Shader>>();
            let _ = shaders.insert(
                &TERRAIN_SHADER_HANDLE,
                Shader::from_wesl(
                    include_str!("../assets/shaders/terrain.wesl"),
                    "shaders/terrain.wesl",
                ),
            );
            let _ = shaders.insert(
                &WATER_SHADER_HANDLE,
                Shader::from_wesl(
                    include_str!("../assets/shaders/water.wesl"),
                    "shaders/water.wesl",
                ),
            );
            let _ = shaders.insert(
                &WIND_SHADER_HANDLE,
                Shader::from_wesl(
                    include_str!("../assets/shaders/wind_foliage.wesl"),
                    "shaders/wind_foliage.wesl",
                ),
            );
        }

        app.add_plugins((
            MaterialPlugin::<TerrainMaterial>::default(),
            MaterialPlugin::<WaterMaterial>::default(),
            MaterialPlugin::<WindMaterial>::default(),
            MaterialPlugin::<XrayMaterial>::default(),
        ));
    }
}

/// Cria uma `Image` RGBA8 nítida (filtro "vizinho mais próximo") para sprites e ícones de pixel
/// art.
///
/// * `width`, `height`: tamanho em pixels; `rgba`: `width · height · 4` bytes, linha a linha, de
///   cima para baixo (normalmente `Layer::bytes` de `pixelart`).
/// * Formato `Rgba8UnormSrgb`: os bytes são cores em sRGB e a GPU os converte para linear ao
///   amostrar, que é o espaço em que a iluminação calcula.
/// * `ImageSampler::nearest()`: ao ampliar, cada pixel vira um quadrado nítido em vez de borrar.
/// * `MAIN_WORLD | RENDER_WORLD`: os bytes ficam também na memória da CPU (além da GPU), o que
///   permite reescrever a imagem depois; o quadro do jogador é atualizado assim em
///   `animator::animate_player`.
///
/// Usada por `actors` (jogador, NPCs, animais, culturas), `animator` e `ui` (ícones).
pub fn make_pixel_art_image(width: u32, height: u32, rgba: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Gera os bytes RGBA da textura de splat de um mapa: um texel por tile da simulação.
///
/// Uma "splat map" é uma textura de controle: em vez de cor, cada canal diz ao shader qual
/// superfície pintar naquele ponto do chão. Esta é gerada na CPU a partir dos tiles do `Game` e
/// lida pelo fragment shader `terrain.wesl`.
///
/// Canais (bytes 0..255; o shader os lê como 0..1):
///
/// * R = superfície: 0 grama; 128 terra (estrada de terra, placa, margens de água e frentes de
///   porta); 140 capacho de porta; 150 entrada de caverna; 200 paredão de rocha; 235 água (fica sob
///   a malha da água); 255 pedra (calçamento, chafariz, mosaico de rosas, canteiro elevado e o
///   caminho de pedra colocado pelo jogador);
/// * G = 255 se o canteiro está arado (só na fazenda);
/// * B = 255 se o canteiro está regado (só na fazenda);
/// * A = 255 sempre (o shader não usa).
///
/// Como o shader transforma R em máscaras (`smoothstep(a, b, x)` sobe suavemente de 0 em `a` a 1
/// em `b`):
///
/// ```text
/// terra = smoothstep(0,16, 0,44, r) · (1 - smoothstep(0,68, 0,88, r))
/// pedra = smoothstep(0,70, 0,92, r)
/// ```
///
/// Assim 128..150 (≈ 0,50..0,59) dão terra pura, 200 (≈ 0,78) mistura terra e pedra, 235 e 255
/// dão pedra. O shader amostra a textura duas vezes: com filtro bilinear e UV perturbada por ruído
/// (`splat_soft`, transições orgânicas entre grama e caminho) e no centro exato do tile
/// (`splat_tile`, bordas nítidas dos canteiros arados em G/B, com sulcos e solo molhado).
///
/// Linhas na ordem `ty` (norte → sul), colunas `tx` (oeste → leste); o texel de `(tx, ty)`
/// começa no byte `(ty · w + tx) · 4`. Custo O(w · h), com até 6 leituras de tile por texel.
/// Chamada por `create_terrain_material` e por `actors::sync_splat` quando o solo muda.
pub fn build_splat_bytes(game: &Game, map: MapId) -> Vec<u8> {
    let (w, h) = game.map_dims(map);
    let mut bytes = vec![0u8; w * h * 4];
    for ty in 0..h {
        for tx in 0..w {
            let t = game.get_tile(map, tx as i32, ty as i32);
            let mut surface_r = match t {
                tiles::DIRT_PATH | tiles::SIGN => 128u8,
                // Calçamento, base do chafariz, lajes da praça e o caminho de pedra do jogador
                // (`DECOR_PATH`, 34).
                tiles::COBBLESTONE
                | tiles::FOUNTAIN
                | tiles::ROSE_INLAY
                | tiles::RAISED_PLANTER
                | tiles::DECOR_PATH => 255u8,
                tiles::WATER => 235u8,
                tiles::DOOR_MAT => 140u8,
                tiles::CAVE_ENTRANCE => 150u8,
                tiles::CLIFF => 200u8,
                _ => 0u8,
            };
            // `near(dx, dy, ids)`: o vizinho em `(tx + dx, ty + dy)` é um dos `ids`? Fora do mapa
            // `get_tile` devolve `TREE`, então a borda nunca conta como água.
            let near = |dx: i32, dy: i32, ids: &[u8]| {
                ids.contains(&game.get_tile(map, tx as i32 + dx, ty as i32 + dy))
            };
            // Margem de areia em volta da água (4 vizinhos) e terra batida na frente de cada
            // porta: o tile logo ao sul do capacho, o lado voltado para a câmera.
            if surface_r == 0
                && (near(1, 0, &[tiles::WATER])
                    || near(-1, 0, &[tiles::WATER])
                    || near(0, 1, &[tiles::WATER])
                    || near(0, -1, &[tiles::WATER]))
            {
                surface_r = 128;
            }
            if surface_r == 0 && near(0, -1, &[tiles::DOOR_MAT]) {
                surface_r = 128;
            }
            // Faixas fixas de terra batida na fazenda (tiles escritos à mão): diante do celeiro
            // (porta em 30,5), do galinheiro (porta em 36,5) e da caixa de remessa e do poço
            // (linha 6, tx 12..15).
            if map == MapId::Farm
                && surface_r == 0
                && (((28..=32).contains(&tx) && (6..=7).contains(&ty))
                    || ((35..=37).contains(&tx) && ty == 6)
                    || ((11..=16).contains(&tx) && ty == 7))
            {
                surface_r = 128;
            }
            let idx = (ty * w + tx) * 4;
            bytes[idx] = surface_r;
            if map == MapId::Farm {
                // Na fazenda `w == FARM_W`, então o índice do canteiro é o mesmo do tile.
                let plot = game.farm_plots[ty * FARM_W + tx];
                bytes[idx + 1] = if plot.tilled { 255 } else { 0 };
                bytes[idx + 2] = if plot.watered { 255 } else { 0 };
            }
            bytes[idx + 3] = 255;
        }
    }
    bytes
}

/// Tinta sazonal do chão: `rgb` multiplica a paleta da grama e `w` controla a neve. No inverno a
/// grama que aparece entre as manchas de neve vira palha dormente em vez do verde de primavera.
///
/// * Primavera `(1, 1, 1, 0)`: a paleta original do shader;
/// * Verão `(1,10, 1,02, 0,80, 0)`: mais quente, menos azul;
/// * Outono `(1,55, 0,92, 0,52, 0)`: puxa para o laranja;
/// * Inverno `(1,85, 0,62, 1,0, 0,72)`: palha, com neve de intensidade 0,72.
///
/// Chamada por `create_terrain_material`. A estação faz parte da chave de cena (`SceneKey`), então
/// trocar de estação reconstrói a cena e, com ela, o material com a tinta nova.
pub fn season_grass_tint(season: Season) -> Vec4 {
    match season {
        Season::Primavera => Vec4::new(1.0, 1.0, 1.0, 0.0),
        Season::Verao => Vec4::new(1.10, 1.02, 0.80, 0.0),
        Season::Outono => Vec4::new(1.55, 0.92, 0.52, 0.0),
        Season::Inverno => Vec4::new(1.85, 0.62, 1.0, 0.72),
    }
}

/// Cria a textura de splat e o material de terreno de um mapa aberto (Fazenda, Vila, Montanha).
///
/// Chamada pelos construtores de cena (`scene::farm`, `scene::town`, `scene::mountain`) ao montar
/// a cena. Recebe os armazéns de assets onde registrar a imagem e o material, o `Game` (só
/// leitura) e o mapa. Devolve o handle do material (para a malha do chão) e o da imagem de splat
/// (guardado em `ActiveScene::splat` para `actors::sync_splat` regravar).
///
/// A imagem tem `w x h` texels (um por tile) no formato `Rgba8Unorm`, **sem** sRGB: são dados, não
/// cores, e o shader precisa ler exatamente `byte / 255`. Amostrador:
///
/// * `ClampToEdge`: fora de `[0, 1]` repete a borda em vez de dar a volta no mapa;
/// * filtro `Linear` (bilinear) ao ampliar e reduzir: entre os centros de dois tiles os valores se
///   misturam, o que dá as transições suaves de `splat_soft` no shader;
/// * `mipmap_filter: Nearest`: a imagem não tem mipmaps, só o nível 0.
///
/// O `StandardMaterial` base é branco e fosco; o fragment shader do terreno sobrescreve cor,
/// rugosidade e refletância. `sun_warmth` e `dapple_strength` começam em 1,0 e 0,85 e
/// `lighting::update_lighting` os ajusta depois.
pub fn create_terrain_material(
    images: &mut Assets<Image>,
    terrain_mats: &mut Assets<TerrainMaterial>,
    game: &Game,
    map: MapId,
) -> (Handle<TerrainMaterial>, Handle<Image>) {
    let (w, h) = game.map_dims(map);
    let mut splat_img = Image::new(
        Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        build_splat_bytes(game, map),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    splat_img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Nearest,
        ..Default::default()
    });
    let splat_image = images.add(splat_img);
    let terrain = terrain_mats.add(TerrainMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.88,
            reflectance: 0.22,
            ..Default::default()
        },
        extension: TerrainExtension {
            params: TerrainParams {
                map_size: Vec2::new(w as f32, h as f32),
                sun_warmth: 1.0,
                dapple_strength: 0.85,
                grass_tint: season_grass_tint(game.season),
            },
            splat_tex: splat_image.clone(),
        },
    });
    (terrain, splat_image)
}

/// Cria todos os materiais compartilhados e devolve o `SharedMaterials` com os handles.
///
/// Chamada uma vez em `Startup` por `main::setup_materials` (e pelo teste de contagem de
/// vértices em `scene`). `_images` não é usado. Cada `add` registra um asset e devolve o `Handle`.
///
/// Campos de `StandardMaterial` usados aqui:
///
/// * `perceptual_roughness` (0..1): 0 espelhado, 1 totalmente fosco;
/// * `reflectance` (0..1): força do reflexo especular de materiais não metálicos (0,5 é o padrão
///   do Bevy);
/// * `metallic` (0..1): 0 dielétrico (madeira, pedra), 1 metal;
/// * `emissive` (`LinearRgba`, pode passar de 1): luz própria, somada independentemente da
///   iluminação da cena;
/// * `unlit`: mostra a cor base sem cálculo de luz;
/// * `AlphaMode::Blend`: translucidez por mistura (desenhado depois dos opacos, ordenado por
///   distância);
/// * `depth_bias`: desloca a profundidade do material em direção à câmera, para que marcadores
///   rentes ao chão não "briguem" com ele (z-fighting);
/// * `cull_mode: None`: desenha as duas faces de cada triângulo.
pub fn create_shared_materials(
    _images: &mut Assets<Image>,
    std_mats: &mut Assets<StandardMaterial>,
    water_mats: &mut Assets<WaterMaterial>,
    wind_mats: &mut Assets<WindMaterial>,
) -> SharedMaterials {
    // Água: o shader sobrescreve rugosidade e refletância; daqui valem o modo `Blend` (o shader
    // devolve alfa entre 0,82 na margem e 0,94 no centro) e as flags do material.
    let water = water_mats.add(WaterMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.12,
            reflectance: 0.65,
            ..Default::default()
        },
        extension: WaterExtension {
            params: WaterParams {
                shallow_color: Vec4::new(0.18, 0.80, 0.86, 1.0),
                deep_color: Vec4::new(0.06, 0.44, 0.74, 1.0),
                foam_color: Vec4::new(0.94, 0.99, 1.00, 1.0),
                sparkle_intensity: 0.85,
                _pad: Vec3::ZERO,
            },
        },
    });

    // Copas: balanço amplo (0,085) e lento, ancorado a 1,15 de altura (troncos parados), com a
    // curvatura chegando a 1 a 2,35 acima disso.
    let tree_canopy_wind = wind_mats.add(WindMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.78,
            reflectance: 0.24,
            ..Default::default()
        },
        extension: WindExtension {
            wind: WindParams {
                strength: 0.085,
                speed: 1.55,
                anchor_y: 1.15,
                height_scale: 2.35,
            },
        },
    });

    // Grama: balanço curto (0,065) e mais rápido, ancorado no chão; a curvatura chega a 1 a 0,42
    // de altura. Sem culling: as lâminas são planas e vistas dos dois lados.
    let meadow_foliage_wind = wind_mats.add(WindMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.76,
            reflectance: 0.22,
            cull_mode: None,
            ..Default::default()
        },
        extension: WindExtension {
            wind: WindParams {
                strength: 0.065,
                speed: 2.15,
                anchor_y: 0.0,
                height_scale: 0.42,
            },
        },
    });

    // Fábrica dos materiais brancos coloridos por vértice: só rugosidade e refletância variam.
    let painted = |rough: f32, refl: f32| StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: rough,
        reflectance: refl,
        ..Default::default()
    };
    // No literal da struct os campos são associados por nome; a ordem aqui não precisa seguir a
    // declaração.
    SharedMaterials {
        painted: std_mats.add(painted(0.84, 0.22)),
        painted_gloss: std_mats.add(painted(0.34, 0.45)),
        painted_ghost: std_mats.add(StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 1.0, 0.26),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.9,
            ..Default::default()
        }),
        roof_blue: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.30, 0.47, 0.66),
            perceptual_roughness: 0.72,
            reflectance: 0.28,
            ..Default::default()
        }),
        roof_rose: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.76, 0.42, 0.55),
            perceptual_roughness: 0.74,
            reflectance: 0.28,
            ..Default::default()
        }),
        ember_glow: std_mats.add(StandardMaterial {
            base_color: Color::WHITE,
            emissive: LinearRgba::rgb(1.6, 1.0, 0.45),
            perceptual_roughness: 0.5,
            ..Default::default()
        }),
        tile_blocked: std_mats.add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.42, 0.36, 0.55),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            depth_bias: 4.0,
            ..Default::default()
        }),
        droplet: std_mats.add(StandardMaterial {
            base_color: Color::srgba(0.82, 0.95, 1.0, 0.75),
            emissive: LinearRgba::rgb(0.10, 0.16, 0.22),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.1,
            ..Default::default()
        }),
        window_indoor: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.86, 0.95, 1.0),
            emissive: LinearRgba::rgb(1.4, 1.6, 1.8),
            perceptual_roughness: 0.2,
            ..Default::default()
        }),
        water,
        tree_canopy_wind,
        meadow_foliage_wind,
        plaster_cream: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.96, 0.92, 0.84),
            perceptual_roughness: 0.86,
            reflectance: 0.20,
            ..Default::default()
        }),
        timber_walnut: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.35, 0.22, 0.14),
            perceptual_roughness: 0.82,
            reflectance: 0.22,
            ..Default::default()
        }),
        timber_oak: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.58, 0.39, 0.23),
            perceptual_roughness: 0.80,
            reflectance: 0.24,
            ..Default::default()
        }),
        roof_terracotta: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.74, 0.34, 0.24),
            perceptual_roughness: 0.74,
            reflectance: 0.28,
            ..Default::default()
        }),
        barn_red: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.68, 0.24, 0.21),
            perceptual_roughness: 0.82,
            reflectance: 0.22,
            ..Default::default()
        }),
        coop_sage: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.54, 0.68, 0.49),
            perceptual_roughness: 0.80,
            reflectance: 0.22,
            ..Default::default()
        }),
        stone_warm: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.62, 0.61, 0.58),
            perceptual_roughness: 0.90,
            reflectance: 0.18,
            ..Default::default()
        }),
        brick_chimney: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.66, 0.35, 0.28),
            perceptual_roughness: 0.88,
            reflectance: 0.18,
            ..Default::default()
        }),
        iron_dark: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.22, 0.24, 0.27),
            metallic: 0.65,
            perceptual_roughness: 0.45,
            ..Default::default()
        }),
        // Começa apagado; `lighting::update_lighting` acende (cor quente e emissão) ao anoitecer.
        window_glow: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.62, 0.80, 0.94),
            emissive: LinearRgba::NONE,
            perceptual_roughness: 0.20,
            reflectance: 0.65,
            ..Default::default()
        }),
        lantern_glow: std_mats.add(StandardMaterial {
            base_color: Color::srgb(0.95, 0.88, 0.72),
            emissive: LinearRgba::rgb(0.3, 0.2, 0.08),
            perceptual_roughness: 0.28,
            ..Default::default()
        }),
        // Sombra de contato: 22% de opacidade (a malha ainda esmaece até 0 na borda pela cor dos
        // vértices). `depth_bias` 2,0, menor que o das retículas (4,0).
        shadow_disc: std_mats.add(StandardMaterial {
            base_color: Color::srgba(0.07, 0.11, 0.20, 0.22),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            depth_bias: 2.0,
            ..Default::default()
        }),
        tile_selector: std_mats.add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.95, 0.62, 0.82),
            emissive: LinearRgba::rgb(0.55, 0.48, 0.16),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            depth_bias: 4.0,
            ..Default::default()
        }),
        smoke_puff: std_mats.add(StandardMaterial {
            base_color: Color::srgba(0.95, 0.96, 0.98, 0.42),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..Default::default()
        }),
        firefly_glow: std_mats.add(StandardMaterial {
            base_color: Color::srgba(0.96, 0.92, 0.46, 0.92),
            emissive: LinearRgba::rgb(2.4, 2.0, 0.45),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..Default::default()
        }),
    }
}

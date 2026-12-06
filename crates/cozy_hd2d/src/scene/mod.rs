//! Gerência da cena 3D estática do HD-2D, derivada do mapa atual da simulação.
//!
//! # Onde fica na arquitetura
//!
//! O núcleo de simulação (`src/`, crate `fazendinha_wasm`) é a fonte da verdade: o `Game` guarda
//! os grids de tiles de cada mapa, o mapa atual (`Game::map`), a estação, o andar e a semente da
//! mina e o nível/estilo da casa. Neste app Bevy o `Game` vive dentro do `Resource`
//! `SimResource` (arquitetura híbrida: simulação em Rust puro, ECS só para apresentação; ver
//! `docs/adr/0002-ecs-hibrido-simulacao-em-resource.md`). Este módulo apenas *lê* o `Game` e
//! monta a geometria 3D equivalente; nunca escreve na simulação.
//!
//! Toda a geometria estática sai de `Game::get_tile`, então colisões, portas e interações têm
//! uma única definição, no núcleo: uma parede 3D está onde está porque o tile `tiles::WALL` está
//! lá, e não o contrário. O frontend 2D (`web/` + `src/render`) lê os mesmos tiles.
//!
//! # Fluxo
//!
//! ```text
//! manage_scene (schedule Update, logo depois de step_simulation)
//!   key = SceneKey::of(game)            mapa + estação + andar/semente + variante da casa
//!   key == cena ativa e mesmo epoch?    não faz nada (caso de quase todos os quadros)
//!   senão:
//!     despawn de toda entidade com SceneEntity
//!     key fora do cache? -> build_scene -> farm | town | mountain | mine | interior ::build
//!     spawn_scene(cena do cache)        1 entidade por malha, luz, baforada e partícula
//! animate_scene_fx (Update, a cada quadro): fumaça, partículas no ar e jato da fonte
//! ```
//!
//! # Estático x dinâmico
//!
//! A cena montada aqui só usa dados que não mudam durante a visita ao mapa ou que fazem parte da
//! `SceneKey`. O que muda jogando (plantações, decorações do jogador, ovos, rochas da mina, a
//! grama dentro dos limites do mapa) é sincronizado por sistemas de `actors.rs` (`sync_plots`,
//! `sync_placed`, `sync_coop_eggs`, `sync_mine_props`, `sync_meadow`...), que também marcam suas
//! entidades com `SceneEntity` para que sumam junto na troca de cena.
//!
//! # Desenho em lote (batching)
//!
//! Os construtores acumulam triângulos em `MeshBuilder`s (`meshes.rs`) agrupados por material
//! compartilhado (`Batches` aqui, `kit::Kit` em `kit.rs`). No fim, cada grupo vira **uma** malha
//! e **uma** entidade com `Transform::IDENTITY` (os vértices já estão em coordenadas de mundo).
//! O número de entidades de malha de um mapa é o número de grupos (algumas dezenas), e não o
//! número de objetos. As cores vêm por vértice sobre materiais brancos, então um único material
//! serve a objetos de muitas cores.
//!
//! # Oclusão (raio-X e silhueta)
//!
//! Cada construtor também registra caixas alinhadas aos eixos (`Occluder`) em volta do que é alto
//! (casas, árvores, falésias). `actors::sync_player` lança raios do corpo do jogador em direção à
//! câmera; se algum raio atravessa uma caixa, a silhueta do jogador é desenhada por cima de tudo
//! e, se a caixa tem grupo (`OccluderGroup`), o prédio inteiro fica translúcido.
//!
//! # Ordem sugerida de leitura
//!
//! 1. este arquivo: `SceneKey`, `SceneBuild`, `Batches`, `manage_scene`, `spawn_scene`;
//! 2. `ground.rs`: relevo e água a partir dos tiles (e a invariante "andável = `Y = 0`");
//! 3. `kit.rs`: o kit modular de props (árvores, cercas, casas, móveis);
//! 4. um mapa externo (`farm.rs`, `town.rs`, `mountain.rs`) e depois `interior.rs` e `mine.rs`.

// Um construtor por mapa (ou família de mapas), mais o relevo/água e o kit de props comuns.
pub mod farm;
pub mod ground;
pub mod interior;
pub mod kit;
pub mod mine;
pub mod mountain;
pub mod town;

use std::collections::HashMap;

use bevy::{light::NotShadowCaster, prelude::*};
use fazendinha_wasm::{types::MapId, world::Game};

use crate::{
    lighting::CozyNightPointLight,
    materials::{GraphicsProfile, SharedMaterials, TerrainMaterial, WaterMaterial, WindMaterial},
    meshes::MeshBuilder,
    sim::SimResource,
};

/// Marca toda entidade que pertence à cena ativa: é o rótulo usado para apagá-la na troca.
///
/// Um `Component` no Bevy é um dado anexado a uma entidade (como um componente de GameObject no
/// Unity, mas sem comportamento: a lógica fica nos sistemas). Este não tem campos; é um
/// *marcador*, usado só como filtro (`Query<Entity, With<SceneEntity>>`). Quem insere:
/// `spawn_scene` e os sistemas dinâmicos de `actors.rs`. Quem apaga: `manage_scene`.
#[derive(Component)]
pub struct SceneEntity;

/// Grupo de oclusão de uma malha: um prédio inteiro (ou outro conjunto alto) que fica
/// translúcido enquanto esconde o jogador.
///
/// O `u16` é o id do grupo (por exemplo `town::GROUP_GENERAL`) e é o mesmo de
/// `Occluder::group`. Inserido por `spawn_scene` nas malhas com `SceneMesh::group`; lido por
/// `actors::sync_player`, que troca o material dessas malhas por `painted_ghost` (ou as esconde,
/// quando o material não é um `StandardMaterial`) enquanto o jogador está atrás do prédio.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct OccluderGroup(pub u16);

/// Uma baforada de fumaça subindo de uma chaminé ou da forja.
///
/// `spawn_scene` cria 6 por respiro (`SceneBuild::smoke_vents`); `animate_scene_fx` as move.
#[derive(Component)]
pub struct SmokePuff {
    /// Ponto de saída da fumaça, em unidades de mundo (topo da chaminé).
    pub vent: Vec3,
    /// Fração do ciclo de vida da baforada, em `0..1`: 0 = acabou de sair, perto de 1 = quase
    /// dissipada. Avança `0,24` por segundo real (um ciclo leva cerca de 4,2 s).
    pub phase: f32,
}

/// Partícula flutuante de ambiente: pólen de dia, vaga-lume à noite, poeira nos interiores.
///
/// A aparência muda trocando o material compartilhado `firefly_glow` (ver `animate_scene_fx`),
/// não cada entidade.
#[derive(Component)]
pub struct AmbientDrifter {
    /// Centro da órbita, em unidades de mundo (vem de `SceneBuild::drifters`).
    pub home: Vec3,
    /// Defasagem do movimento (soma-se ao tempo em segundos), para as partículas não andarem em
    /// sincronia; vale `índice * 2,37`.
    pub seed: f32,
}

/// Uma gota do jato animado da fonte da praça (10 gotas por fonte).
#[derive(Component)]
pub struct FountainJet {
    /// Centro da fonte no chão, em unidades de mundo (devolvido por `kit::push_fountain`).
    pub base: Vec3,
    /// Fração do voo da gota, em `0..1`; avança `0,9` por segundo real.
    pub phase: f32,
}

/// Identidade de uma cena construída: tudo o que, se mudar, exige outra geometria estática.
///
/// É a chave do cache (`SceneCache::scenes`) e o que `manage_scene` compara a cada quadro para
/// saber se precisa trocar de cena. Por que cada campo está aqui:
///
/// * `map`: cada mapa tem seu grid de tiles e seu construtor;
/// * `season`: árvores, grama, canteiros e neve mudam com a estação (só nos mapas externos);
/// * `mine_floor` e `mine_seed`: as paredes de cada andar saem da semente, e cada entrada num
///   andar sorteia uma semente nova (`Game::enter_mine_floor`); revisitar o mesmo número de
///   andar é, portanto, outra cena;
/// * `variant`: na fazenda, a reforma (`house_level`) e a cor do telhado (`house_style`) mudam a
///   geometria e o material da casa.
///
/// Campos que não se aplicam ao mapa ficam em 0 (ver `SceneKey::of`): assim um interior visto
/// no verão e no inverno reaproveita a mesma cena. Deriva `Hash` e `Eq` para servir de chave de
/// `HashMap`, e `Copy` porque são só 12 bytes de inteiros.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneKey {
    /// `MapId` como número (`MapId::Farm = 0` ... `MapId::Mountain = 10`).
    pub map: u8,
    /// `Season` como número; sempre 0 em interiores e na mina.
    pub season: u8,
    /// Andar da mina (`1..=100`); 0 fora da mina.
    pub mine_floor: u16,
    /// Semente do layout do andar (`Game::mine_seed`); 0 fora da mina.
    pub mine_seed: u32,
    /// Fazenda: `house_level * 4 + house_style` (reforma 0..=2 e telhado 0..=2 mudam a
    /// geometria da casa). Como o estilo cabe em 2 bits, cada par gera um valor único. 0 nos
    /// outros mapas.
    pub variant: u16,
}

impl SceneKey {
    /// Calcula a chave da cena que o `Game` pede agora.
    ///
    /// Barato (só lê campos), por isso `manage_scene` pode chamá-la todo quadro. Note que
    /// `MapId::is_indoor` também vale para a mina, então a mina ignora a estação.
    pub fn of(game: &Game) -> Self {
        let mine = game.map == MapId::Mine;
        Self {
            map: game.map as u8,
            season: if game.map.is_indoor() {
                0
            } else {
                game.season as u8
            },
            mine_floor: if mine { game.mine_floor } else { 0 },
            mine_seed: if mine { game.mine_seed } else { 0 },
            variant: if game.map == MapId::Farm {
                game.house_level as u16 * 4 + game.house_style as u16
            } else {
                0
            },
        }
    }

    /// Converte o campo numérico `map` de volta para `MapId`.
    pub fn map(self) -> MapId {
        MapId::from_u8(self.map)
    }
}

/// O material de uma malha da cena, de qualquer um dos quatro tipos usados pelo HD-2D.
///
/// Um `Handle<T>` é uma referência contada para um asset guardado em `Assets<T>` (parecido com
/// uma referência a um asset no Unity): clonar o handle não copia o material. Como o componente
/// `MeshMaterial3d<M>` é genérico no tipo do material, uma lista heterogênea de malhas precisa
/// deste enum para guardar handles de tipos diferentes; `spawn_scene` desembrulha cada variante.
#[derive(Clone)]
pub enum SceneMat {
    /// Material PBR padrão do Bevy (madeira, pedra, vidro, brilhos...).
    Std(Handle<StandardMaterial>),
    /// `ExtendedMaterial` com shader de vértice de vento (copas, grama, flores).
    Wind(Handle<WindMaterial>),
    /// `ExtendedMaterial` do chão, que pinta grama/terra/pedra a partir do mapa de splat.
    Terrain(Handle<TerrainMaterial>),
    /// `ExtendedMaterial` da superfície da água (cor rasa/funda, espuma, brilho).
    Water(Handle<WaterMaterial>),
}

impl SceneMat {
    /// Diz se dois materiais são exatamente o mesmo asset (mesma variante e mesmo id).
    ///
    /// Compara `AssetId`s, não o conteúdo: dois materiais iguais criados separadamente contam
    /// como diferentes. É o critério de agrupamento de `Batches`.
    fn same(&self, other: &SceneMat) -> bool {
        match (self, other) {
            (SceneMat::Std(a), SceneMat::Std(b)) => a.id() == b.id(),
            (SceneMat::Wind(a), SceneMat::Wind(b)) => a.id() == b.id(),
            (SceneMat::Terrain(a), SceneMat::Terrain(b)) => a.id() == b.id(),
            (SceneMat::Water(a), SceneMat::Water(b)) => a.id() == b.id(),
            _ => false,
        }
    }
}

/// Uma malha pronta da cena: vira exatamente uma entidade em `spawn_scene`.
#[derive(Clone)]
pub struct SceneMesh {
    /// Nome da entidade (componente `Name`), útil no inspetor e nos testes, por exemplo
    /// `"Tavern_solid"` ou `"FarmTerrain"`.
    pub name: String,
    /// A malha já com vértices em coordenadas de mundo (a entidade usa `Transform::IDENTITY`).
    pub mesh: Handle<Mesh>,
    /// O material compartilhado do lote.
    pub mat: SceneMat,
    /// Grupo de oclusão (vira o componente `OccluderGroup`); `None` = nunca fica translúcida.
    pub group: Option<u16>,
    /// Se a malha projeta sombra; `false` insere `NotShadowCaster` (vidros, brilhos, grama,
    /// chão e água, que só recebem sombra).
    pub cast_shadows: bool,
}

/// Uma luz pontual da cena (lampião, janela, lareira, forja, tocha da mina).
#[derive(Clone, Copy)]
pub struct SceneLight {
    /// Posição em unidades de mundo.
    pub pos: Vec3,
    /// Cor da luz.
    pub color: Color,
    /// Intensidade máxima, na unidade do `PointLight` do Bevy (lúmens).
    pub intensity: f32,
    /// Alcance em unidades de mundo (tiles): além dele a luz não ilumina.
    pub range: f32,
    /// Lampiões e janelas só acendem depois do entardecer; lareiras, forjas e luzes da mina
    /// ficam sempre acesas. Quando `true`, a luz nasce com intensidade 0 e
    /// `lighting::update_lighting` a acende pelo componente `CozyNightPointLight`.
    pub night_only: bool,
    /// Se a luz gera mapa de sombra (`shadow_maps_enabled`); todas as luzes criadas pelos
    /// construtores atuais usam `false`, e a sombra da cena vem só do sol.
    pub shadows: bool,
}

/// Qual regime de iluminação a cena usa; lido por `lighting.rs`, `audio.rs`, `ambience.rs` e
/// `actors.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingKind {
    /// Mapas externos: sol, céu e névoa seguem a hora do dia, a estação e o clima.
    Outdoor,
    /// Interiores: luz ambiente quente; as janelas mostram a hora do dia lá fora.
    Interior,
    /// Mina: escuridão com as luzes do bioma e o lampião do jogador.
    Mine,
}

/// Caixa alinhada aos eixos (AABB) que pode esconder o jogador da câmera.
///
/// Não é desenhada: serve só ao teste de oclusão de `actors::sync_player`, que lança raios de
/// três alturas do corpo do jogador na direção da câmera e verifica se atravessam a caixa
/// (método das "fatias", ou *slab test*).
#[derive(Clone, Copy, Debug)]
pub struct Occluder {
    /// Canto mínimo, em unidades de mundo.
    pub min: Vec3,
    /// Canto máximo, em unidades de mundo.
    pub max: Vec3,
    /// Grupo de malhas que fica translúcido quando esta caixa esconde o jogador; `None` (árvores,
    /// casas da fazenda, falésias) só ativa a silhueta do jogador.
    pub group: Option<u16>,
}

/// Tudo o que um construtor de mapa produz: a "receita" completa de uma cena.
///
/// É o valor guardado no cache. Contém handles (malhas, materiais, imagem de splat) e dados
/// simples (luzes, oclusores, pontos de efeito); `spawn_scene` transforma isso em entidades.
/// Clonar é barato no que pesa: clonar um `Handle` só incrementa um contador de referência.
#[derive(Clone)]
pub struct SceneBuild {
    /// A chave para a qual a cena foi construída.
    pub key: SceneKey,
    /// As malhas em lote (uma entidade cada).
    pub meshes: Vec<SceneMesh>,
    /// As luzes pontuais (uma entidade cada).
    pub lights: Vec<SceneLight>,
    /// Caixas que podem esconder o jogador (copiadas para `ActiveScene::occluders`).
    pub occluders: Vec<Occluder>,
    /// Pontos de saída de fumaça, em unidades de mundo (6 baforadas por ponto).
    pub smoke_vents: Vec<Vec3>,
    /// Centros das partículas flutuantes, em unidades de mundo (1 partícula por ponto).
    pub drifters: Vec<Vec3>,
    /// Centro da fonte da praça, se o mapa tiver uma (10 gotas animadas).
    pub fountain: Option<Vec3>,
    /// Textura de splat do terreno (um texel por tile), criada em
    /// `materials::create_terrain_material`; `actors::sync_splat` a reescreve quando o solo muda
    /// (arado, caminhos). `None` em interiores e na mina.
    pub splat: Option<Handle<Image>>,
    /// Regime de iluminação.
    pub lighting: LightingKind,
    /// Tamanho jogável em tiles (largura, altura do grid do núcleo): limites da câmera.
    pub size: Vec2,
}

impl SceneBuild {
    /// Cria uma cena vazia para `key`, com o tamanho jogável em tiles e o regime de luz.
    pub fn new(key: SceneKey, size: Vec2, lighting: LightingKind) -> Self {
        Self {
            key,
            meshes: Vec::new(),
            lights: Vec::new(),
            occluders: Vec::new(),
            smoke_vents: Vec::new(),
            drifters: Vec::new(),
            fountain: None,
            splat: None,
            lighting,
            size,
        }
    }

    /// Acrescenta uma malha já pronta (terreno, água, um lote montado à mão), sem grupo de
    /// oclusão. `name` vira o `Name` da entidade.
    pub fn push(
        &mut self,
        name: impl Into<String>,
        mesh: Handle<Mesh>,
        mat: SceneMat,
        cast_shadows: bool,
    ) {
        self.meshes.push(SceneMesh {
            name: name.into(),
            mesh,
            mat,
            group: None,
            cast_shadows,
        });
    }

    /// Acrescenta uma luz pontual sem sombra. `pos` em unidades de mundo, `intensity` em
    /// lúmens, `range` em tiles; `night_only` = só acende à noite (ver `SceneLight`).
    pub fn light(&mut self, pos: Vec3, color: Color, intensity: f32, range: f32, night_only: bool) {
        self.lights.push(SceneLight {
            pos,
            color,
            intensity,
            range,
            night_only,
            shadows: false,
        });
    }
}

/// Lotes de geometria indexados por (nome, material, grupo de oclusão); cada lote vira uma
/// malha no fim.
///
/// Por que agrupar: juntar os objetos que usam o mesmo material numa só malha faz o mapa ser
/// desenhado por uma entidade por lote, e não uma por objeto (menos entidades para o ECS e para
/// a extração do renderizador, menos chamadas de desenho). O preço é que um lote é indivisível:
/// não dá para mover, esconder ou trocar o material de só uma parte. Por isso o grupo de
/// oclusão entra na chave (cada prédio da vila é um lote separado e pode ficar translúcido
/// sozinho) e o que muda jogando fica fora (em `actors.rs`).
///
/// ```text
/// list[i] = (nome, material, grupo, projeta_sombra, MeshBuilder)
/// get("Tavern_solid", painted, Some(4)) -> procura (nome, material, grupo) iguais
///                                         ou cria um lote novo; devolve o builder
/// finish() -> um Mesh asset + um SceneMesh por lote não vazio
/// ```
///
/// A busca é linear em `list`, o que basta para as poucas dezenas de lotes de um mapa.
#[derive(Default)]
pub struct Batches {
    /// Os lotes, na ordem de criação: (nome, material, grupo, projeta sombra, geometria).
    list: Vec<(String, SceneMat, Option<u16>, bool, MeshBuilder)>,
}

impl Batches {
    /// Devolve o builder do lote (nome, material, grupo), criando-o se preciso; a geometria
    /// desse lote projeta sombra.
    pub fn get(&mut self, name: &str, mat: &SceneMat, group: Option<u16>) -> &mut MeshBuilder {
        self.get_with(name, mat, group, true)
    }

    /// Igual a `Batches::get`, para geometria que não deve projetar sombra (brilhos, vidros,
    /// decalques, grama).
    pub fn get_unshadowed(
        &mut self,
        name: &str,
        mat: &SceneMat,
        group: Option<u16>,
    ) -> &mut MeshBuilder {
        self.get_with(name, mat, group, false)
    }

    /// Implementação comum de `get` e `get_unshadowed`.
    ///
    /// Basta um pedido "sem sombra" para o lote inteiro deixar de projetar sombra: a flag só
    /// passa de `true` para `false`, nunca volta.
    fn get_with(
        &mut self,
        name: &str,
        mat: &SceneMat,
        group: Option<u16>,
        shadows: bool,
    ) -> &mut MeshBuilder {
        let pos = self
            .list
            .iter()
            .position(|(n, m, g, _, _)| n == name && m.same(mat) && *g == group);
        let idx = match pos {
            Some(i) => {
                if !shadows {
                    self.list[i].3 = false;
                }
                i
            }
            None => {
                self.list.push((
                    name.to_string(),
                    mat.clone(),
                    group,
                    shadows,
                    MeshBuilder::default(),
                ));
                self.list.len() - 1
            }
        };
        &mut self.list[idx].4
    }

    /// Converte cada lote não vazio num asset `Mesh` (em `meshes`) e o acrescenta a `out`.
    ///
    /// Consome `self`: os vetores de vértices são movidos para a malha, sem cópia. Lotes vazios
    /// são ignorados (não criam entidade).
    pub fn finish(self, meshes: &mut Assets<Mesh>, out: &mut SceneBuild) {
        for (name, mat, group, shadows, builder) in self.list {
            if builder.is_empty() {
                continue;
            }
            out.meshes.push(SceneMesh {
                name,
                mesh: meshes.add(builder.into_mesh()),
                mat,
                group,
                cast_shadows: shadows,
            });
        }
    }
}

/// Cenas já construídas, mantidas entre visitas: ir e voltar entre a fazenda e a vila
/// reaproveita as malhas em vez de gerá-las de novo.
///
/// Um `Resource` no Bevy é um valor global único no `World` (um "singleton" acessível a qualquer
/// sistema por `Res<T>`/`ResMut<T>`). Registrado com `init_resource` em `main.rs`.
///
/// Política de descarte (aplicada por `manage_scene` só quando precisa construir uma chave nova):
/// guarda um único andar da mina e só as cenas externas da estação atual; interiores (que
/// ignoram a estação) ficam até um `epoch` novo. Assim o cache não cresce sem limite.
#[derive(Resource, Default)]
pub struct SceneCache {
    /// As cenas por chave.
    pub scenes: HashMap<SceneKey, SceneBuild>,
    /// Quantas construções aconteceram desde o início (cache misses).
    pub builds: u32,
    /// Quanto tempo cada construção levou (milissegundos), para o relatório de benchmark
    /// (`showcase.rs`) e o aquecimento (`warmup.rs`, que o esvazia).
    pub build_log: Vec<(SceneKey, f32)>,
}

/// Estado da cena que está na tela agora; lido por câmera, luz, áudio e atores.
#[derive(Resource, Default)]
pub struct ActiveScene {
    /// Chave da cena ativa; `None` antes da primeira construção.
    pub key: Option<SceneKey>,
    /// Regime de iluminação da cena ativa.
    pub lighting: Option<LightingKind>,
    /// Caixas de oclusão da cena ativa (cópia de `SceneBuild::occluders`), testadas a cada
    /// quadro por `actors::sync_player`.
    pub occluders: Vec<Occluder>,
    /// Textura de splat do terreno da cena ativa (ver `SceneBuild::splat`).
    pub splat: Option<Handle<Image>>,
    /// Tamanho jogável em tiles (limites da câmera).
    pub size: Vec2,
    /// `true` só no quadro seguinte a uma troca de cena: a câmera pula para o jogador em vez de
    /// deslizar e os sistemas dinâmicos de `actors.rs` reconstroem tudo. `manage_scene` zera a
    /// flag no começo de cada execução.
    pub just_changed: bool,
    /// Contador de trocas de cena; `lighting.rs` o usa na chave do seu próprio cache para
    /// recalcular a iluminação depois de cada troca.
    pub transitions: u32,
    /// O `SimResource::epoch` para o qual a cena foi construída. O epoch sobe quando o `Game`
    /// inteiro é substituído (novo jogo, carregar save, fim do aquecimento); aí o cache todo é
    /// descartado, porque as cenas guardadas vieram de outro `Game`.
    pub epoch: u32,
}

/// Contexto emprestado aos construtores de cena: onde guardar os assets criados.
///
/// O tempo de vida `'a` diz que o contexto só existe enquanto os empréstimos dos
/// `ResMut<Assets<...>>` de `manage_scene` (ou do `testing::Rig`) existirem.
pub struct BuildCtx<'a> {
    /// Coleção de malhas: cada lote finalizado é adicionado aqui.
    pub meshes: &'a mut Assets<Mesh>,
    /// Coleção de imagens (a textura de splat do terreno).
    pub images: &'a mut Assets<Image>,
    /// Coleção de materiais de terreno (um por mapa externo construído).
    pub terrain_mats: &'a mut Assets<TerrainMaterial>,
    /// Materiais compartilhados por todas as cenas, criados uma vez na inicialização.
    pub shared: &'a SharedMaterials,
    /// Perfil gráfico (desktop ou web).
    pub profile: GraphicsProfile,
}

/// Constrói a cena de `key` chamando o construtor do mapa certo.
///
/// Os sete interiores compartilham `interior::build` (o mapa vem em `key.map`). Função pura em
/// relação ao `Game` (só lê); os efeitos colaterais são os assets adicionados a `ctx`.
pub fn build_scene(ctx: &mut BuildCtx, game: &Game, key: SceneKey) -> SceneBuild {
    match key.map() {
        MapId::Farm => farm::build(ctx, game, key),
        MapId::Town => town::build(ctx, game, key),
        MapId::Mountain => mountain::build(ctx, game, key),
        MapId::Mine => mine::build(ctx, game, key),
        _ => interior::build(ctx, game, key),
    }
}

/// Sistema que troca o mundo visível quando a simulação entra em outro mapa, andar ou estação
/// (ou quando o `Game` inteiro é substituído).
///
/// Roda no `Update`, encadeado logo depois de `step_simulation` (ver `main.rs`), então enxerga o
/// estado do `Game` já avançado neste quadro, e antes dos sistemas `sync_*` de `actors.rs`, que
/// dependem de `ActiveScene`.
///
/// Parâmetros de sistema do Bevy usados aqui: `Res<T>`/`ResMut<T>` (leitura/escrita de um
/// `Resource`), `Query<Entity, With<SceneEntity>>` (todas as entidades com o marcador; `With`
/// filtra sem ler o componente) e `Commands` (fila de alterações estruturais, como spawn e
/// despawn, aplicadas pelo Bevy num ponto de sincronização depois do sistema; por isso a cena
/// antiga e a nova nunca coexistem na tela).
///
/// Algoritmo:
///
/// ```text
/// 1. just_changed = false
/// 2. key = SceneKey::of(game); new_game = epoch mudou
/// 3. se key == ativa e !new_game: retorna            (caminho de quase todos os quadros)
/// 4. se new_game: esvazia o cache inteiro
/// 5. despawn de toda entidade SceneEntity            (malhas, luzes, efeitos, dinâmicos)
/// 6. se key não está no cache:
///      descarta: outros andares da mina, cenas externas de outra estação,
///                o mesmo mapa com outra variante
///      constrói (medindo o tempo em ms), guarda no cache
/// 7. spawn_scene(cena do cache); atualiza ActiveScene; just_changed = true
/// ```
///
/// Custo: O(1) nos quadros sem troca. Numa troca, O(entidades da cena) para despawn/spawn e, se
/// houver cache miss, o custo da construção (que percorre o grid de tiles do mapa).
#[allow(clippy::too_many_arguments)]
pub fn manage_scene(
    mut commands: Commands,
    sim: Res<SimResource>,
    mut active: ResMut<ActiveScene>,
    mut cache: ResMut<SceneCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut terrain_mats: ResMut<Assets<TerrainMaterial>>,
    shared: Res<SharedMaterials>,
    profile: Res<GraphicsProfile>,
    existing: Query<Entity, With<SceneEntity>>,
) {
    active.just_changed = false;
    let key = SceneKey::of(&sim.game);
    // Um epoch diferente significa outro `Game` (novo jogo, save carregado): nada do cache vale.
    let new_game = active.epoch != sim.epoch;
    if active.key == Some(key) && !new_game {
        return;
    }
    if new_game {
        cache.scenes.clear();
        active.epoch = sim.epoch;
    }
    // Apaga também as entidades dinâmicas de `actors.rs`; elas se reconstroem ao ver
    // `just_changed`.
    for e in &existing {
        commands.entity(e).despawn();
    }
    if !cache.scenes.contains_key(&key) {
        // Mantém um único andar da mina e só as cenas externas da estação atual; descarta também
        // a versão antiga de um mapa cuja variante mudou (casa reformada ou repintada).
        cache.scenes.retain(|k, _| {
            let other_mine = k.map == MapId::Mine as u8 && key.map == MapId::Mine as u8;
            let stale_season =
                k.season != key.season && !k.map().is_indoor() && !key.map().is_indoor();
            let stale_variant = k.map == key.map && k.variant != key.variant;
            !other_mine && !stale_season && !stale_variant
        });
        let mut ctx = BuildCtx {
            meshes: &mut meshes,
            images: &mut images,
            terrain_mats: &mut terrain_mats,
            shared: &shared,
            profile: *profile,
        };
        // `bevy::platform::time::Instant` funciona também no WASM, onde `std::time::Instant`
        // não está disponível.
        let started = bevy::platform::time::Instant::now();
        let built = build_scene(&mut ctx, &sim.game, key);
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        debug_assert!(built.key == key, "scene builder returned another key");
        cache.build_log.push((built.key, ms));
        cache.builds += 1;
        cache.scenes.insert(key, built);
    }
    // Cópia da receita: clonar os handles só incrementa contadores de referência; a geometria
    // em si continua única em `Assets<Mesh>`.
    let scene = cache.scenes.get(&key).expect("scene just cached").clone();
    spawn_scene(&mut commands, &scene, &shared);
    active.key = Some(key);
    active.lighting = Some(scene.lighting);
    active.occluders = scene.occluders.clone();
    active.splat = scene.splat.clone();
    active.size = scene.size;
    active.just_changed = true;
    active.transitions += 1;
}

/// Cria as entidades de uma cena a partir da receita (`SceneBuild`); todas recebem
/// `SceneEntity`.
///
/// Entidades criadas:
///
/// * uma por `SceneMesh`: `Mesh3d` + `MeshMaterial3d` do tipo certo + `Transform::IDENTITY`
///   (os vértices já estão no mundo), mais `NotShadowCaster` e `OccluderGroup` quando cabem;
/// * uma `PointLight` por `SceneLight`; as noturnas nascem apagadas e ganham
///   `CozyNightPointLight`, que `lighting.rs` usa para acendê-las ao anoitecer;
/// * 6 `SmokePuff` por respiro de fumaça, com fases espalhadas (`i / 6`) para formar uma coluna
///   contínua, defasadas entre chaminés (`+ índice * 0,37`);
/// * um `AmbientDrifter` por ponto de partícula e 10 `FountainJet` se houver fonte.
///
/// As baforadas, partículas e gotas usam malhas e materiais compartilhados (`actors::shared_*`,
/// `SharedMaterials`), então não criam assets novos.
fn spawn_scene(commands: &mut Commands, scene: &SceneBuild, shared: &SharedMaterials) {
    for m in &scene.meshes {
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
        if let Some(g) = m.group {
            e.insert(OccluderGroup(g));
        }
    }
    for l in &scene.lights {
        let mut e = commands.spawn((
            SceneEntity,
            PointLight {
                color: l.color,
                intensity: if l.night_only { 0.0 } else { l.intensity },
                range: l.range,
                // Raio físico da fonte de luz (unidades de mundo): suaviza o brilho especular.
                radius: 0.3,
                shadow_maps_enabled: l.shadows,
                ..Default::default()
            },
            Transform::from_translation(l.pos),
        ));
        if l.night_only {
            e.insert(CozyNightPointLight {
                max_intensity: l.intensity,
            });
        }
    }
    let puff = shared.smoke_puff.clone();
    for (vi, vent) in scene.smoke_vents.iter().enumerate() {
        for i in 0..6 {
            commands.spawn((
                SceneEntity,
                SmokePuff {
                    vent: *vent,
                    phase: i as f32 / 6.0 + vi as f32 * 0.37,
                },
                Mesh3d(crate::actors::shared_puff_mesh()),
                MeshMaterial3d(puff.clone()),
                NotShadowCaster,
                Transform::from_translation(*vent),
            ));
        }
    }
    for (i, home) in scene.drifters.iter().enumerate() {
        commands.spawn((
            SceneEntity,
            AmbientDrifter {
                home: *home,
                seed: i as f32 * 2.37,
            },
            Mesh3d(crate::actors::shared_mote_mesh()),
            MeshMaterial3d(shared.firefly_glow.clone()),
            NotShadowCaster,
            Transform::from_translation(*home),
        ));
    }
    if let Some(base) = scene.fountain {
        for i in 0..10 {
            commands.spawn((
                SceneEntity,
                FountainJet {
                    base,
                    phase: i as f32 / 10.0,
                },
                Mesh3d(crate::actors::shared_droplet_mesh()),
                MeshMaterial3d(shared.droplet.clone()),
                NotShadowCaster,
                Transform::from_translation(base),
            ));
        }
    }
}

/// Sistema que anima a fumaça das chaminés, as partículas flutuantes e o jato da fonte da cena
/// ativa; roda a cada quadro no `Update` (depois da câmera).
///
/// As três `Query` pedem `&mut Transform`. O Bevy recusa (pânico B0001) duas consultas
/// mutáveis que possam acessar o mesmo componente da mesma entidade; os filtros `Without<...>`
/// provam ao agendador que os três conjuntos de entidades são disjuntos. `Local<T>` é estado
/// privado e persistente do sistema (como uma variável `static` só dele).
///
/// Matemática (tempos em segundos reais, distâncias em unidades de mundo):
///
/// ```text
/// fumaça:  p += 0,24·dt (mod 1)                    ciclo de ~4,2 s por baforada
///          pos = vent + (0,85p + 0,12·sin(1,4t + 6p),  2,4p,  −0,25p)
///                sobe 2,4, deriva para leste e um pouco para o norte, oscila ±0,12
///          escala = max((0,45 + 1,15p)·(1 − 0,65p), 0,05)
///                cresce até ~0,70 (p ≈ 0,57) e encolhe para 0,56 no fim
/// partícula: k = 0,9t + seed
///          pos = home + (0,85·sin 0,8k,  0,28·cos 1,3k + 0,15,  0,75·cos 0,65k)
///                curva de Lissajous 3D: as frequências 0,8 : 1,3 : 0,65 = 16 : 26 : 13
///                (vigésimos), então o desenho só se repete a cada 40π em k (~140 s)
///          escala = 0,75 + 0,30·sin 3,2k                   (cintilar)
/// gota:    p += 0,9·dt (mod 1)                     ~1,1 s de voo
///          ângulo = 37p rad (≈ 5,9 voltas), raio = 0,55p     espiral que abre
///          y = 1,35 + 0,9p − 1,9p²                 parábola balística: pico em p ≈ 0,24,
///                                                   termina em 0,35 (abaixo da água da bacia)
///          escala = 1 − 0,5p
/// ```
///
/// O material `firefly_glow` é compartilhado por todas as partículas: ele é reescrito só quando
/// o modo (interior / noite / dia) muda, guardado em `last_mode`. Pegar um asset com `get_mut`
/// o marca como modificado e faz o Bevy reenviá-lo à GPU; fazer isso todo quadro seria
/// desperdício.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn animate_scene_fx(
    time: Res<Time>,
    sim: Res<SimResource>,
    shared: Res<SharedMaterials>,
    active: Res<ActiveScene>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut smoke_q: Query<
        (&mut Transform, &mut SmokePuff),
        (Without<AmbientDrifter>, Without<FountainJet>),
    >,
    mut drifter_q: Query<
        (&mut Transform, &AmbientDrifter),
        (Without<SmokePuff>, Without<FountainJet>),
    >,
    mut jet_q: Query<
        (&mut Transform, &mut FountainJet),
        (Without<SmokePuff>, Without<AmbientDrifter>),
    >,
    mut last_mode: Local<Option<u8>>,
) {
    let dt = time.delta_secs();
    let t = time.elapsed_secs();
    for (mut tf, mut puff) in &mut smoke_q {
        puff.phase = (puff.phase + dt * 0.24).fract();
        let p = puff.phase;
        let drift = Vec3::new(
            p * 0.85 + (t * 1.4 + p * 6.0).sin() * 0.12,
            p * 2.4,
            -p * 0.25,
        );
        tf.translation = puff.vent + drift;
        tf.scale = Vec3::splat(((0.45 + p * 1.15) * (1.0 - p * 0.65)).max(0.05));
    }
    // Noite = fora de 06:15..18:15 (minutos de jogo; 375 = 06:15, 1095 = 18:15).
    let night = !(375.0..=1095.0).contains(&sim.game.minutes);
    // "Interior" aqui inclui a mina (tudo que não é `Outdoor`).
    let indoor = active.lighting != Some(LightingKind::Outdoor);
    // 0 = poeira de interior, 1 = vaga-lumes, 2 = pólen de dia.
    let mode = if indoor {
        0
    } else if night {
        1
    } else {
        2
    };
    if *last_mode != Some(mode) {
        *last_mode = Some(mode);
        if let Some(mut m) = std_mats.get_mut(&shared.firefly_glow) {
            if indoor {
                m.base_color = Color::srgba(1.0, 0.95, 0.82, 0.55);
                m.emissive = LinearRgba::rgb(0.35, 0.30, 0.22);
            } else if night {
                m.base_color = Color::srgba(0.98, 0.92, 0.42, 0.92);
                m.emissive = LinearRgba::rgb(3.2, 2.5, 0.45);
            } else {
                m.base_color = Color::srgba(1.0, 0.88, 0.92, 0.72);
                m.emissive = LinearRgba::rgb(0.45, 0.36, 0.38);
            }
        }
    }
    for (mut tf, d) in &mut drifter_q {
        let k = t * 0.9 + d.seed;
        tf.translation = d.home
            + Vec3::new(
                (k * 0.8).sin() * 0.85,
                (k * 1.3).cos() * 0.28 + 0.15,
                (k * 0.65).cos() * 0.75,
            );
        tf.scale = Vec3::splat(0.75 + (k * 3.2).sin() * 0.30);
    }
    for (mut tf, mut jet) in &mut jet_q {
        jet.phase = (jet.phase + dt * 0.9).fract();
        let p = jet.phase;
        let ang = jet.phase * 37.0;
        let r = p * 0.55;
        tf.translation =
            jet.base + Vec3::new(ang.cos() * r, 1.35 + p * 0.9 - p * p * 1.9, ang.sin() * r);
        tf.scale = Vec3::splat(1.0 - p * 0.5);
    }
}

/// Constrói cenas sem um `App` rodando, para os testes deste módulo e de `scene::mine`.
///
/// `Assets<T>` é só uma coleção e pode ser criada à mão fora de um `World`; assim os testes
/// exercitam os mesmos construtores do jogo sem janela nem GPU.
#[cfg(test)]
pub(crate) mod testing {
    use bevy::{mesh::VertexAttributeValues, prelude::*};
    use fazendinha_wasm::{
        mine::{MINE_H, MINE_W},
        types::MapId,
        world::Game,
    };

    use super::{build_scene, kit::Kit, Batches, BuildCtx, LightingKind, SceneBuild, SceneKey};
    use crate::materials::{
        create_shared_materials, GraphicsProfile, SharedMaterials, TerrainMaterial, WaterMaterial,
        WindMaterial,
    };

    /// Bancada de testes: as coleções de assets que um `App` teria, criadas à mão.
    pub struct Rig {
        /// Malhas criadas pelos construtores.
        meshes: Assets<Mesh>,
        /// Imagens (texturas de splat).
        images: Assets<Image>,
        /// Materiais de terreno.
        terrain: Assets<TerrainMaterial>,
        /// Materiais compartilhados, criados como no jogo (`create_shared_materials`).
        shared: SharedMaterials,
    }

    impl Rig {
        /// Cria a bancada com coleções vazias e os materiais compartilhados do jogo.
        pub fn new() -> Self {
            let mut images = Assets::<Image>::default();
            let shared = create_shared_materials(
                &mut images,
                &mut Assets::<StandardMaterial>::default(),
                &mut Assets::<WaterMaterial>::default(),
                &mut Assets::<WindMaterial>::default(),
            );
            Self {
                meshes: Assets::default(),
                images,
                terrain: Assets::default(),
                shared,
            }
        }

        /// Constrói a cena que `game` pede agora (perfil desktop), como `manage_scene` faria.
        pub fn scene(&mut self, game: &Game) -> SceneBuild {
            let mut ctx = BuildCtx {
                meshes: &mut self.meshes,
                images: &mut self.images,
                terrain_mats: &mut self.terrain,
                shared: &self.shared,
                profile: GraphicsProfile::Desktop,
            };
            build_scene(&mut ctx, game, SceneKey::of(game))
        }

        /// Constrói os props dinâmicos da mina exatamente como `actors::sync_mine_props` e
        /// devolve o total de vértices (os ids 43..=51 menos o elevador 47 são
        /// `tiles::ROCK..=tiles::MUSHROOM` sem `tiles::LIFT`).
        pub fn props(&mut self, game: &Game) -> usize {
            let pal = super::mine::mine_palette(game.mine_floor);
            let mut kit = Kit::default();
            for i in 0..MINE_W * MINE_H {
                let t = game.mine_tiles[i];
                if (43..=51).contains(&t) && t != 47 {
                    super::mine::push_mine_prop(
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
            self.flush(kit)
        }

        /// Finaliza um `Kit` em malhas (como os construtores fazem) e devolve o total de
        /// vértices; 0 = nada visível.
        pub fn flush(&mut self, kit: Kit) -> usize {
            let mut b = Batches::default();
            kit.flush("MineProps", &mut b, &self.shared, None);
            let mut out = SceneBuild::new(
                SceneKey {
                    map: MapId::Mine as u8,
                    season: 0,
                    mine_floor: 0,
                    mine_seed: 0,
                    variant: 0,
                },
                Vec2::ZERO,
                LightingKind::Mine,
            );
            b.finish(&mut self.meshes, &mut out);
            self.vertices(&out)
        }

        /// Soma os vértices de todas as malhas de `out`.
        ///
        /// Entra em pânico se alguma malha não tiver posições ou tiver uma coordenada não finita
        /// (NaN/infinito, sinal de divisão por zero num construtor).
        pub fn vertices(&self, out: &SceneBuild) -> usize {
            out.meshes
                .iter()
                .map(|m| {
                    match self
                        .meshes
                        .get(&m.mesh)
                        .and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION))
                    {
                        Some(VertexAttributeValues::Float32x3(v)) => {
                            assert!(
                                v.iter().flatten().all(|c| c.is_finite()),
                                "{}: non-finite vertex",
                                m.name
                            );
                            v.len()
                        }
                        _ => panic!("{}: mesh without positions", m.name),
                    }
                })
                .sum()
        }

        /// Impressão digital (hash) de tudo o que uma cena construída produz: nome, vértices
        /// (posição, normal, UV, cor), índices, grupo e sombra de cada malha; luzes, oclusores,
        /// respiros de fumaça, partículas, fonte; e os bytes das texturas criadas (o splat do
        /// terreno). Os materiais compartilhados não entram: são os mesmos em toda cena.
        ///
        /// Serve aos testes dourados: o hash capturado antes de reorganizar um construtor tem de
        /// sair igual depois. Usa os bits exatos dos `f32` (`to_bits`), então qualquer diferença,
        /// por menor que seja, muda o resultado. Variante do FNV-1a por palavra de 32 bits.
        pub fn digest(&self, out: &SceneBuild) -> u64 {
            let mut h: u64 = 0xCBF2_9CE4_8422_2325;
            let mut mix = |w: u32| {
                h ^= w as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01B3);
            };
            let floats =
                |mix: &mut dyn FnMut(u32), v: &[f32]| v.iter().for_each(|f| mix(f.to_bits()));
            for m in &out.meshes {
                m.name.bytes().for_each(|b| mix(b as u32));
                mix(m.group.map_or(u32::MAX, u32::from));
                mix(m.cast_shadows as u32);
                let mesh = self.meshes.get(&m.mesh).expect("malha da cena");
                for attr in [
                    Mesh::ATTRIBUTE_POSITION,
                    Mesh::ATTRIBUTE_NORMAL,
                    Mesh::ATTRIBUTE_UV_0,
                    Mesh::ATTRIBUTE_COLOR,
                ] {
                    match mesh.attribute(attr) {
                        Some(VertexAttributeValues::Float32x3(v)) => {
                            floats(&mut mix, v.as_flattened())
                        }
                        Some(VertexAttributeValues::Float32x2(v)) => {
                            floats(&mut mix, v.as_flattened())
                        }
                        Some(VertexAttributeValues::Float32x4(v)) => {
                            floats(&mut mix, v.as_flattened())
                        }
                        Some(_) => mix(0xBAD),
                        None => mix(0),
                    }
                }
                if let Some(indices) = mesh.indices() {
                    indices.iter().for_each(|i| mix(i as u32));
                }
            }
            for l in &out.lights {
                floats(&mut mix, &l.pos.to_array());
                floats(&mut mix, &l.color.to_linear().to_f32_array());
                floats(&mut mix, &[l.intensity, l.range]);
            }
            for o in &out.occluders {
                floats(&mut mix, &o.min.to_array());
                floats(&mut mix, &o.max.to_array());
                mix(o.group.map_or(u32::MAX, u32::from));
            }
            for p in out
                .smoke_vents
                .iter()
                .chain(&out.drifters)
                .chain(&out.fountain)
            {
                floats(&mut mix, &p.to_array());
            }
            for (_, image) in self.images.iter() {
                if let Some(data) = &image.data {
                    data.iter().for_each(|&b| mix(b as u32));
                }
            }
            h
        }
    }
}

/// Testes da construção de cenas de todos os mapas (a mina tem os seus em `scene::mine`).
#[cfg(test)]
mod tests {
    use fazendinha_wasm::types::{MapId, Season};

    use super::{testing::Rig, *};

    /// Teste dourado do construtor da fazenda (`farm::build`): o hash de `Rig::digest` nas 4
    /// estações e em 3 combinações de reforma/telhado da casa foi capturado antes de dividir a
    /// função; continuar igual prova que a divisão não mudou nenhum vértice nem textura. Se
    /// uma mudança de arte for intencional, confira no jogo e troque `FARM_SCENE_HASH` pelo
    /// valor que a falha mostra.
    #[test]
    fn farm_scene_output_is_unchanged() {
        let mut game = Game::new();
        game.map = MapId::Farm;
        let mut hash = 0u64;
        let mut seen = std::collections::HashSet::new();
        let cases = [
            (Season::Primavera, 0, 0),
            (Season::Verao, 0, 0),
            (Season::Outono, 0, 0),
            (Season::Inverno, 0, 0),
            (Season::Primavera, 1, 2),
            (Season::Inverno, 2, 1),
        ];
        for (season, level, style) in cases {
            // Uma bancada nova por caso: as texturas de um caso não entram no hash do outro.
            let mut rig = Rig::new();
            game.season = season;
            game.house_level = level;
            game.house_style = style;
            let scene = rig.scene(&game);
            let digest = rig.digest(&scene);
            // Sanidade do próprio teste: cada caso muda a cena, então um hash repetido diria que
            // o `digest` não está enxergando a geometria.
            assert!(
                seen.insert(digest),
                "{season:?} {level} {style}: hash repetido"
            );
            hash = hash.rotate_left(7) ^ digest;
        }
        assert_eq!(hash, FARM_SCENE_HASH, "farm::build mudou: {hash:#018X}");
    }

    /// Hash de `farm_scene_output_is_unchanged` capturado antes da divisão de `farm::build`.
    const FARM_SCENE_HASH: u64 = 0xE74E_CE86_9B8F_CA2D;

    /// Todo mapa (menos a mina) é construído nas quatro estações com a chave pedida, o tamanho
    /// jogável do núcleo, mais de 2.000 vértices finitos e luzes válidas; e os interiores
    /// ignoram a estação (19 chaves distintas = 3 mapas externos x 4 estações + 7 interiores).
    #[test]
    fn every_map_builds_in_every_season() {
        let mut rig = Rig::new();
        let mut game = Game::new();
        let mut keys = std::collections::HashSet::new();
        for map in 0..=10u8 {
            let map = MapId::from_u8(map);
            if map == MapId::Mine {
                continue; // os 100 andares têm teste próprio em scene::mine
            }
            for season in [
                Season::Primavera,
                Season::Verao,
                Season::Outono,
                Season::Inverno,
            ] {
                game.map = map;
                game.season = season;
                let key = SceneKey::of(&game);
                let scene = rig.scene(&game);
                let (w, h) = game.map_dims(map);
                assert_eq!(scene.key, key);
                assert_eq!(scene.size, Vec2::new(w as f32, h as f32), "{map:?}");
                let verts = rig.vertices(&scene);
                assert!(verts > 2_000, "{map:?} {season:?}: only {verts} vertices");
                assert!(
                    scene
                        .lights
                        .iter()
                        .all(|l| l.pos.is_finite() && l.range > 0.0),
                    "{map:?}"
                );
                keys.insert(key);
            }
        }
        // 3 mapas externos x 4 estações + 7 interiores (independentes da estação).
        assert_eq!(keys.len(), 3 * 4 + 7);
    }
}

//! Diretor de animação do jogador: dos eventos da simulação aos clipes de pixel-art.
//!
//! Transforma o que a simulação fez neste quadro (eventos de som, o cronômetro do golpe, o estado
//! da pesca, mudanças no inventário) em clipes de pixel-art em camadas e acrescenta o "game feel"
//! em volta deles: o mundo muda no quadro de impacto, e não no clique; partículas de impacto; o
//! item colhido erguido sobre a cabeça; e a linha de pesca 3D saindo da ponta da vara.
//!
//! Nada aqui altera a simulação; o módulo só a lê.
//!
//! # Onde fica na arquitetura
//!
//! O núcleo de simulação (crate `fazendinha_wasm`, pasta `src/` da raiz) é a fonte da verdade: um
//! `Game` comum, em Rust puro, guardado no `Resource` `SimResource`. O app HD-2D
//! (`crates/cozy_hd2d`) usa o ECS do Bevy só para a apresentação, e este módulo faz parte dela. O
//! núcleo não emite "eventos de animação": o animador deduz a ação pelos efeitos que o núcleo já
//! produz para o jogo 2D (o som que tocaria, o cronômetro `swing_timer`, a energia gasta, o item
//! que entrou na mochila, a troca do modo de pesca).
//!
//! # O que ele produz
//!
//! * o clipe (`Clip`) e o quadro do sprite do fazendeiro, rasterizado sob demanda por
//!   `pixelart::render_humanoid` e guardado em cache (`PlayerAnim::pixels`);
//! * o **portão de impacto** (`ImpactGate`): segura as mudanças visíveis do mundo (solo arado,
//!   rega, colheita, obstáculo quebrado, ovos, lã) até o quadro de impacto da ferramenta;
//! * partículas de impacto (terra, lascas, pedra com faíscas, grama, gotas, sementes, folhas, lã)
//!   lançadas nesse quadro, no tile alvo;
//! * o item colhido ou pescado erguido sobre a cabeça (entidade `HeldIcon`);
//! * a ponta da vara (`PlayerAnim::rod_tip`), de onde `actors::sync_fishing` estica a linha de
//!   pesca (`FishLine`) até a boia.
//!
//! # A máquina de estados
//!
//! O estado vive no `Resource` `PlayerAnim` e tem duas camadas:
//!
//! ```text
//! camada base (loops, escolhida a cada quadro por PlayerAnim::current)
//!   pescando:  WaitingBite -> FishWait | BiteAlert -> FishBite | Reeling -> FishReel
//!   senão, andando (input_mask != 0 e walk_anim > 0) -> Walk (fase = walk_anim / 4,5)
//!   senão                                           -> Idle (pisca 0,12 s a cada 3,7 s)
//!
//! sobreposição de ação ("one-shot", PlayerAnim::oneshot), desenhada no lugar da base
//!   começa em observe():  som de ação na fila | salto do swing_timer (golpe sem som)
//!                         | pesca saindo de Idle (Cast)
//!                         | pesca voltando a Idle com item novo na mochila (Catch)
//!   termina quando:       passou clip.duration()
//!                         | o jogador anda depois de impact_time + 0,05 s
//!                         | o mapa muda (cancelada, partículas descartadas)
//!                         | outra ação começa (substitui a atual)
//! ```
//!
//! # O tempo
//!
//! Tudo é medido em **segundos reais** desde o início do app (`Time::elapsed_secs`, o `now` das
//! funções). Cada clipe é uma tabela de quadros `(u, segundos de pausa)` em `pixelart::anim`: a
//! duração é a soma das pausas e o instante de impacto é a soma das pausas antes do quadro de
//! impacto (`Clip::impact_time`). Valores atuais:
//!
//! ```text
//! clipe                quadros  duração   impacto
//! Hoe / Axe / Pickaxe     8     0,445 s   0,210 s
//! Scythe                  8     0,420 s   0,200 s
//! Water                   8     0,520 s   0,150 s
//! Plant                   7     0,420 s   0,180 s
//! Harvest                 9     0,720 s   0,170 s
//! Interact                5     0,300 s   0,100 s  (não fecha o portão)
//! Care / Shear / Milk     7     0,510 s   0,120 s
//! Eat                     7     0,650 s   0
//! Cast                    7     0,465 s   0,220 s  (iniciado pela pesca: sem portão)
//! Catch                   5     0,810 s   0
//! ```
//!
//! # Um golpe de enxada, quadro a quadro (ordem dos sistemas em `main.rs`)
//!
//! ```text
//! quadro N    gameplay_input -> HeldCommands::submit -> Game::click_world
//!               (o núcleo ara o solo, cobra energia, enfileira SFX_HOE, arma swing_timer)
//!             step_simulation
//!             animate_player -> observe: SFX_HOE => clipe Hoe; energia caiu => válido;
//!               partículas em now + 0,21 s; gate.until = now + 0,21 s
//!             sync_plots / sync_splat: portão fechado => o chão na tela ainda é o antigo
//!             update_audio: toca e esvazia a fila de sons
//! quadro N+k  (now >= início + 0,21 s)
//!             animate_player -> take_due_impact: torrões de terra no tile
//!             sync_splat: portão aberto => a textura de splat mostra o solo arado
//! ```
//!
//! Se outro comando chega antes do impacto, `sim::HeldCommands` chama `PlayerAnim::land_now` (o
//! impacto pendente acontece já neste quadro) e roda o comando novo no quadro seguinte: cada ação
//! mostra o próprio golpe e nenhuma se perde (decisão D-28 em `docs/hd2d-full-world/DECISIONS.md`).
//!
//! # Quem chama
//!
//! * `setup_animator`: schedule `Startup`, depois de `setup_actors` (cadeia em `main.rs`);
//! * `animate_player` e `update_fx_particles`: schedule `Update`, logo depois de `sync_player`, na
//!   cadeia de sincronização da cena, antes dos sistemas que leem o portão;
//! * `PlayerAnim::impact_pending` / `land_now`: `sim::HeldCommands` (entrada do jogador);
//! * leitores do portão: `actors::{sync_animals, sync_plots, sync_splat, sync_coop_eggs,
//!   sync_mine_props, sync_meadow}` e `recorder::capture_recorder`;
//! * testes: `animator_tests.rs` reproduz a ordem do app quadro a quadro contra a simulação real.
//!
//! # Ordem de leitura sugerida
//!
//! `PlayerAnim` (campos) -> `PlayerAnim::observe` -> `ImpactGate` -> `PlayerAnim::current` ->
//! `animate_player` -> `clip_for_sfx` / `fx_for` -> `spawn_fx` / `update_fx_particles`.

use std::collections::HashMap;

use bevy::{light::NotShadowCaster, prelude::*};
use fazendinha_wasm::{
    hd2d_sprites::render_item_icon_rgba,
    types::{FishingMode, MapId},
    types::{
        ITEM_AXE, ITEM_CROP_BASE, ITEM_FISHING_ROD, ITEM_HOE, ITEM_MILKER, ITEM_PICKAXE,
        ITEM_SCYTHE, ITEM_SEED_BASE, ITEM_SHEARS, ITEM_WATERING_CAN,
    },
    world::{
        Game, SFX_CHICKEN, SFX_CHOP, SFX_COIN, SFX_COW, SFX_DOOR, SFX_EAT, SFX_HARVEST, SFX_HEART,
        SFX_HOE, SFX_PICK, SFX_PLANT, SFX_SCYTHE, SFX_SHEEP, SFX_WATER,
    },
};

use crate::{
    actors::{PlayerSprite, SpriteAssets, PITCH_DEG},
    coords::sim_to_world,
    materials::make_pixel_art_image,
    meshes::upright_sprite_offset,
    pixelart::{self, anim, humanoid, tools, Clip, Extra, Look, CELL_H, CELL_W, FEET_Y},
    scene::SceneEntity,
    sim::{Hover, SimResource},
};

/// Unidades de mundo por pixel dos sprites em camadas (o fazendeiro fica com ~1,5 tile de altura).
///
/// A célula do sprite tem `CELL_W` x `CELL_H` = 64 x 78 pixels, ou seja, ocupa 2,05 x 2,5
/// unidades de mundo. `actors.rs` usa o mesmo valor para dimensionar os quads de sprite (jogador,
/// animais, culturas, obstáculos). Aumentar deixa todos esses sprites maiores no mundo.
pub const PXN: f32 = 0.032;

/// Receita de uma rajada de partículas.
///
/// Campos da tupla, em ordem: número de partículas; malha compartilhada; materiais usados em
/// rodízio (repetir um material aumenta a proporção dele); velocidade horizontal máxima (unidades
/// de mundo/s); impulso vertical base (unidades/s); vida nominal (s); escala base da malha. O
/// lifetime `'a` amarra as referências a `FxAssets`.
type FxRecipe<'a> = (
    u32,
    &'a Handle<Mesh>,
    Vec<&'a Handle<StandardMaterial>>,
    f32,
    f32,
    f32,
    f32,
);

/// Identifica um quadro rasterizado do fazendeiro; é também a chave do cache de pixels.
///
/// Duas chaves iguais produzem imagens idênticas pixel a pixel, então a textura do jogador só é
/// refeita quando a chave muda. `Hash` + `Eq` permitem usá-la num `HashMap`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FrameKey {
    /// Clipe (ação ou loop) mostrado.
    pub clip: Clip,
    /// Índice do quadro na tabela do clipe (`Clip::frames`).
    pub frame: u8,
    /// Direção do olhar: 0 baixo (sul), 1 cima (norte), 2 esquerda, 3 direita (`Game::pdir`).
    pub dir: u8,
    /// O que vai além do clipe: nível da ferramenta (cor do metal) e piscada.
    pub extra: Extra,
}

/// Famílias de efeito visual lançadas nos quadros de impacto.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fx {
    /// Torrões de terra e poeira (enxada).
    Soil,
    /// Lascas de madeira (machado).
    Wood,
    /// Lascas de pedra com faíscas (picareta).
    Stone,
    /// Fiapos de grama (foice).
    Grass,
    /// Gotas d'água (regador).
    Water,
    /// Sementes (plantio).
    Seeds,
    /// Folhas, brilhos e terra (colheita).
    Harvest,
    /// Tufos de lã (tosquia).
    Wool,
}

/// Um clipe que toca uma vez ("one-shot") em andamento, desenhado no lugar da camada base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneShot {
    /// Clipe da ação.
    pub clip: Clip,
    /// Instante de início, em segundos desde o início do app.
    ///
    /// O quadro mostrado é `clip.frame_at(now - start)`; `land_now` recua este valor para saltar
    /// até o impacto.
    pub start: f32,
    /// Nível da ferramenta quando a ação começou.
    ///
    /// Trocar de ferramenta no meio do golpe mantém a ferramenta do golpe.
    pub tier: u8,
}

/// Partículas esperando o quadro de impacto do clipe.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PendingImpact {
    /// Instante do impacto, em segundos desde o início do app.
    at: f32,
    /// Família de partículas a lançar.
    fx: Fx,
    /// Centro do tile alvo, em unidades de mundo (Y = 0).
    pos: Vec3,
}

/// O que o diretor viu e fez num quadro (para testes e diagnóstico).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Observed {
    /// Um clipe começou neste quadro.
    pub started: Option<Clip>,
    /// A ação mudou o mundo (golpes de ferramenta no vazio ainda balançam, mas sem partículas).
    pub valid: bool,
    /// Uma troca de mapa encerrou o clipe e descartou as partículas pendentes.
    pub cancelled: bool,
}

/// Estado da máquina de animação do jogador.
///
/// É um `Resource` do Bevy: um dado global único no `World`, acessado pelos sistemas com
/// `Res<PlayerAnim>` (leitura) ou `ResMut<PlayerAnim>` (escrita), parecido com um singleton ou
/// "manager" no Unity. Guarda a ação em curso, fotografias do `Game` do quadro anterior (para
/// detectar o que mudou), o impacto pendente e o cache de quadros rasterizados. Escrito por
/// `animate_player` e por `sim::HeldCommands` (via `land_now`); lido por `actors::sync_fishing`
/// (`rod_tip`) e pelo gravador (`key`).
#[derive(Resource)]
pub struct PlayerAnim {
    /// Ação em andamento por cima da camada base, se houver.
    oneshot: Option<OneShot>,
    /// `Game::swing_timer` do quadro anterior, em segundos.
    ///
    /// O núcleo arma o cronômetro a cada golpe (0,32 s nas ferramentas, 0,22 s na
    /// ordenha/tosquia) e o desconta a cada tick, então um salto para cima de mais de 0,05 s quer
    /// dizer "golpe novo neste quadro".
    prev_swing: f32,
    /// Modo de pesca do quadro anterior (para detectar lançamento e captura).
    prev_fish: FishingMode,
    /// Inventário do quadro anterior, `(item, quantidade)` por espaço (para achar o item ganho).
    prev_inv: Vec<(u16, u16)>,
    /// Energia do quadro anterior.
    ///
    /// Se caiu, a ferramenta funcionou: o núcleo só cobra energia quando algum tile mudou.
    prev_energy: i32,
    /// Cargas do regador no quadro anterior (encher o regador muda as cargas sem gastar energia).
    prev_water: i32,
    /// Mapa do quadro anterior; `None` antes da primeira observação.
    prev_map: Option<MapId>,
    /// Item erguido sobre a cabeça, `(id do item, nível usado no ícone)`.
    ///
    /// Preenchido na colheita e na captura de peixe (sempre com nível 1); limpo quando a ação
    /// termina.
    shown_item: Option<(u16, u8)>,
    /// Partículas agendadas para o quadro de impacto.
    impact: Option<PendingImpact>,
    /// Fim do clipe de lançamento da vara, em segundos desde o início do app.
    ///
    /// É gravado em `observe`, mas nenhum código o lê hoje.
    fish_cast_until: f32,
    /// Último quadro enviado à textura do jogador; `None` antes do primeiro.
    pub key: Option<FrameKey>,
    /// Pixels RGBA8 (`CELL_W` x `CELL_H` x 4 bytes) de cada quadro já rasterizado.
    ///
    /// Nunca é esvaziado; o número de chaves é finito (clipes x quadros x 4 direções x níveis x
    /// piscada).
    cache: HashMap<FrameKey, Vec<u8>>,
    /// Ponta da vara de pesca em coordenadas de mundo, quando o quadro atual mostra a vara.
    ///
    /// Lida por `actors::sync_fishing` para esticar a linha até a boia.
    pub rod_tip: Option<Vec3>,
    /// Aparência do fazendeiro (cabelo, chapéu, roupas) usada na rasterização.
    look: Look,
    /// Quantos quadros foram rasterizados de fato (faltas no cache); contador de diagnóstico.
    pub frames_rendered: u32,
}

impl Default for PlayerAnim {
    /// Estado inicial: nenhuma ação, cache vazio e o visual padrão do fazendeiro.
    ///
    /// Nenhum quadro mostrado ainda; a aparência vem de `Look::farmer`. As fotografias `prev_*`
    /// começam zeradas; `observe` as acerta na primeira chamada para não confundir o estado
    /// inicial com uma mudança. `init_resource::<PlayerAnim>()` (em `main.rs`) usa esta função.
    fn default() -> Self {
        Self {
            oneshot: None,
            prev_swing: 0.0,
            prev_fish: FishingMode::Idle,
            prev_inv: Vec::new(),
            prev_energy: 0,
            prev_water: 0,
            prev_map: None,
            shown_item: None,
            impact: None,
            fish_cast_until: 0.0,
            key: None,
            cache: HashMap::new(),
            rod_tip: None,
            look: Look::farmer(),
            frames_rendered: 0,
        }
    }
}

impl PlayerAnim {
    /// Pixels RGBA8 do quadro `key`, rasterizados e guardados no cache na primeira vez.
    ///
    /// Na falta, chama `pixelart::render_humanoid` (projeta o esqueleto 3D do personagem e o pinta
    /// em pixel-art, a parte cara) e incrementa `frames_rendered`; nas vezes seguintes é só uma
    /// consulta ao `HashMap`. `animate_player` chama esta função apenas quando a chave muda.
    pub fn pixels(&mut self, key: FrameKey) -> &Vec<u8> {
        if !self.cache.contains_key(&key) {
            self.frames_rendered += 1;
            let layer =
                pixelart::render_humanoid(&self.look, key.clip, key.frame, key.dir, key.extra);
            self.cache.insert(key, layer.bytes());
        }
        &self.cache[&key]
    }

    /// Lê o que a simulação fez desde o último quadro e inicia clipes, partículas e o portão.
    ///
    /// Olha os eventos de som, o cronômetro do golpe, energia, água, inventário e mudanças na
    /// pesca; inicia clipes, agenda as partículas do impacto e fecha o portão de impacto.
    /// `target` é o tile em que a ação trabalhou.
    ///
    /// Parâmetros: `game` já atualizado neste quadro; `now` em segundos desde o início do app;
    /// `target` é o centro do tile alvo em unidades de mundo (`target_tile`); `gate` é o portão,
    /// que pode ser fechado (ação nova) ou aberto (troca de mapa). Devolve o `Observed` do quadro.
    ///
    /// Algoritmo:
    ///
    /// ```text
    /// 1. primeira chamada: copia inventário, energia e água para não ver "mudança" no início;
    /// 2. mapa mudou?  -> cancela clipe, partículas e item erguido; abre o portão;
    /// 3. pescando?    -> ignora a fila de sons (os sons da pesca não são ações de trabalho);
    ///    senão percorre os sons da fila (sfx_head..sfx_tail, sem consumir) e fica com o de
    ///    maior prioridade (clip_for_sfx); sem som, mas com golpe novo -> clipe do item na mão;
    /// 4. achou um clipe: decide se a ação valeu (ferramentas: energia caiu; regador: energia
    ///    caiu ou cargas mudaram; outros: sempre), inicia o one-shot (substitui o anterior),
    ///    escolhe o item erguido (colheita), agenda as partículas e fecha o portão até
    ///    now + impact_time (só se válida, com impacto > 0 e diferente de Interact);
    /// 5. pesca: Idle -> ativa inicia Cast; BiteAlert/Reeling -> Idle com item novo na
    ///    mochila inicia Catch com o peixe erguido (se o peixe escapou, não há Catch);
    /// 6. guarda as fotografias prev_* para o próximo quadro.
    /// ```
    ///
    /// A fila de sons não é consumida aqui: quem a esvazia é `audio::update_audio`, que roda mais
    /// tarde no mesmo quadro, então cada som é visto aqui exatamente uma vez. Custo: O(tamanho da
    /// fila + espaços do inventário) por quadro, com um `Vec` do inventário alocado por quadro.
    pub fn observe(
        &mut self,
        game: &Game,
        now: f32,
        target: Vec3,
        gate: &mut ImpactGate,
    ) -> Observed {
        let mut out = Observed::default();
        // Id do item no espaço selecionado da barra.
        let held = game.inv[game.selected_slot].item;
        let inv = inventory(game);
        // Primeira chamada (fotografia vazia) ou inventário redimensionado: começa do estado
        // atual, senão todo item pareceria "ganho".
        if self.prev_inv.len() != inv.len() {
            self.prev_inv = inv.clone();
        }
        // Primeira chamada: energia e água de referência, para não marcar a primeira ação como
        // válida (ou inválida) por comparação com zero.
        if self.prev_map.is_none() {
            self.prev_energy = game.energy;
            self.prev_water = game.water_charges;
        }

        // Uma troca de mapa encerra o que estava tocando: as partículas pertencem à cena antiga, e
        // a cena nova é montada a partir do estado atual de qualquer forma. Abrir o portão
        // (`until <= now`) deixa a cena nova mostrar o mundo como ele está.
        if self.prev_map.is_some_and(|m| m != game.map) {
            out.cancelled = self.oneshot.is_some() || self.impact.is_some();
            self.oneshot = None;
            self.impact = None;
            self.shown_item = None;
            gate.until = gate.until.min(now);
        }
        self.prev_map = Some(game.map);

        // Durante a pesca, os clipes vêm só do estado da pesca: os sons dela (o respingo do
        // lançamento, o sino da mordida, a fisgada) não são trabalho de ferramenta, carinho nem
        // colheita. Conta como pescando também o quadro em que a pesca acabou de terminar.
        let fishing = game.fishing.mode != FishingMode::Idle || self.prev_fish != FishingMode::Idle;
        // Golpe novo: o núcleo rearmou `swing_timer` (ele só desce entre um golpe e outro).
        let swung = game.swing_timer > self.prev_swing + 0.05;
        // Melhor candidato até agora: (clipe, prioridade).
        let mut best: Option<(Clip, u8)> = None;
        // A fila de sons é um buffer circular (`sfx_queue[sfx_head..sfx_tail]`, com volta). Começar
        // em `sfx_tail` pula o laço inteiro: é assim que a pesca ignora os sons.
        let mut i = if fishing {
            game.sfx_tail
        } else {
            game.sfx_head
        };
        while i != game.sfx_tail {
            if let Some(c) = clip_for_sfx(game.sfx_queue[i], held, swung) {
                // Prioridade estritamente maior: num empate vence o som mais antigo.
                if best.is_none_or(|b| c.1 > b.1) {
                    best = Some(c);
                }
            }
            i = (i + 1) % game.sfx_queue.len();
        }
        // Golpe sem som reconhecido (por exemplo, enxada no caminho): ainda balança a ferramenta
        // na mão, com a menor prioridade.
        if best.is_none() && swung && !fishing {
            best = Some((clip_for_item(held), 1));
        }
        if let Some((clip, _)) = best {
            // Ferramentas de lavoura só gastam energia quando funcionaram; um golpe no vazio
            // (enxada no caminho, regador vazio) ainda balança, mas não lança partículas nem segura
            // nada.
            let valid = match clip {
                Clip::Hoe | Clip::Axe | Clip::Pickaxe | Clip::Scythe => {
                    game.energy < self.prev_energy
                }
                Clip::Water => {
                    game.energy < self.prev_energy || game.water_charges != self.prev_water
                }
                _ => true,
            };
            out.started = Some(clip);
            out.valid = valid;
            // Começa (ou recomeça) o one-shot agora; o nível é o da ferramenta na mão neste quadro.
            self.oneshot = Some(OneShot {
                clip,
                start: now,
                tier: tier_of(game, held),
            });
            self.shown_item = None;
            if clip == Clip::Harvest {
                // Ergue o item que acabou de entrar na mochila (a cultura colhida).
                self.shown_item = gained(&self.prev_inv, &inv).map(|i| (i, 1));
            }
            // Segundos do início do clipe até o quadro de impacto.
            let impact = clip.impact_time();
            // Uma ação nova descarta partículas ainda pendentes. Entre comandos do jogador isso não
            // chega a acontecer: `HeldCommands` antecipa o impacto anterior (`land_now`) antes de
            // rodar o comando seguinte.
            self.impact = None;
            if valid {
                if let Some(fx) = fx_for(clip) {
                    self.impact = Some(PendingImpact {
                        at: now + impact,
                        fx,
                        pos: target,
                    });
                }
                // Fecha o portão até o impacto. `Interact` (porta, venda) não segura o mundo.
                if impact > 0.0 && clip != Clip::Interact {
                    gate.until = now + impact;
                }
            }
        }
        // Transições da pesca.
        let mode = game.fishing.mode;
        if mode != self.prev_fish {
            if self.prev_fish == FishingMode::Idle && mode != FishingMode::Idle {
                // Linha na água: anima o lançamento (sem partículas nem portão).
                self.oneshot = Some(OneShot {
                    clip: Clip::Cast,
                    start: now,
                    tier: tier_of(game, held),
                });
                self.fish_cast_until = now + Clip::Cast.duration();
                out.started = Some(Clip::Cast);
                out.valid = true;
            } else if mode == FishingMode::Idle
                && matches!(
                    self.prev_fish,
                    FishingMode::BiteAlert | FishingMode::Reeling
                )
            {
                // A pesca terminou depois da mordida: só é captura se um item novo entrou na
                // mochila neste quadro (o peixe), que é erguido sobre a cabeça.
                if let Some(item) = gained(&self.prev_inv, &inv) {
                    self.oneshot = Some(OneShot {
                        clip: Clip::Catch,
                        start: now,
                        tier: tier_of(game, held),
                    });
                    self.shown_item = Some((item, 1));
                    out.started = Some(Clip::Catch);
                    out.valid = true;
                }
            }
        }
        // Fotografias para comparar no próximo quadro.
        self.prev_fish = mode;
        self.prev_swing = game.swing_timer;
        self.prev_inv = inv;
        self.prev_energy = game.energy;
        self.prev_water = game.water_charges;
        out
    }

    /// Se o impacto de uma ação ainda está por vir (a mudança no mundo está sendo segurada).
    ///
    /// Verdadeiro se o portão está fechado em `now` ou se há partículas agendadas para depois de
    /// `now`. `sim::HeldCommands` usa isto para decidir se um comando novo roda já ou espera.
    pub fn impact_pending(&self, now: f32, gate: &ImpactGate) -> bool {
        gate.closed(now) || self.impact.is_some_and(|p| p.at > now)
    }

    /// Faz o impacto pendente acontecer agora.
    ///
    /// As partículas voam e a mudança no mundo aparece neste quadro, e o clipe salta para o quadro
    /// de impacto. Usado quando o próximo comando chega antes do impacto, para que cada ação ainda
    /// mostre o próprio resultado (ver D-28).
    ///
    /// Efeitos: antecipa `PendingImpact::at` para `now` (as partículas saem em `take_due_impact`
    /// ainda neste quadro), abre o portão (`until <= now`) e, se o clipe ainda não chegou ao
    /// impacto, recua `start` para que `now - start == impact_time`.
    pub fn land_now(&mut self, now: f32, gate: &mut ImpactGate) {
        if let Some(p) = &mut self.impact {
            p.at = p.at.min(now);
        }
        gate.until = gate.until.min(now);
        if let Some(os) = &mut self.oneshot {
            let since = now - os.start;
            if since < os.clip.impact_time() {
                os.start = now - os.clip.impact_time();
            }
        }
    }

    /// O impacto pendente, se já chegou a hora: onde vão as partículas.
    ///
    /// Devolve `(família, posição)` uma única vez e limpa o agendamento; antes da hora devolve
    /// `None` sem mudar nada. Chamado por `animate_player` a cada quadro, logo depois de `observe`.
    fn take_due_impact(&mut self, now: f32) -> Option<(Fx, Vec3)> {
        match self.impact {
            Some(p) if now >= p.at => {
                self.impact = None;
                Some((p.fx, p.pos))
            }
            _ => None,
        }
    }

    /// O clipe e o quadro a mostrar e o nível da ferramenta desenhada.
    ///
    /// Prioridade:
    ///
    /// ```text
    /// 1. one-shot ativo: enquanto t = now - start < duração, a menos que o jogador esteja
    ///    andando depois do impacto (t > impacto + 0,05 s): andar cancela a ação já resolvida;
    /// 2. senão (limpa one-shot e item erguido), pelo modo de pesca:
    ///    WaitingBite -> FishWait, BiteAlert -> FishBite, Reeling -> FishReel;
    /// 3. andando -> Walk, com a fase vinda de Game::walk_anim / 4,5 (o núcleo soma 9 por
    ///    segundo com direção apertada: 2 ciclos de passo por segundo, seguindo o contador de
    ///    passada da simulação e não o relógio do app);
    /// 4. parado -> Idle, com uma piscada de 0,12 s a cada 3,7 s.
    /// ```
    ///
    /// Os loops usam `now` como relógio (`frame_at(now)`), então ficam em fase com o tempo do app e
    /// não com o instante em que começaram. O nível da ferramenta só aparece em clipes com
    /// ferramenta ou vara; nos demais é forçado a 1, o que também faz esses quadros compartilharem
    /// a mesma entrada de cache.
    pub fn current(&mut self, game: &Game, now: f32) -> (Clip, u8, Extra) {
        let held = game.inv[game.selected_slot].item;
        // Andando de fato: tecla de direção apertada, passada avançando e fora da pesca.
        let moving =
            game.input_mask != 0 && game.walk_anim > 0.0 && game.fishing.mode == FishingMode::Idle;
        let mut extra = Extra {
            tier: tier_of(game, held),
            blink: false,
        };
        // `Option::filter` numa cópia (`OneShot` é `Copy`): mantém o one-shot só se ainda vale.
        let (clip, frame) = if let Some(os) = self.oneshot.filter(|os| {
            let t = now - os.start;
            // Andar cancela um one-shot depois que o impacto dele aconteceu.
            t < os.clip.duration() && !(moving && t > os.clip.impact_time() + 0.05)
        }) {
            // Desenha a ferramenta com que o golpe começou.
            extra.tier = os.tier;
            (os.clip, os.clip.frame_at(now - os.start))
        } else {
            // Ação terminada (ou nenhuma): volta à camada base.
            self.oneshot = None;
            self.shown_item = None;
            match game.fishing.mode {
                FishingMode::WaitingBite => (Clip::FishWait, Clip::FishWait.frame_at(now)),
                FishingMode::BiteAlert => (Clip::FishBite, Clip::FishBite.frame_at(now)),
                FishingMode::Reeling => (Clip::FishReel, Clip::FishReel.frame_at(now)),
                _ if moving => (Clip::Walk, Clip::Walk.frame_at_phase(game.walk_anim / 4.5)),
                _ => {
                    // Pisca durante 0,12 s a cada 3,7 s.
                    extra.blink = now.rem_euclid(3.7) < 0.12;
                    (Clip::Idle, Clip::Idle.frame_at(now))
                }
            }
        };
        // Clipes sem ferramenta na mão desenham sempre o nível 1.
        if !matches!(
            clip,
            Clip::Hoe
                | Clip::Axe
                | Clip::Pickaxe
                | Clip::Scythe
                | Clip::Water
                | Clip::Cast
                | Clip::FishWait
                | Clip::FishBite
                | Clip::FishReel
                | Clip::Catch
        ) {
            extra.tier = 1;
        }
        (clip, frame, extra)
    }
}

/// Segura as mudanças visíveis do mundo até o quadro de impacto da ação.
///
/// Vale para as atualizações dinâmicas: solo, culturas, obstáculos, ovos, lã, capim. A simulação
/// muda na hora do clique; o portão atrasa só a apresentação. Enquanto ele está fechado, os
/// sistemas de sincronização (`actors::sync_plots`, `sync_splat`, `sync_animals`,
/// `sync_coop_eggs`, `sync_mine_props`, `sync_meadow`) não aplicam o estado novo do `Game`, e a
/// tela continua mostrando o mundo de antes do golpe (exceto no quadro em que a cena acabou de ser
/// trocada). Eles o recebem como `Res<ImpactGate>` (somente leitura). Fechado por `observe`,
/// aberto pelo tempo, por `land_now` ou por uma troca de mapa.
#[derive(Resource, Default)]
pub struct ImpactGate {
    /// Instante, em segundos desde o início do app, até o qual o portão fica fechado.
    ///
    /// O padrão 0, ou qualquer instante que já passou, significa portão aberto.
    pub until: f32,
}

impl ImpactGate {
    /// Se o portão ainda está fechado no instante `now` (segundos desde o início do app).
    pub fn closed(&self, now: f32) -> bool {
        now < self.until
    }
}

/// Uma partícula de impacto em voo.
///
/// É um `Component`: um dado anexado a uma entidade do ECS (parecido com um componente só de
/// dados no Unity). `update_fx_particles` busca todas as entidades que o têm e as move.
#[derive(Component)]
pub struct FxParticle {
    /// Velocidade, em unidades de mundo por segundo.
    vel: Vec3,
    /// Vida restante, em segundos; a entidade é removida em 0.
    life: f32,
    /// Vida nominal da receita, em segundos (referência para o encolhimento final).
    max: f32,
    /// Velocidade de giro, em radianos por segundo (o sinal dá o sentido).
    spin: f32,
    /// Escala inicial da malha.
    size: f32,
}

/// Marca a entidade do quadradinho com o ícone do item erguido sobre a cabeça (existe uma só).
#[derive(Component)]
pub struct HeldIcon;

/// Um segmento da linha de pesca 3D.
///
/// O número é o índice do segmento, de 0 (na ponta da vara) a `FISH_LINE_SEGMENTS - 1` (na boia).
/// Posicionado por `actors::sync_fishing`.
#[derive(Component)]
pub struct FishLine(pub usize);

/// Quantos segmentos retos aproximam a curva da linha de pesca.
///
/// A barriga da linha é uma parábola calculada em `actors::sync_fishing`. Mais segmentos = curva
/// mais lisa, com mais entidades.
pub const FISH_LINE_SEGMENTS: usize = 8;

/// Malhas e materiais compartilhados pelas partículas e pelo ícone erguido.
///
/// Criados uma vez em `setup_animator`. Um `Handle<T>` é uma referência (com contagem) a um asset
/// guardado em `Assets<T>`, parecido com uma referência a asset no Unity/Unreal. Reaproveitar os
/// mesmos handles evita criar uma malha ou um material por partícula e deixa o Bevy agrupar os
/// desenhos.
#[derive(Resource)]
pub struct FxAssets {
    /// Lasca/torrão: caixinha de 0,07 x 0,05 x 0,06 unidades.
    chip: Handle<Mesh>,
    /// Gota, semente ou tufo: icosfera de raio 0,04 sem subdivisão (20 faces).
    mote: Handle<Mesh>,
    /// Fiapo de grama: caixinha alta de 0,025 x 0,11 x 0,025.
    blade: Handle<Mesh>,
    /// Terra (marrom fosco).
    soil: Handle<StandardMaterial>,
    /// Madeira clara.
    wood: Handle<StandardMaterial>,
    /// Pedra cinza.
    stone: Handle<StandardMaterial>,
    /// Faísca: emissiva e sem iluminação ("unlit"), brilha sozinha.
    spark: Handle<StandardMaterial>,
    /// Folha verde.
    leaf: Handle<StandardMaterial>,
    /// Água: azul claro translúcido, sem iluminação.
    water: Handle<StandardMaterial>,
    /// Semente (bege).
    seed: Handle<StandardMaterial>,
    /// Poeira: bege translúcido, sem iluminação. Também é o material provisório do ícone erguido.
    dust: Handle<StandardMaterial>,
    /// Lã (quase branca).
    wool: Handle<StandardMaterial>,
    /// Quad de 0,46 x 0,46 unidades onde o ícone do item erguido é desenhado.
    icon_quad: Handle<Mesh>,
    /// Material de cada ícone já usado, por `(item, nível)`; criado sob demanda.
    icons: HashMap<(u16, u8), Handle<StandardMaterial>>,
}

/// Cria os recursos visuais do animador (partículas, ícone erguido, linha de pesca).
///
/// Insere o `Resource` `FxAssets` e cria a entidade do ícone erguido e os segmentos da linha de
/// pesca, todos escondidos até serem usados.
///
/// Sistema do schedule `Startup` (roda uma vez, antes do primeiro `Update`). `Commands` enfileira
/// criações de entidades e recursos, que o Bevy aplica depois do sistema;
/// `ResMut<Assets<Mesh>>` e `ResMut<Assets<StandardMaterial>>` são os armazéns de assets, e `add`
/// devolve um `Handle`. Essas entidades não levam `SceneEntity`, então sobrevivem às trocas de
/// cena.
pub fn setup_animator(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    // Atalho para um material fosco de cor sólida (sRGB), rugosidade 0,9.
    let solid = |mats: &mut Assets<StandardMaterial>, r: f32, g: f32, b: f32| {
        mats.add(StandardMaterial {
            base_color: Color::srgb(r, g, b),
            perceptual_roughness: 0.9,
            ..Default::default()
        })
    };
    let fx = FxAssets {
        chip: meshes.add(Cuboid::new(0.07, 0.05, 0.06)),
        mote: meshes.add(Sphere::new(0.04).mesh().ico(0).unwrap()),
        blade: meshes.add(Cuboid::new(0.025, 0.11, 0.025)),
        soil: solid(&mut mats, 0.42, 0.29, 0.18),
        wood: solid(&mut mats, 0.86, 0.66, 0.42),
        stone: solid(&mut mats, 0.62, 0.62, 0.66),
        spark: mats.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.86, 0.45),
            emissive: LinearRgba::rgb(2.4, 1.6, 0.5),
            unlit: true,
            ..Default::default()
        }),
        leaf: solid(&mut mats, 0.42, 0.70, 0.30),
        water: mats.add(StandardMaterial {
            base_color: Color::srgba(0.62, 0.86, 1.0, 0.8),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..Default::default()
        }),
        seed: solid(&mut mats, 0.80, 0.66, 0.40),
        dust: mats.add(StandardMaterial {
            base_color: Color::srgba(0.86, 0.78, 0.64, 0.55),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..Default::default()
        }),
        wool: solid(&mut mats, 0.97, 0.95, 0.90),
        icon_quad: meshes.add(Rectangle::new(0.46, 0.46)),
        icons: HashMap::new(),
    };
    // O ícone erguido: uma única entidade, escondida até haver item para mostrar. Sem sombra
    // (`NotShadowCaster`), como os demais sprites.
    commands.spawn((
        Name::new("HeldIcon"),
        HeldIcon,
        Mesh3d(fx.icon_quad.clone()),
        MeshMaterial3d(fx.dust.clone()),
        NotShadowCaster,
        Transform::IDENTITY,
        Visibility::Hidden,
    ));
    // Linha de pesca: uma caixa fina de comprimento 1 em Z, esticada em Z até o comprimento de
    // cada segmento por `actors::sync_fishing`. Branca, translúcida e sem iluminação.
    let seg = meshes.add(Cuboid::new(0.012, 0.012, 1.0));
    let line_mat = mats.add(StandardMaterial {
        base_color: Color::srgba(0.95, 0.97, 1.0, 0.85),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..Default::default()
    });
    for i in 0..FISH_LINE_SEGMENTS {
        commands.spawn((
            Name::new("FishLine"),
            FishLine(i),
            Mesh3d(seg.clone()),
            MeshMaterial3d(line_mat.clone()),
            NotShadowCaster,
            Transform::IDENTITY,
            Visibility::Hidden,
        ));
    }
    commands.insert_resource(fx);
}

/// Clipe de ação para o item na mão.
///
/// Usado quando houve golpe sem som reconhecido (golpe no vazio) e nas poses congeladas da
/// captura. Sementes (`ITEM_SEED_BASE..ITEM_CROP_BASE`) plantam; o resto faz o gesto genérico
/// `Interact`.
fn clip_for_item(item: u16) -> Clip {
    match item {
        ITEM_HOE => Clip::Hoe,
        ITEM_WATERING_CAN => Clip::Water,
        ITEM_AXE => Clip::Axe,
        ITEM_PICKAXE => Clip::Pickaxe,
        ITEM_SCYTHE => Clip::Scythe,
        ITEM_MILKER => Clip::Milk,
        ITEM_SHEARS => Clip::Shear,
        i if (ITEM_SEED_BASE..ITEM_CROP_BASE).contains(&i) => Clip::Plant,
        _ => Clip::Interact,
    }
}

/// Clipe de um evento de som, com a sua prioridade.
///
/// Trabalho de ferramenta vence a moeda de uma venda. O mugido da vaca ou o balido da ovelha só
/// são ordenha ou tosquia quando o núcleo deu um golpe (`swung`): fazer carinho com o balde ou a
/// tesoura na mão faz o mesmo som e é um afago.
///
/// Prioridades: ferramentas 9; plantio e colheita 8; ordenha e tosquia 7; carinho 6; comer 5;
/// porta e moeda 2 (o golpe sem som de `observe` usa 1). Os outros sons (melhoria de ferramenta,
/// erro) devolvem `None`.
fn clip_for_sfx(sfx: u8, held: u16, swung: bool) -> Option<(Clip, u8)> {
    Some(match sfx {
        SFX_HOE => (Clip::Hoe, 9),
        SFX_WATER => (Clip::Water, 9),
        SFX_CHOP => (Clip::Axe, 9),
        SFX_PICK => (Clip::Pickaxe, 9),
        SFX_SCYTHE => (Clip::Scythe, 9),
        SFX_PLANT => (Clip::Plant, 8),
        SFX_HARVEST => (Clip::Harvest, 8),
        SFX_COW if held == ITEM_MILKER && swung => (Clip::Milk, 7),
        SFX_SHEEP if held == ITEM_SHEARS && swung => (Clip::Shear, 7),
        SFX_COW | SFX_SHEEP | SFX_CHICKEN | SFX_HEART => (Clip::Care, 6),
        SFX_EAT => (Clip::Eat, 5),
        SFX_DOOR | SFX_COIN => (Clip::Interact, 2),
        _ => return None,
    })
}

/// Família de partículas de cada clipe.
///
/// `None` para ações sem partículas (`Interact`, `Care`, `Milk`, `Eat`, pesca, loops).
fn fx_for(clip: Clip) -> Option<Fx> {
    Some(match clip {
        Clip::Hoe => Fx::Soil,
        Clip::Axe => Fx::Wood,
        Clip::Pickaxe => Fx::Stone,
        Clip::Scythe => Fx::Grass,
        Clip::Water => Fx::Water,
        Clip::Plant => Fx::Seeds,
        Clip::Harvest => Fx::Harvest,
        Clip::Shear => Fx::Wool,
        _ => return None,
    })
}

/// Clipe e quadro de uma pose congelada da captura (`SimResource::pose_override`).
///
/// `item` 0 = colheita; vara = o clipe do modo de pesca atual; outro item = `clip_for_item`.
/// `progress` (0..1) é comparado com o `u` (tempo normalizado) de cada quadro do clipe e vence o
/// mais próximo. Pré-condição: `progress` não pode ser NaN (o `partial_cmp(..).unwrap()` entraria
/// em pânico).
fn override_clip(item: u16, progress: f32, fishing: FishingMode) -> (Clip, u8) {
    let clip = match item {
        0 => Clip::Harvest,
        ITEM_FISHING_ROD => match fishing {
            FishingMode::BiteAlert => Clip::FishBite,
            FishingMode::Reeling => Clip::FishReel,
            FishingMode::Idle | FishingMode::WaitingBite => Clip::FishWait,
        },
        i => clip_for_item(i),
    };
    let frames = clip.frames();
    // Índice do quadro cujo `u` (`.1 .0` = primeiro campo da tupla do quadro) está mais perto de
    // `progress`.
    let best = frames
        .iter()
        .enumerate()
        .min_by(|a, b| {
            (a.1 .0 - progress)
                .abs()
                .partial_cmp(&(b.1 .0 - progress).abs())
                .unwrap()
        })
        .map(|(i, _)| i)
        .unwrap_or(0);
    (clip, best as u8)
}

/// Nível da ferramenta desenhada para o item.
///
/// O valor de `Game::tool_levels` (1 normal a 5 mithril) para as cinco ferramentas básicas, cujos
/// ids 1..=5 seguem a ordem de `tool_levels`; 1 para o resto.
fn tier_of(game: &Game, item: u16) -> u8 {
    if (1..=5).contains(&item) {
        game.tool_levels[(item - 1) as usize]
    } else {
        1
    }
}

/// Fotografia do inventário: `(item, quantidade)` de cada espaço. Aloca um `Vec` por chamada.
fn inventory(game: &Game) -> Vec<(u16, u16)> {
    game.inv.iter().map(|s| (s.item, s.count)).collect()
}

/// O item cuja quantidade aumentou desde o último quadro.
///
/// Compara o TOTAL de cada id somando todos os espaços, então mover um item de um espaço para
/// outro não conta como ganho. Devolve o primeiro id (na ordem atual dos espaços) cujo total
/// cresceu, ignorando espaços vazios (id 0). Custo O(n²), com n = número de espaços do inventário.
fn gained(prev: &[(u16, u16)], now: &[(u16, u16)]) -> Option<u16> {
    // Soma das quantidades de `item` em todos os espaços da lista.
    let total = |list: &[(u16, u16)], item: u16| {
        list.iter()
            .filter(|s| s.0 == item)
            .map(|s| s.1 as u32)
            .sum::<u32>()
    };
    now.iter()
        .map(|s| s.0)
        .filter(|&i| i != 0)
        .find(|&i| total(now, i) > total(prev, i))
}

/// Tile em que a ação trabalha: o tile da retícula quando está ao alcance; senão, o tile à frente.
///
/// Devolve o centro do tile em unidades de mundo (`tx + 0,5`, 0, `ty + 0,5`). No modo teclado,
/// `sim::update_hover` já põe o tile à frente na retícula, com alcance verdadeiro. O caso "à
/// frente" daqui parte do tile dos pés (`py + 4` pixels da simulação, abaixo do centro) e anda
/// um tile na direção do olhar (`pdir`: 0 sul = +Z, 1 norte = -Z, 2 oeste = -X, 3 leste = +X).
fn target_tile(game: &Game, hover: &Hover) -> Vec3 {
    if let (Some((tx, ty)), true) = (hover.tile, hover.in_reach) {
        return Vec3::new(tx as f32 + 0.5, 0.0, ty as f32 + 0.5);
    }
    let feet = sim_to_world(game.px, game.py + 4.0);
    let (tx, tz) = (feet.x.floor(), feet.z.floor());
    let (dx, dz) = match game.pdir {
        0 => (0.0, 1.0),
        1 => (0.0, -1.0),
        2 => (-1.0, 0.0),
        _ => (1.0, 0.0),
    };
    Vec3::new(tx + dx + 0.5, 0.0, tz + dz + 0.5)
}

/// Sistema que anima o sprite do jogador a cada quadro.
///
/// Escolhe o clipe e o quadro do jogador e atualiza a imagem do sprite, o portão de impacto, o
/// item erguido sobre a cabeça e a ponta da vara usada pela linha de pesca.
///
/// Sistema do schedule `Update`, na cadeia de sincronização de `main.rs`, logo depois de
/// `sync_player` (que já posicionou o sprite neste quadro). Parâmetros do Bevy: `Res<T>` é leitura
/// de um `Resource`, `ResMut<T>` é escrita; `Query<dados, filtros>` percorre entidades: `With<X>`
/// exige o componente X e `Without<X>` o exclui. O `Without<HeldIcon>` da primeira consulta é
/// obrigatório: as duas consultas tocam `Transform` (uma lendo, outra escrevendo), e o Bevy só
/// aceita isso quando prova que nenhuma entidade casa com as duas.
///
/// Passos:
///
/// ```text
/// 1. observa os eventos do quadro (ou zera a ação se a captura congelou uma pose);
/// 2. se chegou o impacto, lança as partículas;
/// 3. escolhe clipe + quadro; se a chave mudou, rasteriza (cache) e troca os pixels da textura;
/// 4. calcula a ponta da vara e posiciona/mostra o ícone do item erguido.
/// ```
///
/// Custo por quadro: constante, exceto na troca de quadro (cópia dos pixels, ~20 KB) e na primeira
/// vez de cada quadro (rasterização).
#[allow(clippy::too_many_arguments)]
pub fn animate_player(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<SimResource>,
    hover: Res<Hover>,
    sprites: Res<SpriteAssets>,
    mut anim_state: ResMut<PlayerAnim>,
    mut gate: ResMut<ImpactGate>,
    mut fx: ResMut<FxAssets>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    player_q: Query<&Transform, (With<PlayerSprite>, Without<HeldIcon>)>,
    mut icon_q: Query<
        (
            &mut Transform,
            &mut MeshMaterial3d<StandardMaterial>,
            &mut Visibility,
        ),
        With<HeldIcon>,
    >,
) {
    // Segundos desde o início do app: o relógio de todas as animações.
    let now = time.elapsed_secs();
    let game = &sim.game;
    // Reempresta o `ResMut` como um `&mut PlayerAnim` comum: assim dá para emprestar campos
    // diferentes ao mesmo tempo (cada acesso pelo `ResMut` passaria pelo `DerefMut` do recurso
    // inteiro).
    let st = &mut *anim_state;

    // 1. Eventos deste quadro. Com pose congelada (tour de captura) não se observa nada.
    if sim.pose_override.is_none() {
        st.observe(game, now, target_tile(game, &hover), &mut gate);
    } else {
        st.oneshot = None;
    }

    // 2. Quadro de impacto: libera a atualização do mundo (o portão abre pelo tempo) e lança as
    //    partículas.
    if let Some((kind, pos)) = st.take_due_impact(now) {
        spawn_fx(&mut commands, &fx, kind, pos, now);
    }

    // 3. Qual clipe e qual quadro?
    let (clip, frame, extra) = if let Some((item, progress)) = sim.pose_override {
        // Pose de colheita congelada: ergue uma cultura qualquer (a primeira) sobre a cabeça.
        if item == 0 {
            st.shown_item = Some((ITEM_CROP_BASE, 1));
        }
        let (clip, frame) = override_clip(item, progress, game.fishing.mode);
        (
            clip,
            frame,
            Extra {
                tier: tier_of(game, item),
                blink: false,
            },
        )
    } else {
        st.current(game, now)
    };
    // `& 3` garante direção 0..3.
    let key = FrameKey {
        clip,
        frame,
        dir: game.pdir & 3,
        extra,
    };
    if st.key != Some(key) {
        st.key = Some(key);
        // Cópia dos bytes do cache (uma alocação por troca de quadro): a imagem fica dona dos
        // dela. Pedir acesso mutável ao asset (`get_mut`) gera um evento de modificação, e o Bevy
        // reenvia a textura à GPU.
        let px = st.pixels(key).clone();
        if let Some(mut img) = images.get_mut(&sprites.player_image) {
            img.data = Some(px);
        }
    }

    // 4. Ponta da vara (para a linha 3D) e o item erguido sobre a cabeça.
    // Pose do esqueleto do quadro atual (inclui a ferramenta, se houver).
    let pose = anim::pose(clip, frame, key.dir, extra);
    // Posição do sprite do jogador no mundo (o pé, no chão).
    let base = player_q
        .single()
        .map(|t| t.translation)
        .unwrap_or(Vec3::ZERO);
    // Se a ferramenta da pose é a vara: ponta 3D no espaço do personagem -> pixel do sprite
    // (`project`, x para a direita e y para baixo) -> deslocamento no mundo a partir do pé
    // (`s.x - CELL_W/2` pixels à direita do centro, `FEET_Y + 1 - s.y` pixels acima da linha dos
    // pés, convertidos por `upright_sprite_offset` com a inclinação do sprite e `PXN`).
    st.rod_tip = pose
        .tool
        .filter(|t| t.kind == humanoid::ToolKind::Rod)
        .map(|t| {
            let s = humanoid::project(key.dir, tools::rod_tip(&t));
            base + upright_sprite_offset(s.x - CELL_W as f32 * 0.5, FEET_Y + 1.0 - s.y, PXN)
        });
    if let Ok((mut tf, mut mat, mut vis)) = icon_q.single_mut() {
        // Ponto da mão onde o item fica (só em trechos de `Harvest` e `Catch`).
        let anchor = anim::shown_item_anchor(clip, frame);
        match (anchor, st.shown_item) {
            (Some(a), Some((item, tier))) => {
                let s = humanoid::project(key.dir, a);
                // Efeito "pop": a escala vai de 40% a 100% entre ~0,07 s e ~0,17 s depois do
                // impacto; sem one-shot (pose congelada), tamanho cheio.
                let pop = if let Some(os) = st.oneshot {
                    ((now - os.start - clip.impact_time()) * 6.0).clamp(0.4, 1.0)
                } else {
                    1.0
                };
                // Mesmo cálculo de posição da vara, mais 0,05 em +Z (em direção à câmera) para o
                // ícone ficar na frente do sprite.
                tf.translation = base
                    + upright_sprite_offset(s.x - CELL_W as f32 * 0.5, FEET_Y + 1.0 - s.y, PXN)
                    + Vec3::new(0.0, 0.0, 0.05);
                // Inclina o quad para trás no ângulo da câmera (40 graus): fica de frente para ela.
                tf.rotation = Quat::from_rotation_x(-PITCH_DEG.to_radians());
                tf.scale = Vec3::splat(pop);
                // Material do ícone, criado na primeira vez: imagem 16x16 do ícone do item
                // (`render_item_icon_rgba`, do núcleo), sem iluminação, alfa com corte em 0,5 e
                // visível dos dois lados.
                let want = fx
                    .icons
                    .entry((item, tier))
                    .or_insert_with(|| {
                        let img = images.add(make_pixel_art_image(
                            16,
                            16,
                            render_item_icon_rgba(item, tier).to_vec(),
                        ));
                        std_mats.add(StandardMaterial {
                            base_color_texture: Some(img),
                            alpha_mode: AlphaMode::Mask(0.5),
                            unlit: true,
                            cull_mode: None,
                            ..Default::default()
                        })
                    })
                    .clone();
                // Só escreve se mudou: qualquer escrita via `Mut` (mesmo com o mesmo valor) dispara
                // a detecção de mudança do Bevy para o componente.
                if mat.0 != want {
                    mat.0 = want;
                }
                *vis = Visibility::Visible;
            }
            _ => *vis = Visibility::Hidden,
        }
    }
    // Uso fictício: `CELL_H` é importado, mas não é usado em mais nenhum lugar deste arquivo.
    let _ = CELL_H;
}

/// Lança uma rajada de partículas de impacto em volta de `at`.
///
/// `kind` escolhe a receita; `at` é o centro do tile alvo, em unidades de mundo. Cada partícula é
/// uma entidade nova com `FxParticle`, malha e material compartilhados de `FxAssets`, sem sombra e
/// marcada com `SceneEntity` (some junto com a cena numa troca de mapa).
///
/// Aleatoriedade determinística: `rnd(i, k)` é um hash inteiro do índice da partícula `i`, de um
/// "canal" `k` (1 a 9, um por propriedade, para que sejam independentes) e de uma semente vinda de
/// `now` em milissegundos. Devolve 16 bits normalizados para 0..1. Os multiplicadores 2654435761 e
/// 2246822519 são os primos do xxHash32 (o primeiro fica perto de 2^32/phi, o "hash de Knuth"); os
/// `xor` com deslocamentos espalham os bits altos nos baixos.
///
/// Para cada partícula:
///
/// ```text
/// ângulo  a = rnd * 2pi            raio  r = 0,2 + 0,8 * rnd
/// vel     = (cos a * speed * r,  up * (0,6..1,2),  sin a * speed * r * 0,8)
/// início  = at + (+-0,2, 0,08..0,18, +-0,2)   (+0,4 em Y para as gotas d'água)
/// tamanho = size * (0,7..1,3)      vida = life * (0,8..1,2)      giro = +-9 rad/s
/// ```
///
/// O espalhamento em Z é 20% menor que em X. Os materiais da receita são usados em rodízio
/// (`i % len`). Custo: O(quantidade), no máximo 14 entidades por impacto.
fn spawn_fx(commands: &mut Commands, fx: &FxAssets, kind: Fx, at: Vec3, now: f32) {
    let seed = (now * 1000.0) as u32;
    let rnd = |i: u32, k: u32| -> f32 {
        let mut h = i.wrapping_mul(2_654_435_761) ^ k.wrapping_mul(40_503) ^ seed.wrapping_mul(97);
        h = (h ^ (h >> 15)).wrapping_mul(2_246_822_519);
        ((h ^ (h >> 13)) & 0xFFFF) as f32 / 65_535.0
    };
    // Receitas: (quantidade, malha, materiais, velocidade, impulso vertical, vida, tamanho).
    let (count, mesh, mats, speed, up, life, size): FxRecipe = match kind {
        Fx::Soil => (
            12,
            &fx.chip,
            vec![&fx.soil, &fx.soil, &fx.dust],
            1.5,
            2.6,
            0.55,
            0.9,
        ),
        Fx::Wood => (
            10,
            &fx.chip,
            vec![&fx.wood, &fx.wood, &fx.soil],
            2.0,
            2.8,
            0.6,
            0.85,
        ),
        Fx::Stone => (
            12,
            &fx.chip,
            vec![&fx.stone, &fx.stone, &fx.spark],
            2.2,
            2.6,
            0.5,
            0.8,
        ),
        Fx::Grass => (12, &fx.blade, vec![&fx.leaf], 2.0, 1.8, 0.6, 1.0),
        Fx::Water => (14, &fx.mote, vec![&fx.water], 1.0, 1.4, 0.45, 0.9),
        Fx::Seeds => (6, &fx.mote, vec![&fx.seed], 0.6, 1.0, 0.4, 0.6),
        Fx::Harvest => (
            10,
            &fx.mote,
            vec![&fx.leaf, &fx.spark, &fx.soil],
            1.4,
            2.4,
            0.6,
            0.8,
        ),
        Fx::Wool => (8, &fx.mote, vec![&fx.wool], 0.8, 1.2, 0.8, 1.6),
    };
    for i in 0..count {
        // Direção horizontal (radianos) e fração da velocidade máxima.
        let a = rnd(i, 1) * std::f32::consts::TAU;
        let r = 0.2 + rnd(i, 2) * 0.8;
        let vel = Vec3::new(
            a.cos() * speed * r,
            up * (0.6 + rnd(i, 3) * 0.6),
            a.sin() * speed * r * 0.8,
        );
        let start =
            at + Vec3::new(
                (rnd(i, 4) - 0.5) * 0.4,
                0.08 + rnd(i, 5) * 0.1,
                (rnd(i, 6) - 0.5) * 0.4,
            ) + if kind == Fx::Water {
                Vec3::Y * 0.4
            } else {
                Vec3::ZERO
            };
        let mat = mats[(i as usize) % mats.len()].clone();
        let s = size * (0.7 + rnd(i, 7) * 0.6);
        commands.spawn((
            SceneEntity,
            FxParticle {
                vel,
                life: life * (0.8 + rnd(i, 8) * 0.4),
                max: life,
                spin: (rnd(i, 9) - 0.5) * 18.0,
                size: s,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat),
            NotShadowCaster,
            Transform::from_translation(start).with_scale(Vec3::splat(s)),
        ));
    }
}

/// Move as partículas de impacto (gravidade, quique no chão) e as remove quando somem.
///
/// Sistema do schedule `Update`, logo depois de `animate_player`. Por partícula e por quadro:
///
/// ```text
/// dt    = min(delta, 0,05 s)        um quadro lento não faz as partículas saltarem
/// vida -= dt; vida <= 0 -> despawn (aplicado pelo Bevy depois do sistema)
/// vel.y -= 9 * dt                   gravidade de 9 unidades de mundo/s²
/// pos  += vel * dt                  Euler semi-implícito (velocidade antes da posição)
/// pos.y < 0,03 -> pos.y = 0,03; vel = (0,4 vx, -0,25 vy, 0,4 vz)   quique amortecido
/// gira  spin rad/s no eixo Z local e 0,6 * spin no eixo X local
/// escala = size * clamp(vida / (0,35 * vida nominal), 0, 1)
///          (tamanho cheio até restarem 35% da vida nominal, depois encolhe até 0)
/// ```
///
/// Custo: O(partículas vivas) por quadro.
pub fn update_fx_particles(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut FxParticle, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut p, mut tf) in &mut q {
        p.life -= dt;
        if p.life <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        p.vel.y -= 9.0 * dt;
        tf.translation += p.vel * dt;
        // Chão em Y = 0,03 (o centro da partícula para um pouco acima do terreno).
        if tf.translation.y < 0.03 {
            tf.translation.y = 0.03;
            p.vel = Vec3::new(p.vel.x * 0.4, -p.vel.y * 0.25, p.vel.z * 0.4);
        }
        tf.rotate_local_z(p.spin * dt);
        tf.rotate_local_x(p.spin * 0.6 * dt);
        let k = (p.life / (p.max * 0.35)).clamp(0.0, 1.0);
        tf.scale = Vec3::splat(p.size * k);
    }
}

/// Auditoria da animação quadro a quadro contra a simulação real (arquivo `animator_tests.rs`).
#[cfg(test)]
#[path = "animator_tests.rs"]
mod tests;

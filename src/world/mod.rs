//! O estado do mundo (`Game`) e o coração do núcleo de simulação do Fazendinha Vale Verde.
//!
//! # Onde fica na arquitetura
//!
//! `Game` é a **fonte da verdade** do jogo: um struct Rust comum, sem engine, que guarda tudo o
//! que existe no mundo (calendário, jogador, mapas, animais, aldeões, inventário e as filas de
//! eventos para a interface). Os dois frontends trabalham sobre ele:
//!
//! * o **jogo 2D do navegador** (`web/` + `src/render`): o JavaScript chama as funções
//!   exportadas em `src/wasm_api.rs`, que operam sobre uma instância global de `Game`, e o
//!   renderizador de `src/render` desenha cada quadro no framebuffer `Game::fb`;
//! * o **app HD-2D em Bevy** (`crates/cozy_hd2d`): guarda um `Game` dentro de um `Resource` e
//!   chama `Game::tick` uma vez por quadro; o ECS só cuida da apresentação (malhas, sprites, luz,
//!   som), lendo o estado depois de cada passo.
//!
//! Nenhum frontend decide regra de jogo: eles traduzem entrada em chamadas a `Game` e desenham o
//! resultado.
//!
//! # Organização
//!
//! Os métodos de `Game` ficam espalhados em vários blocos `impl Game`, um por domínio. Neste
//! diretório (`src/world/`):
//!
//! * `mod.rs` (este arquivo): o struct, `Game::new` e os serviços que todos os outros usam — RNG,
//!   fila de sons, toasts, partículas e inventário;
//! * `tick.rs`: o passo da simulação (relógio, movimento, IA, partículas ambientes);
//! * `calendar.rs`: a virada do dia;
//! * `terrain.rs`: consultas ao grid de tiles (dimensões, leitura, vizinhança, solidez);
//! * `movement.rs`: colisão entre personagens e movimento do jogador;
//! * `warps.rs`: portas e transições entre mapas;
//! * `villagers.rs` e `livestock.rs`: aldeões e animais;
//! * `maps.rs` (construção dos mapas), `actions.rs` (interagir / usar o item da mão),
//!   `farming.rs` e `fishing.rs`;
//! * `traffic_tests.rs`: cenários de espaço compartilhado (só em testes).
//!
//! Fora daqui: `src/commands.rs` (comandos da interface e modais), `src/mine.rs`,
//! `src/progression.rs`, `src/cooking.rs`, `src/save.rs`, `src/traffic.rs` (regras de espaço
//! compartilhado) e `src/tiles.rs` (catálogo de tiles).
//!
//! Ordem de leitura sugerida: este arquivo → `tick.rs` → `movement.rs` → `terrain.rs` →
//! `livestock.rs` e `villagers.rs` (com `src/traffic.rs` ao lado) → `warps.rs` → `calendar.rs`.
//!
//! # Unidades
//!
//! * posições em **pixels da simulação**: 16 por tile, `y` cresce para o sul;
//! * `tx`/`ty` em **tiles** (`tx = px >> 4`, divisão por 16 arredondando para baixo);
//! * tempo em **segundos reais** (`dt`) ou em **minutos de jogo** (`Game::minutes`; o relógio anda
//!   7 minutos de jogo por segundo real).

use crate::cooking::*;
use crate::mine::{MINE_FLOORS, MINE_H, MINE_W};
use crate::npcs::*;
use crate::progression::{PlacedDecoration, PlacedStructure, SKILL_COUNT};
use crate::render::*;
use crate::types::*;

/// Se o tile `(tx, ty)` da fazenda fica no pasto cercado dos animais (colunas 26..=40, linhas
/// 3..=13; a cerca é traçada em `build_farm_map`). Fonte única para as regras que dependem do
/// pasto: não arar (`apply_tool_on_tile`), não instalar estruturas (`place_structure`), não
/// aceitar estrutura no pasto ao ler o save e não sortear mato lá dentro na criação do mapa.
/// Antes o retângulo estava escrito à mão em quatro lugares.
pub(crate) fn in_pasture(tx: i32, ty: i32) -> bool {
    (26..=40).contains(&tx) && (3..=13).contains(&ty)
}

// Submódulos: cada um acrescenta um bloco `impl Game` de um domínio (ver a lista no topo). São
// privados, mas os métodos `pub` que declaram continuam visíveis onde `Game` for visível — a
// visibilidade de um método vem do seu próprio `pub`, não do módulo em que ele está.
mod actions;
mod calendar;
mod farming;
mod fishing;
mod livestock;
mod maps;
mod movement;
mod terrain;
mod tick;
mod villagers;
mod warps;

// ---- Tamanhos dos mapas, em tiles ----
//
// Cada mapa é um array de tamanho fixo dentro de `Game` (`[u8; W * H]`), indexado por
// `y * W + x`. Mudar um tamanho exige refazer o layout em `maps.rs` e as coordenadas escritas
// à mão (portas em `warps.rs`, zonas em `src/traffic.rs`, rotas em `villagers.rs`).

/// Largura da fazenda, em tiles.
///
/// Também define o índice `y * FARM_W + x` dos canteiros gravado no save (`PLOTS` em `save.rs`):
/// mudar o valor invalida saves antigos.
pub const FARM_W: usize = 44;

/// Alcance, em pixels da simulação (centro a centro), para conversar, abrir a loja ou presentear
/// um aldeão. Uma só constante para a dica de contexto, `interact` (E) e `use_active_item`
/// (Espaço/clique): antes eram 28, 30 e 28 px, e havia um anel em que E agia sem dica (AUD-11).
/// O alcance dos animais é `commands::ANIMAL_CARE_REACH` (26 px), agora usado também pela dica
/// (que usava 24 px).
pub const NPC_REACH_PX: f32 = 30.0;

/// Período das fases de caminhada (`Game::walk_anim`, `NpcState::walk_anim`): depois de 36
/// unidades o ciclo visível se repete igual nos dois frontends.
///
/// Por que 36: o 2D desenha o quadro `walk_anim as u8 & 3` (período 4); o HD-2D usa
/// `walk_anim / 4,5` para o jogador e `walk_anim / 3,6` para os aldeões (períodos 4,5 e 3,6).
/// 36 é o menor múltiplo comum de 4, 4,5 e 3,6, então subtrair 36 não muda nenhum quadro.
///
/// Por que existe (AUD-16): sem a volta, o contador crescia sem limite; `walk_anim as u8`
/// **satura** em 255 (conversões float→inteiro em Rust param no máximo do tipo, não dão a
/// volta), e `255 & 3 = 3` congelava a caminhada do 2D depois de 255 / 9 ≈ 28,3 s andando sem
/// parar (≈ 39 s para os aldeões, que somam 6,5/s). Mesmo sem o `as u8`, um `f32` que só cresce
/// perde precisão: perto de 2²¹ o passo de 0,15 por quadro some no arredondamento.
pub const WALK_ANIM_PERIOD: f32 = 36.0;

/// Período da fase de animação dos animais (`Animal::anim_phase`) e dos aldeões
/// (`NpcState::anim_phase`). 16 é múltiplo de 2 (o 2D usa `anim_phase as i32 & 1`) e de 3,2 (o
/// HD-2D usa `anim_phase · 1,25 mod 4`), então a volta não muda nenhum quadro. Mesmo motivo de
/// `WALK_ANIM_PERIOD`: a fase só crescia, sem nunca voltar a 0.
pub const ANIM_PHASE_PERIOD: f32 = 16.0;

/// Avança um contador de fase cíclico em `delta` e o mantém em (0, `period`].
///
/// Subtrai o período (em vez de `rem_euclid`) só quando passa dele: o resultado nunca é 0 para
/// `delta > 0`, o que importa porque `walk_anim > 0` significa "andando". Igual a `period` conta
/// como o começo do ciclo seguinte (mesmo quadro de 0). Supõe `delta < period`, o que vale com
/// folga: `tick` limita `dt` a 0,05 s, e o maior passo é 9 × 0,05 = 0,45. O(1).
pub fn advance_phase(phase: f32, delta: f32, period: f32) -> f32 {
    let next = phase + delta;
    if next > period {
        next - period
    } else {
        next
    }
}
/// Altura da fazenda, em tiles.
pub const FARM_H: usize = 32;
/// Largura da Vila Mineral, em tiles.
pub const TOWN_W: usize = 48;
/// Altura da Vila Mineral, em tiles.
pub const TOWN_H: usize = 34;
/// Largura da trilha da montanha (entre a vila e a mina), em tiles.
pub const MOUNTAIN_W: usize = 32;
/// Altura da trilha da montanha, em tiles.
pub const MOUNTAIN_H: usize = 26;
/// Largura de todos os interiores (casa, lojas, celeiro, galinheiro), em tiles.
pub const INDOOR_W: usize = 16;
/// Altura de todos os interiores, em tiles.
pub const INDOOR_H: usize = 12;

// ---- Ids de efeitos sonoros ----
//
// A simulação não toca som: ela enfileira um id (`push_sfx`) e cada frontend esvazia a fila
// (`pop_sfx`) a cada quadro e sintetiza o som — o 2D com WebAudio em `web/app.js`
// (`audio.playSfx`), o HD-2D com tons gerados em `crates/cozy_hd2d/src/audio.rs` (`sfx_tone`).
// O HD-2D também espia a fila sem consumi-la (`crates/cozy_hd2d/src/animator.rs`) para escolher
// a animação da ação. Os números são um contrato com esses consumidores (o 2D usa até o literal
// 8 para a moeda): não renumerar. O valor 0 é reservado para "fila vazia".

/// Som da enxada arando a terra.
pub const SFX_HOE: u8 = 1;
/// Som de água: regador e pesca.
pub const SFX_WATER: u8 = 2;
/// Som do machado.
pub const SFX_CHOP: u8 = 3;
/// Som da picareta (na fazenda e na mina).
pub const SFX_PICK: u8 = 4;
/// Som da foice.
pub const SFX_SCYTHE: u8 = 5;
/// Som de plantar; também ao abastecer o cocho.
pub const SFX_PLANT: u8 = 6;
/// Som de colheita: culturas, ovos, flores e peixes recolhidos.
pub const SFX_HARVEST: u8 = 7;
/// Som de moedas: vendas, pagamento da caixa de envio, achados valiosos.
pub const SFX_COIN: u8 = 8;
/// Mugido da vaca (carinho, ordenha, compra).
pub const SFX_COW: u8 = 9;
/// Cacarejo da galinha.
pub const SFX_CHICKEN: u8 = 10;
/// Balido da ovelha.
pub const SFX_SHEEP: u8 = 11;
/// Som de afeição: presentes, eventos de coração, ração na mão.
pub const SFX_HEART: u8 = 12;
/// Som de porta: transições de mapa; também ao abrir loja e em conversas comuns.
pub const SFX_DOOR: u8 = 13;
/// Som de conquista: melhorias, níveis, receitas aprendidas, casamento.
pub const SFX_UPGRADE: u8 = 14;
/// Som de comer (e de cozinhar).
pub const SFX_EAT: u8 = 15;
/// Som de ação recusada (sem energia, sem dinheiro, mochila cheia...).
pub const SFX_ERROR: u8 = 16;

/// O estado completo de uma partida: a fonte da verdade compartilhada pelos dois frontends.
///
/// É um struct comum (nada de ECS), com campos públicos agrupados por assunto. Os grids dos
/// mapas, o pool de partículas e a fila de sons são arrays de tamanho fixo guardados dentro do
/// próprio struct. Quem muda o estado é a própria simulação (`tick`, ações, comandos); os
/// frontends escrevem diretamente só a entrada (`input_mask`, `hover_tx`/`hover_ty`), chamam
/// métodos para o resto e leem os campos para desenhar (ferramentas de desenvolvimento, jornadas
/// automáticas e testes também ajustam campos à mão).
///
/// O que vai para o save está em `save.rs` (`Game::export_save`); os campos descritos abaixo como
/// "não vai para o save" recomeçam do valor de `new` ao carregar.
pub struct Game {
    /// Estado do gerador pseudoaleatório xorshift32 (ver `rand_u32`).
    ///
    /// Só `rand_u32` o lê e escreve. Começa numa semente fixa em `new`, não vai para o save e
    /// nunca pode valer 0 (zero é ponto fixo do xorshift).
    pub rng: u32,
    /// Quantos passos (`tick`) já rodaram, com volta ao passar de `u32::MAX`.
    ///
    /// Serve só a efeitos "a cada N quadros" (fumaça, partículas ambientes, pulinho dos pardais)
    /// e às animações do renderizador 2D; as regras de jogo não dependem dele (ver o teste
    /// `shared_space_is_deterministic_and_ignores_the_frame_counter`). Não vai para o save.
    pub tick_count: u32,
    /// Regras de espaço compartilhado (`src/traffic.rs`).
    ///
    /// Zonas de passagem livre, desvio ao ser empurrado e o vagar determinístico dos animais. Não
    /// vai para o save: o estado dura poucos segundos de cada vez.
    pub traffic: crate::traffic::Traffic,

    // ---- Calendário e relógio ----
    /// Dia da estação, `1..=14` (cada estação tem 14 dias). Avança em `advance_day`.
    pub day: u32,
    /// Estação atual, no ciclo Primavera → Verão → Outono → Inverno.
    pub season: Season,
    /// Ano, a partir de 1; aumenta quando o Inverno vira Primavera.
    pub year: u32,
    /// Clima do dia, sorteado na virada do dia (`advance_day`).
    ///
    /// Chuva rega os canteiros arados, abriga os animais e leva os aldeões para dentro.
    pub weather: Weather,
    /// Relógio do dia, em minutos de jogo desde a meia-noite.
    ///
    /// Vai de 360,0 (06:00) a 1560,0 (02:00 da madrugada seguinte, quando o jogador desmaia);
    /// valores acima de 1440 são a madrugada, então `minutes / 60` passa de 24. Anda 7 minutos
    /// de jogo por segundo real em `tick` e fica parado enquanto há modal aberto.
    pub minutes: f32,

    // ---- Jogador ----
    /// Mapa onde o jogador está. Muda em `check_warps`, na mina e em `advance_day`.
    pub map: MapId,
    /// Posição x do jogador, em pixels da simulação: o centro da sua caixa de colisão.
    pub px: f32,
    /// Posição y do jogador, em pixels da simulação (`y` cresce para o sul).
    pub py: f32,
    /// Para onde o jogador olha: 0 = baixo (sul), 1 = cima, 2 = esquerda, 3 = direita.
    ///
    /// Define o tile à frente (`front_tile`), alvo padrão das ações.
    pub pdir: u8,
    /// Fase da animação de caminhada do jogador, em (0, `WALK_ANIM_PERIOD`] enquanto ele anda.
    ///
    /// Cresce 9 unidades por segundo real enquanto ele anda (`advance_phase`, que dá a volta em
    /// 36) e volta a 0 quando para. O renderizador 2D usa a parte inteira módulo 4 como quadro do
    /// sprite; o HD-2D a divide por 4,5 para achar o quadro do clipe de caminhada. `> 0` também
    /// quer dizer "andando" para o animador do HD-2D.
    pub walk_anim: f32,
    /// Segundos reais que ainda faltam do gesto de ferramenta (0,22 s a 0,32 s ao usar uma).
    ///
    /// Só animação: `tick` desconta `dt`; o 2D desenha o golpe e o HD-2D detecta golpes novos
    /// quando o valor sobe.
    pub swing_timer: f32,
    /// Energia atual, em pontos. Ferramentas gastam, comida recupera, a virada do dia restaura.
    pub energy: i32,
    /// Energia máxima (150). Nada a altera depois de `new` e ela não vai para o save.
    pub max_energy: i32,
    /// Ouro disponível.
    pub gold: u32,
    /// Ouro dos itens postos hoje na caixa de envio; pago na virada do dia.
    pub pending_shipping_gold: u32,
    /// Quanto a caixa de envio pagou na última virada do dia.
    ///
    /// Escrito por `advance_day`; hoje nenhum outro código o lê, e ele não vai para o save.
    pub last_shipped_gold: u32,
    /// Ouro ganho na partida inteira (vendas diretas e caixa de envio).
    ///
    /// Hoje nenhum código o lê, e ele não vai para o save.
    pub total_earned: u32,

    // ---- Regador, ferramentas e progressão ----
    /// Cargas de água no regador; cada rega gasta uma. Reabastece em água, poço ou fonte.
    pub water_charges: i32,
    /// Capacidade do regador: 40, mais 30 a cada melhoria do regador na ferraria.
    pub max_water: i32,
    /// Nível (1 a 5) de cada ferramenta básica, indexado por `item - 1`.
    ///
    /// Índices: 0 enxada, 1 regador, 2 machado, 3 picareta, 4 foice. Níveis: 1 = normal, 2 = cobre,
    /// 3 = prata, 4 = ouro, 5 = mithril (máximo).
    pub tool_levels: [u8; 5],
    /// Pescaria em andamento: a máquina de estados `FishingMode` e o minijogo (`fishing.rs`).
    pub fishing: FishingState,
    /// Quantos peixes de cada espécie (índice em `FISHES`) já foram pescados.
    pub fish_caught: [u16; FISH_COUNT],
    /// XP acumulado por habilidade (índices `SKILL_*` de `progression.rs`).
    pub skill_xp: [u32; SKILL_COUNT],
    /// Pontos de habilidade ainda não gastos na árvore de progressão.
    pub skill_points: u16,
    /// Nós da árvore já desbloqueados: o nó `i` de `NODES` acende o bit `1 << i`.
    pub skill_unlocks: u16,
    /// Estruturas fabricadas e colocadas na fazenda (espantalhos e irrigadores).
    pub structures: Vec<PlacedStructure>,
    /// Decorações compradas e colocadas pelo jogador (na fazenda e na casa).
    pub decorations: Vec<PlacedDecoration>,
    /// Nível de reforma da casa: 0 (inicial) a 2.
    pub house_level: u8,
    /// Cor escolhida para o telhado da casa: 0, 1 ou 2.
    pub house_style: u8,
    /// Receitas aprendidas: a receita `i` de `COOKING_RECIPES` acende o bit `1 << i`.
    pub recipe_unlocks: u16,
    /// Modal da cozinha aberto. Como os outros modais, pausa o relógio (`modal_open`).
    pub kitchen_open: bool,
    /// Efeito de comida ativo (`BUFF_*` de `cooking.rs`), ou `BUFF_NONE`.
    pub buff_kind: u8,
    /// Minutos de jogo que restam do efeito de comida; `tick` desconta junto com o relógio.
    pub buff_minutes: f32,

    // ---- Inventário ----
    /// Os `INV_SIZE` (24) espaços do inventário.
    ///
    /// Os `HOTBAR_SIZE` (10) primeiros formam a barra rápida. `ITEM_NONE` marca espaço vazio.
    pub inv: [InvSlot; INV_SIZE],
    /// Índice do espaço selecionado (o item "na mão"), em `0..INV_SIZE`.
    pub selected_slot: usize,

    // ---- Entrada ----
    /// Teclas de movimento seguradas, escritas pelos frontends a cada quadro.
    ///
    /// Bit 0 (valor 1) = cima, bit 1 (2) = baixo, bit 2 (4) = esquerda, bit 3 (8) = direita.
    pub input_mask: u8,
    /// Coluna do tile destacado pelo cursor (2D) ou pela retícula (HD-2D); -1 = nenhum.
    ///
    /// Escrito pelos frontends; o renderizador 2D desenha o destaque nesse tile.
    pub hover_tx: i32,
    /// Linha do tile destacado; -1 = nenhum.
    pub hover_ty: i32,

    // ---- Mapas e fazenda ----
    /// Grid de tiles da fazenda (ids de `src/tiles.rs`), em ordem de linhas: `y * FARM_W + x`.
    pub farm_tiles: [u8; FARM_W * FARM_H],
    /// Estado de cada canteiro da fazenda, no mesmo índice de `farm_tiles`.
    ///
    /// Arado, regado, cultura e dias de crescimento, obstáculo (pedra, galho, mato...).
    pub farm_plots: [FarmPlot; FARM_W * FARM_H],
    /// Grid de tiles da Vila Mineral.
    pub town_tiles: [u8; TOWN_W * TOWN_H],
    /// Grid de tiles da trilha da montanha.
    pub mountain_tiles: [u8; MOUNTAIN_W * MOUNTAIN_H],
    /// Grids dos sete interiores, todos `INDOOR_W × INDOOR_H`.
    ///
    /// Ordem: 0 casa da fazenda, 1 armazém, 2 rancho, 3 ferraria, 4 taverna, 5 celeiro,
    /// 6 galinheiro (a mesma usada por `get_tile`).
    pub indoor_tiles: [[u8; INDOOR_W * INDOOR_H]; 7],
    /// Grid do andar atual da mina, refeito a cada andar por `generate_mine_floor`.
    pub mine_tiles: [u8; MINE_W * MINE_H],
    /// Dano acumulado em cada rocha do andar, paralelo a `mine_tiles`.
    ///
    /// Cada golpe soma a força da picareta; a rocha quebra ao atingir a sua dureza.
    pub mine_damage: [u8; MINE_W * MINE_H],
    /// Andar atual da mina, em `1..=MINE_FLOORS`.
    pub mine_floor: u16,
    /// Andar mais fundo já alcançado (limita o elevador da mina).
    pub mine_deepest: u16,
    /// Rochas quebradas no andar atual; a escada abre quando chega a `mine_stairs_needed`.
    pub mine_broken: u8,
    /// Semente do layout do andar atual da mina.
    ///
    /// Sorteada (`rand_u32`) ao entrar num andar e misturada com o número do andar e a posição
    /// de cada tile em `generate_mine_floor`.
    pub mine_seed: u32,
    /// Baús de marco já abertos: bit `andar / 10 - 1` para os andares 10, 20, …, 100.
    pub mine_chests: u16,
    /// Ovos nos ninhos do galinheiro, um valor por tile do interior.
    ///
    /// 0 = nada, 1 = ovo, 2 = ovo dourado. Não vai para o save.
    pub coop_eggs: [u8; INDOOR_W * INDOOR_H],

    // ---- Animais e pasto ----
    /// Os animais da fazenda (vacas, galinhas, ovelhas), em qualquer mapa.
    ///
    /// O índice é a identidade do animal nas tabelas de `traffic` e nos testes.
    pub animals: Vec<Animal>,
    /// Porções de ração no cocho.
    ///
    /// Cada ração posta rende 3; `advance_day` desconta uma por animal que não comeu no dia.
    pub trough_feed: u16,

    // ---- Aldeões e romance ----
    /// Estado dos 9 aldeões (`NPC_COUNT`), indexado pelo id de `NPCS`.
    ///
    /// Os 5 primeiros (`0..ROMANCE_COUNT`) são os pretendentes; os 4 últimos, os lojistas.
    pub npcs: [NpcState; NPC_COUNT],
    /// Id do aldeão com quem o jogador se casou, se casou.
    pub married_to: Option<usize>,

    // ---- Partículas e bichinhos do cenário ----
    /// Pool fixo de 160 partículas; slots com `active == false` estão livres.
    ///
    /// Efeitos de ação, fumaça, chuva, pétalas; nada é alocado ao soltar partículas. Desenhadas
    /// pelo renderizador 2D; o HD-2D tem partículas próprias.
    pub particles: [Particle; 160],
    /// Os 14 bichinhos do cenário (borboletas e pardais).
    ///
    /// Animados em `tick` e desenhados pelos dois frontends.
    pub critters: [Critter; 14],

    // ---- Modais e mensagens para a interface ----
    /// Loja aberta: 0 = nenhuma, 1 = armazém, 2 = rancho, 3 = ferraria, 4 = taverna.
    ///
    /// O mesmo código de `NpcDef::vendor_kind`. Diferente de 0 conta como modal aberto.
    pub active_shop: u8,
    /// Aldeão cujo diálogo está aberto (`0..NPC_COUNT`), ou -1 quando nenhum.
    ///
    /// É `i32` por causa do -1, que vai assim mesmo para o JSON da UI.
    pub active_dialogue_npc: i32,
    /// Fala principal do diálogo aberto.
    pub dialogue_text: String,
    /// Linha secundária do diálogo (evento de coração, receita aprendida, afeição ganha).
    pub dialogue_sub: String,
    /// Mensagem curta de rodapé (toast) exibida pelos HUDs.
    pub toast_text: String,
    /// Segundos reais que o toast ainda fica visível; `tick` desconta.
    pub toast_timer: f32,
    /// Resumo da manhã escrito por `advance_day`.
    ///
    /// Enquanto não estiver vazio é um modal (pausa o relógio); o jogador o dispensa e ele volta
    /// a ficar vazio.
    pub morning_summary: String,
    /// Dica de contexto do HUD (por exemplo `[E / Clique] Conversar com Ann`).
    ///
    /// Recalculada no fim de cada `tick` por `update_context_hint`.
    pub context_hint: String,

    // ---- Fila de sons (ver `push_sfx` / `pop_sfx`) ----
    /// Buffer circular de ids `SFX_*` à espera de um frontend.
    ///
    /// Cabem 15: uma posição fica sempre vazia (ver `push_sfx`).
    pub sfx_queue: [u8; 16],
    /// Próxima posição a ler (`pop_sfx`).
    pub sfx_head: usize,
    /// Próxima posição a escrever (`push_sfx`). A fila está vazia quando `sfx_head == sfx_tail`.
    pub sfx_tail: usize,

    // ---- Buffers lidos pelo JavaScript direto da memória do WASM ----
    //
    // Ficam dentro do `Game` (e não em variáveis locais) porque a função exportada devolve um
    // ponteiro para eles: o buffer precisa continuar vivo depois que ela retorna, até o JS ler.
    /// Framebuffer do renderizador 2D: `SCREEN_W * SCREEN_H` (480 × 270) pixels.
    ///
    /// Cada `u32` está no formato de `render::rgba` (R no byte mais baixo), que na memória
    /// little-endian do WASM fica R, G, B, A — o layout que `ImageData` espera. `render_frame`
    /// (`wasm_api.rs`) devolve o ponteiro.
    pub fb: Vec<u32>,
    /// Ícone de item 16 × 16, desenhado sob demanda por `render_item_icon`.
    pub icon_buf: [u32; 16 * 16],
    /// Retrato de aldeão 48 × 48, desenhado sob demanda por `render_portrait`.
    pub portrait_buf: [u32; 48 * 48],
    /// JSON com o estado da interface, montado por `build_ui_json` (`wasm_api.rs`).
    pub ui_json: String,
    /// Texto do save exportado por `export_save` (`wasm_api.rs`).
    pub save_json: String,
}

/// Cenários de espaço compartilhado (portas, porteira, ponte) rodando o `tick` real.
#[cfg(test)]
mod traffic_tests;

/// Mochila cheia, cocho e regador: regressões do AUD-03, AUD-07 e AUD-10.
#[cfg(test)]
mod inventory_tests;

/// Caminhada longa sem congelar: regressão do AUD-16.
#[cfg(test)]
mod anim_tests;

/// `Game::default()` é o mesmo que `Game::new()`.
impl Default for Game {
    /// Uma partida nova e determinística; ver `Game::new`.
    fn default() -> Self {
        Self::new()
    }
}

impl Game {
    /// Cria uma partida nova: Dia 1 da Primavera do Ano 1, 06:00, o jogador na fazenda.
    ///
    /// Monta o estado em duas etapas:
    ///
    /// 1. o literal do struct fixa os valores iniciais (650 de ouro, 150 de energia, regador
    ///    com 40 cargas, ferramentas no nível 1, sementes fixas do RNG e da mina);
    /// 2. as chamadas seguintes preenchem o que depende de lógica: os mapas (`build_maps`), o
    ///    primeiro andar da mina, o inventário e os animais iniciais (`setup_starter_state`),
    ///    os bichinhos do cenário, os aldeões pela agenda das 06:00 e os animais.
    ///
    /// Os aldeões nascem com `map: MapId::Farmhouse`, um valor provisório: como `place_npc` só
    /// reposiciona quem muda de mapa, isso garante que `update_npc_schedules` ponha cada um no
    /// seu lugar.
    ///
    /// Determinística: como todas as sementes são fixas, duas chamadas produzem o mesmo estado
    /// (os testes de determinismo dependem disso). Aloca o framebuffer e reserva capacidade para
    /// os textos de UI e save.
    pub fn new() -> Self {
        let mut g = Self {
            rng: 0xC0FFEE42,
            tick_count: 0,
            traffic: Default::default(),
            day: 1,
            season: Season::Primavera,
            year: 1,
            weather: Weather::Sunny,
            minutes: 360.0, // 06:00
            map: MapId::Farm,
            // Na frente da casa da fazenda: tile (11, 8), em pixels.
            px: 11.5 * 16.0,
            py: 8.2 * 16.0,
            pdir: 0,
            walk_anim: 0.0,
            swing_timer: 0.0,
            energy: 150,
            max_energy: 150,
            gold: 650,
            pending_shipping_gold: 0,
            last_shipped_gold: 0,
            total_earned: 0,
            water_charges: 40,
            max_water: 40,
            tool_levels: [1, 1, 1, 1, 1],
            fishing: FishingState::default(),
            fish_caught: [0; FISH_COUNT],
            skill_xp: [0; SKILL_COUNT],
            skill_points: 0,
            skill_unlocks: 0,
            structures: Vec::new(),
            decorations: Vec::new(),
            house_level: 0,
            house_style: 0,
            inv: [InvSlot::default(); INV_SIZE],
            selected_slot: 0,
            input_mask: 0,
            hover_tx: -1,
            hover_ty: -1,
            farm_tiles: [0; FARM_W * FARM_H],
            farm_plots: [FarmPlot::default(); FARM_W * FARM_H],
            town_tiles: [0; TOWN_W * TOWN_H],
            mountain_tiles: [0; MOUNTAIN_W * MOUNTAIN_H],
            indoor_tiles: [[0; INDOOR_W * INDOOR_H]; 7],
            // 41 = `tiles::CAVE_FLOOR`; `generate_mine_floor` logo abaixo refaz o andar.
            mine_tiles: [41; MINE_W * MINE_H],
            mine_damage: [0; MINE_W * MINE_H],
            mine_floor: 1,
            mine_deepest: 1,
            mine_broken: 0,
            mine_seed: 0xA17E_2026,
            mine_chests: 0,
            coop_eggs: [0; INDOOR_W * INDOOR_H],
            animals: Vec::with_capacity(16),
            trough_feed: 6,
            // Valores provisórios (mapa, posição): `update_npc_schedules` posiciona cada um.
            // 50 pontos de amizade = meio coração (100 por coração).
            npcs: core::array::from_fn(|id| NpcState {
                id,
                map: MapId::Farmhouse,
                x: 20.0 * 16.0,
                y: 16.0 * 16.0,
                home_x: 20.0 * 16.0,
                home_y: 16.0 * 16.0,
                target_x: 20.0 * 16.0,
                target_y: 16.0 * 16.0,
                route_step: 0,
                wait_timer: 1.5,
                walk_anim: 0.0,
                dir: 0,
                anim_phase: 0.0,
                points: 50,
                talked_today: false,
                gifted_today: false,
                status: RelationStatus::Single,
                heart_events_seen: 0,
            }),
            married_to: None,
            particles: [Particle::default(); 160],
            critters: [Critter::default(); 14],
            active_shop: 0,
            recipe_unlocks: 0,
            kitchen_open: false,
            buff_kind: BUFF_NONE,
            buff_minutes: 0.0,
            active_dialogue_npc: -1,
            dialogue_text: String::new(),
            dialogue_sub: String::new(),
            toast_text: String::from("Bem-vindo à Fazenda Vale Verde! Use WASD para andar e 1-9/Clique para ferramentas!"),
            toast_timer: 6.5,
            morning_summary: String::new(),
            context_hint: String::new(),
            sfx_queue: [0; 16],
            sfx_head: 0,
            sfx_tail: 0,
            fb: vec![0; SCREEN_W * SCREEN_H],
            icon_buf: [0; 256],
            portrait_buf: [0; 48 * 48],
            ui_json: String::with_capacity(8192),
            save_json: String::with_capacity(16384),
        };
        g.build_maps();
        g.generate_mine_floor();
        g.setup_starter_state();
        g.init_critters();
        g.update_npc_schedules();
        // Redundante: `update_npc_schedules` já termina chamando `sync_animal_locations`.
        g.sync_animal_locations();
        g
    }

    /// Sorteia o próximo número pseudoaleatório de 32 bits (xorshift32 de Marsaglia).
    ///
    /// **Algoritmo**: três "xor com deslocamento" sobre o estado `x`, com o trio (13, 17, 5):
    ///
    /// ```text
    /// x ^= x << 13
    /// x ^= x >> 17
    /// x ^= x << 5
    /// ```
    ///
    /// Cada passo é uma transformação linear invertível sobre os 32 bits; com esse trio, qualquer
    /// estado diferente de zero percorre todos os 2³² − 1 valores não nulos antes de se repetir.
    /// Zero é ponto fixo (0 gera 0 para sempre), por isso a semente nunca é 0. É barato (O(1),
    /// só deslocamentos e xor) e suficiente para sorteios de jogo; não serve para criptografia.
    ///
    /// **Por que determinismo importa**: a mesma semente e a mesma sequência de chamadas dão
    /// sempre os mesmos sorteios (clima, colheitas, mina, partículas). Isso torna testes,
    /// jornadas automáticas e reproduções de bugs repetíveis. Como o estado é um só para o jogo
    /// inteiro, cada número depende de *quantas* chamadas vieram antes — e as partículas
    /// ambientes de `tick` também sorteiam, então a sequência muda com o número de quadros. Por
    /// isso o vagar dos animais usa um hash por animal (`Traffic::next_decision`) em vez daqui.
    ///
    /// Uso típico: `rand_u32() % n` para um inteiro em `0..n` (o viés do módulo é desprezível
    /// para `n` pequeno). Efeito colateral: avança `rng`.
    #[inline]
    pub fn rand_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    /// Enfileira um efeito sonoro (`SFX_*`) para os frontends tocarem.
    ///
    /// A fila é um buffer circular de `sfx_queue.len()` (16) posições: `sfx_tail` aponta onde
    /// escrever e `sfx_head` onde ler, e os dois dão a volta com `% len`. Uma posição fica
    /// sempre vazia para distinguir "cheia" (`tail + 1 == head`, módulo 16) de "vazia"
    /// (`tail == head`), então cabem 15 sons. Com a fila cheia o som novo é descartado em
    /// silêncio: a fila nunca cresce. O(1).
    pub fn push_sfx(&mut self, sfx: u8) {
        let next = (self.sfx_tail + 1) % self.sfx_queue.len();
        if next != self.sfx_head {
            self.sfx_queue[self.sfx_tail] = sfx;
            self.sfx_tail = next;
        }
    }

    /// Retira o som mais antigo da fila; devolve 0 quando ela está vazia.
    ///
    /// Os frontends chamam em laço até receber 0, a cada quadro: o 2D pela exportação
    /// `pop_sfx` de `wasm_api.rs` (laço em `web/app.js`), o HD-2D em
    /// `crates/cozy_hd2d/src/audio.rs`. Por isso nenhum `SFX_*` vale 0. O(1).
    pub fn pop_sfx(&mut self) -> u8 {
        if self.sfx_head == self.sfx_tail {
            return 0;
        }
        let s = self.sfx_queue[self.sfx_head];
        self.sfx_head = (self.sfx_head + 1) % self.sfx_queue.len();
        s
    }

    /// Mostra uma mensagem curta (toast) por 3,8 segundos reais, substituindo a anterior.
    ///
    /// Reaproveita a `String` existente (`clear` + `push_str`), que só realoca se o texto novo
    /// não couber. `tick` desconta `toast_timer`; os HUDs dos dois frontends exibem `toast_text`
    /// enquanto o timer for positivo.
    pub fn show_toast(&mut self, msg: &str) {
        self.toast_text.clear();
        self.toast_text.push_str(msg);
        self.toast_timer = 3.8;
    }

    /// Solta até `count` partículas em volta de `(wx, wy)`, em pixels da simulação.
    ///
    /// * `color`: cor no formato de `render::rgba`;
    /// * `kind`: tipo da partícula (0 pixel com gravidade, 1 coração, 2 água, 3 folha/pétala,
    ///   4 brilho, 5 fumaça — ver `Particle`).
    ///
    /// Percorre o pool fixo `particles` ocupando os slots livres; com o pool cheio, solta menos
    /// (ou nenhuma). Cada partícula consome dois sorteios do RNG:
    ///
    /// ```text
    /// r1 = (rand % 100) / 50 - 1.0      em [-1,0; 0,98]: espalhamento horizontal
    /// r2 = (rand % 100) / 50 - 1.3      em [-1,3; 0,68]: puxado para cima (y negativo)
    /// posição = (wx + 4·r1, wy + 3·r2)                 até ±4 px em x
    /// vx      = 26·r1                                  px/s
    /// vy      = -18 - 10·|r2|   corações (1) e fumaça (5): sobem devagar
    ///         = 28·r2 - 10      demais: um "estouro", quase sempre para cima
    /// vida    = 1,1 s (coração) ou 0,55 s
    /// ```
    ///
    /// O(tamanho do pool) por chamada; não aloca. Quem desenha é o renderizador 2D.
    pub fn spawn_particles(&mut self, wx: f32, wy: f32, count: usize, color: u32, kind: u8) {
        let mut spawned = 0;
        for i in 0..self.particles.len() {
            if !self.particles[i].active {
                // Sorteia antes de pegar `&mut self.particles[i]`: `rand_u32` também precisa
                // de `&mut self`, e o borrow checker não deixa os dois empréstimos juntos.
                let r1 = (self.rand_u32() % 100) as f32 / 50.0 - 1.0;
                let r2 = (self.rand_u32() % 100) as f32 / 50.0 - 1.3;
                let p = &mut self.particles[i];
                p.active = true;
                p.x = wx + r1 * 4.0;
                p.y = wy + r2 * 3.0;
                p.vx = r1 * 26.0;
                p.vy = if kind == 1 || kind == 5 {
                    -18.0 - (r2.abs() * 10.0)
                } else {
                    r2 * 28.0 - 10.0
                };
                p.max_life = if kind == 1 { 1.1 } else { 0.55 };
                p.life = p.max_life;
                p.color = color;
                p.size = 2;
                p.kind = kind;
                spawned += 1;
                if spawned >= count {
                    break;
                }
            }
        }
    }

    /// Coloca `count` unidades de `item` no inventário; devolve se coube. **Tudo ou nada**: sem
    /// espaço para todas as unidades, o inventário fica exatamente como estava.
    ///
    /// É a porta única de entrada de itens na mochila (colheita, mineração, pesca, compras,
    /// cozinha, fabricação, recompensas, produtos animais, presentes e decorações passam por
    /// aqui ou por `add_items`). Quem gasta algo para receber itens (energia, ouro, ingredientes,
    /// o obstáculo do canteiro, o produto do animal) deve conferir antes com `can_add`/
    /// `can_add_all`, ou chamar esta função **antes** de gastar e desistir se ela devolver
    /// `false` — o padrão "validar, depois efetivar" que evita perda de itens (AUD-03).
    ///
    /// Regras de empilhamento: ver `insert_into`. O(`INV_SIZE`).
    pub fn add_item(&mut self, item: u16, count: u16) -> bool {
        self.add_items(&[(item, count)])
    }

    /// Coloca vários itens de uma vez (`(id, quantidade)`), tudo ou nada.
    ///
    /// Transação simples por cópia: o inventário é um array `Copy` de 24 espaços (96 bytes),
    /// então copiar, aplicar na cópia e só no fim gravar de volta custa menos que qualquer
    /// estrutura de desfazer. Usada quando uma ação rende mais de um item (pedra + minério, baú da
    /// pesca) e nenhum deles pode chegar sem o outro. O(itens × `INV_SIZE`).
    pub fn add_items(&mut self, items: &[(u16, u16)]) -> bool {
        let mut inv = self.inv;
        if items
            .iter()
            .all(|&(item, count)| insert_into(&mut inv, item, count))
        {
            self.inv = inv;
            true
        } else {
            false
        }
    }

    /// Avisa que a mochila está cheia (toast + som de erro). Quem chama não mudou nada no
    /// mundo: o obstáculo, o produto ou o recurso continuam onde estavam.
    pub(crate) fn warn_inventory_full(&mut self) {
        self.show_toast("Mochila cheia! Venda ou guarde itens para liberar espaço.");
        self.push_sfx(SFX_ERROR);
    }

    /// Se `count` unidades de `item` caberiam na mochila agora (sem mudar nada).
    pub fn can_add(&self, item: u16, count: u16) -> bool {
        self.can_add_all(&[(item, count)])
    }

    /// Se todos os itens caberiam juntos na mochila agora (sem mudar nada). Mesma simulação de
    /// `add_items`, numa cópia que é descartada.
    pub fn can_add_all(&self, items: &[(u16, u16)]) -> bool {
        let mut inv = self.inv;
        items
            .iter()
            .all(|&(item, count)| insert_into(&mut inv, item, count))
    }

    /// Gasta `qty` unidades do espaço `slot`, se houver o bastante; devolve se gastou.
    ///
    /// Índice inválido, espaço vazio ou quantidade insuficiente: devolve `false` sem mudar nada.
    /// Esvaziar o espaço o marca como `ITEM_NONE`.
    pub fn consume_slot(&mut self, slot: usize, qty: u16) -> bool {
        if slot >= INV_SIZE || self.inv[slot].item == ITEM_NONE || self.inv[slot].count < qty {
            return false;
        }
        self.inv[slot].count -= qty;
        if self.inv[slot].count == 0 {
            self.inv[slot].item = ITEM_NONE;
        }
        true
    }
}

/// Insere `count` unidades de `item` em `inv`; devolve se tudo coube. Pode deixar `inv` mudado
/// pela metade quando devolve `false` — por isso só é chamada sobre cópias (`add_items`,
/// `can_add_all`).
///
/// 1. `ITEM_NONE` ou `count == 0`: nada a fazer, devolve `true`;
/// 2. itens que não são ferramenta completam primeiro os espaços que já têm o mesmo item, até
///    `u16::MAX` por espaço (antes a soma saturava e o excedente sumia sem aviso);
/// 3. o que sobrar ocupa espaços vazios, na ordem;
/// 4. ferramentas nunca empilham: ocupam um espaço vazio com toda a quantidade pedida.
fn insert_into(inv: &mut [InvSlot; INV_SIZE], item: u16, mut count: u16) -> bool {
    if item == ITEM_NONE || count == 0 {
        return true;
    }
    if !item_is_tool(item) {
        for s in inv.iter_mut().filter(|s| s.item == item) {
            let room = u16::MAX - s.count;
            let moved = room.min(count);
            s.count += moved;
            count -= moved;
            if count == 0 {
                return true;
            }
        }
    }
    match inv.iter_mut().find(|s| s.item == ITEM_NONE) {
        Some(s) => {
            *s = InvSlot { item, count };
            true
        }
        None => false,
    }
}

//! API C (FFI) exportada para o jogo 2D no navegador (`web/app.js`).
//!
//! # Onde fica na arquitetura
//!
//! O crate é compilado como `cdylib` para WebAssembly, gerando `web/fazendinha.wasm`. O
//! JavaScript instancia o módulo sem importações (`WebAssembly.instantiate(buf, {})`) e chama as
//! funções deste arquivo diretamente: `wasm.tick_game(dt)`, `wasm.render_frame()` e assim por
//! diante. Cada função é uma casca fina sobre um método de `Game` (as regras ficam em
//! `src/world/`, `src/commands.rs`, `src/save.rs`...): ela só converte tipos numéricos e entrega
//! ponteiros para a memória do módulo. O app HD-2D não usa este arquivo; ele guarda o próprio
//! `Game` num `Resource` do Bevy e chama os métodos direto.
//!
//! # `extern "C"` e `#[no_mangle]`
//!
//! * `extern "C"` faz a função usar a convenção de chamada do C, a ABI estável que outras
//!   linguagens entendem (a ABI do Rust não é estável). No WebAssembly isso significa que
//!   parâmetros e retornos são números da máquina wasm: `u8`, `u32`, `i32`, `usize` e ponteiros
//!   viram `i32`, e `f32` continua `f32`; o JS vê tudo como `number`. Não dá para passar
//!   `String`, `Vec`, `Option` nem referências: texto e pixels atravessam a fronteira como
//!   (ponteiro, comprimento) na memória linear.
//! * `#[no_mangle]` desliga o *mangling*, a codificação que o Rust aplica aos nomes de símbolos
//!   (caminho do módulo + hash) para evitar colisões. Sem ela a exportação se chama exatamente
//!   `tick_game`, o nome que o JS usa. Num `cdylib`, toda função `pub extern "C"` com
//!   `#[no_mangle]` vira uma exportação do módulo. Na edição 2024 do Rust o atributo é escrito
//!   `#[unsafe(no_mangle)]`, porque um nome global pode colidir com outro símbolo; este crate usa
//!   a edição 2021.
//!
//! # Estado global: `static` + `UnsafeCell` + `unsafe impl Sync`
//!
//! O JS não tem como guardar uma referência Rust entre chamadas, então a instância do jogo mora
//! num `static` (`GAME`) e cada exportação a busca com `game()`. Três peças fazem isso compilar:
//!
//! 1. `static` exige um valor imutável e `Sync` (seguro de compartilhar entre threads), porque
//!    qualquer thread pode lê-lo;
//! 2. `UnsafeCell` é a primitiva de "mutabilidade interior": permite obter um `*mut T` a partir
//!    de um `&`, mas por isso mesmo não é `Sync`;
//! 3. o invólucro `WasmCell` declara `unsafe impl Sync`, a promessa do programador ao compilador
//!    de que não haverá acesso concorrente.
//!
//! A promessa vale porque o WebAssembly aqui é **single-threaded**: o módulo não usa memória
//! compartilhada nem threads, só a thread principal do JS o executa, o laço de eventos nunca
//! interrompe uma exportação no meio, e o código Rust não chama o JS de volta (não há
//! importações), então não existe reentrância. Uma exportação termina antes da próxima começar.
//! Mesmo numa thread só, dois `&mut` vivos para o mesmo valor seriam comportamento indefinido;
//! por isso cada exportação chama `game()` uma vez e não guarda a referência.
//!
//! Por que não `static mut`: criar referências a um `static mut` é desencorajado pelo compilador
//! (lint `static_mut_refs`). Alternativas com verificação em tempo de execução seriam
//! `thread_local!` com `RefCell` ou um `Mutex`, ao custo de uma checagem por chamada.
//!
//! Atenção: o crate também é `rlib` e este módulo compila em alvos nativos (o HD-2D o linka). Lá
//! a promessa de `Sync` depende de ninguém chamar estas funções de várias threads; hoje nenhum
//! código nativo as chama.
//!
//! # Contrato numérico com o JS
//!
//! * booleanos de entrada chegam como `u8` (0 = falso, qualquer outro = verdadeiro); os de saída
//!   são `u8` 0 ou 1;
//! * índices e ids chegam como `u32` e são convertidos para `usize`/`u16` aqui;
//! * comprimentos são `usize`, 32 bits no wasm32, contados em **bytes** (não em caracteres);
//! * ponteiros (`*const u8`, `*const u32`) são deslocamentos em bytes na memória linear
//!   (`wasm.memory.buffer`): o JS cria uma vista (`Uint8Array`, `Uint8ClampedArray`) a partir
//!   deles;
//! * códigos especiais: `pop_sfx` devolve 0 com a fila vazia; `fishing_mode` devolve 0..=3
//!   (`FishingMode`); `fishing_treasure_state` usa -1 e 2 como marcadores; `mine_travel(0)` sai
//!   da mina.
//!
//! # Buffers de saída
//!
//! Texto (`build_ui_json`, `export_save`) e pixels (`render_frame`, `render_item_icon`,
//! `render_portrait`) ficam em campos do `Game` (`ui_json`, `save_json`, `fb`, `icon_buf`,
//! `portrait_buf`) para continuarem vivos depois que a função retorna; devolver o ponteiro de uma
//! variável local deixaria o JS lendo memória liberada. O ponteiro vale até a próxima chamada que
//! reescreva o mesmo buffer. Quando a memória do wasm cresce, o `ArrayBuffer` antigo é
//! invalidado, por isso o JS cria a vista logo depois de cada chamada, sem guardá-la.
//!
//! Pixels são `u32` no formato de `render::rgba` (`r | g << 8 | b << 16 | a << 24`). Como o wasm
//! é little-endian, na memória cada pixel fica na ordem R, G, B, A, exatamente o layout de
//! `ImageData` do canvas; o JS copia sem converter nada.
//!
//! # Buffer de importação
//!
//! Para levar texto do JS para o Rust o caminho é o inverso, em três passos: o JS pede espaço com
//! `alloc_import_buf(n)`, escreve os `n` bytes UTF-8 no ponteiro devolvido e chama
//! `import_save_buf(n)`. O buffer (`IMPORT_BUF`) fica fora do `Game`: é só área de transferência.
//!
//! Ordem de leitura sugerida: `WasmCell`, `GAME` e `game`; as exportações curtas; o JSON da UI
//! (`build_ui_json`); e o par `alloc_import_buf`/`import_save_buf`.

use std::cell::UnsafeCell;
use std::fmt::Write;

use crate::{cooking::*, mine::*, npcs::*, progression::*, render::*, types::*, world::*};

/// Célula global mutável para o WebAssembly single-threaded (ver "Estado global" acima).
///
/// Envolve um `UnsafeCell<T>` só para poder declarar `Sync` e ser usada num `static`.
struct WasmCell<T>(UnsafeCell<T>);
// SAFETY: o módulo wasm roda numa thread só e sem reentrância (o Rust não chama o JS de volta),
// então nunca há dois acessos simultâneos ao conteúdo. Ver a seção "Estado global" do módulo.
unsafe impl<T> Sync for WasmCell<T> {}

/// A instância única do jogo usada pelo 2D.
///
/// Fica `None` até a primeira chamada a `init_game` ou `game()`.
static GAME: WasmCell<Option<Game>> = WasmCell(UnsafeCell::new(None));
/// Área de transferência para o texto de um save vindo do JS (`alloc_import_buf`).
static IMPORT_BUF: WasmCell<Vec<u8>> = WasmCell(UnsafeCell::new(Vec::new()));

/// Devolve o `Game` global, criando-o na primeira vez (inicialização preguiçosa).
///
/// Assim uma exportação chamada antes de `init_game` não encontra um jogo inexistente. O
/// `&'static mut` devolvido só pode ser usado dentro da exportação que o pediu (ver "Estado
/// global" no topo do módulo).
#[inline]
fn game() -> &'static mut Game {
    // SAFETY: thread única e sem reentrância; cada exportação pega esta referência uma vez e a
    // solta ao retornar, então não existem dois `&mut` vivos ao mesmo tempo.
    unsafe {
        let slot = &mut *GAME.0.get();
        if slot.is_none() {
            *slot = Some(Game::new());
        }
        slot.as_mut().unwrap()
    }
}

/// Acrescenta `s` a `out` escapando o necessário para caber numa string JSON entre aspas.
///
/// Escapa aspas (`"`), barra invertida e quebra de linha; descarta `\r`. Os demais caracteres,
/// inclusive acentos e emoji, passam como estão (JSON aceita UTF-8). Outros caracteres de controle
/// (tabulação, por exemplo) não são escapados: os textos do jogo não os usam.
fn json_escape(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
}

/// Cria um jogo novo, descartando o atual.
///
/// O JS chama ao iniciar o módulo e ao entrar num perfil ou criar um; ao entrar, o save do
/// perfil é aplicado em seguida por cima do jogo recém-criado (`import_save_buf`).
#[no_mangle]
pub extern "C" fn init_game() {
    // SAFETY: mesmo argumento de `game()`: thread única, nenhuma outra referência viva.
    unsafe {
        *GAME.0.get() = Some(Game::new());
    }
}

/// Desbloqueia o nó `node` da árvore de habilidades (`NODES`); 1 se deu certo, 0 se não.
#[no_mangle]
pub extern "C" fn unlock_skill(node: u32) -> u8 {
    game().unlock_node(node as usize) as u8
}

/// Fabrica a receita `recipe` (índice em `RECIPES`: espantalho e irrigadores); 1 se fabricou.
#[no_mangle]
pub extern "C" fn craft_item(recipe: u32) -> u8 {
    game().craft_recipe(recipe as usize) as u8
}

/// Cozinha o prato `recipe` (índice em `COOKING_RECIPES`) no fogão; 1 se cozinhou.
#[no_mangle]
pub extern "C" fn cook_recipe(recipe: u32) -> u8 {
    game().cook_recipe(recipe as usize) as u8
}

/// Compra a decoração de id `item` (`ITEM_STONE_PATH..=ITEM_LAMP`); 1 se comprou.
#[no_mangle]
pub extern "C" fn buy_decoration(item: u32) -> u8 {
    game().buy_decoration(item as u16) as u8
}

/// Reforma a casa para o próximo nível; 1 se reformou.
#[no_mangle]
pub extern "C" fn upgrade_house() -> u8 {
    game().upgrade_house() as u8
}

/// Escolhe o estilo visual `style` da casa; 1 se aplicou.
#[no_mangle]
pub extern "C" fn set_house_style(style: u32) -> u8 {
    game().set_house_style(style as u8) as u8
}

/// Viaja pelo elevador da mina até o andar `floor`; 0 sai da mina. Devolve 1 se viajou.
///
/// Só aceita o andar 1 ou múltiplos de 5 já alcançados (regras em `Game::travel_mine`).
#[no_mangle]
pub extern "C" fn mine_travel(floor: u32) -> u8 {
    game().travel_mine(floor as u16) as u8
}

/// Largura do framebuffer em pixels (`SCREEN_W`, 480): a resolução interna do jogo 2D.
#[no_mangle]
pub extern "C" fn screen_w() -> u32 {
    SCREEN_W as u32
}

/// Altura do framebuffer em pixels (`SCREEN_H`, 270).
#[no_mangle]
pub extern "C" fn screen_h() -> u32 {
    SCREEN_H as u32
}

/// Avança a simulação em `dt` segundos reais (`Game::tick`).
///
/// O JS chama uma vez por quadro de `requestAnimationFrame`, com `dt` já limitado a 0,05 s.
#[no_mangle]
pub extern "C" fn tick_game(dt: f32) {
    game().tick(dt);
}

/// Desenha o quadro atual e devolve o ponteiro do framebuffer.
///
/// O buffer tem `SCREEN_W × SCREEN_H` pixels `u32` RGBA (ver "Buffers de saída" acima); o JS lê
/// `480 × 270 × 4` bytes a partir do ponteiro e os põe no canvas com `putImageData`.
#[no_mangle]
pub extern "C" fn render_frame() -> *const u32 {
    let g = game();
    g.render();
    g.fb.as_ptr()
}

/// Tira o próximo som da fila (`SFX_*`); 0 quando a fila está vazia.
///
/// O JS chama em laço a cada quadro até receber 0 e toca cada som com o sintetizador WebAudio.
#[no_mangle]
pub extern "C" fn pop_sfx() -> u8 {
    game().pop_sfx()
}

/// Define as teclas de movimento seguradas: bit 0 cima, 1 baixo, 2 esquerda, 3 direita.
#[no_mangle]
pub extern "C" fn set_input(mask: u8) {
    game().input_mask = mask;
}

/// Informa o pixel da tela sob o cursor, para o destaque do tile (`hover_tx`, `hover_ty`).
///
/// `sx`, `sy`: pixel do framebuffer (0..480, 0..270). Soma a posição da câmera para obter pixels
/// da simulação e divide por 16 (`>> 4`) para obter o tile. Fora da tela, o destaque é desligado
/// (`-1`).
#[no_mangle]
pub extern "C" fn set_hover_pixel(sx: i32, sy: i32) {
    let g = game();
    if sx < 0 || sy < 0 || sx >= SCREEN_W as i32 || sy >= SCREEN_H as i32 {
        g.hover_tx = -1;
        g.hover_ty = -1;
        return;
    }
    // Canto superior esquerdo da câmera, em pixels da simulação.
    let (cx, cy) = g.camera_pos();
    g.hover_tx = (sx + cx) >> 4;
    g.hover_ty = (sy + cy) >> 4;
}

/// Clique no canvas no pixel de tela `(sx, sy)`; `right_click` diferente de 0 = botão direito.
///
/// Converte para pixels da simulação somando a câmera e repassa a `Game::click_world`.
#[no_mangle]
pub extern "C" fn click_canvas(sx: i32, sy: i32, right_click: u8) {
    let g = game();
    let (cx, cy) = g.camera_pos();
    g.click_world((sx + cx) as f32, (sy + cy) as f32, right_click != 0);
}

/// Tecla `E`: fecha o modal de cima ou interage (`Game::press_interact`).
#[no_mangle]
pub extern "C" fn press_interact() {
    game().press_interact();
}

/// Tecla `Espaço`: usa o item no tile à frente (`Game::press_action`).
#[no_mangle]
pub extern "C" fn press_action() {
    game().press_action();
}

/// Diz se o botão do minijogo de pesca está segurado (`hold` diferente de 0).
///
/// O JS chama ao apertar e ao soltar Espaço ou o botão esquerdo, e com 0 ao perder o foco.
#[no_mangle]
pub extern "C" fn set_reel_hold(hold: u8) {
    game().fishing.reel_hold = hold != 0;
}

/// Etapa da pesca como número: 0 parado, 1 esperando, 2 mordida ("!"), 3 minijogo.
///
/// O cast `as u8` usa os discriminantes de `FishingMode` (`#[repr(u8)]`); mudá-los quebraria o JS.
#[no_mangle]
pub extern "C" fn fishing_mode() -> u8 {
    game().fishing.mode as u8
}

/// Id do item do peixe fisgado, para o JS desenhar o ícone no widget do minijogo.
#[no_mangle]
pub extern "C" fn fishing_fish_item() -> u32 {
    let g = game();
    (ITEM_FISH_BASE + g.fishing.fish_idx as u16) as u32
}

/// Base da barra verde no minijogo, em fração da coluna (0 = fundo, 1 = topo).
#[no_mangle]
pub extern "C" fn fishing_bar_pos() -> f32 {
    game().fishing.bar_pos
}

/// Altura da barra verde, em fração da coluna.
#[no_mangle]
pub extern "C" fn fishing_bar_size() -> f32 {
    game().fishing.bar_size
}

/// Altura do peixe na coluna, em fração (0 = fundo, 1 = topo).
#[no_mangle]
pub extern "C" fn fishing_fish_pos() -> f32 {
    game().fishing.fish_pos
}

/// Progresso da captura, de 0 (o peixe escapa) a 1 (capturado).
#[no_mangle]
pub extern "C" fn fishing_progress() -> f32 {
    game().fishing.progress
}

/// Estado do baú do minijogo codificado num só `f32`.
///
/// Valores: -1 sem baú, 2 já garantido, ou a posição dele na coluna (0,20 a 0,79) enquanto está
/// em disputa. Como a posição nunca passa de 1, o JS distingue os casos com `< 0` e `> 1.5`.
#[no_mangle]
pub extern "C" fn fishing_treasure_state() -> f32 {
    let f = &game().fishing;
    if !f.has_treasure {
        -1.0
    } else if f.treasure_claimed {
        2.0
    } else {
        f.treasure_pos
    }
}

/// Fecha todos os modais da simulação e cancela a pesca (`Game::close_modals`).
///
/// O JS chama ao abrir menus e painéis HTML próprios.
#[no_mangle]
pub extern "C" fn close_modals() {
    game().close_modals();
}

/// Dorme na hora (`Game::sleep_now`), pelo botão de dormir do atlas.
#[no_mangle]
pub extern "C" fn sleep_now() {
    game().sleep_now();
}

/// Seleciona o espaço `slot` da mochila (`Game::select_slot`).
#[no_mangle]
pub extern "C" fn select_slot(slot: u32) {
    game().select_slot(slot as usize);
}

/// Troca dois espaços da mochila (`Game::swap_slots`).
#[no_mangle]
pub extern "C" fn swap_slots(a: u32, b: u32) {
    game().swap_slots(a as usize, b as usize);
}

/// Compra `qty` unidades do item `item_id` (`Game::shop_buy_item`).
///
/// `qty` é limitado a `u16::MAX` antes da conversão, para um valor grande não "dar a volta".
#[no_mangle]
pub extern "C" fn shop_buy_item(item_id: u32, qty: u32) {
    game().shop_buy_item(item_id as u16, qty.min(u16::MAX as u32) as u16);
}

/// Vende um item (ou a pilha, com `sell_all` diferente de 0) do espaço `slot`.
#[no_mangle]
pub extern "C" fn shop_sell_slot(slot: u32, sell_all: u8) {
    game().shop_sell_slot(slot as usize, sell_all != 0);
}

/// Compra um animal: `kind_id` 0 galinha, 1 vaca, outro valor ovelha.
///
/// O resultado (`bool`) é descartado: o JS lê o efeito no próximo JSON da UI.
#[no_mangle]
pub extern "C" fn shop_buy_animal(kind_id: u32) {
    game().shop_buy_animal(kind_id);
}

/// Melhora a ferramenta `tool_idx` (0 enxada .. 4 foice) na ferraria; o resultado é descartado.
#[no_mangle]
pub extern "C" fn shop_upgrade_tool(tool_idx: u32) {
    game().shop_upgrade_tool(tool_idx as usize);
}

/// Dá o item do espaço `slot` ao aldeão do diálogo aberto (`Game::gift_dialogue_npc`).
#[no_mangle]
pub extern "C" fn gift_dialogue_npc(slot: u32) {
    game().gift_dialogue_npc(slot as usize);
}

/// Desenha o ícone 16 × 16 do item `item_id` e devolve o ponteiro dos pixels (`icon_buf`).
///
/// As ferramentas básicas (ids 1..=5) aparecem no nível atual do jogador (cor do metal); os
/// demais itens, no nível 1. O JS guarda o resultado num cache por item e nível.
#[no_mangle]
pub extern "C" fn render_item_icon(item_id: u32) -> *const u32 {
    let g = game();
    let item = item_id as u16;
    let tier = if (1..=5).contains(&item) {
        g.tool_levels[(item - 1) as usize]
    } else {
        1
    };
    render_item_icon_buf(&mut g.icon_buf, item, tier);
    g.icon_buf.as_ptr()
}

/// Desenha o retrato 48 × 48 do aldeão `npc_id` e devolve o ponteiro dos pixels.
///
/// `mood`: expressão; a partir de 1 o retrato sorri, a partir de 2 ganha um coraçãozinho.
#[no_mangle]
pub extern "C" fn render_portrait(npc_id: u32, mood: u32) -> *const u32 {
    let g = game();
    render_portrait_buf(&mut g.portrait_buf, npc_id as usize, mood as u8);
    g.portrait_buf.as_ptr()
}

/// Monta o JSON com todo o estado que a interface HTML do 2D precisa e devolve o ponteiro.
///
/// O comprimento em bytes vem de `ui_json_len`; o JS decodifica com `TextDecoder` e faz
/// `JSON.parse`. É chamado a cada 0,12 s e depois de cada ação do jogador. O texto fica em
/// `g.ui_json` (ver "Buffers de saída" no topo do módulo); cada chamada aloca uma `String` nova.
///
/// Campos, na ordem:
///
/// * relógio e lugar: `day`, `season`/`seasonIdx`, `year`, `weather`/`weatherIdx`, `hour`,
///   `min`, `map`/`mapIdx`, `px`, `py` (pixels da simulação);
/// * jogador: `houseLevel`, `houseStyle`, `gold`, `pendingGold`, `energy`, `maxEnergy`,
///   `water`, `maxWater`, `selected`, `trough`;
/// * modais e textos: `activeShop`, `dialogueNpc`, `dialogueText`, `dialogueSub`, `toast` (vazio
///   quando o aviso expirou), `morning`, `hint`;
/// * progresso: `toolLevels` (5), `fishCaught` (8), `skillPoints`, `skills`, `skillNodes`,
///   `recipes` (fabricação), `kitchenOpen`, `recipeUnlocks`, `buffKind`, `buffMinutes`,
///   `cookingRecipes`;
/// * mina: `mineFloor`, `mineDeepest`, `mineBroken`, `mineNeeded`, `mineBiome`;
/// * listas: `inv` (24 espaços com nome, descrição e preço de venda), `animals`, `npcs`.
///
/// O JSON é montado à mão com `write!`; nos textos de formatação, `{{` e `}}` são chaves
/// literais. Textos dinâmicos passam por `json_escape`; nomes que vêm de tabelas constantes
/// (estação, mapa, itens, aldeões) são escritos direto, o que só funciona porque eles não contêm
/// aspas nem barras invertidas.
#[no_mangle]
pub extern "C" fn build_ui_json() -> *const u8 {
    let g = game();
    // Capacidade inicial em bytes, para evitar realocações durante a montagem.
    let mut s = String::with_capacity(8192);

    // Relógio da UI: minutos de jogo → hora (24:00–25:59 aparecem como 0 e 1) e minuto
    // arredondado para baixo de 10 em 10.
    let total_m = g.minutes as u32;
    let disp_h = (total_m / 60) % 24;
    let disp_m = (total_m % 60 / 10) * 10;

    let _ = write!(
        s,
        "{{\"day\":{},\"season\":\"{}\",\"seasonIdx\":{},\"year\":{},\"weather\":\"{}\",\"weatherIdx\":{},\"hour\":{},\"min\":{},\"map\":\"{}\",\"mapIdx\":{},\"px\":{},\"py\":{},\"houseLevel\":{},\"houseStyle\":{},\"gold\":{},\"pendingGold\":{},\"energy\":{},\"maxEnergy\":{},\"water\":{},\"maxWater\":{},\"selected\":{},\"trough\":{},\"activeShop\":{},\"dialogueNpc\":{},",
        g.day,
        g.season.name(),
        g.season as u8,
        g.year,
        g.weather.name(),
        g.weather as u8,
        disp_h,
        disp_m,
        g.map.name(),
        g.map as u8,
        g.px as i32,
        g.py as i32,
        g.house_level,
        g.house_style,
        g.gold,
        g.pending_shipping_gold,
        g.energy,
        g.max_energy,
        g.water_charges,
        g.max_water,
        g.selected_slot,
        g.trough_feed,
        g.active_shop,
        g.active_dialogue_npc
    );

    // Textos livres (diálogos, avisos, resumo da manhã, dica): sempre escapados.
    s.push_str("\"dialogueText\":\"");
    json_escape(&mut s, &g.dialogue_text);
    s.push_str("\",\"dialogueSub\":\"");
    json_escape(&mut s, &g.dialogue_sub);
    s.push_str("\",\"toast\":\"");
    if g.toast_timer > 0.0 {
        json_escape(&mut s, &g.toast_text);
    }
    s.push_str("\",\"morning\":\"");
    json_escape(&mut s, &g.morning_summary);
    s.push_str("\",\"hint\":\"");
    json_escape(&mut s, &g.context_hint);
    s.push_str("\",");

    // Níveis das ferramentas e contagem de peixes (os 8 índices de `FISHES` escritos à mão).
    let _ = write!(
        s,
        "\"toolLevels\":[{},{},{},{},{}],\"fishCaught\":[{},{},{},{},{},{},{},{}],",
        g.tool_levels[0],
        g.tool_levels[1],
        g.tool_levels[2],
        g.tool_levels[3],
        g.tool_levels[4],
        g.fish_caught[0],
        g.fish_caught[1],
        g.fish_caught[2],
        g.fish_caught[3],
        g.fish_caught[4],
        g.fish_caught[5],
        g.fish_caught[6],
        g.fish_caught[7]
    );

    // Habilidades: nível atual, XP acumulada e a XP total exigida para o próximo nível (no
    // nível 10, o máximo, repete a do próprio nível 10).
    let _ = write!(s, "\"skillPoints\":{},\"skills\":[", g.skill_points);
    for (i, name) in SKILL_NAMES.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let level = g.skill_level(i);
        let next = if level < 10 {
            xp_for_level(level + 1)
        } else {
            xp_for_level(10)
        };
        let _ = write!(
            s,
            "{{\"name\":\"{}\",\"level\":{},\"xp\":{},\"nextXp\":{}}}",
            name, level, g.skill_xp[i], next
        );
    }
    // Árvore de habilidades: `prerequisite` -1 = sem pré-requisito.
    s.push_str("],\"skillNodes\":[");
    for (i, node) in NODES.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"id\":{},\"skill\":{},\"level\":{},\"prerequisite\":{},\"unlocked\":{},\"name\":\"",
            i,
            node.skill,
            node.level,
            node.prerequisite.map(|n| n as i32).unwrap_or(-1),
            g.has_node(i)
        );
        json_escape(&mut s, node.name);
        s.push_str("\",\"description\":\"");
        json_escape(&mut s, node.description);
        s.push_str("\"}");
    }
    // Receitas de fabricação, com quanto de cada material o jogador tem (`have`). Custos com
    // item 0 são espaços vazios da tabela e ficam de fora.
    s.push_str("],\"recipes\":[");
    for (i, recipe) in RECIPES.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"id\":{},\"item\":{},\"node\":{},\"name\":\"{}\",\"costs\":[",
            i, recipe.item, recipe.node, recipe.name
        );
        let mut first = true;
        for &(item, qty) in &recipe.costs {
            if item == 0 {
                continue;
            }
            if !first {
                s.push(',');
            }
            first = false;
            let _ = write!(
                s,
                "{{\"item\":{},\"name\":\"{}\",\"qty\":{},\"have\":{}}}",
                item,
                item_name(item),
                qty,
                g.item_count(item)
            );
        }
        s.push_str("]}");
    }
    s.push_str("],");

    // Cozinha: receitas (`learned` = bit `i` de `recipe_unlocks`) e bônus ativo.
    let _ = write!(s, "\"kitchenOpen\":{},\"recipeUnlocks\":{},\"buffKind\":{},\"buffMinutes\":{},\"cookingRecipes\":[",
        g.kitchen_open, g.recipe_unlocks, g.buff_kind, g.buff_minutes.ceil() as u32);
    for (i, recipe) in COOKING_RECIPES.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{{\"id\":{},\"item\":{},\"name\":\"{}\",\"teacher\":\"{}\",\"hearts\":{},\"learned\":{},\"energy\":{},\"buff\":{},\"minutes\":{},\"note\":\"{}\",\"ingredients\":[",
            i, recipe.item, item_name(recipe.item), NPCS[recipe.teacher].name, recipe.hearts,
            g.recipe_unlocks & (1 << i) != 0, item_edible_energy(recipe.item), recipe.buff, recipe.minutes, recipe.note);
        let mut first = true;
        for &(item, qty) in &recipe.ingredients {
            if item == 0 {
                continue;
            }
            if !first {
                s.push(',');
            }
            first = false;
            let _ = write!(
                s,
                "{{\"item\":{},\"name\":\"{}\",\"qty\":{},\"have\":{}}}",
                item,
                item_name(item),
                qty,
                g.item_count(item)
            );
        }
        s.push_str("]}");
    }
    s.push_str("],");

    let _ = write!(s, "\"mineFloor\":{},\"mineDeepest\":{},\"mineBroken\":{},\"mineNeeded\":{},\"mineBiome\":\"{}\",",
        g.mine_floor, g.mine_deepest, g.mine_broken, g.mine_stairs_needed(), mine_biome(g.mine_floor));

    // Mochila: os 24 espaços, com o preço de venda na estação atual.
    s.push_str("\"inv\":[");
    for i in 0..INV_SIZE {
        if i > 0 {
            s.push(',');
        }
        let it = g.inv[i].item;
        let cnt = g.inv[i].count;
        let sell = item_sell_price(it, g.season);
        let _ = write!(
            s,
            "{{\"id\":{},\"count\":{},\"sell\":{},\"name\":\"",
            it, cnt, sell
        );
        json_escape(&mut s, item_name(it));
        s.push_str("\",\"desc\":\"");
        json_escape(&mut s, item_desc(it));
        s.push_str("\"}");
    }
    s.push_str("],");

    // Resumo dos animais: `hearts` = afeição / 100 (0 a 5).
    s.push_str("\"animals\":[");
    for (i, a) in g.animals.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"kind\":\"{}\",\"name\":\"{}\",\"hearts\":{},\"fed\":{},\"ready\":{},\"location\":\"{}\"}}",
            a.kind.name(),
            a.name,
            a.affection / 100,
            a.fed_today,
            a.product_ready,
            a.map.name()
        );
    }
    s.push_str("],");

    // Aldeões e romance: `hearts` = pontos / 100 (0 a 10); a biografia é escapada.
    s.push_str("\"npcs\":[");
    for (i, (n, def)) in g.npcs.iter().zip(NPCS.iter()).enumerate() {
        if i > 0 {
            s.push(',');
        }
        let hearts = n.points / 100;
        let st = match n.status {
            RelationStatus::Single => "Solteiro(a)",
            RelationStatus::Dating => "Namorando 💕",
            RelationStatus::Married => "Casado(a) 💍",
        };
        let _ = write!(
            s,
            "{{\"id\":{},\"name\":\"{}\",\"role\":\"{}\",\"romance\":{},\"hearts\":{},\"pts\":{},\"heartColor\":\"{}\",\"status\":\"{}\",\"location\":\"{}\",\"loves\":\"{}\",\"bio\":\"",
            i,
            def.name,
            def.role,
            def.romanceable,
            hearts,
            n.points,
            heart_color_name(hearts),
            st,
            n.map.name(),
            def.loves_hint
        );
        json_escape(&mut s, def.bio);
        s.push_str("\"}");
    }
    s.push_str("]}");

    // Guarda no `Game` para o ponteiro continuar válido depois do retorno.
    g.ui_json = s;
    g.ui_json.as_ptr()
}

/// Comprimento em bytes (UTF-8) do último JSON montado por `build_ui_json`.
#[no_mangle]
pub extern "C" fn ui_json_len() -> usize {
    game().ui_json.len()
}

/// Gera o save `FAZ1` (`Game::export_save`, formato em `src/save.rs`) e devolve o ponteiro.
///
/// O texto fica em `save_json`; o nome do campo é histórico, o conteúdo não é JSON. O JS lê o
/// comprimento com `export_save_len` e grava no `localStorage` (`web/save-store.js`).
#[no_mangle]
pub extern "C" fn export_save() -> *const u8 {
    let g = game();
    g.save_json = g.export_save();
    g.save_json.as_ptr()
}

/// Comprimento em bytes do último save gerado por `export_save`.
#[no_mangle]
pub extern "C" fn export_save_len() -> usize {
    game().save_json.len()
}

/// Reserva `len` bytes (zerados) no buffer de importação e devolve o ponteiro para o JS escrever.
///
/// Primeiro passo do protocolo de importação (ver "Buffer de importação" no topo do módulo).
/// Cada chamada pode realocar o buffer, invalidando o ponteiro anterior.
#[no_mangle]
pub extern "C" fn alloc_import_buf(len: usize) -> *mut u8 {
    // SAFETY: thread única e sem reentrância; nenhuma outra referência a `IMPORT_BUF` está viva.
    unsafe {
        let buf = &mut *IMPORT_BUF.0.get();
        buf.clear();
        buf.resize(len, 0);
        buf.as_mut_ptr()
    }
}

/// Aplica o save escrito no buffer de importação; devolve 1 se aplicou, 0 se não.
///
/// `len`: quantos bytes do buffer usar. Devolve 0 se `len` passa do tamanho reservado, se os
/// bytes não são UTF-8 válido ou se `Game::from_save` recusar o texto (cabeçalho, versão,
/// arquivo cortado, campo corrompido; ver `src/save.rs`).
///
/// Transação simples: o save é lido num `Game` novo e só **depois** de validado inteiro ele
/// substitui o jogo global. Um save corrompido deixa a partida atual intacta, e o JS mostra o
/// mensagem de erro no menu (`loadFromBrowser` devolve `false`). O motivo detalhado
/// (`SaveError::message`) não atravessa a fronteira C — ela só passa números —; quem quer vê-lo
/// é o HD-2D, que chama `Game::from_save` direto.
#[no_mangle]
pub extern "C" fn import_save_buf(len: usize) -> u8 {
    // `data` empresta direto do buffer global, sem copiar.
    // SAFETY: thread única; `IMPORT_BUF` não é alterado enquanto `data` está em uso.
    let data = unsafe {
        let buf = &*IMPORT_BUF.0.get();
        if len > buf.len() {
            return 0;
        }
        match core::str::from_utf8(&buf[..len]) {
            Ok(s) => s,
            Err(_) => return 0,
        }
    };
    match Game::from_save(data) {
        Ok(loaded) => {
            *game() = loaded;
            1
        }
        Err(_) => 0,
    }
}

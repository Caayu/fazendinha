//! Formato de save `FAZ1`: exportação, validação e importação, compartilhadas pelo jogo 2D
//! (WASM) e pelo app HD-2D (Bevy).
//!
//! # Onde fica na arquitetura
//!
//! O save é um texto compacto, em linhas, gerado a partir de um `Game` (a fonte da verdade da
//! simulação, `src/world/mod.rs`). É o mesmo formato que o navegador sempre guardou. As funções
//! daqui trabalham sobre qualquer instância de `Game`, então o frontend que tem a própria
//! simulação (o app Bevy) salva e carrega exatamente o que o jogador vê, e não a instância
//! global do WASM. Este arquivo não sabe *onde* o texto fica guardado:
//!
//! * **2D**: `web/app.js` pede o texto pela exportação `export_save` (`src/wasm_api.rs`) e o
//!   guarda no `localStorage` por meio de `web/save-store.js` (até 3 perfis; o save da chave
//!   antiga `fazendinha_vale_verde_save_v1` é migrado para um perfil). Para carregar, copia o texto
//!   para o buffer de importação e chama `import_save_buf`, que usa `import_save_unchecked`.
//! * **HD-2D**: `SaveStore` (`crates/cozy_hd2d/src/persistence.rs`, um `Resource` do Bevy) guarda
//!   3 espaços de save com três backends: arquivos no diretório de dados do usuário no desktop
//!   (gravação num arquivo temporário seguida de renomeação atômica, com a versão anterior em
//!   `.bak`), `localStorage` com prefixo próprio quando roda no navegador, e memória para testes
//!   e automação. Ele confere o texto com `validate_save` antes de gravar e carrega com
//!   `Game::from_save`. Os arquivos `.faz` que o jogador exporta e importa têm este mesmo texto.
//!
//! # O formato
//!
//! Texto UTF-8 em linhas terminadas por `\n` (`\r\n` também é aceito na leitura). Cada linha
//! começa com uma etiqueta e tem os campos separados por `|`; dentro de um campo os sub-valores
//! vão separados por `,` (e `:` em `PLOTS`). Os números são decimais, exceto a grade da mina,
//! que é hexadecimal. As linhas, na ordem em que `export_save` as escreve:
//!
//! ```text
//! FAZ1|dia|estação|ano|clima|minutos|ouro|ouro_na_caixa|energia|cargas|max_cargas|cocho|
//!      casado_com|mapa|posição                               (uma linha só, 15 campos)
//! TOOLS|enxada|regador|machado|picareta|foice
//! FISH|n0|n1|n2|n3|n4|n5|n6|n7
//! INV|item,qtd|item,qtd|...                                   (24 espaços)
//! NPCS|pontos,status,eventos,conversou,presenteou|...         (9 aldeões)
//! ANIMALS|espécie,afeição,alimentado,produto,dias_lã|...      (um por animal)
//! PLOTS|índice:arado,regado,tem_cultura,cultura,dias,maduro,obstáculo|...
//! SKILLS|xp_cultivo|xp_pesca|xp_culinária|pontos|nós|xp_mineração
//! MINE|andar|mais_fundo|rochas|semente|baús|grade
//! STRUCTS|x,y,tipo|...
//! HOUSE|nível|estilo
//! COOK|receitas|bônus|minutos_de_bônus
//! DECOR|mapa,x,y,tipo|...
//! ```
//!
//! Significado e unidade de cada campo:
//!
//! * `FAZ1`: `dia` 1..=14 da estação; `estação` `Season as u8` (0 primavera .. 3 inverno); `ano`
//!   a partir de 1; `clima` `Weather as u8` (0 sol, 1 brisa, 2 chuva); `minutos` de jogo desde a
//!   meia-noite, truncados (360 = 06:00 .. 1560 = 02:00 do dia seguinte); `ouro`;
//!   `ouro_na_caixa` (`pending_shipping_gold`, pago na manhã seguinte); `energia`; `cargas` e
//!   `max_cargas` do regador; `cocho` (porções de ração); `casado_com` (índice do pretendente ou
//!   -1); `mapa` (`MapId as u8`, 0 fazenda .. 10 montanha); `posição` empacotada como
//!   `px · 10000 + py`, em pixels inteiros da simulação (184 e 131 viram `1840131`; funciona
//!   porque nenhum mapa chega a 10000 px de altura).
//! * `TOOLS`: `tool_levels`, 1 normal .. 5 mithril.
//! * `FISH`: `fish_caught`, quantas vezes cada espécie foi pescada, na ordem de `FISHES`.
//! * `INV`: id do item (`ITEM_*`, 0 = vazio) e quantidade de cada espaço, em ordem.
//! * `NPCS`: pontos de amizade (100 por coração, até 1000); status 0 solteiro, 1 namorando,
//!   2 casado; bits dos eventos de coração já vistos; conversou e presenteou hoje (0/1).
//! * `ANIMALS`: espécie (0 galinha, 1 vaca, 2 ovelha); afeição (0..=500, 100 por coração);
//!   alimentado hoje e produto pronto (0/1); dias até a lã crescer de novo.
//! * `PLOTS`: só os canteiros não vazios (arados, com cultura ou com obstáculo). `índice` é
//!   `y · FARM_W + x`; os sete valores são os campos de `FarmPlot` na ordem da struct.
//! * `SKILLS`: XP de Cultivo, Pesca e Culinária, pontos de habilidade livres, nós desbloqueados
//!   (bit `i` = nó `i` de `NODES`) e, por último, a XP de Mineração, que é opcional na leitura:
//!   linhas `SKILLS` de 6 campos continuam válidas.
//! * `MINE`: andar atual (1..=100), andar mais fundo alcançado, rochas quebradas no andar,
//!   semente do gerador procedural, baús de marco abertos (bit `andar / 10 − 1`) e a grade do
//!   andar: `MINE_W × MINE_H` = 936 tiles em ordem de linhas, 3 dígitos hexadecimais por tile (2
//!   do id do tile e 1 do dano acumulado), sem separadores (2808 caracteres).
//! * `STRUCTS`: estruturas colocadas na fazenda: tile `x,y` e tipo (0 espantalho, 1 irrigador,
//!   2 irrigador avançado).
//! * `HOUSE`: nível da casa (0..=2) e estilo (0..=2).
//! * `COOK`: receitas aprendidas (bit `i` = `COOKING_RECIPES[i]`), bônus de comida ativo
//!   (`BUFF_*`) e minutos de jogo que faltam para ele acabar (arredondados para cima).
//! * `DECOR`: decorações: mapa (0 fazenda, 2 casa), tile `x,y` e tipo (0 caminho e 1 cerca, na
//!   fazenda; 2 tapete, 3 mesa, 4 vaso e 5 luminária, na casa).
//!
//! **Não são gravados** (são reconstruídos ou recomeçam do padrão): os grids de tiles (refeitos
//! pelo gerador de mapas, com estruturas e decorações reaplicadas), os nomes e as posições dos
//! animais, as posições dos aldeões (recalculadas pela agenda), os ovos nos ninhos do
//! galinheiro, o estado do gerador aleatório (`rng`), `max_energy`, `total_earned`,
//! `last_shipped_gold`, a pesca, partículas, avisos e modais.
//!
//! # Validação e compatibilidade
//!
//! `validate_save` só confere o cabeçalho: é a porta de entrada do HD-2D. A leitura em si
//! (`import_save_unchecked`) é permissiva de propósito, para abrir saves antigos e saves de outras
//! versões:
//!
//! * etiquetas desconhecidas são ignoradas, e seções ausentes ficam com o valor padrão (o
//!   primeiro save do 2D não tinha `SKILLS`, `MINE`, `STRUCTS`, `HOUSE`, `COOK` nem `DECOR`);
//! * campos ilegíveis viram o padrão (`unwrap_or`); valores fora da faixa são limitados ou
//!   mascarados; listas curtas preenchem só o que existe;
//! * um save sem vara de pesca ganha uma (a pesca veio depois do formato);
//! * cenário novo que caiu em cima de um canteiro salvo vira grama, e decorações da casa cujo
//!   chão mudou são remanejadas ou devolvidas à mochila.
//!
//! As linhas são aplicadas na ordem do arquivo; `STRUCTS` e `DECOR` consultam os canteiros, por
//! isso dependem de `PLOTS` vir antes (como `export_save` escreve).
//!
//! Ordem de leitura sugerida: `export_save` (define o formato), `validate_save`, `from_save` e
//! `import_save_unchecked`.

use std::fmt::Write;

use crate::commands::animal_name;
use crate::cooking::{BUFF_MINING, BUFF_NONE, COOKING_RECIPES};
use crate::mine::{MINE_FLOORS, MINE_H, MINE_W};
use crate::npcs::{NPC_COUNT, ROMANCE_COUNT};
use crate::progression::{xp_for_level, PlacedDecoration, PlacedStructure, NODES, SKILL_COUNT};
use crate::tiles::{self, obstacle};
use crate::types::*;
use crate::world::*;

/// Por que um texto foi recusado como save `FAZ1` (resultado de `validate_save`).
///
/// `Copy` e `Eq` porque é só uma etiqueta: o texto para o jogador vem de `message`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// O texto está vazio (ou só tem espaços).
    Empty,
    /// O texto não começa com o cabeçalho `FAZ1|`.
    NotFaz1,
    /// A linha de cabeçalho não tem os 14 campos numéricos que todo save `FAZ1` tem.
    TruncatedHeader,
}

impl SaveError {
    /// Mensagem em português para mostrar ao jogador (usada pelo `SaveStore` do HD-2D).
    pub fn message(self) -> &'static str {
        match self {
            SaveError::Empty => "O arquivo de save está vazio.",
            SaveError::NotFaz1 => "Este arquivo não é um save FAZ1 da Fazendinha.",
            SaveError::TruncatedHeader => "O save está incompleto ou corrompido.",
        }
    }
}

/// Confere se `data` parece um save `FAZ1`, sem tocar em nenhum estado de jogo.
///
/// Regras: ignora um BOM inicial (o caractere invisível `U+FEFF` que alguns editores do Windows
/// põem no começo de arquivos UTF-8); o texto não pode estar vazio; a primeira linha precisa
/// começar com `FAZ1|` e ter pelo menos 15 campos, dos quais os 14 depois da etiqueta precisam
/// ser inteiros. As demais linhas não são conferidas: a leitura delas é tolerante.
///
/// Chamada por `Game::from_save` e pelo `SaveStore` do HD-2D antes de gravar e ao importar.
pub fn validate_save(data: &str) -> Result<(), SaveError> {
    let data = data.trim_start_matches('\u{feff}');
    if data.trim().is_empty() {
        return Err(SaveError::Empty);
    }
    let header = data.lines().next().unwrap_or("");
    if !header.starts_with("FAZ1|") {
        return Err(SaveError::NotFaz1);
    }
    let parts: Vec<&str> = header.split('|').collect();
    if parts.len() < 15
        || parts[1..15]
            .iter()
            .any(|p| p.trim().parse::<i64>().is_err())
    {
        return Err(SaveError::TruncatedHeader);
    }
    Ok(())
}

impl Game {
    /// Restaura um jogo novo a partir de `data`; se o texto não for um save, falha sem efeitos.
    ///
    /// Valida com `validate_save`, cria um `Game::new()` limpo e aplica o texto com
    /// `import_save_unchecked` (sem o BOM). É a forma recomendada de carregar: o HD-2D a usa para
    /// carregar, importar e resumir cada espaço de save.
    pub fn from_save(data: &str) -> Result<Game, SaveError> {
        validate_save(data)?;
        let mut game = Game::new();
        game.import_save_unchecked(data.trim_start_matches('\u{feff}'));
        Ok(game)
    }

    /// Serializa o estado persistente do jogo no texto `FAZ1` descrito no topo deste arquivo.
    ///
    /// Não muda o estado. O 2D a chama pela exportação `export_save`, a cada 20 s e quando a aba
    /// é escondida ou fechada; o HD-2D, pelo `SaveStore` (salvar, salvamento automático, fechar a
    /// janela). `export_save(import(x)) == x` para todo texto gerado aqui (teste
    /// `round_trip_restores_every_persistent_field`).
    ///
    /// `write!`/`writeln!` sobre uma `String` usam o trait `std::fmt::Write`, que devolve um
    /// `Result` por generalidade; escrever na memória nunca falha, então `let _ =` descarta o
    /// resultado. Custo: O(tiles da fazenda + tiles da mina) por chamada.
    pub fn export_save(&self) -> String {
        let g = self;
        // Capacidade inicial em bytes: evita realocações num save típico (a grade da mina
        // sozinha ocupa 2808 bytes).
        let mut out = String::with_capacity(16384);
        // `married_to` vira o índice do pretendente ou -1 ("solteiro").
        let married = g.married_to.map(|v| v as i32).unwrap_or(-1);
        let _ = writeln!(
            out,
            "FAZ1|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            g.day,
            g.season as u8,
            g.year,
            g.weather as u8,
            g.minutes as u32,
            g.gold,
            g.pending_shipping_gold,
            g.energy,
            g.water_charges,
            g.max_water,
            g.trough_feed,
            married,
            g.map as u8,
            // Posição empacotada num só inteiro: px · 10000 + py (pixels truncados).
            (g.px as i32) * 10000 + (g.py as i32)
        );
        let _ = writeln!(
            out,
            "TOOLS|{}|{}|{}|{}|{}",
            g.tool_levels[0],
            g.tool_levels[1],
            g.tool_levels[2],
            g.tool_levels[3],
            g.tool_levels[4]
        );
        out.push_str("FISH");
        for c in g.fish_caught.iter() {
            let _ = write!(out, "|{}", c);
        }
        out.push('\n');
        out.push_str("INV");
        for s in g.inv.iter() {
            let _ = write!(out, "|{},{}", s.item, s.count);
        }
        out.push('\n');

        out.push_str("NPCS");
        for n in g.npcs.iter() {
            let _ = write!(
                out,
                "|{},{},{},{},{}",
                n.points,
                n.status as u8,
                n.heart_events_seen,
                n.talked_today as u8,
                n.gifted_today as u8
            );
        }
        out.push('\n');

        out.push_str("ANIMALS");
        for a in g.animals.iter() {
            let _ = write!(
                out,
                "|{},{},{},{},{}",
                a.kind as u8, a.affection, a.fed_today as u8, a.product_ready as u8, a.wool_days
            );
        }
        out.push('\n');

        // Lista esparsa: só os canteiros que diferem do padrão (`FarmPlot::default()`).
        out.push_str("PLOTS");
        for (idx, p) in g.farm_plots.iter().enumerate() {
            if p.tilled || p.has_crop || p.obstacle != obstacle::NONE {
                let _ = write!(
                    out,
                    "|{}:{},{},{},{},{},{},{}",
                    idx,
                    p.tilled as u8,
                    p.watered as u8,
                    p.has_crop as u8,
                    p.crop,
                    p.days_grown,
                    p.harvest_ready as u8,
                    p.obstacle
                );
            }
        }
        out.push('\n');

        // A XP de Mineração (`skill_xp[3]`) vai no fim da linha; ver o formato no topo.
        let _ = writeln!(
            out,
            "SKILLS|{}|{}|{}|{}|{}|{}",
            g.skill_xp[0],
            g.skill_xp[1],
            g.skill_xp[2],
            g.skill_points,
            g.skill_unlocks,
            g.skill_xp[3]
        );
        let _ = write!(
            out,
            "MINE|{}|{}|{}|{}|{}|",
            g.mine_floor, g.mine_deepest, g.mine_broken, g.mine_seed, g.mine_chests
        );
        // Grade da mina: `{:02X}` = id do tile em 2 dígitos hexadecimais maiúsculos; `{:X}` =
        // dano em 1 dígito (por isso o limite em 15).
        for (&tile, &damage) in g.mine_tiles.iter().zip(g.mine_damage.iter()) {
            let _ = write!(out, "{:02X}{:X}", tile, damage.min(15));
        }
        out.push('\n');
        out.push_str("STRUCTS");
        for structure in &g.structures {
            let _ = write!(out, "|{},{},{}", structure.x, structure.y, structure.kind);
        }
        out.push('\n');
        let _ = writeln!(out, "HOUSE|{}|{}", g.house_level, g.house_style);
        let _ = writeln!(
            out,
            "COOK|{}|{}|{}",
            g.recipe_unlocks,
            g.buff_kind,
            g.buff_minutes.ceil() as u32
        );
        out.push_str("DECOR");
        for decor in &g.decorations {
            let _ = write!(
                out,
                "|{},{},{},{}",
                decor.map as u8, decor.x, decor.y, decor.kind
            );
        }
        out.push('\n');
        out
    }

    /// Aplica um save sobre esta instância com as regras permissivas da importação original do 2D.
    ///
    /// Prefira `Game::from_save`, que valida e parte de um jogo novo. Este método é usado direto
    /// pela exportação `import_save_buf` do 2D, cujo JavaScript já confere o prefixo `FAZ1|` e
    /// chama `init_game` antes de carregar um perfil.
    ///
    /// Algoritmo:
    ///
    /// 1. desfaz estruturas e decorações da instância (o tile volta a grama, assoalho ou fogão) e
    ///    zera casa, culinária, habilidades e mina, para que seções ausentes no texto fiquem no
    ///    padrão;
    /// 2. percorre as linhas em ordem; cada etiqueta conhecida atualiza seus campos, com
    ///    `unwrap_or` para valores ilegíveis e limites (`min`, `clamp`, máscaras de bits) para
    ///    valores fora da faixa; etiquetas desconhecidas são ignoradas;
    /// 3. pós-processamento: cenário que caiu sobre um canteiro salvo vira grama, a agenda dos
    ///    aldeões é recalculada e, se faltar a vara de pesca, ela é adicionada.
    ///
    /// Efeitos: substitui quase todo o estado persistente e mostra um aviso (`show_toast`).
    /// Custo: O(tamanho do texto + tiles da fazenda + tiles da mina).
    pub fn import_save_unchecked(&mut self, data: &str) {
        let g = self;
        // Passo 1: limpa o que pode ter sido colocado antes nesta instância.
        for structure in &g.structures {
            g.farm_tiles[structure.y as usize * FARM_W + structure.x as usize] = tiles::GRASS;
        }
        g.structures.clear();
        for decor in &g.decorations {
            if decor.map == MapId::Farm {
                g.farm_tiles[decor.y as usize * FARM_W + decor.x as usize] = tiles::GRASS;
            } else {
                // Na casa, devolve o chão original: assoalho, ou o fogão em (12, 4) e (13, 4).
                g.indoor_tiles[0][decor.y as usize * INDOOR_W + decor.x as usize] =
                    if decor.y == 4 && (decor.x == 12 || decor.x == 13) {
                        tiles::STOVE
                    } else {
                        tiles::WOOD_FLOOR
                    };
            }
        }
        g.decorations.clear();
        g.house_level = 0;
        g.house_style = 0;
        g.recipe_unlocks = 0;
        g.kitchen_open = false;
        g.buff_kind = BUFF_NONE;
        g.buff_minutes = 0.0;
        g.skill_xp = [0; SKILL_COUNT];
        g.skill_points = 0;
        g.skill_unlocks = 0;
        g.mine_floor = 1;
        g.mine_deepest = 1;
        g.mine_broken = 0;
        // Semente padrão do gerador da mina (a mesma de `Game::new`).
        g.mine_seed = 0xA17E_2026;
        g.mine_chests = 0;
        g.generate_mine_floor();
        // Passo 2: uma linha por vez, na ordem do arquivo. `lines` aceita `\n` e `\r\n`.
        for line in data.lines() {
            let parts: Vec<&str> = line.split('|').collect();
            if parts.is_empty() {
                continue;
            }
            match parts[0] {
                // Cabeçalho incompleto (menos de 15 campos) é ignorado por inteiro.
                "FAZ1" if parts.len() >= 15 => {
                    g.day = parts[1].parse().unwrap_or(1);
                    g.season = Season::from_u8(parts[2].parse().unwrap_or(0));
                    g.year = parts[3].parse().unwrap_or(1);
                    g.weather = Weather::from_u8(parts[4].parse().unwrap_or(0));
                    g.minutes = parts[5].parse::<u32>().unwrap_or(360) as f32;
                    g.gold = parts[6].parse().unwrap_or(650);
                    g.pending_shipping_gold = parts[7].parse().unwrap_or(0);
                    g.energy = parts[8].parse().unwrap_or(150);
                    g.water_charges = parts[9].parse().unwrap_or(40);
                    g.max_water = parts[10].parse().unwrap_or(40);
                    g.trough_feed = parts[11].parse().unwrap_or(6);
                    // Só aceita o índice de um pretendente existente; -1 (ou lixo) = solteiro.
                    let m: i32 = parts[12].parse().unwrap_or(-1);
                    g.married_to = if m >= 0 && (m as usize) < ROMANCE_COUNT {
                        Some(m as usize)
                    } else {
                        None
                    };
                    g.map = MapId::from_u8(parts[13].parse().unwrap_or(0));
                    // Desempacota `px · 10000 + py`; o padrão 1360130 é o ponto (136, 130) px.
                    let packed: i32 = parts[14].parse().unwrap_or(1360130);
                    g.px = (packed / 10000) as f32;
                    g.py = (packed % 10000) as f32;
                }
                "TOOLS" if parts.len() >= 6 => {
                    for i in 0..5 {
                        g.tool_levels[i] = parts[i + 1].parse().unwrap_or(1);
                    }
                }
                "SKILLS" if parts.len() >= 6 => {
                    // XP limitada à do nível 10 (o máximo); a de Mineração é opcional (campo 6).
                    for i in 0..3 {
                        g.skill_xp[i] = parts[i + 1]
                            .parse::<u32>()
                            .unwrap_or(0)
                            .min(xp_for_level(10));
                    }
                    g.skill_xp[3] = parts
                        .get(6)
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(0)
                        .min(xp_for_level(10));
                    // 36 = 4 habilidades × 9 níveis ganhos (1 ponto por nível, do 2 ao 10).
                    g.skill_points = parts[4].parse::<u16>().unwrap_or(0).min(36);
                    // Mantém só os bits dos nós que existem em `NODES`.
                    g.skill_unlocks =
                        parts[5].parse::<u16>().unwrap_or(0) & ((1 << NODES.len()) - 1);
                }
                "MINE" if parts.len() >= 7 => {
                    g.mine_floor = parts[1].parse::<u16>().unwrap_or(1).clamp(1, MINE_FLOORS);
                    g.mine_deepest = parts[2]
                        .parse::<u16>()
                        .unwrap_or(1)
                        .clamp(g.mine_floor, MINE_FLOORS);
                    g.mine_broken = parts[3].parse::<u8>().unwrap_or(0);
                    g.mine_seed = parts[4].parse().unwrap_or(0xA17E_2026);
                    // 10 bits: um por baú de marco (andares 10, 20, ..., 100).
                    g.mine_chests = parts[5].parse::<u16>().unwrap_or(0) & 0x03ff;
                    // Gera o andar pela semente primeiro; a grade salva, se válida, sobrescreve.
                    g.generate_mine_floor();
                    let raw = parts[6].as_bytes();
                    // A grade só é usada se tiver o tamanho exato: 3 bytes por tile.
                    if raw.len() == MINE_W * MINE_H * 3 {
                        for idx in 0..g.mine_tiles.len() {
                            let chunk = &raw[idx * 3..idx * 3 + 3];
                            if let Ok(piece) = core::str::from_utf8(chunk) {
                                if let (Ok(tile), Ok(damage)) = (
                                    u8::from_str_radix(&piece[..2], 16),
                                    u8::from_str_radix(&piece[2..], 16),
                                ) {
                                    // Só aceita ids de tile da mina e dano até 3, a maior
                                    // resistência de uma rocha.
                                    if (tiles::CAVE_FLOOR..=tiles::MUSHROOM).contains(&tile)
                                        && damage <= 3
                                    {
                                        g.mine_tiles[idx] = tile;
                                        g.mine_damage[idx] = damage;
                                    }
                                }
                            }
                        }
                    }
                }
                "STRUCTS" => {
                    g.structures.clear();
                    // No máximo 64 estruturas, o mesmo limite de `place_structure`.
                    for raw in parts.iter().skip(1).take(64) {
                        let vals: Vec<u8> = raw.split(',').filter_map(|v| v.parse().ok()).collect();
                        // Descarta tipo inválido e posições na borda ou fora da fazenda.
                        if vals.len() != 3
                            || vals[2] > 2
                            || vals[0] == 0
                            || vals[1] == 0
                            || vals[0] as usize >= FARM_W - 1
                            || vals[1] as usize >= FARM_H - 1
                        {
                            continue;
                        }
                        let idx = vals[1] as usize * FARM_W + vals[0] as usize;
                        let plot = g.farm_plots[idx];
                        // Só reinstala em grama livre (depende de `PLOTS` já ter sido lido).
                        if g.farm_tiles[idx] == tiles::GRASS
                            && !plot.tilled
                            && !plot.has_crop
                            && plot.obstacle == obstacle::NONE
                        {
                            g.farm_tiles[idx] = tiles::SCARECROW + vals[2];
                            g.structures.push(PlacedStructure {
                                x: vals[0],
                                y: vals[1],
                                kind: vals[2],
                            });
                        }
                    }
                }
                "HOUSE" if parts.len() >= 3 => {
                    g.house_level = parts[1].parse::<u8>().unwrap_or(0).min(2);
                    g.house_style = parts[2].parse::<u8>().unwrap_or(0).min(2);
                }
                "COOK" if parts.len() >= 4 => {
                    // Mantém só os bits das receitas que existem.
                    g.recipe_unlocks =
                        parts[1].parse::<u16>().unwrap_or(0) & ((1 << COOKING_RECIPES.len()) - 1);
                    g.buff_kind = parts[2].parse::<u8>().unwrap_or(0).min(BUFF_MINING);
                    // Duração restante do bônus em minutos de jogo, no máximo 360 (6 horas).
                    g.buff_minutes = parts[3].parse::<u32>().unwrap_or(0).min(360) as f32;
                    if g.buff_minutes == 0.0 {
                        g.buff_kind = BUFF_NONE;
                    }
                }
                "DECOR" => {
                    // No máximo 160 decorações, o mesmo limite de `place_decoration`.
                    for raw in parts.iter().skip(1).take(160) {
                        let vals: Vec<u8> = raw.split(',').filter_map(|v| v.parse().ok()).collect();
                        if vals.len() != 4 || vals[3] > 5 {
                            continue;
                        }
                        // Mapa, dimensões e o tile de chão esperado (`base`): 0 = `tiles::GRASS`
                        // na fazenda (só caminho e cerca), 5 = `tiles::WOOD_FLOOR` na casa (os
                        // demais tipos).
                        let (map, w, h, base) = match vals[0] {
                            0 if vals[3] <= 1 => (MapId::Farm, FARM_W, FARM_H, 0),
                            2 if vals[3] >= 2 => (MapId::Farmhouse, INDOOR_W, INDOOR_H, 5),
                            _ => continue,
                        };
                        let (mut x, mut y) = (vals[1] as usize, vals[2] as usize);
                        // Mesmos limites de `place_decoration`: fora da borda e das duas últimas
                        // linhas do mapa.
                        if x < 1 || y < 1 || x >= w - 1 || y >= h - 2 {
                            continue;
                        }
                        // Na casa, se o chão daquele ponto não é mais assoalho (a planta mudou),
                        // procura o primeiro assoalho livre (linhas 3..=9, colunas 3..=13); sem
                        // nenhum, devolve a decoração para a mochila.
                        if map == MapId::Farmhouse && g.get_tile(map, x as i32, y as i32) != base {
                            if let Some((nx, ny)) = (3..=9)
                                .flat_map(|row| (3..=13).map(move |col| (col, row)))
                                .find(|&(col, row)| g.get_tile(map, col, row) == base)
                            {
                                x = nx as usize;
                                y = ny as usize;
                            } else {
                                g.add_item(ITEM_STONE_PATH + vals[3] as u16, 1);
                                continue;
                            }
                        }
                        if g.get_tile(map, x as i32, y as i32) != base {
                            continue;
                        }
                        if map == MapId::Farm {
                            let plot = g.farm_plots[y * FARM_W + x];
                            if plot.tilled || plot.has_crop || plot.obstacle != obstacle::NONE {
                                continue;
                            }
                            g.farm_tiles[y * FARM_W + x] = tiles::DECOR_PATH + vals[3];
                        } else {
                            g.indoor_tiles[0][y * INDOOR_W + x] = tiles::DECOR_PATH + vals[3];
                        }
                        g.decorations.push(PlacedDecoration {
                            map,
                            x: x as u8,
                            y: y as u8,
                            kind: vals[3],
                        });
                    }
                }
                // `parts.len() - 1` é o número de campos depois da etiqueta; listas mais curtas
                // que o esperado só preenchem o começo.
                "FISH" => {
                    for i in 0..FISH_COUNT.min(parts.len() - 1) {
                        g.fish_caught[i] = parts[i + 1].parse().unwrap_or(0);
                    }
                }
                "INV" => {
                    for i in 0..INV_SIZE.min(parts.len() - 1) {
                        let mut sp = parts[i + 1].split(',');
                        g.inv[i].item = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        g.inv[i].count = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    }
                }
                "NPCS" => {
                    for i in 0..NPC_COUNT.min(parts.len() - 1) {
                        let mut sp = parts[i + 1].split(',');
                        g.npcs[i].points = sp.next().and_then(|v| v.parse().ok()).unwrap_or(50);
                        g.npcs[i].status =
                            match sp.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(0) {
                                1 => crate::npcs::RelationStatus::Dating,
                                2 => crate::npcs::RelationStatus::Married,
                                _ => crate::npcs::RelationStatus::Single,
                            };
                        g.npcs[i].heart_events_seen =
                            sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        g.npcs[i].talked_today = sp.next().unwrap_or("0") == "1";
                        g.npcs[i].gifted_today = sp.next().unwrap_or("0") == "1";
                    }
                }
                "ANIMALS" => {
                    g.animals.clear();
                    // Quantos animais de cada espécie já foram lidos (índice = `AnimalKind as u8`).
                    let mut per_kind = [0usize; 3];
                    for (ai, raw) in parts.iter().skip(1).enumerate() {
                        let mut sp = raw.split(',');
                        let kind = match sp.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(0) {
                            0 => AnimalKind::Chicken,
                            1 => AnimalKind::Cow,
                            _ => AnimalKind::Sheep,
                        };
                        let aff: u16 = sp.next().and_then(|v| v.parse().ok()).unwrap_or(100);
                        let fed = sp.next().unwrap_or("1") == "1";
                        let rdy = sp.next().unwrap_or("1") == "1";
                        let wool: u8 = sp.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        // Os nomes não são gravados: são refeitos com o mesmo rodízio por espécie
                        // usado na compra, então "Cocó" continua "Cocó" depois de carregar.
                        let kind_idx = kind as usize;
                        let name = animal_name(kind, per_kind[kind_idx]);
                        per_kind[kind_idx] += 1;
                        // A posição também não é gravada: os animais são espalhados pelo pasto
                        // da fazenda (x de 29 a 37 tiles, y de 8,5 a 11,5 tiles).
                        g.animals.push(Animal {
                            kind,
                            name,
                            map: MapId::Farm,
                            x: (29.0 + ((ai * 2) % 9) as f32) * 16.0,
                            y: (8.5 + (ai % 4) as f32) * 16.0,
                            vx: 0.0,
                            vy: 0.0,
                            dir: 0,
                            move_timer: 1.0,
                            anim_phase: 0.0,
                            fed_today: fed,
                            petted_today: false,
                            product_ready: rdy,
                            wool_days: wool,
                            affection: aff,
                            emote_timer: 0.0,
                            emote_kind: 0,
                        });
                    }
                }
                "PLOTS" => {
                    // Lista esparsa: começa de canteiros vazios e aplica só os gravados.
                    g.farm_plots.fill(FarmPlot::default());
                    for raw in parts.iter().skip(1) {
                        if let Some((idx_s, rest)) = raw.split_once(':') {
                            if let Ok(idx) = idx_s.parse::<usize>() {
                                if idx < g.farm_plots.len() {
                                    let vals: Vec<u8> =
                                        rest.split(',').filter_map(|v| v.parse().ok()).collect();
                                    if vals.len() >= 7 {
                                        g.farm_plots[idx] = FarmPlot {
                                            tilled: vals[0] != 0,
                                            watered: vals[1] != 0,
                                            has_crop: vals[2] != 0,
                                            crop: vals[3],
                                            days_grown: vals[4],
                                            harvest_ready: vals[5] != 0,
                                            obstacle: vals[6],
                                        };
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // Passo 3: preserva culturas e objetos de saves antigos onde hoje há cenário novo
        // (árvore, arbusto, feno, banco, toras ou espantalho): o tile volta a ser grama.
        for idx in 0..g.farm_tiles.len() {
            let plot = &g.farm_plots[idx];
            if matches!(
                g.farm_tiles[idx],
                tiles::TREE
                    | tiles::BERRY_BUSH
                    | tiles::HAY_BALE
                    | tiles::BENCH
                    | tiles::LOG_PILE
                    | tiles::SCARECROW
            ) && (plot.tilled || plot.has_crop || plot.obstacle != obstacle::NONE)
            {
                g.farm_tiles[idx] = tiles::GRASS;
            }
        }
        // Coloca os aldeões onde a agenda manda para a hora carregada.
        g.update_npc_schedules();
        // Saves de antes da pesca não têm a vara: ela é dada aqui.
        if !g.inv.iter().any(|s| s.item == ITEM_FISHING_ROD) {
            g.add_item(ITEM_FISHING_ROD, 1);
            g.show_toast("🎣 Vara de Pesca adicionada à sua mochila!");
        } else {
            g.show_toast("Progresso carregado com sucesso! 💾");
        }
    }
}

/// Testes do formato `FAZ1`: validação, ida e volta e casos especiais.
#[cfg(test)]
mod tests {
    use super::*;

    /// Textos que não são saves são recusados, e `from_save` falha sem criar estado.
    #[test]
    fn rejects_text_that_is_not_a_save_without_side_effects() {
        assert_eq!(validate_save(""), Err(SaveError::Empty));
        assert_eq!(validate_save("hello"), Err(SaveError::NotFaz1));
        assert_eq!(validate_save("FAZ1|1|2"), Err(SaveError::TruncatedHeader));
        assert!(Game::from_save("FAZ1|x|0|1|0|360|1|0|1|1|1|1|-1|0|1").is_err());
    }

    /// Exportar, importar e exportar de novo dá o mesmo texto, e os campos persistentes voltam.
    #[test]
    fn round_trip_restores_every_persistent_field() {
        let mut g = Game::new();
        g.gold = 4321;
        g.day = 9;
        g.season = Season::Outono;
        g.year = 2;
        g.house_level = 1;
        g.house_style = 2;
        g.tool_levels = [2, 3, 1, 4, 1];
        g.skill_xp = [120, 40, 900, 15];
        g.skill_points = 3;
        g.recipe_unlocks = 0b101;
        g.mine_deepest = 35;
        g.mine_chests = 0b11;
        g.map = MapId::Barn;
        g.px = 8.0 * 16.0;
        g.py = 9.0 * 16.0;
        g.npcs[0].points = 512;
        g.add_item(ITEM_STONE_PATH, 2);
        g.farm_plots[20 * FARM_W + 20] = FarmPlot {
            tilled: true,
            watered: true,
            has_crop: true,
            crop: 3,
            days_grown: 2,
            harvest_ready: false,
            obstacle: 0,
        };

        let text = g.export_save();
        let back = Game::from_save(&text).expect("valid save");
        assert_eq!(back.export_save(), text, "export(import(x)) must be stable");
        assert_eq!(back.map, MapId::Barn);
        assert_eq!(back.gold, 4321);
        assert_eq!(back.tool_levels, [2, 3, 1, 4, 1]);
        assert_eq!(back.mine_deepest, 35);
        assert_eq!(back.npcs[0].points, 512);
        assert_eq!(back.farm_plots[20 * FARM_W + 20].crop, 3);
    }

    /// Os nomes dos animais, que não são gravados, saem iguais depois de salvar e carregar.
    #[test]
    fn animal_names_survive_save_and_load() {
        let mut g = Game::new();
        g.gold = 50_000;
        g.shop_buy_animal(0);
        g.shop_buy_animal(1);
        let names: Vec<&str> = g.animals.iter().map(|a| a.name).collect();
        let back = Game::from_save(&g.export_save()).unwrap();
        let loaded: Vec<&str> = back.animals.iter().map(|a| a.name).collect();
        assert_eq!(loaded, names);
    }

    /// Todos os mapas (0..=10) voltam com a mesma posição; na mina, também o andar e a grade.
    #[test]
    fn every_map_round_trips_including_the_mine() {
        for id in 0..=10u8 {
            let mut g = Game::new();
            let map = MapId::from_u8(id);
            if map == MapId::Mine {
                g.enter_mine_floor(17);
                g.px = 10.0 * 16.0;
                g.py = 8.0 * 16.0;
            } else {
                g.map = map;
                let (w, h) = g.map_dims(map);
                g.px = (w as f32 / 2.0) * 16.0;
                g.py = (h as f32 / 2.0) * 16.0;
            }
            let back = Game::from_save(&g.export_save()).unwrap();
            assert_eq!(back.map, map, "map {id}");
            assert_eq!((back.px as i32, back.py as i32), (g.px as i32, g.py as i32));
            if map == MapId::Mine {
                assert_eq!(back.mine_floor, 17);
                assert_eq!(back.mine_tiles, g.mine_tiles);
            }
        }
    }
}

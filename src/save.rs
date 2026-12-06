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
//!   para o buffer de importação e chama `import_save_buf`, que lê com `Game::from_save` e só
//!   troca o jogo global se a leitura inteira deu certo.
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
//!      casado_com|mapa|posição|linhas                        (uma linha só, 16 campos)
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
//! EGGS|índice:tipo|...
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
//!   porque nenhum mapa chega a 10000 px de altura); `linhas`, o total de linhas do save
//!   (cabeçalho incluído), para reconhecer um arquivo cortado. `linhas` foi acrescentado no fim
//!   (ADR 0006): saves anteriores têm 15 campos e continuam válidos, e versões anteriores do
//!   jogo ignoram o campo extra.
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
//! * `EGGS`: ovos esperando no chão do galinheiro (`coop_eggs`), lista esparsa: `índice` é
//!   `y · INDOOR_W + x` no galinheiro e `tipo` 1 ovo, 2 ovo dourado. Acrescentada depois
//!   (AUD-04): antes os ovos nos ninhos sumiam ao recarregar.
//!
//! **Não são gravados** (são reconstruídos ou recomeçam do padrão): os grids de tiles (refeitos
//! pelo gerador de mapas, com estruturas e decorações reaplicadas), os nomes e as posições dos
//! animais, as posições dos aldeões (recalculadas pela agenda), o estado do gerador aleatório
//! (`rng`), `max_energy`, `total_earned`,
//! `last_shipped_gold`, a pesca, partículas, avisos e modais.
//!
//! # Validação e compatibilidade
//!
//! A leitura é **estrita para dados corrompidos e tolerante para dados antigos** (AUD-01):
//!
//! * `validate_save` é o portão barato (só o cabeçalho): texto vazio, sem `FAZ1|`, de outra
//!   versão (`FAZ2|…`), cabeçalho curto ou arquivo com menos linhas do que o cabeçalho declara;
//! * `Game::from_save` faz a leitura completa num `Game::new()` descartável. Qualquer campo
//!   ilegível, id inexistente (item, cultura, espécie, mapa, tile da mina, tipo de estrutura ou
//!   decoração), índice fora dos limites, entrada com sub-valores a mais ou a menos (sinal de
//!   corte no meio da linha) ou estado impossível (dia 0, energia acima do máximo, quantidade
//!   num espaço vazio, maduro sem cultura, baú fora de andar de marco, dois casamentos) devolve
//!   `SaveError::Corrupt` com a seção e o motivo. **Nada é aplicado ao jogo de quem chamou** e
//!   nenhuma entrada provoca pânico;
//! * continua tolerante com o que saves antigos legitimamente têm: seções ausentes ficam no
//!   padrão (o primeiro save do 2D não tinha `SKILLS`, `MINE`, `STRUCTS`, `HOUSE`, `COOK` nem
//!   `DECOR`), listas mais curtas preenchem só o começo, campos opcionais no fim (`linhas`, XP de
//!   Mineração) podem faltar, etiquetas desconhecidas são ignoradas, XP/pontos/bits de nós e de
//!   receitas acima do que existe hoje são limitados, e um save sem vara de pesca ganha uma;
//! * objetos que hoje não cabem onde estavam (estrutura no pasto, decoração sobre um canteiro,
//!   decoração da casa num chão que mudou) são remanejados ou **devolvidos à mochila**, nunca
//!   descartados.
//!
//! As seções são aplicadas numa ordem fixa (`SECTIONS`), não na ordem do arquivo: `STRUCTS` e
//! `DECOR` consultam os canteiros, então dependem de `PLOTS` ter sido lido antes.
//!
//! Ordem de leitura sugerida: `export_save` (define o formato), `validate_save`, `from_save`,
//! `apply_save` e as funções `read_*`, uma por seção.

use std::fmt::Write;

use crate::commands::{animal_name, ANIMAL_CAPACITY};
use crate::cooking::{BUFF_MINING, BUFF_NONE, COOKING_RECIPES};
use crate::mine::{MINE_FLOORS, MINE_H, MINE_W};
use crate::npcs::{NPC_COUNT, ROMANCE_COUNT};
use crate::progression::{xp_for_level, PlacedDecoration, PlacedStructure, NODES};
use crate::tiles::{self, obstacle};
use crate::types::*;
use crate::world::*;

/// Por que um texto foi recusado como save `FAZ1` (resultado de `validate_save` e de
/// `Game::from_save`).
///
/// `Copy` e `Eq` porque é só uma etiqueta com textos estáticos: a frase para o jogador vem de
/// `message` (ou de `Display`). `Corrupt` diz **em que linha** (a etiqueta da seção) e **o que**
/// estava errado, para que a tela de saves e quem depura um arquivo saibam onde olhar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// O texto está vazio (ou só tem espaços).
    Empty,
    /// O texto não começa com o cabeçalho `FAZ1|`.
    NotFaz1,
    /// O cabeçalho é de outra versão do formato (`FAZ2|…`): o save foi feito por uma versão mais
    /// nova do jogo, que esta não sabe ler.
    UnsupportedVersion,
    /// A linha de cabeçalho não tem os 14 campos numéricos que todo save `FAZ1` tem.
    TruncatedHeader,
    /// O cabeçalho declara mais linhas do que o texto tem: o arquivo foi cortado no meio (cópia
    /// interrompida, disco cheio, edição à mão).
    Truncated,
    /// Uma seção conhecida tem um campo ilegível, um id inexistente, um índice fora dos limites
    /// ou um estado que o jogo nunca produz. `section` é a etiqueta da linha (`"INV"`,
    /// `"MINE"`…); `detail`, o problema em português.
    Corrupt {
        /// Etiqueta da linha onde o problema foi encontrado.
        section: &'static str,
        /// O que estava errado, em português, para mostrar ao jogador.
        detail: &'static str,
    },
}

impl SaveError {
    /// Mensagem em português para mostrar ao jogador (usada pelo `SaveStore` do HD-2D).
    ///
    /// Devolve `String` porque `Corrupt` monta a frase com a seção e o detalhe.
    pub fn message(self) -> String {
        match self {
            SaveError::Empty => "O arquivo de save está vazio.".into(),
            SaveError::NotFaz1 => "Este arquivo não é um save FAZ1 da Fazendinha.".into(),
            SaveError::UnsupportedVersion => {
                "Este save foi feito por uma versão mais nova do jogo.".into()
            }
            SaveError::TruncatedHeader => "O save está incompleto ou corrompido.".into(),
            SaveError::Truncated => "O save está incompleto: o arquivo foi cortado.".into(),
            SaveError::Corrupt { section, detail } => {
                format!("O save está corrompido (linha {section}: {detail}).")
            }
        }
    }
}

/// `Display` permite escrever o erro com `{}` e `to_string()` (mesmo texto de `message`).
impl std::fmt::Display for SaveError {
    /// Escreve `message()` no formatador (uma alocação; erro de save é raro, o custo não importa).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// `Error` deixa `SaveError` circular por `?` em funções que devolvem `Box<dyn Error>`.
impl std::error::Error for SaveError {}

/// Número de campos do cabeçalho depois da etiqueta `FAZ1` que todo save tem (dia .. posição).
const HEADER_FIELDS: usize = 14;

/// Confere o cabeçalho de `data`, sem tocar em nenhum estado de jogo. É o portão **barato**:
/// O(tamanho do texto), sem gerar mapas.
///
/// Regras: ignora um BOM inicial (o caractere invisível `U+FEFF` que alguns editores do Windows
/// põem no começo de arquivos UTF-8); o texto não pode estar vazio; a primeira linha precisa
/// começar com `FAZ1|` (outro `FAZn|` é `UnsupportedVersion`) e ter pelo menos 15 campos, dos
/// quais os 14 depois da etiqueta precisam ser inteiros. Se o cabeçalho tiver o 16º campo
/// (número de linhas, gravado desde a correção do AUD-01), o texto precisa ter pelo menos essas
/// linhas não vazias — é assim que um arquivo cortado exatamente numa quebra de linha é
/// reconhecido. Saves antigos, sem esse campo, continuam aceitos.
///
/// O conteúdo das outras linhas **não** é conferido aqui: isso é trabalho de `Game::from_save`,
/// que faz a leitura completa. O `SaveStore` do HD-2D chama esta função antes de cada gravação
/// (inclusive a gravação de saída preparada a cada segundo no navegador), por isso ela precisa
/// continuar barata.
pub fn validate_save(data: &str) -> Result<(), SaveError> {
    let data = data.trim_start_matches('\u{feff}');
    if data.trim().is_empty() {
        return Err(SaveError::Empty);
    }
    let header = data.lines().next().unwrap_or("");
    if !header.starts_with("FAZ1|") {
        // `FAZ` seguido de dígitos e `|`: o formato é nosso, mas de outra versão.
        let version = header
            .strip_prefix("FAZ")
            .and_then(|rest| rest.split_once('|'));
        return match version {
            Some((digits, _))
                if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) =>
            {
                Err(SaveError::UnsupportedVersion)
            }
            _ => Err(SaveError::NotFaz1),
        };
    }
    let parts: Vec<&str> = header.split('|').collect();
    if parts.len() < HEADER_FIELDS + 1
        || parts[1..=HEADER_FIELDS]
            .iter()
            .any(|p| p.trim().parse::<i64>().is_err())
    {
        return Err(SaveError::TruncatedHeader);
    }
    if let Some(declared) = parts.get(HEADER_FIELDS + 1) {
        let declared: usize = declared.trim().parse().map_err(|_| SaveError::Corrupt {
            section: "FAZ1",
            detail: "número de linhas ilegível",
        })?;
        let present = data.lines().filter(|l| !l.trim().is_empty()).count();
        if present < declared {
            return Err(SaveError::Truncated);
        }
    }
    Ok(())
}

// ---- Leitura de campos ----
//
// Funções pequenas que transformam "texto do campo" em valor ou em `SaveError::Corrupt` com o
// contexto da seção. Concentrar aqui o "o que é um campo válido" deixa as funções de cada seção
// curtas e iguais entre si: lê, confere a regra do jogo, aplica.

/// Função que lê uma seção do save: recebe o `Game` em construção e os campos da linha depois
/// da etiqueta (`INV|...` → os campos de `...`). Um alias só para a tabela de `apply_save`
/// caber numa linha legível.
type SectionReader = fn(&mut Game, &[&str]) -> Result<(), SaveError>;

/// Atalho para montar o erro `Corrupt` de uma seção.
fn corrupt(section: &'static str, detail: &'static str) -> SaveError {
    SaveError::Corrupt { section, detail }
}

/// `Ok(())` se a regra vale; senão, `Corrupt` com o contexto dado. Lê-se como uma asserção:
/// `ensure(dia <= 14, "FAZ1", "dia fora de 1..=14")?`.
fn ensure(ok: bool, section: &'static str, detail: &'static str) -> Result<(), SaveError> {
    if ok {
        Ok(())
    } else {
        Err(corrupt(section, detail))
    }
}

/// Lê um número de qualquer tipo inteiro (`u8`, `u16`, `i32`…). O tipo de destino já recusa
/// valores que não cabem nele (`300` num `u8`, `-1` num `u32`), então cada chamada ganha de
/// graça a verificação de faixa do próprio tipo.
fn num<T: std::str::FromStr>(
    field: &str,
    section: &'static str,
    detail: &'static str,
) -> Result<T, SaveError> {
    field.trim().parse().map_err(|_| corrupt(section, detail))
}

/// Lê um sinalizador gravado como `0`/`1` (o formato nunca escreve outro valor).
fn flag(field: &str, section: &'static str, detail: &'static str) -> Result<bool, SaveError> {
    match field.trim() {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(corrupt(section, detail)),
    }
}

/// Divide um campo composto (`"item,qtd"`) e exige exatamente `n` sub-valores: um a menos é um
/// arquivo cortado no meio da entrada; um a mais, lixo.
fn subfields<'a>(raw: &'a str, n: usize, section: &'static str) -> Result<Vec<&'a str>, SaveError> {
    let vals: Vec<&str> = raw.split(',').collect();
    ensure(
        vals.len() == n,
        section,
        "entrada com número errado de valores",
    )?;
    Ok(vals)
}

/// As seções conhecidas, **na ordem em que são aplicadas**. `STRUCTS` e `DECOR` consultam os
/// canteiros, por isso vêm depois de `PLOTS`; o resto é independente. Aplicar numa ordem fixa
/// (e não na ordem das linhas do arquivo) faz um save editado à mão, com as linhas trocadas,
/// carregar igual.
const SECTIONS: [&str; 14] = [
    "FAZ1", "TOOLS", "FISH", "INV", "NPCS", "ANIMALS", "PLOTS", "SKILLS", "MINE", "STRUCTS",
    "HOUSE", "COOK", "DECOR", "EGGS",
];

impl Game {
    /// Lê `data` num jogo **novo**; se qualquer parte for inválida, falha sem efeitos.
    ///
    /// É a única porta de leitura de saves (o 2D e o HD-2D a usam). Transação simples: o estado
    /// é montado num `Game::new()` descartável e só é devolvido se o texto inteiro passou por
    /// `validate_save` e pela leitura estrita de `apply_save`. Quem chama substitui o próprio jogo
    /// só no `Ok` — um save corrompido nunca deixa a partida atual pela metade.
    ///
    /// Nunca entra em pânico, para nenhuma entrada (teste
    /// `garbage_never_panics_and_always_returns_an_error`). Custo: o de `Game::new()` (gera os
    /// mapas) mais O(tamanho do texto + tiles da fazenda + tiles da mina).
    pub fn from_save(data: &str) -> Result<Game, SaveError> {
        validate_save(data)?;
        let mut game = Game::new();
        game.apply_save(data.trim_start_matches('\u{feff}'))?;
        Ok(game)
    }

    /// Serializa o estado persistente do jogo no texto `FAZ1` descrito no topo deste arquivo.
    ///
    /// Não muda o estado. O 2D a chama pela exportação `export_save`, a cada 20 s e quando a aba
    /// é escondida ou fechada; o HD-2D, pelo `SaveStore` (salvar, salvamento automático, fechar a
    /// janela). `export_save(import(x)) == x` para todo texto gerado aqui (teste
    /// `round_trip_restores_every_persistent_field`).
    ///
    /// O corpo (todas as linhas menos o cabeçalho) é escrito primeiro, para que o cabeçalho
    /// possa declarar o número total de linhas (o 16º campo, que denuncia arquivos cortados).
    ///
    /// `write!`/`writeln!` sobre uma `String` usam o trait `std::fmt::Write`, que devolve um
    /// `Result` por generalidade; escrever na memória nunca falha, então `let _ =` descarta o
    /// resultado. Custo: O(tiles da fazenda + tiles da mina) por chamada.
    pub fn export_save(&self) -> String {
        let g = self;
        // Capacidade inicial em bytes: evita realocações num save típico (a grade da mina
        // sozinha ocupa 2808 bytes).
        let mut body = String::with_capacity(16384);
        let _ = writeln!(
            body,
            "TOOLS|{}|{}|{}|{}|{}",
            g.tool_levels[0],
            g.tool_levels[1],
            g.tool_levels[2],
            g.tool_levels[3],
            g.tool_levels[4]
        );
        body.push_str("FISH");
        for c in g.fish_caught.iter() {
            let _ = write!(body, "|{}", c);
        }
        body.push('\n');
        body.push_str("INV");
        for s in g.inv.iter() {
            let _ = write!(body, "|{},{}", s.item, s.count);
        }
        body.push('\n');

        body.push_str("NPCS");
        for n in g.npcs.iter() {
            let _ = write!(
                body,
                "|{},{},{},{},{}",
                n.points,
                n.status as u8,
                n.heart_events_seen,
                n.talked_today as u8,
                n.gifted_today as u8
            );
        }
        body.push('\n');

        body.push_str("ANIMALS");
        for a in g.animals.iter() {
            let _ = write!(
                body,
                "|{},{},{},{},{}",
                a.kind as u8, a.affection, a.fed_today as u8, a.product_ready as u8, a.wool_days
            );
        }
        body.push('\n');

        // Lista esparsa: só os canteiros que diferem do padrão (`FarmPlot::default()`).
        body.push_str("PLOTS");
        for (idx, p) in g.farm_plots.iter().enumerate() {
            if p.tilled || p.has_crop || p.obstacle != obstacle::NONE {
                let _ = write!(
                    body,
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
        body.push('\n');

        // A XP de Mineração (`skill_xp[3]`) vai no fim da linha; ver o formato no topo.
        let _ = writeln!(
            body,
            "SKILLS|{}|{}|{}|{}|{}|{}",
            g.skill_xp[0],
            g.skill_xp[1],
            g.skill_xp[2],
            g.skill_points,
            g.skill_unlocks,
            g.skill_xp[3]
        );
        let _ = write!(
            body,
            "MINE|{}|{}|{}|{}|{}|",
            g.mine_floor, g.mine_deepest, g.mine_broken, g.mine_seed, g.mine_chests
        );
        // Grade da mina: `{:02X}` = id do tile em 2 dígitos hexadecimais maiúsculos; `{:X}` =
        // dano em 1 dígito (por isso o limite em 15).
        for (&tile, &damage) in g.mine_tiles.iter().zip(g.mine_damage.iter()) {
            let _ = write!(body, "{:02X}{:X}", tile, damage.min(15));
        }
        body.push('\n');
        body.push_str("STRUCTS");
        for structure in &g.structures {
            let _ = write!(body, "|{},{},{}", structure.x, structure.y, structure.kind);
        }
        body.push('\n');
        let _ = writeln!(body, "HOUSE|{}|{}", g.house_level, g.house_style);
        let _ = writeln!(
            body,
            "COOK|{}|{}|{}",
            g.recipe_unlocks,
            g.buff_kind,
            g.buff_minutes.ceil() as u32
        );
        body.push_str("DECOR");
        for decor in &g.decorations {
            let _ = write!(
                body,
                "|{},{},{},{}",
                decor.map as u8, decor.x, decor.y, decor.kind
            );
        }
        body.push('\n');
        body.push_str("EGGS");
        for (idx, &egg) in g.coop_eggs.iter().enumerate().filter(|(_, &e)| e > 0) {
            let _ = write!(body, "|{idx}:{egg}");
        }
        body.push('\n');

        // Cabeçalho, com o total de linhas (o corpo + o próprio cabeçalho) no fim.
        let lines = body.lines().count() + 1;
        // `married_to` vira o índice do pretendente ou -1 ("solteiro").
        let married = g.married_to.map(|v| v as i32).unwrap_or(-1);
        let mut out = String::with_capacity(body.len() + 128);
        let _ = writeln!(
            out,
            "FAZ1|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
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
            (g.px as i32) * 10000 + (g.py as i32),
            lines
        );
        out.push_str(&body);
        out
    }

    /// Aplica um save já aprovado por `validate_save` sobre um `Game::new()` (só `from_save`
    /// chama). Devolve o primeiro problema encontrado; nesse caso esta instância fica pela
    /// metade e é descartada por quem chamou.
    ///
    /// Algoritmo:
    ///
    /// 1. **separa** as linhas por etiqueta (`SECTIONS`); etiqueta repetida é erro, etiqueta
    ///    desconhecida é ignorada (uma versão futura pode acrescentar seções);
    /// 2. **aplica** as seções na ordem de `SECTIONS`, cada uma com a sua função `read_*`, que lê
    ///    cada campo estritamente (ver "Validação e compatibilidade" no topo do arquivo);
    /// 3. **confere** as regras que cruzam seções (casamento × status dos aldeões);
    /// 4. **ajusta** o que os saves antigos pedem: cenário novo sobre canteiro salvo vira grama, a
    ///    agenda dos aldeões é recalculada e a vara de pesca é dada a quem não tem.
    ///
    /// Custo: O(tamanho do texto + tiles da fazenda + tiles da mina).
    fn apply_save(&mut self, data: &str) -> Result<(), SaveError> {
        // Passo 1: uma linha por seção. `lines` aceita `\n` e `\r\n`.
        let mut found: [Option<Vec<&str>>; SECTIONS.len()] = Default::default();
        for line in data.lines() {
            let parts: Vec<&str> = line.split('|').collect();
            if let Some(i) = SECTIONS.iter().position(|s| *s == parts[0]) {
                ensure(found[i].is_none(), SECTIONS[i], "seção repetida")?;
                found[i] = Some(parts);
            }
        }
        // Passo 2: na ordem fixa. Cada função recebe os campos depois da etiqueta.
        let readers: [SectionReader; SECTIONS.len()] = [
            Game::read_header,
            Game::read_tools,
            Game::read_fish,
            Game::read_inventory,
            Game::read_villagers,
            Game::read_animals,
            Game::read_plots,
            Game::read_skills,
            Game::read_mine,
            Game::read_structures,
            Game::read_house,
            Game::read_cooking,
            Game::read_decorations,
            Game::read_eggs,
        ];
        for (parts, read) in found.iter().zip(readers) {
            if let Some(parts) = parts {
                read(self, &parts[1..])?;
            }
        }
        // Passo 3 e 4.
        self.check_marriage()?;
        self.finish_load();
        Ok(())
    }

    /// `FAZ1`: calendário, dinheiro, energia, regador, cocho, casamento, mapa e posição.
    ///
    /// Os 14 campos já são inteiros (conferido por `validate_save`); aqui cada um é lido no tipo
    /// do campo e conferido contra a regra do jogo. O 15º campo (número de linhas) foi usado por
    /// `validate_save` e é ignorado.
    fn read_header(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "FAZ1";
        ensure(f.len() >= HEADER_FIELDS, S, "cabeçalho incompleto")?;
        let day: u32 = num(f[0], S, "dia ilegível")?;
        ensure((1..=14).contains(&day), S, "dia fora de 1..=14")?;
        let season: u8 = num(f[1], S, "estação ilegível")?;
        ensure(season <= 3, S, "estação inexistente")?;
        let year: u32 = num(f[2], S, "ano ilegível")?;
        ensure(year >= 1, S, "ano zero")?;
        let weather: u8 = num(f[3], S, "clima ilegível")?;
        ensure(weather <= 2, S, "clima inexistente")?;
        // 360 = 06:00 (o dia começa) .. 1560 = 02:00 (o jogador desmaia).
        let minutes: u32 = num(f[4], S, "horário ilegível")?;
        ensure((360..=1560).contains(&minutes), S, "horário fora do dia")?;
        let energy: i32 = num(f[7], S, "energia ilegível")?;
        ensure(
            (0..=self.max_energy).contains(&energy),
            S,
            "energia fora de 0..=máximo",
        )?;
        let water: i32 = num(f[8], S, "cargas do regador ilegíveis")?;
        let max_water: i32 = num(f[9], S, "capacidade do regador ilegível")?;
        ensure(
            max_water >= 1 && (0..=max_water).contains(&water),
            S,
            "cargas do regador fora da capacidade",
        )?;
        // Índice do pretendente ou -1 (solteiro); a coerência com `NPCS` é conferida depois.
        let married: i32 = num(f[11], S, "casamento ilegível")?;
        ensure(
            married == -1 || (0..ROMANCE_COUNT as i32).contains(&married),
            S,
            "cônjuge inexistente",
        )?;
        let map: u8 = num(f[12], S, "mapa ilegível")?;
        ensure(map <= MapId::Mountain as u8, S, "mapa inexistente")?;
        let map = MapId::from_u8(map);
        // Posição empacotada `px · 10000 + py`, em pixels; precisa cair dentro do mapa.
        let packed: i32 = num(f[13], S, "posição ilegível")?;
        ensure(packed >= 0, S, "posição negativa")?;
        let (px, py) = (packed / 10000, packed % 10000);
        let (w, h) = self.map_dims(map);
        ensure(
            (px as usize) < w * 16 && (py as usize) < h * 16,
            S,
            "posição fora do mapa",
        )?;

        self.day = day;
        self.season = Season::from_u8(season);
        self.year = year;
        self.weather = Weather::from_u8(weather);
        self.minutes = minutes as f32;
        self.gold = num(f[5], S, "ouro ilegível")?;
        self.pending_shipping_gold = num(f[6], S, "ouro da caixa ilegível")?;
        self.energy = energy;
        self.water_charges = water;
        self.max_water = max_water;
        self.trough_feed = num(f[10], S, "ração do cocho ilegível")?;
        self.married_to = (married >= 0).then_some(married as usize);
        self.map = map;
        self.px = px as f32;
        self.py = py as f32;
        Ok(())
    }

    /// `TOOLS`: nível de cada ferramenta de lavoura, 1 (normal) a 5 (mithril). Um nível 0 daria
    /// custo de melhoria 0 na ferraria (AUD-04).
    fn read_tools(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "TOOLS";
        ensure(f.len() >= 5, S, "faltam ferramentas")?;
        for (i, field) in f.iter().take(5).enumerate() {
            let level: u8 = num(field, S, "nível ilegível")?;
            ensure((1..=5).contains(&level), S, "nível fora de 1..=5")?;
            self.tool_levels[i] = level;
        }
        Ok(())
    }

    /// `FISH`: contagem de capturas por espécie. Lista mais curta preenche só o começo (saves
    /// de quando havia menos peixes); mais longa é erro.
    fn read_fish(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "FISH";
        ensure(f.len() <= FISH_COUNT, S, "mais espécies que o jogo tem")?;
        for (i, field) in f.iter().enumerate() {
            self.fish_caught[i] = num(field, S, "contagem ilegível")?;
        }
        Ok(())
    }

    /// `INV`: os espaços da mochila, em ordem. Cada id precisa existir (`item_exists`), um espaço
    /// vazio tem quantidade 0 e um ocupado tem pelo menos 1.
    fn read_inventory(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "INV";
        ensure(f.len() <= INV_SIZE, S, "mais espaços que a mochila tem")?;
        for (i, raw) in f.iter().enumerate() {
            let v = subfields(raw, 2, S)?;
            let item: u16 = num(v[0], S, "id de item ilegível")?;
            let count: u16 = num(v[1], S, "quantidade ilegível")?;
            ensure(
                item == ITEM_NONE || item_exists(item),
                S,
                "item inexistente",
            )?;
            ensure(
                (item == ITEM_NONE) == (count == 0),
                S,
                "quantidade incoerente com o espaço",
            )?;
            self.inv[i] = InvSlot { item, count };
        }
        Ok(())
    }

    /// `NPCS`: amizade e relação com cada aldeão, na ordem de `NPCS`.
    ///
    /// Namoro e casamento só com pretendentes (`NpcDef::romanceable`). A coerência entre
    /// `Married` e o cônjuge do cabeçalho é conferida depois, em `check_marriage`.
    fn read_villagers(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "NPCS";
        ensure(f.len() <= NPC_COUNT, S, "mais aldeões que o jogo tem")?;
        for (i, raw) in f.iter().enumerate() {
            let v = subfields(raw, 5, S)?;
            let points: u16 = num(v[0], S, "amizade ilegível")?;
            ensure(points <= 1000, S, "amizade acima de 10 corações")?;
            let status = match num::<u8>(v[1], S, "relação ilegível")? {
                0 => crate::npcs::RelationStatus::Single,
                1 => crate::npcs::RelationStatus::Dating,
                2 => crate::npcs::RelationStatus::Married,
                _ => return Err(corrupt(S, "relação inexistente")),
            };
            ensure(
                status == crate::npcs::RelationStatus::Single || crate::npcs::NPCS[i].romanceable,
                S,
                "romance com quem não é pretendente",
            )?;
            let npc = &mut self.npcs[i];
            npc.points = points;
            npc.status = status;
            npc.heart_events_seen = num(v[2], S, "eventos ilegíveis")?;
            npc.talked_today = flag(v[3], S, "conversa do dia ilegível")?;
            npc.gifted_today = flag(v[4], S, "presente do dia ilegível")?;
        }
        Ok(())
    }

    /// `ANIMALS`: um animal por entrada (no máximo `ANIMAL_CAPACITY`).
    ///
    /// Nomes e posições não são gravados: os nomes são refeitos com o mesmo rodízio por espécie
    /// usado na compra (`animal_name`), então "Cocó" continua "Cocó" depois de carregar; as
    /// posições espalham os animais pelo pasto (x de 29 a 37 tiles, y de 8,5 a 11,5 tiles).
    fn read_animals(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "ANIMALS";
        ensure(
            f.len() <= ANIMAL_CAPACITY,
            S,
            "mais animais que o pasto comporta",
        )?;
        self.animals.clear();
        // Quantos animais de cada espécie já foram lidos (índice = `AnimalKind as u8`).
        let mut per_kind = [0usize; 3];
        for (ai, raw) in f.iter().enumerate() {
            let v = subfields(raw, 5, S)?;
            let kind = match num::<u8>(v[0], S, "espécie ilegível")? {
                0 => AnimalKind::Chicken,
                1 => AnimalKind::Cow,
                2 => AnimalKind::Sheep,
                _ => return Err(corrupt(S, "espécie inexistente")),
            };
            let affection: u16 = num(v[1], S, "afeição ilegível")?;
            ensure(affection <= 500, S, "afeição acima de 5 corações")?;
            let kind_idx = kind as usize;
            let name = animal_name(kind, per_kind[kind_idx]);
            per_kind[kind_idx] += 1;
            self.animals.push(Animal {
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
                fed_today: flag(v[2], S, "alimentado ilegível")?,
                petted_today: false,
                product_ready: flag(v[3], S, "produto pronto ilegível")?,
                wool_days: num(v[4], S, "dias da lã ilegíveis")?,
                affection,
                emote_timer: 0.0,
                emote_kind: 0,
            });
        }
        Ok(())
    }

    /// `PLOTS`: lista esparsa `índice:arado,regado,tem_cultura,cultura,dias,maduro,obstáculo`.
    ///
    /// Começa de canteiros vazios e aplica só os gravados. Regras: índice dentro da fazenda e
    /// não repetido; uma cultura existente se `tem_cultura`; maduro só com cultura; obstáculo
    /// entre `obstacle::NONE` e `obstacle::EGG`.
    fn read_plots(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "PLOTS";
        self.farm_plots.fill(FarmPlot::default());
        // Quais canteiros já foram lidos, para recusar índices repetidos.
        let mut seen = vec![false; self.farm_plots.len()];
        for raw in f {
            let (idx, rest) = raw
                .split_once(':')
                .ok_or(corrupt(S, "canteiro sem índice"))?;
            let idx: usize = num(idx, S, "índice ilegível")?;
            ensure(idx < self.farm_plots.len(), S, "canteiro fora da fazenda")?;
            ensure(!seen[idx], S, "canteiro repetido")?;
            seen[idx] = true;
            let v = subfields(rest, 7, S)?;
            let plot = FarmPlot {
                tilled: flag(v[0], S, "arado ilegível")?,
                watered: flag(v[1], S, "regado ilegível")?,
                has_crop: flag(v[2], S, "cultura ilegível")?,
                crop: num(v[3], S, "cultura ilegível")?,
                days_grown: num(v[4], S, "dias de crescimento ilegíveis")?,
                harvest_ready: flag(v[5], S, "maduro ilegível")?,
                obstacle: num(v[6], S, "obstáculo ilegível")?,
            };
            ensure(
                !plot.has_crop || CropKind::from_u8(plot.crop).is_some(),
                S,
                "cultura inexistente",
            )?;
            ensure(
                !plot.harvest_ready || plot.has_crop,
                S,
                "maduro sem cultura",
            )?;
            ensure(plot.obstacle <= obstacle::EGG, S, "obstáculo inexistente")?;
            self.farm_plots[idx] = plot;
        }
        Ok(())
    }

    /// `SKILLS`: XP de Cultivo, Pesca e Culinária, pontos livres, nós e, opcional no fim, a XP de
    /// Mineração (linhas de 5 campos, anteriores à mineração, continuam válidas).
    ///
    /// Compatibilidade: XP acima do nível 10, pontos acima de 36 (4 habilidades × 9 níveis) e
    /// bits de nós inexistentes são **limitados**, não recusados — são números que versões
    /// antigas do balanceamento podiam produzir, e limitá-los não perde nada do jogador.
    fn read_skills(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "SKILLS";
        ensure(f.len() >= 5, S, "faltam campos de habilidade")?;
        let cap = xp_for_level(10);
        // As 3 primeiras XPs (Cultivo, Pesca, Culinária) vêm nos 3 primeiros campos.
        for (xp, raw) in self.skill_xp.iter_mut().zip(f).take(3) {
            *xp = num::<u32>(raw, S, "XP ilegível")?.min(cap);
        }
        self.skill_xp[3] = match f.get(5) {
            Some(v) => num::<u32>(v, S, "XP de Mineração ilegível")?.min(cap),
            None => 0,
        };
        self.skill_points = num::<u16>(f[3], S, "pontos ilegíveis")?.min(36);
        self.skill_unlocks = num::<u16>(f[4], S, "nós ilegíveis")? & ((1 << NODES.len()) - 1);
        Ok(())
    }

    /// `MINE`: andar, mais fundo, rochas quebradas, semente, baús abertos e a grade do andar.
    ///
    /// Linhas com menos de 6 campos (saves de antes da grade) só deixam a mina no padrão. A grade,
    /// quando presente, precisa ter exatamente 3 dígitos hexadecimais por tile; ela é lida **em
    /// bytes** (`u8::is_ascii_hexdigit` e conta direta), o que elimina o pânico do AUD-01: o
    /// código antigo fatiava uma `&str` (`&piece[..2]`) e um caractere multibyte (`é`) no meio do
    /// corte derrubava o jogo. Um baú (`CHEST`) só vale num andar de marco (múltiplo de 10) cujo
    /// baú ainda não foi aberto (AUD-02).
    fn read_mine(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "MINE";
        if f.len() < 6 {
            return Ok(());
        }
        let floor: u16 = num(f[0], S, "andar ilegível")?;
        ensure(
            (1..=MINE_FLOORS).contains(&floor),
            S,
            "andar fora de 1..=100",
        )?;
        let deepest: u16 = num(f[1], S, "andar mais fundo ilegível")?;
        ensure(
            (floor..=MINE_FLOORS).contains(&deepest),
            S,
            "andar mais fundo acima do atual",
        )?;
        self.mine_floor = floor;
        self.mine_deepest = deepest;
        self.mine_broken = num(f[2], S, "rochas quebradas ilegíveis")?;
        self.mine_seed = num(f[3], S, "semente ilegível")?;
        // 10 bits: um por baú de marco (andares 10, 20, ..., 100).
        self.mine_chests = num::<u16>(f[4], S, "baús ilegíveis")? & 0x03ff;
        // Gera o andar pela semente; a grade salva, se presente, sobrescreve.
        self.generate_mine_floor();
        let raw = f[5].trim().as_bytes();
        if raw.is_empty() {
            return Ok(());
        }
        ensure(
            raw.len() == MINE_W * MINE_H * 3,
            S,
            "grade com tamanho errado",
        )?;
        ensure(
            raw.iter().all(u8::is_ascii_hexdigit),
            S,
            "grade com caractere inválido",
        )?;
        // Valor de um dígito hexadecimal ASCII (já conferido acima).
        let hex = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8;
        let milestone_open =
            floor.is_multiple_of(10) && self.mine_chests & (1 << (floor / 10 - 1)) == 0;
        // `as_chunks::<3>` corta a grade em blocos `[u8; 3]` (o tamanho exato já foi conferido,
        // então não sobra resto); o tamanho fixo dispensa a checagem de limites de `chunk[i]`.
        let (cells, _) = raw.as_chunks::<3>();
        for (idx, chunk) in cells.iter().enumerate() {
            let tile = hex(chunk[0]) * 16 + hex(chunk[1]);
            let damage = hex(chunk[2]);
            // Só ids de tile da mina e dano até 3, a maior resistência de uma rocha.
            ensure(
                (tiles::CAVE_FLOOR..=tiles::MUSHROOM).contains(&tile),
                S,
                "tile que não é da mina",
            )?;
            ensure(damage <= 3, S, "dano acima da resistência")?;
            ensure(
                tile != tiles::CHEST || milestone_open,
                S,
                "baú fora de um andar de marco",
            )?;
            self.mine_tiles[idx] = tile;
            self.mine_damage[idx] = damage;
        }
        Ok(())
    }

    /// `STRUCTS`: espantalhos e irrigadores colocados na fazenda (no máximo 64, o limite de
    /// `place_structure`).
    ///
    /// Tipo inválido ou posição fora da fazenda é erro. Uma estrutura válida num lugar onde hoje
    /// não pode ficar (no pasto, ou sobre um canteiro/cenário) não é descartada: o item volta
    /// para a mochila (compatibilidade com saves de antes dessas regras; AUD-04).
    fn read_structures(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "STRUCTS";
        ensure(f.len() <= 64, S, "mais de 64 estruturas")?;
        self.structures.clear();
        for raw in f {
            let v = subfields(raw, 3, S)?;
            let x: u8 = num(v[0], S, "x ilegível")?;
            let y: u8 = num(v[1], S, "y ilegível")?;
            let kind: u8 = num(v[2], S, "tipo ilegível")?;
            ensure(kind <= 2, S, "tipo de estrutura inexistente")?;
            ensure(
                x >= 1 && y >= 1 && (x as usize) < FARM_W - 1 && (y as usize) < FARM_H - 1,
                S,
                "estrutura fora da fazenda",
            )?;
            let idx = y as usize * FARM_W + x as usize;
            let plot = self.farm_plots[idx];
            let free = self.farm_tiles[idx] == tiles::GRASS
                && !plot.tilled
                && !plot.has_crop
                && plot.obstacle == obstacle::NONE;
            if free && !in_pasture(x as i32, y as i32) {
                self.farm_tiles[idx] = tiles::SCARECROW + kind;
                self.structures.push(PlacedStructure { x, y, kind });
            } else {
                self.add_item(ITEM_SCARECROW + kind as u16, 1);
            }
        }
        Ok(())
    }

    /// `HOUSE`: nível (0..=2) e estilo (0..=2) da casa.
    fn read_house(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "HOUSE";
        ensure(f.len() >= 2, S, "faltam campos da casa")?;
        let level: u8 = num(f[0], S, "nível ilegível")?;
        let style: u8 = num(f[1], S, "estilo ilegível")?;
        ensure(level <= 2 && style <= 2, S, "nível ou estilo inexistente")?;
        self.house_level = level;
        self.house_style = style;
        Ok(())
    }

    /// `COOK`: receitas aprendidas, bônus de comida e minutos restantes.
    ///
    /// Bits de receitas inexistentes são descartados e a duração é limitada a 360 minutos (6 h
    /// de jogo), como antes; sem duração, não há bônus.
    fn read_cooking(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "COOK";
        ensure(f.len() >= 3, S, "faltam campos da cozinha")?;
        self.recipe_unlocks =
            num::<u16>(f[0], S, "receitas ilegíveis")? & ((1 << COOKING_RECIPES.len()) - 1);
        let buff: u8 = num(f[1], S, "bônus ilegível")?;
        ensure(buff <= BUFF_MINING, S, "bônus inexistente")?;
        self.buff_kind = buff;
        self.buff_minutes = num::<u32>(f[2], S, "duração ilegível")?.min(360) as f32;
        if self.buff_minutes == 0.0 {
            self.buff_kind = BUFF_NONE;
        }
        Ok(())
    }

    /// `DECOR`: decorações `mapa,x,y,tipo` (no máximo 160, o limite de `place_decoration`).
    ///
    /// Caminho e cerca (tipos 0–1) só na fazenda; tapete, mesa, vaso e luminária (2–5) só na
    /// casa. Mapa, tipo ou posição fora das regras de `place_decoration` é erro. Na casa, se o
    /// chão daquele ponto não é mais assoalho (a planta mudou entre versões), a decoração vai para
    /// o primeiro assoalho livre (linhas 3..=9, colunas 3..=13); sem nenhum, volta para a mochila.
    /// Na fazenda, uma decoração sobre um canteiro ocupado também volta para a mochila.
    fn read_decorations(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "DECOR";
        ensure(f.len() <= 160, S, "mais de 160 decorações")?;
        for raw in f {
            let v = subfields(raw, 4, S)?;
            let map: u8 = num(v[0], S, "mapa ilegível")?;
            let (mut x, mut y): (usize, usize) =
                (num(v[1], S, "x ilegível")?, num(v[2], S, "y ilegível")?);
            let kind: u8 = num(v[3], S, "tipo ilegível")?;
            // Mapa, dimensões e o tile de chão esperado.
            let (map, w, h, base) = match (map, kind) {
                (0, 0..=1) => (MapId::Farm, FARM_W, FARM_H, tiles::GRASS),
                (2, 2..=5) => (MapId::Farmhouse, INDOOR_W, INDOOR_H, tiles::WOOD_FLOOR),
                _ => return Err(corrupt(S, "decoração no mapa errado ou inexistente")),
            };
            // Os limites de `place_decoration`: fora da borda e das duas últimas linhas.
            ensure(
                x >= 1 && y >= 1 && x < w - 1 && y < h - 2,
                S,
                "decoração fora do mapa",
            )?;
            let item = ITEM_STONE_PATH + kind as u16;
            if map == MapId::Farmhouse && self.get_tile(map, x as i32, y as i32) != base {
                match (3..=9)
                    .flat_map(|row| (3..=13).map(move |col| (col, row)))
                    .find(|&(col, row)| self.get_tile(map, col, row) == base)
                {
                    Some((nx, ny)) => (x, y) = (nx as usize, ny as usize),
                    None => {
                        self.add_item(item, 1);
                        continue;
                    }
                }
            }
            if map == MapId::Farm {
                let plot = self.farm_plots[y * FARM_W + x];
                let occupied = self.get_tile(map, x as i32, y as i32) != base
                    || plot.tilled
                    || plot.has_crop
                    || plot.obstacle != obstacle::NONE;
                if occupied {
                    self.add_item(item, 1);
                    continue;
                }
                self.farm_tiles[y * FARM_W + x] = tiles::DECOR_PATH + kind;
            } else {
                self.indoor_tiles[0][y * INDOOR_W + x] = tiles::DECOR_PATH + kind;
            }
            self.decorations.push(PlacedDecoration {
                map,
                x: x as u8,
                y: y as u8,
                kind,
            });
        }
        Ok(())
    }

    /// `EGGS`: ovos no chão do galinheiro, `índice:tipo` (1 ovo, 2 ovo dourado).
    fn read_eggs(&mut self, f: &[&str]) -> Result<(), SaveError> {
        const S: &str = "EGGS";
        // A lista é esparsa: o que não está nela é ninho vazio (inclusive os ovos iniciais que
        // `Game::new` põe e que o jogador já recolheu).
        self.coop_eggs.fill(0);
        for raw in f {
            let (idx, kind) = raw.split_once(':').ok_or(corrupt(S, "ovo sem índice"))?;
            let idx: usize = num(idx, S, "índice ilegível")?;
            let kind: u8 = num(kind, S, "tipo ilegível")?;
            ensure(idx < self.coop_eggs.len(), S, "ovo fora do galinheiro")?;
            ensure((1..=2).contains(&kind), S, "tipo de ovo inexistente")?;
            self.coop_eggs[idx] = kind;
        }
        Ok(())
    }

    /// Confere que o cônjuge do cabeçalho e os status `Married` de `NPCS` contam a mesma
    /// história: no máximo um aldeão casado, e ele é o `married_to`.
    ///
    /// Reparo (não erro): cônjuge com status `Dating` volta a `Married`. É o estado que o
    /// AUD-08 (dar o Buquê ao cônjuge rebaixava o casamento) deixou em saves reais; recusá-los
    /// tiraria a fazenda do jogador por um defeito do próprio jogo.
    fn check_marriage(&mut self) -> Result<(), SaveError> {
        use crate::npcs::RelationStatus;
        const S: &str = "NPCS";
        if let Some(spouse) = self.married_to {
            if self.npcs[spouse].status == RelationStatus::Dating {
                self.npcs[spouse].status = RelationStatus::Married;
            }
        }
        for (i, npc) in self.npcs.iter().enumerate() {
            let married = npc.status == RelationStatus::Married;
            ensure(
                married == (self.married_to == Some(i)),
                S,
                "casamento diferente do cabeçalho",
            )?;
        }
        Ok(())
    }

    /// Ajustes finais de qualquer carregamento (passo 4 de `apply_save`).
    ///
    /// * cenário novo (árvore, arbusto, feno, banco, toras, espantalho) que caiu sobre um canteiro
    ///   salvo vira grama, para não esconder a cultura ou o obstáculo de saves antigos;
    /// * os aldeões vão para onde a agenda manda na hora carregada;
    /// * saves de antes da pesca ganham a vara (se couber na mochila; ela é de graça, então
    ///   não caber não perde nada) e o aviso de carregamento.
    fn finish_load(&mut self) {
        for idx in 0..self.farm_tiles.len() {
            let plot = &self.farm_plots[idx];
            if matches!(
                self.farm_tiles[idx],
                tiles::TREE
                    | tiles::BERRY_BUSH
                    | tiles::HAY_BALE
                    | tiles::BENCH
                    | tiles::LOG_PILE
                    | tiles::SCARECROW
            ) && (plot.tilled || plot.has_crop || plot.obstacle != obstacle::NONE)
            {
                self.farm_tiles[idx] = tiles::GRASS;
            }
        }
        self.update_npc_schedules();
        if !self.inv.iter().any(|s| s.item == ITEM_FISHING_ROD)
            && self.add_item(ITEM_FISHING_ROD, 1)
        {
            self.show_toast("🎣 Vara de Pesca adicionada à sua mochila!");
        } else {
            self.show_toast("Progresso carregado com sucesso! 💾");
        }
    }
}

/// Se o tile `(tx, ty)` da fazenda é pasto, onde `place_structure` não deixa instalar nada
/// (colunas 26..=40, linhas 3..=13). Compartilhada com a leitura do save para que as duas
/// apliquem a mesma regra.
pub(crate) fn in_pasture(tx: i32, ty: i32) -> bool {
    (26..=40).contains(&tx) && (3..=13).contains(&ty)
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
        g.coop_eggs.fill(0);
        g.coop_eggs[3 * INDOOR_W + 4] = 2;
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
        assert_eq!(back.coop_eggs, g.coop_eggs, "ovos do galinheiro (AUD-04)");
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

    /// Um save "rico" (dinheiro, mochila, canteiros, animais, mina num andar de marco) usado
    /// como base pelos testes de corrupção: quanto mais seções preenchidas, mais caminhos de
    /// leitura cada mutação exercita.
    fn rich_save() -> String {
        let mut g = Game::new();
        g.gold = 50_000;
        g.shop_buy_animal(0);
        g.shop_buy_animal(1);
        g.add_item(ITEM_STONE_PATH, 3);
        g.farm_plots[12 * FARM_W + 6] = FarmPlot {
            tilled: true,
            watered: false,
            has_crop: true,
            crop: 5,
            days_grown: 3,
            harvest_ready: true,
            obstacle: 0,
        };
        g.enter_mine_floor(20);
        g.px = 10.0 * 16.0;
        g.py = 8.0 * 16.0;
        g.export_save()
    }

    /// Troca o campo `field` (0 = etiqueta) da linha que começa com `tag` por `value`.
    fn with_field(save: &str, tag: &str, field: usize, value: &str) -> String {
        save.lines()
            .map(|line| {
                if line.split('|').next() == Some(tag) {
                    let mut parts: Vec<String> = line.split('|').map(String::from).collect();
                    parts[field] = value.to_string();
                    parts.join("|")
                } else {
                    line.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    /// AUD-01, o caso original: um caractere multibyte (`é`, 2 bytes em UTF-8) no meio da grade
    /// da mina fazia `&piece[..2]` cortar no meio do caractere e entrar em pânico. Agora a grade
    /// é lida em bytes e o save é recusado com a seção certa.
    #[test]
    fn multibyte_character_in_the_mine_grid_is_an_error_not_a_panic() {
        let save = rich_save();
        let mine = save.lines().find(|l| l.starts_with("MINE|")).unwrap();
        let grid = mine.rsplit('|').next().unwrap();
        // Mesmo número de bytes (2808), com "aé" (3 bytes) no lugar do primeiro tile.
        let bad_grid = format!("aé{}", &grid[3..]);
        assert_eq!(bad_grid.len(), grid.len());
        let bad = save.replace(grid, &bad_grid);
        assert_eq!(
            Game::from_save(&bad).err(),
            Some(SaveError::Corrupt {
                section: "MINE",
                detail: "grade com caractere inválido"
            })
        );
    }

    /// Nenhuma entrada derruba a leitura: o save cortado em vários pontos e centenas de
    /// mutações aleatórias (bytes trocados, caracteres multibyte, dígitos inflados, separadores
    /// a mais) sempre devolvem `Ok` ou `Err`, nunca pânico. Um corte no meio de qualquer linha
    /// depois do cabeçalho nunca é aceito como save inteiro.
    #[test]
    fn garbage_never_panics_and_always_returns_an_error() {
        let save = rich_save();
        let header_end = save.find('\n').unwrap();
        // Cortes a cada 41 bytes (e no fim de cada linha): o resultado nunca é aceito.
        let cuts = (header_end + 1..save.len() - 1)
            .step_by(41)
            .chain(save.match_indices('\n').map(|(i, _)| i + 1))
            .filter(|&i| i > header_end && i < save.len() && save.is_char_boundary(i));
        for cut in cuts {
            assert!(
                Game::from_save(&save[..cut]).is_err(),
                "corte em {cut} foi aceito"
            );
        }
        // Mutações pseudoaleatórias e reprodutíveis (LCG de Numerical Recipes).
        let mut seed: u32 = 0x5EED_2026;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 8
        };
        let junk = [
            "é",
            "ç",
            "😀",
            "|",
            ",",
            ":",
            "-1",
            "99999999999",
            "\u{feff}",
            "\r",
            "\n",
            "x",
            "",
            "0",
        ];
        for _ in 0..400 {
            let mut text: Vec<char> = save.chars().collect();
            for _ in 0..1 + next() % 3 {
                let at = next() as usize % text.len();
                let piece = junk[next() as usize % junk.len()];
                let take = (next() % 4) as usize;
                text.splice(at..(at + take).min(text.len()), piece.chars());
            }
            let text: String = text.into_iter().collect();
            let _ = Game::from_save(&text);
        }
    }

    /// Cada problema é recusado com a seção onde está, sem aplicar nada.
    #[test]
    fn each_kind_of_corruption_names_its_section() {
        let save = rich_save();
        let cases: [(&str, usize, &str, &str); 12] = [
            ("FAZ1", 1, "0", "FAZ1"),                    // dia 0
            ("FAZ1", 13, "11", "FAZ1"),                  // mapa 11 não existe
            ("FAZ1", 14, "9999999", "FAZ1"),             // posição fora do mapa
            ("FAZ1", 8, "151", "FAZ1"),                  // energia acima do máximo
            ("TOOLS", 2, "0", "TOOLS"),                  // nível 0 (AUD-04)
            ("INV", 1, "999,1", "INV"),                  // item inexistente
            ("INV", 1, "0,5", "INV"),                    // quantidade num espaço vazio
            ("NPCS", 6, "100,1,0,0,0", "NPCS"),          // namoro com quem não é pretendente
            ("ANIMALS", 1, "7,100,1,1,0", "ANIMALS"),    // espécie inexistente
            ("PLOTS", 1, "9999:1,0,0,0,0,0,0", "PLOTS"), // canteiro fora da fazenda
            ("STRUCTS", 0, "STRUCTS|0,0,9", "STRUCTS"),  // tipo inexistente
            ("HOUSE", 1, "7", "HOUSE"),
        ];
        for (tag, field, value, section) in cases {
            let bad = with_field(&save, tag, field, value);
            match Game::from_save(&bad) {
                Err(SaveError::Corrupt { section: s, .. }) => {
                    assert_eq!(s, section, "{tag}[{field}] = {value}")
                }
                other => panic!(
                    "{tag}[{field}] = {value}: esperava Corrupt, veio {:?}",
                    other.err()
                ),
            }
        }
        // Seção repetida e cultura inexistente.
        let twice = format!("{save}HOUSE|0|0\n");
        assert!(matches!(
            Game::from_save(&twice),
            Err(SaveError::Corrupt {
                section: "HOUSE",
                ..
            })
        ));
        let crop = with_field(&save, "PLOTS", 1, "10:1,0,1,99,0,0,0");
        assert!(matches!(
            Game::from_save(&crop),
            Err(SaveError::Corrupt {
                section: "PLOTS",
                ..
            })
        ));
    }

    /// AUD-02: um baú na grade de um andar que não é de marco é recusado na leitura (antes,
    /// abri-lo calculava `andar / 10 - 1` com andar < 10 e estourava).
    #[test]
    fn a_chest_outside_a_milestone_floor_is_rejected() {
        let mut g = Game::new();
        g.enter_mine_floor(3);
        g.mine_tiles[5 * MINE_W + 5] = tiles::CHEST;
        g.px = 10.0 * 16.0;
        g.py = 8.0 * 16.0;
        assert!(matches!(
            Game::from_save(&g.export_save()),
            Err(SaveError::Corrupt {
                section: "MINE",
                ..
            })
        ));
    }

    /// Versão desconhecida e arquivo cortado exatamente numa quebra de linha têm erros próprios;
    /// um save antigo, sem o campo de linhas no cabeçalho, continua abrindo.
    #[test]
    fn version_truncation_and_old_headers() {
        let save = rich_save();
        assert_eq!(
            validate_save(&save.replacen("FAZ1|", "FAZ2|", 1)),
            Err(SaveError::UnsupportedVersion)
        );
        let lines: Vec<&str> = save.lines().collect();
        let cut = lines[..lines.len() - 2].join("\n");
        assert_eq!(Game::from_save(&cut).err(), Some(SaveError::Truncated));
        // Cabeçalho de 15 campos (antes deste campo existir): aceito, e também sem `DECOR`.
        let mut header: Vec<&str> = lines[0].split('|').collect();
        header.pop();
        let old = std::iter::once(header.join("|"))
            .chain(lines[1..lines.len() - 1].iter().map(|l| l.to_string()))
            .collect::<Vec<_>>()
            .join("\n");
        let back = Game::from_save(&old).expect("save antigo");
        assert_eq!(back.gold, Game::from_save(&save).unwrap().gold);
    }

    /// Reparos que preservam o jogo do jogador em vez de recusar o save: o cônjuge rebaixado a
    /// namoro pelo AUD-08 volta a casado, e uma estrutura que hoje não pode ficar onde estava
    /// (no pasto) volta para a mochila em vez de sumir.
    #[test]
    fn repairs_keep_the_players_things() {
        let mut g = Game::new();
        g.married_to = Some(1);
        g.npcs[1].status = crate::npcs::RelationStatus::Dating;
        g.structures.push(PlacedStructure {
            x: 30,
            y: 5,
            kind: 1,
        });
        let back = Game::from_save(&g.export_save()).unwrap();
        assert!(back.npcs[1].status == crate::npcs::RelationStatus::Married);
        assert!(back.structures.is_empty());
        assert_eq!(back.item_count(ITEM_SPRINKLER), 1);
        // Dois casados, ou casado sem cônjuge no cabeçalho, é corrupção.
        let mut g = Game::new();
        g.npcs[2].status = crate::npcs::RelationStatus::Married;
        assert!(Game::from_save(&g.export_save()).is_err());
    }
}

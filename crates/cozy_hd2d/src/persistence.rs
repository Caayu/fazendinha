//! Espaços de save de verdade do app HD-2D.
//!
//! * Três espaços (*slots*), cada um com um save `FAZ1` produzido por `Game::export_save` na
//!   própria instância de `Game` que o Bevy está rodando (nunca uma global nem uma cópia).
//! * Desktop: arquivos de texto na pasta de dados do usuário
//!   (`%APPDATA%\FazendinhaValeVerde\hd2d` no Windows), gravados num arquivo temporário e depois
//!   renomeados por cima do definitivo, com a versão anterior guardada como `.bak` e usada
//!   automaticamente quando o arquivo atual está ilegível.
//! * Navegador: `localStorage` no espaço de nomes próprio `fazendinha_hd2d_v1:`, então os saves
//!   do jogo 2D nunca são tocados. Saves do 2D só são copiados para cá quando o jogador pede.
//! * Testes e automação usam `SaveStore::memory` ou `--save-dir` (nunca os saves do jogador).
//!
//! **Organização.** Abaixo de tudo há um armazenamento chave/valor de texto (`Backend`: memória,
//! arquivos ou `localStorage`). Sobre ele, `SaveStore` mantém um **índice** (chave `index`) com
//! os perfis (id, nome, espaço, data do último save) e o perfil ativo, e um save por perfil
//! (chave `save_<id>`). Toda gravação com cópia de segurança gera também `<chave>.bak`.
//!
//! ```text
//! chave           desktop (pasta de saves)     navegador (localStorage)
//! index           index.txt   (+ index.bak)    fazendinha_hd2d_v1:index      (+ .bak)
//! save_<id>       save_<id>.txt (+ .bak)        fazendinha_hd2d_v1:save_<id>  (+ .bak)
//! ```
//!
//! Formato do índice (texto, uma linha por perfil):
//!
//! ```text
//! HD2D-SLOTS 1
//! active <id do perfil ativo, ou ->
//! <espaço>|<id>|<updated_at em ms>|<nome>
//! ```
//!
//! Onde fica na arquitetura: apresentação/plataforma. O formato `FAZ1` em si é do núcleo
//! (`src/save.rs`); este módulo só decide onde e como guardar o texto. Quem chama: as telas de
//! título e pausa e o autosave (`ui/screens.rs`), `main.rs` e a jornada. Ordem de leitura
//! sugerida: `Backend` → `Index` → `SaveStore` (`open`, `create`, `save`, `load`, `remove`) →
//! importação/exportação → gravação de saída do navegador (`stage_exit_save`).

use bevy::prelude::*;
use fazendinha_wasm::{save::validate_save, world::Game};

/// Número de espaços de save (0, 1 e 2).
pub const SLOT_LIMIT: usize = 3;
/// Tamanho máximo do nome de uma fazenda, em caracteres (`char`s), depois da limpeza.
pub const NAME_MAX: usize = 24;
/// Chave do índice de perfis no `Backend`.
const INDEX_KEY: &str = "index";
/// Primeira linha obrigatória do índice: identifica o formato e a versão (1).
const INDEX_HEADER: &str = "HD2D-SLOTS 1";

/// Um perfil (uma fazenda) ocupando um espaço de save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// Identificador estável (`s<ms em hexadecimal>_<contador>`, só ASCII alfanumérico e `_`),
    /// usado nas chaves de armazenamento.
    pub id: String,
    /// Nome escolhido pelo jogador, já limpo por `clean_name`; único sem diferenciar
    /// maiúsculas.
    pub name: String,
    /// Milissegundos desde a época Unix do último save bem-sucedido (0 = nunca salvo).
    pub updated_at: u64,
    /// Espaço ocupado, `0..SLOT_LIMIT`.
    pub slot: usize,
}

/// O que a lista de espaços mostra de um save sem carregá-lo no jogo em andamento.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveSummary {
    /// Dia do calendário do jogo (`Game::day`).
    pub day: u32,
    /// Nome da estação ("Primavera", "Verão"...).
    pub season: &'static str,
    /// Ano.
    pub year: u32,
    /// Ouro do jogador.
    pub gold: u32,
    /// Nome do mapa em que o jogador estava.
    pub map: &'static str,
}

/// Tudo o que a tela de espaços precisa saber de um espaço ocupado.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotInfo {
    /// O perfil do espaço.
    pub profile: Profile,
    /// Existe um save gravado (um perfil recém-criado ainda não tem).
    pub has_save: bool,
    /// Resumo do save, se ele existe e pôde ser lido.
    pub summary: Option<SaveSummary>,
    /// Nem o save nem a cópia anterior (`.bak`) podem ser lidos: "Jogar" fica desabilitado e o
    /// jogador decide se apaga ou exporta o arquivo (o jogo nunca apaga sozinho).
    pub corrupt: bool,
    /// O save atual está danificado, mas a cópia anterior é válida: o resumo e "Jogar" usam a
    /// cópia anterior (é o que `load` abre).
    pub from_backup: bool,
    /// Por que o save atual não pôde ser lido (`SaveError::message`), para a tela de espaços
    /// mostrar; `None` quando ele está bom.
    pub problem: Option<String>,
}

/// O índice de perfis em memória (ver o formato no topo do módulo).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Index {
    /// Id do perfil ativo (o que o autosave grava), se houver.
    active: Option<String>,
    /// Perfis, no máximo um por espaço e um por id.
    profiles: Vec<Profile>,
}

impl Index {
    /// Versão de teste de `parse_checked`: texto inválido vira um índice vazio.
    #[cfg(test)]
    fn parse(text: &str) -> Self {
        Self::parse_checked(text).unwrap_or_default()
    }

    /// Lê o índice; `None` quando o texto nem é um índice (corrompido ou de outro formato).
    ///
    /// Um índice válido sem fazendas é `Some` sem perfis: depois que a última fazenda é
    /// apagada, essa é a verdade (e não um motivo para recorrer ao `.bak`).
    ///
    /// Algoritmo: confere o cabeçalho; para cada linha seguinte, `active <id>` define o perfil
    /// ativo (`-` ou vazio = nenhum); as demais são `espaço|id|updated_at|nome` (`splitn(4)`:
    /// o nome é tudo depois do terceiro `|`). Linhas malformadas, espaço fora da faixa, id
    /// inválido ou repetido, ou espaço já ocupado são ignoradas (a primeira ocorrência vence).
    /// No fim, um ativo que não corresponde a nenhum perfil é descartado.
    fn parse_checked(text: &str) -> Option<Self> {
        let mut index = Index::default();
        let mut lines = text.lines();
        if lines.next().map(str::trim) != Some(INDEX_HEADER) {
            return None;
        }
        for line in lines {
            if let Some(active) = line.strip_prefix("active ") {
                let active = active.trim();
                index.active = (!active.is_empty() && active != "-").then(|| active.to_string());
                continue;
            }
            let mut parts = line.splitn(4, '|');
            let (Some(slot), Some(id), Some(updated), Some(name)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let (Ok(slot), Ok(updated)) =
                (slot.trim().parse::<usize>(), updated.trim().parse::<u64>())
            else {
                continue;
            };
            let id = id.trim();
            if slot >= SLOT_LIMIT
                || !valid_id(id)
                || index.profiles.iter().any(|p| p.slot == slot || p.id == id)
            {
                continue;
            }
            index.profiles.push(Profile {
                id: id.to_string(),
                name: clean_name(name),
                updated_at: updated,
                slot,
            });
        }
        if index
            .active
            .as_ref()
            .is_some_and(|a| !index.profiles.iter().any(|p| &p.id == a))
        {
            index.active = None;
        }
        Some(index)
    }

    /// Escreve o índice no formato de texto, com os perfis em ordem de espaço.
    fn serialize(&self) -> String {
        let mut s = format!(
            "{INDEX_HEADER}\nactive {}\n",
            self.active.as_deref().unwrap_or("-")
        );
        let mut profiles = self.profiles.clone();
        profiles.sort_by_key(|p| p.slot);
        for p in profiles {
            s.push_str(&format!(
                "{}|{}|{}|{}\n",
                p.slot, p.id, p.updated_at, p.name
            ));
        }
        s
    }
}

/// Um id é válido se não for vazio, tiver até 40 bytes e só usar ASCII alfanumérico ou `_`.
///
/// Garante que o id pode virar nome de arquivo e chave de `localStorage` sem escape.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Apara espaços, remove os caracteres que o formato do índice reserva e limita o nome a
/// `NAME_MAX` (24) caracteres.
///
/// Remove `|` (separador de campos) e caracteres de controle (como a quebra de linha, que
/// partiria a linha do índice). Apara antes e depois de cortar, para o corte não deixar um
/// espaço sobrando no fim.
pub fn clean_name(name: &str) -> String {
    let filtered: String = name
        .chars()
        .filter(|c| *c != '|' && !c.is_control())
        .collect();
    filtered
        .trim()
        .chars()
        .take(NAME_MAX)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Milissegundos desde a época Unix (relógio de parede).
///
/// No navegador vem de `Date.now()` do JavaScript; no desktop, de `SystemTime`. Devolve 0 se o
/// relógio do sistema estiver antes de 1970.
pub fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

/// Texto relativo para "quando foi o último save", em português.
///
/// `then_ms` e `now` em milissegundos desde a época Unix. Resultados: "ainda não salvo"
/// (`then_ms == 0`), "salvo agora há pouco" (< 1 min), "salvo há 5 min", "salvo há 3 h",
/// "salvo há 1 dia", "salvo há 2 dias". Arredonda para baixo; um relógio que voltou no tempo
/// conta como "agora há pouco" (`saturating_sub`).
pub fn relative_time(then_ms: u64, now: u64) -> String {
    if then_ms == 0 {
        return "ainda não salvo".into();
    }
    let secs = now.saturating_sub(then_ms) / 1000;
    match secs {
        0..=59 => "salvo agora há pouco".into(),
        60..=3599 => format!("salvo há {} min", secs / 60),
        3600..=86_399 => format!("salvo há {} h", secs / 3600),
        _ => {
            let days = secs / 86_400;
            format!(
                "salvo há {} {}",
                days,
                if days == 1 { "dia" } else { "dias" }
            )
        }
    }
}

/// Resumo de um `Game` para a lista de espaços (dia, estação, ano, ouro, mapa).
pub fn summarize(game: &Game) -> SaveSummary {
    SaveSummary {
        day: game.day,
        season: game.season.name(),
        year: game.year,
        gold: game.gold,
        map: game.map.name(),
    }
}

thread_local! {
    /// Navegador: as gravações que salvariam a fazenda em jogo agora, como pares
    /// `(chave, valor)`. A página as grava de forma síncrona quando a aba é ocultada ou fechada
    /// (`hd2d_flush_exit_save`), porque o loop do Bevy não roda numa aba oculta. Qualquer
    /// mudança nos espaços as descarta antes, então uma cópia velha nunca ressuscita uma fazenda
    /// apagada nem sobrescreve um save mais novo. `thread_local` basta: no navegador tudo roda
    /// numa única thread, e no desktop só os testes preparam algo (na própria thread do teste).
    static STAGED_EXIT_SAVE: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Um arquivo de save escolhido: `(nome do arquivo, texto)`, ou o motivo de não ter sido lido.
type PickedSave = Result<(String, String), String>;

/// Navegador: arquivos `.faz` que o jogador escolheu, lidos fora do loop do jogo e esperando
/// por ele.
///
/// Um `Mutex` global (e não um recurso) porque a leitura termina num callback do JavaScript,
/// fora de qualquer sistema do Bevy; no desktop e nos testes o Bevy roda sistemas em várias
/// threads, por isso não serve `thread_local`. `import_picked_saves` (UI) consome a fila.
static PICKED_SAVES: std::sync::Mutex<Vec<PickedSave>> = std::sync::Mutex::new(Vec::new());

/// Entrega um arquivo de save escolhido ao loop do jogo (ver `take_picked_saves`).
///
/// `unwrap_or_else(|e| e.into_inner())` recupera o conteúdo mesmo se o `Mutex` estiver
/// "envenenado" (uma thread entrou em pânico segurando a trava): perder a fila seria pior.
#[cfg(any(test, target_arch = "wasm32"))]
pub fn queue_picked_save(file: PickedSave) {
    PICKED_SAVES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(file);
}

/// Arquivos de save escolhidos desde a última chamada (sempre vazio no desktop, que importa
/// de uma pasta). Esvazia a fila (`std::mem::take` troca o vetor por um vazio).
pub fn take_picked_saves() -> Vec<PickedSave> {
    std::mem::take(&mut *PICKED_SAVES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Nome de fazenda para um arquivo importado.
///
/// O nome do arquivo sem a pasta e sem a extensão (de até 4 caracteres), com `_` e `-` virando
/// espaços e sem o carimbo de tempo que a exportação acrescenta (`minha-fazenda-1733312345.faz`
/// → `minha fazenda`). O carimbo é reconhecido como a última palavra, se houver mais de uma e
/// ela tiver 9 ou mais dígitos.
pub fn import_name_from_file(file: &str) -> String {
    let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let stem = match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.len() <= 4 => stem,
        _ => file,
    };
    let mut words: Vec<&str> = stem
        .split(['_', '-', ' '])
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() > 1
        && words
            .last()
            .is_some_and(|w| w.len() >= 9 && w.chars().all(|c| c.is_ascii_digit()))
    {
        words.pop();
    }
    words.join(" ")
}

/// Descarta a gravação de saída preparada (chamada a cada mudança nos espaços e quando o jogador
/// sai da fazenda).
pub fn discard_staged_exit_save() {
    STAGED_EXIT_SAVE.with(|s| s.borrow_mut().clear());
}

/// Grava a gravação de saída preparada, uma única vez (ela é retirada da fila).
///
/// Devolve se algo foi gravado: falso se não havia nada preparado ou se alguma escrita falhou.
/// Cada escrita guarda a versão anterior em `.bak`.
#[cfg(any(test, target_arch = "wasm32"))]
fn write_staged(backend: &mut Backend) -> bool {
    let writes = STAGED_EXIT_SAVE.with(|s| std::mem::take(&mut *s.borrow_mut()));
    !writes.is_empty()
        && writes
            .iter()
            .all(|(key, value)| backend.set(key, value, true).is_ok())
}

/// Navegador: chamada pela página em `pagehide` e quando a aba é ocultada (via
/// `hd2d_flush_exit_save`). Grava direto no `localStorage`.
#[cfg(target_arch = "wasm32")]
pub fn flush_staged_exit_save() -> bool {
    write_staged(&mut Backend::Browser)
}

/// Armazenamento chave/valor de texto por trás dos espaços.
///
/// Um `enum` com uma variante por plataforma; `#[cfg]` remove as variantes que não existem no
/// alvo atual (o desktop não tem `Browser`, a web não tem `Files`).
enum Backend {
    /// Armazenamento em memória para testes e execuções automatizadas (some ao fechar).
    Memory(std::collections::HashMap<String, String>),
    /// Desktop: um arquivo `<chave>.txt` por chave nesta pasta.
    #[cfg(not(target_arch = "wasm32"))]
    Files(std::path::PathBuf),
    /// Navegador: `localStorage`, com as chaves prefixadas por `WEB_PREFIX`.
    #[cfg(target_arch = "wasm32")]
    Browser,
}

/// Prefixo das chaves do HD-2D no `localStorage` (separa dos saves do jogo 2D).
#[cfg(target_arch = "wasm32")]
const WEB_PREFIX: &str = "fazendinha_hd2d_v1:";
/// O `localStorage` da janela, ou `None` se o navegador o bloquear (modo privado, política).
#[cfg(target_arch = "wasm32")]
fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

impl Backend {
    /// Lê o valor de `key`: `Ok(None)` se não existe, `Err` (mensagem para o jogador) se
    /// existe mas não pôde ser lido.
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        match self {
            Backend::Memory(m) => Ok(m.get(key).cloned()),
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Files(dir) => {
                let path = dir.join(format!("{key}.txt"));
                match std::fs::read_to_string(&path) {
                    Ok(s) => Ok(Some(s)),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(format!("Não foi possível ler {}: {e}", path.display())),
                }
            }
            #[cfg(target_arch = "wasm32")]
            Backend::Browser => {
                let storage =
                    local_storage().ok_or("O navegador bloqueou o armazenamento local.")?;
                storage
                    .get_item(&format!("{WEB_PREFIX}{key}"))
                    .map_err(|_| "Não foi possível ler o armazenamento do navegador.".to_string())
            }
        }
    }

    /// A versão anterior de `key` (`<key>.bak`), quando o backend guarda uma.
    fn get_backup(&self, key: &str) -> Option<String> {
        match self {
            Backend::Memory(m) => m.get(&format!("{key}.bak")).cloned(),
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Files(dir) => std::fs::read_to_string(dir.join(format!("{key}.bak"))).ok(),
            #[cfg(target_arch = "wasm32")]
            Backend::Browser => local_storage()?
                .get_item(&format!("{WEB_PREFIX}{key}.bak"))
                .ok()
                .flatten(),
        }
    }

    /// Grava `value` em `key`; com `keep_backup`, a versão anterior (se houver) vai para
    /// `<key>.bak` antes.
    ///
    /// Desktop, passo a passo:
    ///
    /// ```text
    /// 1. cria a pasta, se faltar
    /// 2. grava o texto inteiro em <key>.tmp
    /// 3. se keep_backup e <key>.txt existe: copia <key>.txt para <key>.bak
    /// 4. renomeia <key>.tmp por cima de <key>.txt
    /// ```
    ///
    /// Assim uma queda no meio da gravação deixa no máximo um `.tmp` incompleto: o `.txt` só é
    /// trocado depois que o texto novo está inteiro no disco (o código não força `fsync`). No
    /// navegador, uma cota cheia vira um erro legível.
    fn set(&mut self, key: &str, value: &str, keep_backup: bool) -> Result<(), String> {
        match self {
            Backend::Memory(m) => {
                if keep_backup {
                    if let Some(old) = m.get(key).cloned() {
                        m.insert(format!("{key}.bak"), old);
                    }
                }
                m.insert(key.to_string(), value.to_string());
                Ok(())
            }
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Files(dir) => {
                std::fs::create_dir_all(&*dir).map_err(|e| {
                    format!(
                        "Não foi possível criar a pasta de saves {}: {e}",
                        dir.display()
                    )
                })?;
                let path = dir.join(format!("{key}.txt"));
                let tmp = dir.join(format!("{key}.tmp"));
                std::fs::write(&tmp, value)
                    .map_err(|e| format!("Não foi possível gravar o save: {e}"))?;
                if keep_backup && path.exists() {
                    let _ = std::fs::copy(&path, dir.join(format!("{key}.bak")));
                }
                std::fs::rename(&tmp, &path)
                    .map_err(|e| format!("Não foi possível concluir o save: {e}"))
            }
            #[cfg(target_arch = "wasm32")]
            Backend::Browser => {
                let storage =
                    local_storage().ok_or("O navegador bloqueou o armazenamento local.")?;
                let full = format!("{WEB_PREFIX}{key}");
                if keep_backup {
                    if let Ok(Some(old)) = storage.get_item(&full) {
                        let _ = storage.set_item(&format!("{full}.bak"), &old);
                    }
                }
                storage.set_item(&full, value).map_err(|_| {
                    "O armazenamento do navegador está cheio ou bloqueado.".to_string()
                })
            }
        }
    }

    /// Apaga `key`, a sua cópia `.bak` e a cópia danificada `.corrupt` guardada por
    /// `SaveStore::load` (erros são ignorados: apagar o que não existe é ok). Só é chamada quando
    /// o jogador pede para apagar o espaço.
    fn remove(&mut self, key: &str) {
        match self {
            Backend::Memory(m) => {
                m.remove(key);
                m.remove(&format!("{key}.bak"));
                m.remove(&format!("{key}.corrupt"));
            }
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Files(dir) => {
                let _ = std::fs::remove_file(dir.join(format!("{key}.txt")));
                let _ = std::fs::remove_file(dir.join(format!("{key}.bak")));
                let _ = std::fs::remove_file(dir.join(format!("{key}.corrupt.txt")));
            }
            #[cfg(target_arch = "wasm32")]
            Backend::Browser => {
                if let Some(s) = local_storage() {
                    let _ = s.remove_item(&format!("{WEB_PREFIX}{key}"));
                    let _ = s.remove_item(&format!("{WEB_PREFIX}{key}.bak"));
                    let _ = s.remove_item(&format!("{WEB_PREFIX}{key}.corrupt"));
                }
            }
        }
    }
}

/// Os espaços de save do jogador: índice em memória mais o armazenamento por trás.
///
/// Recurso do Bevy (`Resource`), inserido em `main.rs`. As telas o leem com `Res<SaveStore>` e o
/// alteram com `ResMut<SaveStore>`. Todos os métodos que mudam os espaços regravam o índice
/// (`persist_index`) e descartam a gravação de saída preparada no navegador.
#[derive(Resource)]
pub struct SaveStore {
    /// Onde os dados ficam (memória, arquivos ou `localStorage`).
    backend: Backend,
    /// Cópia em memória do índice gravado.
    index: Index,
    /// Onde os saves ficam, em texto para os menus (pasta, "este navegador"...).
    pub location: String,
    /// Incrementado a cada mudança, para as telas saberem que precisam se redesenhar.
    pub revision: u32,
    /// Contador para gerar ids únicos dentro da sessão (`make_id`).
    next_id: u32,
}

impl SaveStore {
    /// Espaços em memória (testes, capturas, benchmarks): nada sobrevive ao fechar o app.
    pub fn memory() -> Self {
        Self {
            backend: Backend::Memory(Default::default()),
            index: Index::default(),
            location: "memória (sessão de teste)".into(),
            revision: 0,
            next_id: 0,
        }
    }

    /// Abre o local de saves real do jogador nesta plataforma e carrega o índice.
    ///
    /// No desktop, `dir` substitui a pasta padrão (`default_save_dir`); no navegador ele é
    /// ignorado e o `localStorage` é usado. Os `#[cfg]` escolhem um dos dois blocos na
    /// compilação; os dois definem a mesma variável `store`.
    pub fn open(dir: Option<std::path::PathBuf>) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let mut store = {
            let dir = dir.unwrap_or_else(default_save_dir);
            let location = dir.display().to_string();
            Self {
                backend: Backend::Files(dir),
                index: Index::default(),
                location,
                revision: 0,
                next_id: 0,
            }
        };
        #[cfg(target_arch = "wasm32")]
        let mut store = {
            let _ = dir;
            Self {
                backend: Backend::Browser,
                index: Index::default(),
                location: "este navegador (armazenamento local)".into(),
                revision: 0,
                next_id: 0,
            }
        };
        store.reload_index();
        store
    }

    /// Recarrega o índice do armazenamento.
    ///
    /// O `.bak` só é usado quando o índice principal falta, não pode ser lido ou não é um
    /// índice. Um índice válido e vazio nunca é "consertado" a partir do `.bak`: isso traria
    /// fazendas apagadas de volta. Sem índice nenhum, começa vazio.
    fn reload_index(&mut self) {
        let backup = |b: &Backend| {
            b.get_backup(INDEX_KEY)
                .and_then(|t| Index::parse_checked(&t))
                .unwrap_or_default()
        };
        self.index = match self.backend.get(INDEX_KEY) {
            Ok(Some(text)) => Index::parse_checked(&text).unwrap_or_else(|| backup(&self.backend)),
            _ => backup(&self.backend),
        };
        self.revision += 1;
    }

    /// Grava o índice em memória no armazenamento (com `.bak`).
    ///
    /// Antes descarta a gravação de saída preparada: depois de qualquer mudança nos espaços, a
    /// cópia preparada pode estar desatualizada.
    fn persist_index(&mut self) -> Result<(), String> {
        discard_staged_exit_save();
        self.revision += 1;
        let text = self.index.serialize();
        self.backend.set(INDEX_KEY, &text, true)
    }

    /// Chave do save de um perfil: `save_<id>`.
    fn save_key(id: &str) -> String {
        format!("save_{id}")
    }

    /// Gera um id novo e único: `s<agora em ms, hexadecimal>_<contador>`, repetindo com o
    /// contador seguinte até não colidir com nenhum perfil existente.
    fn make_id(&mut self) -> String {
        self.next_id += 1;
        let mut id = format!("s{:x}_{}", now_ms(), self.next_id);
        while self.index.profiles.iter().any(|p| p.id == id) {
            self.next_id += 1;
            id = format!("s{:x}_{}", now_ms(), self.next_id);
        }
        id
    }

    /// O perfil ativo (o que o autosave grava), se houver.
    pub fn active(&self) -> Option<&Profile> {
        self.index
            .active
            .as_ref()
            .and_then(|a| self.index.profiles.iter().find(|p| &p.id == a))
    }

    /// O perfil com este id, se existir.
    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.index.profiles.iter().find(|p| p.id == id)
    }

    /// Os espaços 0..3 em ordem; `None` para um espaço vazio.
    ///
    /// Para cada perfil, lê o save e faz o parse completo com `Game::from_save` (para o resumo
    /// e para detectar saves corrompidos). Se o save atual não abre, tenta a cópia anterior
    /// (`.bak`) do mesmo jeito que `load`, para a tela prometer exatamente o que "Jogar" fará.
    ///
    /// Um espaço corrompido nunca impede os outros de aparecer: cada um é lido sozinho e
    /// `Game::from_save` não entra em pânico (AUD-01). É trabalho de leitura e parse por
    /// chamada; as telas só chamam ao se redesenhar. `std::array::from_fn` monta o array
    /// chamando a closure com cada índice.
    pub fn slots(&self) -> [Option<SlotInfo>; SLOT_LIMIT] {
        std::array::from_fn(|slot| {
            let p = self.index.profiles.iter().find(|p| p.slot == slot)?;
            let key = Self::save_key(&p.id);
            let text = self.backend.get(&key);
            let has_save = matches!(text, Ok(Some(_)));
            let (game, problem, from_backup) = match text {
                Ok(None) => (None, None, false),
                Ok(Some(text)) => match Game::from_save(&text) {
                    Ok(game) => (Some(game), None, false),
                    Err(err) => {
                        let backup = self.backend.get_backup(&key).map(|b| Game::from_save(&b));
                        match backup {
                            Some(Ok(game)) => (Some(game), Some(err.message()), true),
                            _ => (None, Some(err.message()), false),
                        }
                    }
                },
                Err(read_error) => (None, Some(read_error), false),
            };
            Some(SlotInfo {
                profile: p.clone(),
                has_save,
                summary: game.as_ref().map(summarize),
                corrupt: problem.is_some() && game.is_none(),
                from_backup,
                problem,
            })
        })
    }

    /// O perfil salvo mais recentemente que tem um save gravado (para o botão "Continuar").
    pub fn latest(&self) -> Option<Profile> {
        self.index
            .profiles
            .iter()
            .filter(|p| {
                p.updated_at > 0 && matches!(self.backend.get(&Self::save_key(&p.id)), Ok(Some(_)))
            })
            .max_by_key(|p| p.updated_at)
            .cloned()
    }

    /// O primeiro espaço livre, se houver.
    pub fn free_slot(&self) -> Option<usize> {
        (0..SLOT_LIMIT).find(|s| !self.index.profiles.iter().any(|p| p.slot == *s))
    }

    /// Cria um perfil no espaço `slot` e o torna ativo. Nada do jogo é gravado ainda.
    ///
    /// Erros (mensagens para o jogador): nome vazio depois da limpeza, espaço inválido ou
    /// ocupado, nome já usado (sem diferenciar maiúsculas). Se gravar o índice falhar, desfaz
    /// a criação em memória.
    pub fn create(&mut self, name: &str, slot: usize) -> Result<Profile, String> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err("Digite um nome para a fazenda.".into());
        }
        if slot >= SLOT_LIMIT || self.index.profiles.iter().any(|p| p.slot == slot) {
            return Err("Escolha um espaço vazio para a fazenda.".into());
        }
        if self
            .index
            .profiles
            .iter()
            .any(|p| p.name.to_lowercase() == name.to_lowercase())
        {
            return Err("Esse nome já está em uso em outro espaço.".into());
        }
        let profile = Profile {
            id: self.make_id(),
            name,
            updated_at: 0,
            slot,
        };
        self.index.profiles.push(profile.clone());
        self.index.active = Some(profile.id.clone());
        if let Err(e) = self.persist_index() {
            self.index.profiles.retain(|p| p.id != profile.id);
            self.index.active = None;
            return Err(e);
        }
        Ok(profile)
    }

    /// Torna ativo o perfil `id` e grava o índice.
    pub fn select(&mut self, id: &str) -> Result<(), String> {
        if self.profile(id).is_none() {
            return Err("Fazenda não encontrada.".into());
        }
        self.index.active = Some(id.to_string());
        self.persist_index()
    }

    /// Grava `game` no espaço ativo (erro se nenhum estiver ativo). Usado pelo autosave.
    pub fn save_active(&mut self, game: &Game) -> Result<(), String> {
        let id = self
            .index
            .active
            .clone()
            .ok_or("Escolha um espaço de save antes de jogar.")?;
        self.save(&id, game)
    }

    /// Grava `game` no perfil `id`.
    ///
    /// Passos: exporta o texto `FAZ1`, confere-o com `validate_save` (um save que não passaria
    /// na validação nunca é gravado), grava com `.bak`, atualiza `updated_at` (`max(1)` garante
    /// que nunca fique 0, que significa "nunca salvo") e regrava o índice.
    pub fn save(&mut self, id: &str, game: &Game) -> Result<(), String> {
        if self.profile(id).is_none() {
            return Err("Fazenda não encontrada.".into());
        }
        let text = game.export_save();
        validate_save(&text).map_err(|e| e.message())?;
        self.backend.set(&Self::save_key(id), &text, true)?;
        if let Some(p) = self.index.profiles.iter_mut().find(|p| p.id == id) {
            p.updated_at = now_ms().max(1);
        }
        self.persist_index()
    }

    /// Se os saves sobrevivem à sessão (falso para o armazenamento em memória das execuções
    /// automatizadas).
    pub fn is_persistent(&self) -> bool {
        !matches!(self.backend, Backend::Memory(_))
    }

    /// Prepara o que `save_active` gravaria para `game`, para a página gravar quando a aba for
    /// ocultada ou fechada. Nada é gravado agora.
    ///
    /// Chamada pelo autosave no navegador a cada segundo de jogo. Prepara dois pares
    /// `(chave, valor)`: o save e o índice com `updated_at` novo. Se não houver perfil ativo ou
    /// o save não passar na validação, a preparação fica vazia. A closure chamada na hora
    /// (`(|| { ... })()`) permite usar `?` com `Option` no meio da função.
    pub fn stage_exit_save(&self, game: &Game) {
        let writes = (|| {
            let id = self.index.active.as_ref()?;
            self.profile(id)?;
            let text = game.export_save();
            validate_save(&text).ok()?;
            let mut index = self.index.clone();
            if let Some(p) = index.profiles.iter_mut().find(|p| &p.id == id) {
                p.updated_at = now_ms().max(1);
            }
            Some(vec![
                (Self::save_key(id), text),
                (INDEX_KEY.to_string(), index.serialize()),
            ])
        })();
        STAGED_EXIT_SAVE.with(|s| *s.borrow_mut() = writes.unwrap_or_default());
    }

    /// Restaura o save de `id`, recorrendo ao `.bak` quando a cópia atual está danificada.
    ///
    /// `Ok(None)` significa que o perfil existe mas nunca foi salvo (começa um jogo novo nele).
    /// `Err` traz uma mensagem para o jogador quando nem a cópia atual nem o `.bak` podem ser
    /// lidos; nada é gravado nem apagado nesse caso.
    ///
    /// Ao abrir pelo `.bak`, a cópia danificada é guardada em `<chave>.corrupt` (se ainda não
    /// houver uma) **antes** de o jogo continuar: o próximo salvamento rebaixaria o arquivo
    /// danificado para `.bak` e o seguinte o sobrescreveria. Assim um save inválido nunca é
    /// destruído automaticamente — só "Apagar save", pedido pelo jogador, remove essa cópia.
    /// Por isso `&mut self`.
    pub fn load(&mut self, id: &str) -> Result<Option<Game>, String> {
        if self.profile(id).is_none() {
            return Err("Fazenda não encontrada.".into());
        }
        let key = Self::save_key(id);
        let Some(text) = self.backend.get(&key)? else {
            return Ok(None);
        };
        match Game::from_save(&text) {
            Ok(game) => Ok(Some(game)),
            Err(err) => match self.backend.get_backup(&key).map(|b| Game::from_save(&b)) {
                Some(Ok(game)) => {
                    let quarantine = format!("{key}.corrupt");
                    if matches!(self.backend.get(&quarantine), Ok(None)) {
                        self.backend.set(&quarantine, &text, false)?;
                    }
                    Ok(Some(game))
                }
                _ => Err(format!(
                    "{} O espaço pode ser apagado para recomeçar.",
                    err.message()
                )),
            },
        }
    }

    /// Apaga o perfil `id` e o seu save (com o `.bak`); se era o ativo, fica sem ativo.
    ///
    /// Descarta a gravação de saída preparada antes de apagar, para que ocultar a aba não traga
    /// a fazenda de volta.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        if self.profile(id).is_none() {
            return Err("Fazenda não encontrada.".into());
        }
        discard_staged_exit_save();
        self.backend.remove(&Self::save_key(id));
        self.index.profiles.retain(|p| p.id != id);
        if self.index.active.as_deref() == Some(id) {
            self.index.active = None;
        }
        self.persist_index()
    }

    /// Importa um texto `FAZ1` para um espaço livre com o nome `name`.
    ///
    /// Valida o texto lendo-o com `Game::from_save`; se o nome já existir, tenta "nome 2",
    /// "nome 3"... (cortando a base em `NAME_MAX - 3` caracteres para caber o sufixo). Usa
    /// `create` + `save` e depois devolve o perfil ativo ao que era antes: importar não troca a
    /// fazenda em jogo. Se o save falhar, apaga o perfil recém-criado e regrava o índice com o
    /// ativo anterior, para o disco e a memória concordarem (AUD-05).
    pub fn import_text(&mut self, name: &str, text: &str) -> Result<Profile, String> {
        let game = Game::from_save(text).map_err(|e| e.message())?;
        let slot = self
            .free_slot()
            .ok_or("Os três espaços de save estão ocupados. Apague um antes de importar.")?;
        let mut base = clean_name(name);
        if base.is_empty() {
            base = "Fazenda importada".into();
        }
        let mut candidate = base.clone();
        let mut n = 2;
        while self
            .index
            .profiles
            .iter()
            .any(|p| p.name.to_lowercase() == candidate.to_lowercase())
        {
            candidate = clean_name(&format!(
                "{} {}",
                base.chars().take(NAME_MAX - 3).collect::<String>(),
                n
            ));
            n += 1;
        }
        let previous_active = self.index.active.clone();
        let profile = self.create(&candidate, slot)?;
        if let Err(e) = self.save(&profile.id, &game) {
            // `remove` regrava o índice sem o perfil novo, mas também sem ativo (o ativo era o
            // novo). Restaurar o ativo só em memória deixaria o disco dizendo outra coisa: na
            // próxima abertura o jogo não saberia qual fazenda estava em uso. Por isso o índice
            // é gravado de novo. Se essa regravação falhar, o erro que importa ao jogador
            // continua sendo o do save (`e`).
            let _ = self.remove(&profile.id);
            self.index.active = previous_active;
            let _ = self.persist_index();
            return Err(e);
        }
        self.index.active = previous_active;
        self.persist_index()?;
        Ok(profile)
    }

    /// O texto `FAZ1` de um espaço (para exportar), ou um erro se ele ainda não tem save.
    pub fn export_text(&self, id: &str) -> Result<String, String> {
        self.backend
            .get(&Self::save_key(id))?
            .ok_or_else(|| "Este espaço ainda não tem progresso salvo.".to_string())
    }

    /// Saves do jogo 2D encontrados neste navegador que podem ser importados, como pares
    /// `(nome, texto)`. Sempre vazio no desktop.
    pub fn legacy_saves(&self) -> Vec<(String, String)> {
        #[cfg(target_arch = "wasm32")]
        {
            legacy_browser_saves()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Vec::new()
        }
    }

    /// Copia os saves do jogo 2D para os espaços livres. Os saves 2D ficam intactos.
    ///
    /// Para quando os espaços acabam. Devolve quantos foram importados, ou erro se nenhum foi.
    pub fn import_legacy(&mut self) -> Result<usize, String> {
        let saves = self.legacy_saves();
        if saves.is_empty() {
            return Err("Nenhum save do jogo 2D foi encontrado neste navegador.".into());
        }
        let mut imported = 0;
        for (name, text) in saves {
            if self.free_slot().is_none() {
                break;
            }
            if self.import_text(&name, &text).is_ok() {
                imported += 1;
            }
        }
        if imported == 0 {
            Err("Não há espaço livre ou os saves 2D estão danificados.".into())
        } else {
            Ok(imported)
        }
    }

    /// Desktop: a pasta `importar/` (dentro da pasta de saves) que "Importar save" examina;
    /// `None` com o armazenamento em memória.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn import_dir(&self) -> Option<std::path::PathBuf> {
        match &self.backend {
            Backend::Files(dir) => Some(dir.join("importar")),
            _ => None,
        }
    }

    /// Desktop: importa todo arquivo `.faz`/`.txt` da pasta de importação, em ordem alfabética,
    /// movendo cada um importado para `importar/importados/`.
    ///
    /// Cria a pasta `importar/` se ela faltar. Devolve quantos foram importados; se nenhum, o
    /// último erro encontrado.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn import_from_dir(&mut self) -> Result<usize, String> {
        let dir = self
            .import_dir()
            .ok_or("Importação indisponível nesta sessão.")?;
        let _ = std::fs::create_dir_all(&dir);
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .map_err(|e| format!("Não foi possível abrir {}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("faz") || x.eq_ignore_ascii_case("txt"))
            })
            .collect();
        files.sort();
        if files.is_empty() {
            return Err(format!(
                "Coloque um arquivo .faz em {} e tente de novo.",
                dir.display()
            ));
        }
        let done = dir.join("importados");
        let mut imported = 0;
        let mut last_err = None;
        for f in files {
            let name = import_name_from_file(&f.file_name().unwrap_or_default().to_string_lossy());
            match std::fs::read_to_string(&f)
                .map_err(|e| e.to_string())
                .and_then(|t| self.import_text(&name, &t))
            {
                Ok(_) => {
                    imported += 1;
                    let _ = std::fs::create_dir_all(&done);
                    let _ = std::fs::rename(&f, done.join(f.file_name().unwrap_or_default()));
                }
                Err(e) => last_err = Some(e),
            }
        }
        if imported == 0 {
            Err(last_err.unwrap_or_else(|| "Nenhum save importado.".into()))
        } else {
            Ok(imported)
        }
    }

    /// Grava uma cópia do save do espaço para o jogador guardar. Devolve onde ela foi parar.
    ///
    /// Nome do arquivo: `<nome com não alfanuméricos trocados por _>-<segundos Unix>.faz`.
    /// Desktop: em `exportados/` dentro da pasta de saves (com o armazenamento em memória, nada
    /// é gravado). Navegador: dispara um download.
    pub fn export(&self, id: &str) -> Result<String, String> {
        let text = self.export_text(id)?;
        let name = self.profile(id).map(|p| p.name.clone()).unwrap_or_default();
        let slug: String = name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        let file = format!(
            "{}-{}.faz",
            if slug.is_empty() { "fazenda" } else { &slug },
            now_ms() / 1000
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Backend::Files(dir) = &self.backend else {
                return Ok("memória (sessão de teste)".into());
            };
            let out = dir.join("exportados");
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let path = out.join(file);
            std::fs::write(&path, text).map_err(|e| format!("Não foi possível exportar: {e}"))?;
            Ok(path.display().to_string())
        }
        #[cfg(target_arch = "wasm32")]
        {
            browser_download(&file, &text)?;
            Ok(format!("downloads do navegador ({file})"))
        }
    }
}

/// Pasta de saves padrão no desktop: `<base>/FazendinhaValeVerde/hd2d`.
///
/// `<base>` vem da primeira variável de ambiente definida entre `APPDATA` (Windows),
/// `XDG_DATA_HOME` e `HOME` (usando `$HOME/.local/share`); sem nenhuma, a pasta atual.
#[cfg(not(target_arch = "wasm32"))]
pub fn default_save_dir() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| std::path::PathBuf::from(h).join(".local").join("share"))
        })
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("FazendinhaValeVerde").join("hd2d")
}

/// Navegador: oferece `text` para download com o nome `file`.
///
/// Técnica padrão da web: cria um `Blob` com o texto, gera uma URL temporária para ele
/// (`URL.createObjectURL`), cria um `<a download>` apontando para ela, simula o clique e revoga
/// a URL depois de `DOWNLOAD_URL_TTL_MS`. `dyn_into` converte o `Element` genérico no tipo
/// concreto `HtmlAnchorElement` (falha se o elemento for de outro tipo).
///
/// Por que adiar a revogação: o clique só *agenda* o download; alguns navegadores leem o Blob
/// depois que o clique retorna. Revogar na mesma hora (como antes, AUD-05) podia produzir um
/// download vazio ou falho. O custo de esperar é manter o texto do save (dezenas de KB) na
/// memória do navegador por alguns segundos.
#[cfg(target_arch = "wasm32")]
fn browser_download(file: &str, text: &str) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    let fail = |_| "O navegador não permitiu baixar o arquivo.".to_string();
    let window = web_sys::window().ok_or("Janela indisponível.")?;
    let document = window.document().ok_or("Documento indisponível.")?;
    let parts = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str(text));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("text/plain");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts).map_err(fail)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(fail)?;
    let a: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(fail)?
        .dyn_into()
        .map_err(|_| "Elemento inválido.".to_string())?;
    a.set_href(&url);
    a.set_download(file);
    a.click();
    // Revoga mais tarde, num `setTimeout`. `Closure::once_into_js` vira uma função JS de uso
    // único (liberada após rodar). Se o agendamento falhar, revoga já: melhor um download que
    // talvez falhe do que uma URL que nunca é liberada.
    let revoke_url = url.clone();
    let revoke = wasm_bindgen::closure::Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&revoke_url);
    });
    if window
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            revoke.unchecked_ref(),
            DOWNLOAD_URL_TTL_MS,
        )
        .is_err()
    {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
    Ok(())
}

/// Quanto tempo (ms) a URL temporária do Blob de um download continua válida depois do clique.
/// Folga larga para o navegador começar a ler o arquivo; não atrasa nada para o jogador, só
/// adia a liberação da memória.
#[cfg(target_arch = "wasm32")]
const DOWNLOAD_URL_TTL_MS: i32 = 10_000;

/// `id` do `<input type=file>` oculto que `browser_pick_save_file` põe na página. Com um id
/// fixo, cada abertura do seletor remove a sobra da anterior: navegadores sem o evento
/// `cancel` nunca avisam que o jogador fechou o seletor, e o elemento ficava para trás a cada
/// tentativa (AUD-05). Assim sobra no máximo um.
#[cfg(target_arch = "wasm32")]
const PICKER_INPUT_ID: &str = "fazendinha-save-picker";

/// Navegador: abre o seletor de arquivos do sistema para um save `.faz`.
///
/// O arquivo é lido em segundo plano e chega ao loop do jogo por `take_picked_saves` (a
/// importação acontece lá, em `import_picked_saves`). Fluxo com callbacks do JavaScript:
///
/// ```text
/// <input type=file hidden> → click()            abre o seletor
///   onchange → FileReader.read_as_text(arquivo)
///     onload  → queue_picked_save(Ok((nome, texto)))
///     onerror → queue_picked_save(Err(...))
///   oncancel → queue_picked_save(Err("Nenhum arquivo escolhido."))
/// ```
///
/// `Closure::once_into_js` transforma uma closure Rust numa função JavaScript que pode ser
/// chamada uma vez; a memória dela é liberada depois da chamada. Devolve `Ok` assim que o
/// seletor é aberto, não quando o arquivo chega.
#[cfg(target_arch = "wasm32")]
pub fn browser_pick_save_file() -> Result<(), String> {
    use wasm_bindgen::{closure::Closure, JsCast};
    let unreadable = || "Não foi possível ler o arquivo escolhido.".to_string();
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("Documento indisponível.")?;
    let input: web_sys::HtmlInputElement = document
        .create_element("input")
        .ok()
        .and_then(|e| e.dyn_into().ok())
        .ok_or("O navegador não abriu o seletor de arquivos.")?;
    if let Some(old) = document.get_element_by_id(PICKER_INPUT_ID) {
        old.remove();
    }
    input.set_id(PICKER_INPUT_ID);
    input.set_type("file");
    input.set_accept(".faz,.txt,text/plain");
    input.set_hidden(true);
    // Fica na página enquanto o seletor está aberto (alguns navegadores exigem isso) e é
    // removido depois.
    if let Some(body) = document.body() {
        let _ = body.append_child(&input);
    }
    let picked = input.clone();
    let on_change = Closure::once_into_js(move || {
        let file = picked.files().and_then(|list| list.get(0));
        picked.remove();
        let Some(file) = file else { return };
        let Ok(reader) = web_sys::FileReader::new() else {
            queue_picked_save(Err(unreadable()));
            return;
        };
        let done = reader.clone();
        let name = file.name();
        let on_load = Closure::once_into_js(move || {
            queue_picked_save(
                done.result()
                    .ok()
                    .and_then(|text| text.as_string())
                    .map(|text| (name, text))
                    .ok_or_else(unreadable),
            );
        });
        reader.set_onload(Some(on_load.unchecked_ref()));
        let on_error = Closure::once_into_js(move || queue_picked_save(Err(unreadable())));
        reader.set_onerror(Some(on_error.unchecked_ref()));
        if reader.read_as_text(&file).is_err() {
            queue_picked_save(Err(unreadable()));
        }
    });
    input.set_onchange(Some(on_change.unchecked_ref()));
    let cancelled = input.clone();
    let on_cancel = Closure::once_into_js(move || {
        cancelled.remove();
        queue_picked_save(Err("Nenhum arquivo escolhido.".into()));
    });
    input.set_oncancel(Some(on_cancel.unchecked_ref()));
    input.click();
    Ok(())
}

/// Lê os perfis do jogo 2D (`fazendinha_profiles_v2`) e o save único antigo.
///
/// Para cada perfil do índice JSON do 2D, lê `fazendinha_profile_save_v2_<id>` e o aceita se
/// passar em `validate_save`. Só se nenhum perfil der certo, tenta o formato mais antigo, de um
/// save só (`fazendinha_vale_verde_save_v1`), com o nome "Minha Fazenda". Só lê: nada do 2D é
/// alterado.
#[cfg(target_arch = "wasm32")]
fn legacy_browser_saves() -> Vec<(String, String)> {
    let Some(storage) = local_storage() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Ok(Some(index)) = storage.get_item("fazendinha_profiles_v2") {
        for (id, name) in parse_legacy_profiles(&index) {
            if let Ok(Some(text)) = storage.get_item(&format!("fazendinha_profile_save_v2_{id}")) {
                if validate_save(&text).is_ok() {
                    out.push((name, text));
                }
            }
        }
    }
    if out.is_empty() {
        if let Ok(Some(text)) = storage.get_item("fazendinha_vale_verde_save_v1") {
            if validate_save(&text).is_ok() {
                out.push(("Minha Fazenda".to_string(), text));
            }
        }
    }
    out
}

/// Extrai pares `(id, nome)` do JSON de índice de perfis do 2D sem depender de uma biblioteca
/// de JSON.
///
/// Não é um parser JSON completo; é um leitor sob medida para o formato conhecido:
///
/// ```text
/// 1. pula até a chave "profiles"
/// 2. repete: acha o próximo "{" e o "}" seguinte → um objeto de perfil
/// 2. repete: acha o próximo "{" e o "}" que o fecha, pulando strings inteiras (um "}" dentro
///    do nome não fecha o objeto) → um objeto de perfil
///      dentro dele, para "id" e "name": acha a chave, pula até a próxima aspa e lê a string
///      (read_string trata todos os escapes do JSON: \" \\ \/ \b \f \n \r \t e \uXXXX,
///      inclusive pares substitutos, que juntos formam um emoji)
/// 3. aceita o par se o id tiver de 1 a 40 caracteres ASCII alfanuméricos, "_" ou "-" (o 2D
///    gera ids como "lq3k9x_ab12cd34"); um id vazio ou enorme é ignorado (AUD-05)
/// ```
///
/// Limitação aceita: supõe objetos de perfil sem objetos aninhados (o 2D nunca os grava).
/// Custo O(tamanho do texto).
#[cfg(any(target_arch = "wasm32", test))]
pub fn parse_legacy_profiles(json: &str) -> Vec<(String, String)> {
    // Lê uma string JSON a partir do caractere logo depois da aspa de abertura. Devolve o texto
    // já sem escapes e quantos bytes foram consumidos (incluindo a aspa de fechamento), ou
    // `None` se a string não fechar.
    fn read_string(s: &str) -> Option<(String, usize)> {
        let mut out = String::new();
        let mut chars = s.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Some((out, i + 1)),
                '\\' => match chars.next()?.1 {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'u' => {
                        let high = hex4(&mut chars)?;
                        // UTF-16: um emoji chega como dois `\u` — o "alto" (D800..=DBFF)
                        // seguido do "baixo" (DC00..=DFFF). O código real é
                        // 0x10000 + (alto - D800) * 0x400 + (baixo - DC00). Uma metade
                        // solta não é um caractere válido e vira `?`.
                        let code = if (0xD800..=0xDBFF).contains(&high) {
                            let mut ahead = chars.clone();
                            match (ahead.next(), ahead.next()) {
                                (Some((_, '\\')), Some((_, 'u'))) => match hex4(&mut ahead) {
                                    Some(low) if (0xDC00..=0xDFFF).contains(&low) => {
                                        chars = ahead;
                                        0x10000 + (high - 0xD800) * 0x400 + (low - 0xDC00)
                                    }
                                    _ => high,
                                },
                                _ => high,
                            }
                        } else {
                            high
                        };
                        out.push(char::from_u32(code).unwrap_or('?'));
                    }
                    // `\"`, `\\` e `\/` valem o próprio caractere.
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        None
    }
    // Lê os 4 dígitos hexadecimais de um `\uXXXX`; `None` se faltar algum ou não for hex.
    fn hex4(chars: &mut std::str::CharIndices) -> Option<u32> {
        let hex: String = (0..4)
            .filter_map(|_| chars.next().map(|(_, c)| c))
            .collect();
        if hex.len() != 4 {
            return None;
        }
        u32::from_str_radix(&hex, 16).ok()
    }
    // Posição (em bytes, a partir de `s`) do `}` que fecha o objeto que começa em `s[0] == '{'`,
    // pulando strings com `read_string`. `None` se o objeto não fechar.
    fn object_end(s: &str) -> Option<usize> {
        let mut i = 1;
        while i < s.len() {
            match s.as_bytes()[i] {
                b'"' => i += 1 + read_string(&s[i + 1..])?.1,
                b'}' => return Some(i),
                _ => i += 1,
            }
        }
        None
    }
    let mut result = Vec::new();
    let Some(start) = json.find("\"profiles\"") else {
        return result;
    };
    let mut rest = &json[start..];
    while let Some(obj_start) = rest.find('{') {
        let Some(obj_end) = object_end(&rest[obj_start..]) else {
            break;
        };
        // O texto de um objeto de perfil, de "{" até antes de "}".
        let obj = &rest[obj_start..obj_start + obj_end];
        // Valor string do campo `name` dentro de `obj`: pula `"name"` (nome + 2 aspas) e o que
        // vier até a aspa de abertura do valor.
        let field = |name: &str| -> Option<String> {
            let at = obj.find(&format!("\"{name}\""))?;
            let after = &obj[at + name.len() + 2..];
            let q = after.find('"')?;
            read_string(&after[q + 1..]).map(|(s, _)| s)
        };
        if let (Some(id), Some(name)) = (field("id"), field("name")) {
            let id_ok = !id.is_empty()
                && id.len() <= 40
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if id_ok {
                result.push((id, name));
            }
        }
        rest = &rest[obj_start + obj_end + 1..];
    }
    result
}

/// Testes dos espaços de save, do índice, da importação/exportação e da gravação de saída.
#[cfg(test)]
mod tests {
    use super::*;
    use fazendinha_wasm::types::{MapId, TILE};

    /// Fixa o ciclo completo criar → salvar → carregar → apagar, a limpeza do nome, a unicidade
    /// de nomes sem diferenciar maiúsculas e a recusa de um espaço ocupado.
    #[test]
    fn create_save_load_delete_round_trip() {
        let mut store = SaveStore::memory();
        assert!(store.latest().is_none());
        let p = store.create("  Sítio | Feliz  ", 1).unwrap();
        assert_eq!(p.name, "Sítio  Feliz");
        assert_eq!(store.active().map(|a| a.id.clone()), Some(p.id.clone()));
        assert!(
            store.load(&p.id).unwrap().is_none(),
            "a fresh profile has no save yet"
        );

        let mut game = Game::new();
        game.gold = 4321;
        game.day = 9;
        store.save_active(&game).unwrap();
        let loaded = store.load(&p.id).unwrap().unwrap();
        assert_eq!(loaded.gold, 4321);
        assert_eq!(loaded.day, 9);
        assert_eq!(store.latest().map(|l| l.id), Some(p.id.clone()));
        let slots = store.slots();
        assert!(slots[0].is_none() && slots[2].is_none());
        assert_eq!(
            slots[1].as_ref().unwrap().summary.as_ref().unwrap().gold,
            4321
        );

        assert!(
            store.create("sítio  feliz", 0).is_err(),
            "names are unique ignoring case"
        );
        assert!(store.create("Outra", 1).is_err(), "occupied slot");
        store.remove(&p.id).unwrap();
        assert!(store.active().is_none());
        assert!(store.slots().iter().all(Option::is_none));
    }

    /// Fixa que os três espaços guardam saves independentes e que não há quarto espaço.
    #[test]
    fn three_slots_are_independent() {
        let mut store = SaveStore::memory();
        let mut ids = Vec::new();
        for slot in 0..SLOT_LIMIT {
            let p = store.create(&format!("Fazenda {slot}"), slot).unwrap();
            let mut g = Game::new();
            g.gold = 100 * (slot as u32 + 1);
            store.save(&p.id, &g).unwrap();
            ids.push(p.id);
        }
        assert!(store.free_slot().is_none());
        assert!(store.create("Quarta", 0).is_err());
        for (slot, id) in ids.iter().enumerate() {
            assert_eq!(
                store.load(id).unwrap().unwrap().gold,
                100 * (slot as u32 + 1)
            );
        }
    }

    /// Fixa que um save corrompido é recuperado do `.bak` e que, com os dois corrompidos, o
    /// carregamento dá erro legível e o espaço aparece como corrompido.
    #[test]
    fn corrupt_save_falls_back_to_backup_and_reports_errors() {
        let mut store = SaveStore::memory();
        let p = store.create("Backup", 0).unwrap();
        let mut g = Game::new();
        g.gold = 777;
        store.save(&p.id, &g).unwrap();
        g.gold = 888;
        store.save(&p.id, &g).unwrap();
        // Estraga a cópia atual: o save anterior (no `.bak`) é usado.
        store
            .backend
            .set(&SaveStore::save_key(&p.id), "lixo", false)
            .unwrap();
        let slot = store.slots()[0].clone().unwrap();
        assert!(slot.from_backup && !slot.corrupt && slot.problem.is_some());
        assert_eq!(slot.summary.unwrap().gold, 777);
        assert_eq!(store.load(&p.id).unwrap().unwrap().gold, 777);
        // A cópia danificada foi guardada e sobrevive a dois salvamentos seguidos.
        let quarantine = format!("{}.corrupt", SaveStore::save_key(&p.id));
        store.save(&p.id, &g).unwrap();
        store.save(&p.id, &g).unwrap();
        assert_eq!(
            store.backend.get(&quarantine).unwrap().as_deref(),
            Some("lixo")
        );
        // Estraga as duas: erro legível, e o espaço continua listado como corrompido.
        store
            .backend
            .set(&SaveStore::save_key(&p.id), "lixo", false)
            .unwrap();
        store
            .backend
            .set(&format!("save_{}.bak", p.id), "lixo", false)
            .unwrap();
        assert!(store.load(&p.id).is_err());
        assert!(store.slots()[0].as_ref().unwrap().corrupt);
    }

    /// AUD-01: o save que derrubava a tela de título (um caractere multibyte na grade da mina)
    /// agora aparece como danificado, com o motivo, e não impede os outros espaços de abrir.
    /// Nada é apagado: o texto continua no armazenamento.
    #[test]
    fn a_save_that_used_to_panic_is_listed_as_damaged_beside_healthy_slots() {
        let mut store = SaveStore::memory();
        let bad = store.create("Quebrada", 0).unwrap();
        let good = store.create("Inteira", 1).unwrap();
        let mut g = Game::new();
        g.gold = 1234;
        store.save(&good.id, &g).unwrap();
        let text = g.export_save();
        let grid = text.lines().find(|l| l.starts_with("MINE|")).unwrap();
        let grid = grid.rsplit('|').next().unwrap();
        let broken = text.replace(grid, &format!("aé{}", &grid[3..]));
        let key = SaveStore::save_key(&bad.id);
        store.backend.set(&key, &broken, false).unwrap();
        let slots = store.slots();
        let damaged = slots[0].as_ref().unwrap();
        assert!(damaged.corrupt);
        assert!(damaged.problem.as_deref().unwrap().contains("MINE"));
        assert_eq!(
            slots[1].as_ref().unwrap().summary.as_ref().unwrap().gold,
            1234
        );
        assert!(store.load(&bad.id).is_err());
        assert_eq!(
            store.backend.get(&key).unwrap().as_deref(),
            Some(broken.as_str())
        );
    }

    /// Fixa que o índice sobrevive a serializar e ler de volta, que lixo vira índice vazio e
    /// que espaços repetidos/fora da faixa e ativos inexistentes são descartados.
    #[test]
    fn index_survives_round_trip_and_rejects_garbage() {
        let mut store = SaveStore::memory();
        store.create("Primeira", 0).unwrap();
        store.create("Segunda", 2).unwrap();
        let text = store.index.serialize();
        let parsed = Index::parse(&text);
        assert_eq!(parsed, store.index);
        assert_eq!(Index::parse("qualquer coisa"), Index::default());
        let dup = format!("{INDEX_HEADER}\nactive x\n0|a|0|Um\n0|b|0|Dois\n5|c|0|Fora\n");
        let parsed = Index::parse(&dup);
        assert_eq!(parsed.profiles.len(), 1);
        assert!(parsed.active.is_none());
    }

    /// Fixa que importar e exportar preserva o progresso em vários mapas (inclusive o andar da
    /// mina), que o texto exportado é idêntico ao importado e que não se importa sem espaço livre.
    #[test]
    fn import_and_export_keep_progress_in_every_map() {
        let mut store = SaveStore::memory();
        for (i, map) in [
            MapId::Farm,
            MapId::Town,
            MapId::Farmhouse,
            MapId::Mountain,
            MapId::Mine,
        ]
        .into_iter()
        .enumerate()
        {
            let mut g = Game::new();
            if map == MapId::Mine {
                g.enter_mine_floor(37);
            } else {
                g.map = map;
                g.px = 8.0 * TILE as f32;
                g.py = 8.0 * TILE as f32;
            }
            g.gold = 1000 + i as u32;
            let text = g.export_save();
            let p = store.import_text("Importada", &text);
            if i >= SLOT_LIMIT {
                assert!(p.is_err(), "no free slot left");
                continue;
            }
            let p = p.unwrap();
            let back = store.load(&p.id).unwrap().unwrap();
            assert_eq!(back.map, map);
            assert_eq!(back.gold, 1000 + i as u32);
            if map == MapId::Mine {
                assert_eq!(back.mine_floor, 37);
            }
            assert_eq!(store.export_text(&p.id).unwrap(), text);
        }
        assert!(store.import_text("x", "não é save").is_err());
    }

    /// Fixa que a gravação de saída guarda o estado mais recente uma única vez, que um save
    /// real posterior a descarta e que apagar a fazenda impede que ela volte.
    #[test]
    fn staged_exit_save_keeps_the_latest_state_and_never_revives_a_deleted_farm() {
        let mut store = SaveStore::memory();
        let p = store.create("Aba Fechada", 0).unwrap();
        let mut game = Game::new();
        store.save_active(&game).unwrap();
        // Jogou mais depois do último autosave; então a aba é ocultada.
        game.gold = 4321;
        game.day = 9;
        store.stage_exit_save(&game);
        assert!(write_staged(&mut store.backend));
        store.reload_index();
        let restored = store.load(&p.id).unwrap().unwrap();
        assert_eq!((restored.gold, restored.day), (4321, 9));
        assert!(
            !write_staged(&mut store.backend),
            "a staged save is written once"
        );

        // Um save de verdade depois da preparação vence: a cópia preparada é descartada.
        store.stage_exit_save(&game);
        game.gold = 5000;
        store.save_active(&game).unwrap();
        assert!(!write_staged(&mut store.backend));
        assert_eq!(store.load(&p.id).unwrap().unwrap().gold, 5000);

        // Apagar a fazenda descarta a cópia preparada, então ocultar a aba não a traz de volta.
        store.stage_exit_save(&game);
        store.remove(&p.id).unwrap();
        assert!(!write_staged(&mut store.backend));
        store.reload_index();
        assert!(store.slots().iter().all(|s| s.is_none()));
        assert!(store.load(&p.id).is_err());
    }

    /// AUD-05: `}` dentro de um nome não corta o objeto, pares substitutos viram emoji, escapes
    /// `\r \b \f` são entendidos e ids vazios ou longos demais são ignorados.
    #[test]
    fn legacy_profile_index_edge_cases() {
        let long = "a".repeat(41);
        let json = format!(
            r#"{{"profiles":[{{"name":"Sítio }} 🌻\r","id":"x_1"}},{{"id":"","name":"Vazio"}},{{"id":"{long}","name":"Longo"}},{{"id":"k-2","name":"Solto \ud83c fim"}}]}}"#
        );
        assert_eq!(
            parse_legacy_profiles(&json),
            vec![
                ("x_1".to_string(), "Sítio } \u{1F33B}\r".to_string()),
                ("k-2".to_string(), "Solto ? fim".to_string()),
            ]
        );
    }

    /// Fixa a leitura do índice JSON do jogo 2D, inclusive aspas escapadas no nome.
    #[test]
    fn legacy_profile_index_is_parsed() {
        let json = r#"{"active":"abc_1","profiles":[{"id":"abc_1","name":"Sítio \"Sol\"","updatedAt":5,"slot":0},{"id":"k9_x","name":"Vale","updatedAt":0,"slot":1}]}"#;
        let parsed = parse_legacy_profiles(json);
        assert_eq!(
            parsed,
            vec![
                ("abc_1".to_string(), "Sítio \"Sol\"".to_string()),
                ("k9_x".to_string(), "Vale".to_string())
            ]
        );
    }

    /// Fixa os textos de "quando foi salvo" (nunca, agora, minutos, singular de dia).
    #[test]
    fn relative_times_read_naturally() {
        assert_eq!(relative_time(0, 10), "ainda não salvo");
        assert_eq!(relative_time(1_000, 31_000), "salvo agora há pouco");
        assert_eq!(relative_time(1, 1 + 5 * 60_000), "salvo há 5 min");
        assert_eq!(relative_time(1, 1 + 86_400_000), "salvo há 1 dia");
    }

    /// Fixa, com arquivos de verdade numa pasta temporária: gravação atômica (sem `.tmp`
    /// sobrando) com `.bak`, exportação, apagar a última fazenda sobrevivendo a reabrir, e
    /// recuperação de um índice corrompido pelo `.bak`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn file_backend_writes_atomically_with_backup() {
        let dir = std::env::temp_dir().join(format!("faz_hd2d_test_{}", now_ms()));
        let mut store = SaveStore::open(Some(dir.clone()));
        let p = store.create("Arquivo", 0).unwrap();
        let mut g = Game::new();
        g.gold = 11;
        store.save(&p.id, &g).unwrap();
        g.gold = 22;
        store.save(&p.id, &g).unwrap();
        let mut reopened = SaveStore::open(Some(dir.clone()));
        assert_eq!(reopened.load(&p.id).unwrap().unwrap().gold, 22);
        assert!(dir.join(format!("save_{}.bak", p.id)).exists());
        assert!(!dir.join(format!("save_{}.tmp", p.id)).exists());
        let exported = reopened.export(&p.id).unwrap();
        assert!(std::path::Path::new(&exported).exists());

        // Apagar a última fazenda precisa sobreviver a reabrir (o `.bak` do índice não pode
        // ressuscitá-la).
        let mut store = SaveStore::open(Some(dir.clone()));
        store.remove(&p.id).unwrap();
        let mut reopened = SaveStore::open(Some(dir.clone()));
        assert!(
            reopened.slots().iter().all(|s| s.is_none()),
            "deleted farm came back after reopening"
        );
        assert!(!matches!(reopened.load(&p.id), Ok(Some(_))));

        // Um índice corrompido ainda recorre à cópia de segurança.
        let mut store = SaveStore::open(Some(dir.clone()));
        let q = store.create("Recuperável", 1).unwrap();
        store.save(&q.id, &g).unwrap();
        store.select(&q.id).unwrap();
        std::fs::write(dir.join("index.txt"), "lixo corrompido").unwrap();
        let reopened = SaveStore::open(Some(dir.clone()));
        assert!(
            reopened.slots()[1].is_some(),
            "corrupt index should recover from backup"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

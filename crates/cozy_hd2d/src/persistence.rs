//! Real save slots for the HD-2D app.
//!
//! * Three slots, each holding one `FAZ1` save produced by `Game::export_save` on the very `Game`
//!   instance Bevy is running (never a global or a copy).
//! * Desktop: plain files in the user's data directory (`%APPDATA%\FazendinhaValeVerde\hd2d` on
//!   Windows), written through a temporary file and an atomic rename, with the previous version
//!   kept as `.bak` and used automatically when the current file is unreadable.
//! * Browser: `localStorage` under its own `fazendinha_hd2d_v1:` namespace, so the 2D game's
//!   saves are never touched. 2D saves are only copied in when the player asks for it.
//! * Tests and automation use [`SaveStore::memory`] or `--save-dir` (never the player's saves).

use bevy::prelude::*;
use fazendinha_wasm::{save::validate_save, world::Game};

pub const SLOT_LIMIT: usize = 3;
pub const NAME_MAX: usize = 24;
const INDEX_KEY: &str = "index";
const INDEX_HEADER: &str = "HD2D-SLOTS 1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Milliseconds since the Unix epoch of the last successful save (0 = never saved).
    pub updated_at: u64,
    pub slot: usize,
}

/// What the slot list shows about a save without loading it into the running game.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveSummary {
    pub day: u32,
    pub season: &'static str,
    pub year: u32,
    pub gold: u32,
    pub map: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SlotInfo {
    pub profile: Profile,
    pub has_save: bool,
    pub summary: Option<SaveSummary>,
    /// The save exists but cannot be read (shown so the player can delete it).
    pub corrupt: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Index {
    active: Option<String>,
    profiles: Vec<Profile>,
}

impl Index {
    #[cfg(test)]
    fn parse(text: &str) -> Self {
        Self::parse_checked(text).unwrap_or_default()
    }

    /// `None` when the text is not an index at all (corrupt or foreign); a valid index with no
    /// farms is `Some` with no profiles — after the last farm is deleted, that is the truth.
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
            let (Some(slot), Some(id), Some(updated), Some(name)) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let (Ok(slot), Ok(updated)) = (slot.trim().parse::<usize>(), updated.trim().parse::<u64>()) else {
                continue;
            };
            let id = id.trim();
            if slot >= SLOT_LIMIT || !valid_id(id) || index.profiles.iter().any(|p| p.slot == slot || p.id == id) {
                continue;
            }
            index.profiles.push(Profile { id: id.to_string(), name: clean_name(name), updated_at: updated, slot });
        }
        if index.active.as_ref().is_some_and(|a| !index.profiles.iter().any(|p| &p.id == a)) {
            index.active = None;
        }
        Some(index)
    }

    fn serialize(&self) -> String {
        let mut s = format!("{INDEX_HEADER}\nactive {}\n", self.active.as_deref().unwrap_or("-"));
        let mut profiles = self.profiles.clone();
        profiles.sort_by_key(|p| p.slot);
        for p in profiles {
            s.push_str(&format!("{}|{}|{}|{}\n", p.slot, p.id, p.updated_at, p.name));
        }
        s
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Trims, removes characters the index format reserves and limits the name to 24 characters.
pub fn clean_name(name: &str) -> String {
    let filtered: String = name.chars().filter(|c| *c != '|' && !c.is_control()).collect();
    filtered.trim().chars().take(NAME_MAX).collect::<String>().trim().to_string()
}

/// Milliseconds since the Unix epoch (wall clock).
pub fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }
}

/// "agora há pouco", "há 5 min", "há 3 h", "há 2 dias".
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
            format!("salvo há {} {}", days, if days == 1 { "dia" } else { "dias" })
        }
    }
}

pub fn summarize(game: &Game) -> SaveSummary {
    SaveSummary { day: game.day, season: game.season.name(), year: game.year, gold: game.gold, map: game.map.name() }
}

thread_local! {
    /// Browser: the writes that would save the farm being played right now. The page writes them
    /// synchronously when the tab is hidden or closed (`hd2d_flush_exit_save`), because the Bevy
    /// loop does not run in a hidden tab. Every change to the slots discards them first, so a
    /// stale copy can never bring back a deleted farm or overwrite a newer save.
    static STAGED_EXIT_SAVE: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A picked save file: `(file name, text)`, or why it could not be read.
type PickedSave = Result<(String, String), String>;

/// Browser: `.faz` files the player picked, read outside the game loop and waiting for it.
static PICKED_SAVES: std::sync::Mutex<Vec<PickedSave>> = std::sync::Mutex::new(Vec::new());

/// Hands a picked save file to the game loop (see [`take_picked_saves`]).
#[cfg(any(test, target_arch = "wasm32"))]
pub fn queue_picked_save(file: PickedSave) {
    PICKED_SAVES.lock().unwrap_or_else(|e| e.into_inner()).push(file);
}

/// Save files picked since the last call (always empty on desktop, which imports a folder).
pub fn take_picked_saves() -> Vec<PickedSave> {
    std::mem::take(&mut *PICKED_SAVES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Farm name for an imported file: the file name without its extension, `_`/`-` as spaces and
/// without the time stamp an export adds (`minha-fazenda-1733312345.faz` → `minha fazenda`).
pub fn import_name_from_file(file: &str) -> String {
    let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let stem = match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.len() <= 4 => stem,
        _ => file,
    };
    let mut words: Vec<&str> = stem.split(['_', '-', ' ']).filter(|w| !w.is_empty()).collect();
    if words.len() > 1 && words.last().is_some_and(|w| w.len() >= 9 && w.chars().all(|c| c.is_ascii_digit())) {
        words.pop();
    }
    words.join(" ")
}

pub fn discard_staged_exit_save() {
    STAGED_EXIT_SAVE.with(|s| s.borrow_mut().clear());
}

/// Writes the staged exit save once. Returns whether a save was written.
#[cfg(any(test, target_arch = "wasm32"))]
fn write_staged(backend: &mut Backend) -> bool {
    let writes = STAGED_EXIT_SAVE.with(|s| std::mem::take(&mut *s.borrow_mut()));
    !writes.is_empty() && writes.iter().all(|(key, value)| backend.set(key, value, true).is_ok())
}

/// Browser: called by the page on `pagehide` and when the tab is hidden.
#[cfg(target_arch = "wasm32")]
pub fn flush_staged_exit_save() -> bool {
    write_staged(&mut Backend::Browser)
}

/// Key/value storage behind the slots.
enum Backend {
    /// In-memory store for tests and automated runs.
    Memory(std::collections::HashMap<String, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Files(std::path::PathBuf),
    #[cfg(target_arch = "wasm32")]
    Browser,
}

#[cfg(target_arch = "wasm32")]
const WEB_PREFIX: &str = "fazendinha_hd2d_v1:";
#[cfg(target_arch = "wasm32")]
fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

impl Backend {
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
                let storage = local_storage().ok_or("O navegador bloqueou o armazenamento local.")?;
                storage.get_item(&format!("{WEB_PREFIX}{key}")).map_err(|_| "Não foi possível ler o armazenamento do navegador.".to_string())
            }
        }
    }

    /// The previous version of `key`, when the backend keeps one.
    fn get_backup(&self, key: &str) -> Option<String> {
        match self {
            Backend::Memory(m) => m.get(&format!("{key}.bak")).cloned(),
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Files(dir) => std::fs::read_to_string(dir.join(format!("{key}.bak"))).ok(),
            #[cfg(target_arch = "wasm32")]
            Backend::Browser => local_storage()?.get_item(&format!("{WEB_PREFIX}{key}.bak")).ok().flatten(),
        }
    }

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
                std::fs::create_dir_all(&*dir).map_err(|e| format!("Não foi possível criar a pasta de saves {}: {e}", dir.display()))?;
                let path = dir.join(format!("{key}.txt"));
                let tmp = dir.join(format!("{key}.tmp"));
                std::fs::write(&tmp, value).map_err(|e| format!("Não foi possível gravar o save: {e}"))?;
                if keep_backup && path.exists() {
                    let _ = std::fs::copy(&path, dir.join(format!("{key}.bak")));
                }
                std::fs::rename(&tmp, &path).map_err(|e| format!("Não foi possível concluir o save: {e}"))
            }
            #[cfg(target_arch = "wasm32")]
            Backend::Browser => {
                let storage = local_storage().ok_or("O navegador bloqueou o armazenamento local.")?;
                let full = format!("{WEB_PREFIX}{key}");
                if keep_backup {
                    if let Ok(Some(old)) = storage.get_item(&full) {
                        let _ = storage.set_item(&format!("{full}.bak"), &old);
                    }
                }
                storage.set_item(&full, value).map_err(|_| "O armazenamento do navegador está cheio ou bloqueado.".to_string())
            }
        }
    }

    fn remove(&mut self, key: &str) {
        match self {
            Backend::Memory(m) => {
                m.remove(key);
                m.remove(&format!("{key}.bak"));
            }
            #[cfg(not(target_arch = "wasm32"))]
            Backend::Files(dir) => {
                let _ = std::fs::remove_file(dir.join(format!("{key}.txt")));
                let _ = std::fs::remove_file(dir.join(format!("{key}.bak")));
            }
            #[cfg(target_arch = "wasm32")]
            Backend::Browser => {
                if let Some(s) = local_storage() {
                    let _ = s.remove_item(&format!("{WEB_PREFIX}{key}"));
                    let _ = s.remove_item(&format!("{WEB_PREFIX}{key}.bak"));
                }
            }
        }
    }
}

#[derive(Resource)]
pub struct SaveStore {
    backend: Backend,
    index: Index,
    /// Where saves live, shown in the menus.
    pub location: String,
    /// Bumped on every change so menus know to redraw.
    pub revision: u32,
    next_id: u32,
}

impl SaveStore {
    /// In-memory slots (tests, captures, benchmarks).
    pub fn memory() -> Self {
        Self { backend: Backend::Memory(Default::default()), index: Index::default(), location: "memória (sessão de teste)".into(), revision: 0, next_id: 0 }
    }

    /// The player's real save location for this platform. `dir` overrides it on desktop.
    pub fn open(dir: Option<std::path::PathBuf>) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let mut store = {
            let dir = dir.unwrap_or_else(default_save_dir);
            let location = dir.display().to_string();
            Self { backend: Backend::Files(dir), index: Index::default(), location, revision: 0, next_id: 0 }
        };
        #[cfg(target_arch = "wasm32")]
        let mut store = {
            let _ = dir;
            Self { backend: Backend::Browser, index: Index::default(), location: "este navegador (armazenamento local)".into(), revision: 0, next_id: 0 }
        };
        store.reload_index();
        store
    }

    fn reload_index(&mut self) {
        // The backup is only used when the index itself is missing or unreadable. A valid empty
        // index is never "repaired" from the backup: that would bring deleted farms back.
        let backup = |b: &Backend| b.get_backup(INDEX_KEY).and_then(|t| Index::parse_checked(&t)).unwrap_or_default();
        self.index = match self.backend.get(INDEX_KEY) {
            Ok(Some(text)) => Index::parse_checked(&text).unwrap_or_else(|| backup(&self.backend)),
            _ => backup(&self.backend),
        };
        self.revision += 1;
    }

    fn persist_index(&mut self) -> Result<(), String> {
        discard_staged_exit_save();
        self.revision += 1;
        let text = self.index.serialize();
        self.backend.set(INDEX_KEY, &text, true)
    }

    fn save_key(id: &str) -> String {
        format!("save_{id}")
    }

    fn make_id(&mut self) -> String {
        self.next_id += 1;
        let mut id = format!("s{:x}_{}", now_ms(), self.next_id);
        while self.index.profiles.iter().any(|p| p.id == id) {
            self.next_id += 1;
            id = format!("s{:x}_{}", now_ms(), self.next_id);
        }
        id
    }

    pub fn active(&self) -> Option<&Profile> {
        self.index.active.as_ref().and_then(|a| self.index.profiles.iter().find(|p| &p.id == a))
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.index.profiles.iter().find(|p| p.id == id)
    }

    /// Slots 0..3 in order; `None` for an empty slot.
    pub fn slots(&self) -> [Option<SlotInfo>; SLOT_LIMIT] {
        std::array::from_fn(|slot| {
            let p = self.index.profiles.iter().find(|p| p.slot == slot)?;
            let text = self.backend.get(&Self::save_key(&p.id)).ok().flatten();
            let parsed = text.as_deref().map(Game::from_save);
            Some(SlotInfo {
                profile: p.clone(),
                has_save: text.is_some(),
                summary: parsed.as_ref().and_then(|r| r.as_ref().ok()).map(summarize),
                corrupt: matches!(parsed, Some(Err(_))),
            })
        })
    }

    /// The most recently saved profile that has a save (for "Continuar").
    pub fn latest(&self) -> Option<Profile> {
        self.index
            .profiles
            .iter()
            .filter(|p| p.updated_at > 0 && matches!(self.backend.get(&Self::save_key(&p.id)), Ok(Some(_))))
            .max_by_key(|p| p.updated_at)
            .cloned()
    }

    pub fn free_slot(&self) -> Option<usize> {
        (0..SLOT_LIMIT).find(|s| !self.index.profiles.iter().any(|p| p.slot == *s))
    }

    /// Creates a profile in `slot` and makes it active. Nothing is written for the game yet.
    pub fn create(&mut self, name: &str, slot: usize) -> Result<Profile, String> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err("Digite um nome para a fazenda.".into());
        }
        if slot >= SLOT_LIMIT || self.index.profiles.iter().any(|p| p.slot == slot) {
            return Err("Escolha um espaço vazio para a fazenda.".into());
        }
        if self.index.profiles.iter().any(|p| p.name.to_lowercase() == name.to_lowercase()) {
            return Err("Esse nome já está em uso em outro espaço.".into());
        }
        let profile = Profile { id: self.make_id(), name, updated_at: 0, slot };
        self.index.profiles.push(profile.clone());
        self.index.active = Some(profile.id.clone());
        if let Err(e) = self.persist_index() {
            self.index.profiles.retain(|p| p.id != profile.id);
            self.index.active = None;
            return Err(e);
        }
        Ok(profile)
    }

    pub fn select(&mut self, id: &str) -> Result<(), String> {
        if self.profile(id).is_none() {
            return Err("Fazenda não encontrada.".into());
        }
        self.index.active = Some(id.to_string());
        self.persist_index()
    }

    /// Writes `game` to the active slot.
    pub fn save_active(&mut self, game: &Game) -> Result<(), String> {
        let id = self.index.active.clone().ok_or("Escolha um espaço de save antes de jogar.")?;
        self.save(&id, game)
    }

    pub fn save(&mut self, id: &str, game: &Game) -> Result<(), String> {
        if self.profile(id).is_none() {
            return Err("Fazenda não encontrada.".into());
        }
        let text = game.export_save();
        validate_save(&text).map_err(|e| e.message().to_string())?;
        self.backend.set(&Self::save_key(id), &text, true)?;
        if let Some(p) = self.index.profiles.iter_mut().find(|p| p.id == id) {
            p.updated_at = now_ms().max(1);
        }
        self.persist_index()
    }

    /// Whether saves outlive the session (false for the in-memory store of automated runs).
    pub fn is_persistent(&self) -> bool {
        !matches!(self.backend, Backend::Memory(_))
    }

    /// Stages what `save_active` would write for `game`, for the page to write when the tab
    /// is hidden or closed. Nothing is written now.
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
            Some(vec![(Self::save_key(id), text), (INDEX_KEY.to_string(), index.serialize())])
        })();
        STAGED_EXIT_SAVE.with(|s| *s.borrow_mut() = writes.unwrap_or_default());
    }

    /// Restores the save of `id`, falling back to its backup when the current copy is damaged.
    /// `Ok(None)` means the profile exists but was never saved (start a new game in it).
    pub fn load(&self, id: &str) -> Result<Option<Game>, String> {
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
                Some(Ok(game)) => Ok(Some(game)),
                _ => Err(format!("{} O espaço pode ser apagado para recomeçar.", err.message())),
            },
        }
    }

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

    /// Imports a `FAZ1` text into a free slot under `name`.
    pub fn import_text(&mut self, name: &str, text: &str) -> Result<Profile, String> {
        let game = Game::from_save(text).map_err(|e| e.message().to_string())?;
        let slot = self.free_slot().ok_or("Os três espaços de save estão ocupados. Apague um antes de importar.")?;
        let mut base = clean_name(name);
        if base.is_empty() {
            base = "Fazenda importada".into();
        }
        let mut candidate = base.clone();
        let mut n = 2;
        while self.index.profiles.iter().any(|p| p.name.to_lowercase() == candidate.to_lowercase()) {
            candidate = clean_name(&format!("{} {}", base.chars().take(NAME_MAX - 3).collect::<String>(), n));
            n += 1;
        }
        let previous_active = self.index.active.clone();
        let profile = self.create(&candidate, slot)?;
        if let Err(e) = self.save(&profile.id, &game) {
            let _ = self.remove(&profile.id);
            self.index.active = previous_active;
            return Err(e);
        }
        self.index.active = previous_active;
        self.persist_index()?;
        Ok(profile)
    }

    /// The `FAZ1` text of a slot (for exporting).
    pub fn export_text(&self, id: &str) -> Result<String, String> {
        self.backend.get(&Self::save_key(id))?.ok_or_else(|| "Este espaço ainda não tem progresso salvo.".to_string())
    }

    /// Names of 2D-game saves found in this browser that can be imported.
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

    /// Copies the 2D game's saves into free slots. The 2D saves are left untouched.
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

    /// Desktop: folder scanned by "Importar save".
    #[cfg(not(target_arch = "wasm32"))]
    pub fn import_dir(&self) -> Option<std::path::PathBuf> {
        match &self.backend {
            Backend::Files(dir) => Some(dir.join("importar")),
            _ => None,
        }
    }

    /// Desktop: imports every `.faz`/`.txt` file in the import folder (moved to `importados/`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn import_from_dir(&mut self) -> Result<usize, String> {
        let dir = self.import_dir().ok_or("Importação indisponível nesta sessão.")?;
        let _ = std::fs::create_dir_all(&dir);
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .map_err(|e| format!("Não foi possível abrir {}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("faz") || x.eq_ignore_ascii_case("txt")))
            .collect();
        files.sort();
        if files.is_empty() {
            return Err(format!("Coloque um arquivo .faz em {} e tente de novo.", dir.display()));
        }
        let done = dir.join("importados");
        let mut imported = 0;
        let mut last_err = None;
        for f in files {
            let name = import_name_from_file(&f.file_name().unwrap_or_default().to_string_lossy());
            match std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|t| self.import_text(&name, &t)) {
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

    /// Writes a copy of the slot's save for the player to keep. Returns where it went.
    pub fn export(&self, id: &str) -> Result<String, String> {
        let text = self.export_text(id)?;
        let name = self.profile(id).map(|p| p.name.clone()).unwrap_or_default();
        let slug: String = name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let file = format!("{}-{}.faz", if slug.is_empty() { "fazenda" } else { &slug }, now_ms() / 1000);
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

#[cfg(not(target_arch = "wasm32"))]
pub fn default_save_dir() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("FazendinhaValeVerde").join("hd2d")
}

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
    let a: web_sys::HtmlAnchorElement = document.create_element("a").map_err(fail)?.dyn_into().map_err(|_| "Elemento inválido.".to_string())?;
    a.set_href(&url);
    a.set_download(file);
    a.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

/// Browser: opens the system file picker for a `.faz` save. The file is read in the background
/// and reaches the game loop through [`take_picked_saves`] (the import happens there).
#[cfg(target_arch = "wasm32")]
pub fn browser_pick_save_file() -> Result<(), String> {
    use wasm_bindgen::{closure::Closure, JsCast};
    let unreadable = || "Não foi possível ler o arquivo escolhido.".to_string();
    let document = web_sys::window().and_then(|w| w.document()).ok_or("Documento indisponível.")?;
    let input: web_sys::HtmlInputElement = document
        .create_element("input")
        .ok()
        .and_then(|e| e.dyn_into().ok())
        .ok_or("O navegador não abriu o seletor de arquivos.")?;
    input.set_type("file");
    input.set_accept(".faz,.txt,text/plain");
    input.set_hidden(true);
    // Kept in the page while the picker is open (some browsers need that), removed after.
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
            queue_picked_save(done.result().ok().and_then(|text| text.as_string()).map(|text| (name, text)).ok_or_else(unreadable));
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

/// Reads the 2D game's profiles (`fazendinha_profiles_v2`) and legacy single save.
#[cfg(target_arch = "wasm32")]
fn legacy_browser_saves() -> Vec<(String, String)> {
    let Some(storage) = local_storage() else { return Vec::new() };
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

/// Extracts `(id, name)` pairs from the 2D profile index JSON without a JSON dependency.
#[cfg(any(target_arch = "wasm32", test))]
pub fn parse_legacy_profiles(json: &str) -> Vec<(String, String)> {
    fn read_string(s: &str) -> Option<(String, usize)> {
        let mut out = String::new();
        let mut chars = s.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => return Some((out, i + 1)),
                '\\' => match chars.next()?.1 {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'u' => {
                        let hex: String = (0..4).filter_map(|_| chars.next().map(|(_, c)| c)).collect();
                        out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('?'));
                    }
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        None
    }
    let mut result = Vec::new();
    let Some(start) = json.find("\"profiles\"") else { return result };
    let mut rest = &json[start..];
    while let Some(obj_start) = rest.find('{') {
        let Some(obj_end) = rest[obj_start..].find('}') else { break };
        let obj = &rest[obj_start..obj_start + obj_end];
        let field = |name: &str| -> Option<String> {
            let at = obj.find(&format!("\"{name}\""))?;
            let after = &obj[at + name.len() + 2..];
            let q = after.find('"')?;
            read_string(&after[q + 1..]).map(|(s, _)| s)
        };
        if let (Some(id), Some(name)) = (field("id"), field("name")) {
            if valid_id(&id) || id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                result.push((id, name));
            }
        }
        rest = &rest[obj_start + obj_end + 1..];
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use fazendinha_wasm::types::{MapId, TILE};

    #[test]
    fn create_save_load_delete_round_trip() {
        let mut store = SaveStore::memory();
        assert!(store.latest().is_none());
        let p = store.create("  Sítio | Feliz  ", 1).unwrap();
        assert_eq!(p.name, "Sítio  Feliz");
        assert_eq!(store.active().map(|a| a.id.clone()), Some(p.id.clone()));
        assert!(store.load(&p.id).unwrap().is_none(), "a fresh profile has no save yet");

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
        assert_eq!(slots[1].as_ref().unwrap().summary.as_ref().unwrap().gold, 4321);

        assert!(store.create("sítio  feliz", 0).is_err(), "names are unique ignoring case");
        assert!(store.create("Outra", 1).is_err(), "occupied slot");
        store.remove(&p.id).unwrap();
        assert!(store.active().is_none());
        assert!(store.slots().iter().all(Option::is_none));
    }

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
            assert_eq!(store.load(id).unwrap().unwrap().gold, 100 * (slot as u32 + 1));
        }
    }

    #[test]
    fn corrupt_save_falls_back_to_backup_and_reports_errors() {
        let mut store = SaveStore::memory();
        let p = store.create("Backup", 0).unwrap();
        let mut g = Game::new();
        g.gold = 777;
        store.save(&p.id, &g).unwrap();
        g.gold = 888;
        store.save(&p.id, &g).unwrap();
        // Damage the current copy: the previous save is used.
        store.backend.set(&SaveStore::save_key(&p.id), "lixo", false).unwrap();
        assert_eq!(store.load(&p.id).unwrap().unwrap().gold, 777);
        // Damage both: a readable error, and the slot is still listed as corrupt.
        store.backend.set(&format!("save_{}.bak", p.id), "lixo", false).unwrap();
        assert!(store.load(&p.id).is_err());
        assert!(store.slots()[0].as_ref().unwrap().corrupt);
    }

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

    #[test]
    fn import_and_export_keep_progress_in_every_map() {
        let mut store = SaveStore::memory();
        for (i, map) in [MapId::Farm, MapId::Town, MapId::Farmhouse, MapId::Mountain, MapId::Mine].into_iter().enumerate() {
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

    #[test]
    fn staged_exit_save_keeps_the_latest_state_and_never_revives_a_deleted_farm() {
        let mut store = SaveStore::memory();
        let p = store.create("Aba Fechada", 0).unwrap();
        let mut game = Game::new();
        store.save_active(&game).unwrap();
        // Played on after the last autosave, then the tab is hidden.
        game.gold = 4321;
        game.day = 9;
        store.stage_exit_save(&game);
        assert!(write_staged(&mut store.backend));
        store.reload_index();
        let restored = store.load(&p.id).unwrap().unwrap();
        assert_eq!((restored.gold, restored.day), (4321, 9));
        assert!(!write_staged(&mut store.backend), "a staged save is written once");

        // A real save after staging wins: the staged copy is dropped.
        store.stage_exit_save(&game);
        game.gold = 5000;
        store.save_active(&game).unwrap();
        assert!(!write_staged(&mut store.backend));
        assert_eq!(store.load(&p.id).unwrap().unwrap().gold, 5000);

        // Deleting the farm drops the staged copy, so hiding the tab cannot bring it back.
        store.stage_exit_save(&game);
        store.remove(&p.id).unwrap();
        assert!(!write_staged(&mut store.backend));
        store.reload_index();
        assert!(store.slots().iter().all(|s| s.is_none()));
        assert!(store.load(&p.id).is_err());
    }

    #[test]
    fn legacy_profile_index_is_parsed() {
        let json = r#"{"active":"abc_1","profiles":[{"id":"abc_1","name":"Sítio \"Sol\"","updatedAt":5,"slot":0},{"id":"k9_x","name":"Vale","updatedAt":0,"slot":1}]}"#;
        let parsed = parse_legacy_profiles(json);
        assert_eq!(parsed, vec![("abc_1".to_string(), "Sítio \"Sol\"".to_string()), ("k9_x".to_string(), "Vale".to_string())]);
    }

    #[test]
    fn relative_times_read_naturally() {
        assert_eq!(relative_time(0, 10), "ainda não salvo");
        assert_eq!(relative_time(1_000, 31_000), "salvo agora há pouco");
        assert_eq!(relative_time(0 + 1, 1 + 5 * 60_000), "salvo há 5 min");
        assert_eq!(relative_time(1, 1 + 86_400_000), "salvo há 1 dia");
    }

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
        let reopened = SaveStore::open(Some(dir.clone()));
        assert_eq!(reopened.load(&p.id).unwrap().unwrap().gold, 22);
        assert!(dir.join(format!("save_{}.bak", p.id)).exists());
        assert!(!dir.join(format!("save_{}.tmp", p.id)).exists());
        let exported = reopened.export(&p.id).unwrap();
        assert!(std::path::Path::new(&exported).exists());

        // Deleting the last farm must survive a restart (the index backup must not revive it).
        let mut store = SaveStore::open(Some(dir.clone()));
        store.remove(&p.id).unwrap();
        let reopened = SaveStore::open(Some(dir.clone()));
        assert!(reopened.slots().iter().all(|s| s.is_none()), "deleted farm came back after reopening");
        assert!(!matches!(reopened.load(&p.id), Ok(Some(_))));

        // A corrupt index still falls back to the backup copy.
        let mut store = SaveStore::open(Some(dir.clone()));
        let q = store.create("Recuperável", 1).unwrap();
        store.save(&q.id, &g).unwrap();
        store.select(&q.id).unwrap();
        std::fs::write(dir.join("index.txt"), "lixo corrompido").unwrap();
        let reopened = SaveStore::open(Some(dir.clone()));
        assert!(reopened.slots()[1].is_some(), "corrupt index should recover from backup");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

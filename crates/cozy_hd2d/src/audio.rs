//! Som sintetizado do app HD-2D: efeitos (SFX) tirados da fila da simulação e uma ambiência
//! musical suave que acompanha a área.
//!
//! Não há nenhum arquivo de áudio: cada som é um tom senoidal (`bevy::audio::Pitch`) com
//! frequência e duração fixas. Ao ar livre tocam sininhos pastorais (mais lentos e graves à
//! noite), em interiores uma caixinha de música, e na mina notas graves espaçadas, como gotas.
//! Mudo e volume vêm de `UiState`; nada toca na tela de pausa.
//!
//! Arquitetura: a simulação (`Game`, núcleo em Rust puro) não toca som; ela só enfileira códigos
//! `SFX_*` (`Game::push_sfx`). Este módulo, do lado da apresentação (ECS do Bevy), esvazia essa
//! fila a cada quadro com `Game::pop_sfx` e cria uma entidade de áudio por som. Sistema único:
//! `update_audio`, chamado no fim da cadeia do `Update` (ver `main.rs`).

use std::{collections::HashMap, time::Duration};

use bevy::{
    audio::{AudioPlayer, Pitch, PlaybackSettings, Volume},
    prelude::*,
};
use fazendinha_wasm::world::{
    SFX_CHICKEN, SFX_CHOP, SFX_COIN, SFX_COW, SFX_DOOR, SFX_EAT, SFX_ERROR, SFX_HARVEST, SFX_HEART,
    SFX_HOE, SFX_PICK, SFX_PLANT, SFX_SCYTHE, SFX_SHEEP, SFX_UPGRADE, SFX_WATER,
};

use crate::{
    scene::{ActiveScene, LightingKind},
    sim::{Screen, SimResource, UiState},
};

/// Estado do áudio entre quadros: relógio da melodia ambiente e cache de tons.
///
/// É um `Resource` do Bevy: um valor global único, guardado no `World` e acessado pelos
/// sistemas com `Res<AudioState>` (leitura) ou `ResMut<AudioState>` (escrita). Parecido com um
/// "singleton" de um `GameManager` no Unity, mas o agendador do Bevy sabe quem lê e quem escreve.
#[derive(Resource)]
pub struct AudioState {
    /// Segundos reais até a próxima nota da ambiência; ao chegar a `<= 0` toca uma nota.
    note_timer: f32,
    /// Posição na melodia (índice que cresce sem parar; usa-se `step % melodia.len()`).
    step: usize,
    /// Cache de tons já criados, por `(frequência × 10 em inteiro, duração em ms)`.
    ///
    /// Cada `Pitch` é um asset; sem o cache, cada som criaria um asset novo. Com ele, cada tom
    /// distinto é criado uma vez e depois só o `Handle` (uma referência contada) é clonado.
    pitches: HashMap<(u32, u64), Handle<Pitch>>,
    /// SFX tocados desde o início (para testes e telemetria).
    pub sfx_played: u64,
}

impl Default for AudioState {
    /// Estado inicial: a primeira nota da ambiência toca 1,5 s depois do início.
    fn default() -> Self {
        Self {
            note_timer: 1.5,
            step: 0,
            pitches: HashMap::new(),
            sfx_played: 0,
        }
    }
}

impl AudioState {
    /// Devolve o `Handle` do tom `freq` (Hz) com duração `ms` (milissegundos), criando o asset
    /// só na primeira vez.
    ///
    /// A chave arredonda a frequência para décimos de Hz (`(freq * 10) as u32`), o suficiente
    /// para distinguir todas as notas usadas aqui. `Assets<Pitch>` é a coleção de assets desse
    /// tipo; `assets.add` guarda o valor e devolve o `Handle` que a entidade de áudio usa.
    fn pitch(&mut self, assets: &mut Assets<Pitch>, freq: f32, ms: u64) -> Handle<Pitch> {
        self.pitches
            .entry(((freq * 10.0) as u32, ms))
            .or_insert_with(|| assets.add(Pitch::new(freq, Duration::from_millis(ms))))
            .clone()
    }
}

/// Tom de cada efeito sonoro da simulação: `(frequência em Hz, duração em ms)`.
///
/// Sons "pesados" (enxada, machado, vaca, erro) ficam graves (130–185 Hz); sons de recompensa
/// (moeda, coração, colheita) ficam agudos (660–784 Hz). Códigos desconhecidos tocam um tom
/// neutro de 392 Hz (sol). `sfx` é um código `SFX_*` do núcleo.
pub fn sfx_tone(sfx: u8) -> (f32, u64) {
    match sfx {
        SFX_HOE => (185.0, 75),
        SFX_WATER => (520.0, 95),
        SFX_PLANT => (440.0, 65),
        SFX_HARVEST => (660.0, 110),
        SFX_SCYTHE => (350.0, 65),
        SFX_CHOP => (155.0, 85),
        SFX_PICK => (295.0, 70),
        SFX_COIN | SFX_UPGRADE => (784.0, 120),
        SFX_HEART => (698.0, 130),
        SFX_COW => (146.0, 180),
        SFX_CHICKEN => (880.0, 70),
        SFX_SHEEP => (262.0, 140),
        SFX_DOOR => (247.0, 90),
        SFX_EAT => (494.0, 95),
        SFX_ERROR => (130.0, 110),
        _ => (392.0, 60),
    }
}

/// Melodia do dia: cada nota é `(frequência em Hz, segundos até a próxima nota, duração em ms)`.
///
/// Notas: dó5 (523,25), mi5 (659,25), sol5 (783,99), ré5 (587,33), si4 (493,88), sol4 (392),
/// lá4 (440). Os intervalos longos (1,4–2,8 s) deixam silêncio entre as notas: é ambiência,
/// não música contínua. Aumentar o segundo valor deixa a ambiência mais esparsa.
const DAY: &[(f32, f32, u64)] = &[
    (523.25, 1.8, 220),
    (659.25, 1.4, 200),
    (783.99, 2.2, 260),
    (659.25, 1.6, 200),
    (587.33, 1.5, 210),
    (493.88, 2.6, 250),
    (392.00, 2.8, 260),
    (440.00, 1.9, 210),
];
/// Melodia da noite ao ar livre: sol4, si4, lá4 e mi4, mais grave, lenta (2,9–4 s) e com notas
/// mais longas que a do dia. Mesmo formato de `DAY`.
const NIGHT: &[(f32, f32, u64)] = &[
    (392.00, 3.2, 320),
    (493.88, 2.9, 300),
    (440.00, 3.6, 340),
    (329.63, 4.0, 360),
];
/// Caixinha de música dos interiores: notas agudas e curtas (mi5 a lá5). Mesmo formato de `DAY`.
const INDOOR: &[(f32, f32, u64)] = &[
    (659.25, 2.0, 180),
    (783.99, 2.0, 180),
    (880.00, 2.4, 200),
    (783.99, 2.2, 180),
    (698.46, 2.6, 200),
    (587.33, 3.0, 220),
];
/// Mina: notas graves (sol3, lá3, fá3, mi3) e uma "gota" aguda e curtíssima (mi6, 40 ms).
/// Mesmo formato de `DAY`.
const MINE: &[(f32, f32, u64)] = &[
    (196.00, 3.6, 240),
    (220.00, 4.4, 220),
    (174.61, 3.2, 260),
    (1318.5, 5.0, 40),
    (164.81, 4.0, 260),
];

/// Toca os SFX enfileirados pela simulação e a próxima nota da ambiência, quando for a hora.
///
/// Sistema do Bevy (função cujos parâmetros o agendador preenche): `Commands` enfileira a
/// criação de entidades, `Res`/`ResMut` dão acesso a recursos, `Time` dá o tempo do quadro.
/// Roda a cada quadro, no grupo de apresentação da cadeia do `Update`, depois de
/// `step_simulation` (então os sons deste quadro já estão na fila).
///
/// Algoritmo:
///
/// ```text
/// volume = 0 se mudo, senão ui.volume limitado a 0..1
/// 1. enquanto a fila de SFX não estiver vazia:
///      tira um código; se volume = 0 ou fora do jogo, descarta;
///      senão cria uma entidade AudioPlayer com o tom do código (ganho 0,14 × volume)
/// 2. se mudo ou pausado: fim
/// 3. note_timer -= dt; se ainda > 0: fim
/// 4. escolhe a melodia (título, mina, interior, noite ou dia) e toca a nota `step`;
///    note_timer = espera dessa nota
/// ```
///
/// Efeitos colaterais: esvazia a fila de SFX do `Game` (por isso `ResMut<SimResource>`), cria
/// entidades de áudio com `PlaybackSettings::DESPAWN` (o Bevy as destrói quando o som termina),
/// pode criar assets `Pitch` novos. A "noite" do áudio é antes das 06:00 (360 min) ou depois
/// das 19:00 (1140 min) do relógio do jogo; depois da meia-noite `minutes` passa de 1440 e
/// continua contando como noite.
pub fn update_audio(
    mut commands: Commands,
    time: Res<Time>,
    mut sim: ResMut<SimResource>,
    ui: Res<UiState>,
    active: Res<ActiveScene>,
    mut state: ResMut<AudioState>,
    mut pitches: ResMut<Assets<Pitch>>,
) {
    // Volume linear 0..1 escolhido pelo jogador (0 quando mudo).
    let volume = if ui.muted {
        0.0
    } else {
        ui.volume.clamp(0.0, 1.0)
    };
    // Sempre esvazia a fila: assim os sons não se acumulam enquanto o jogo está mudo ou pausado
    // (senão, ao voltar, todos tocariam de uma vez).
    loop {
        let sfx = sim.game.pop_sfx();
        // `0` é o sinal de "fila vazia" de `Game::pop_sfx`.
        if sfx == 0 {
            break;
        }
        if volume <= 0.0 || ui.screen != Screen::Playing {
            continue;
        }
        let (freq, ms) = sfx_tone(sfx);
        let handle = state.pitch(&mut pitches, freq, ms);
        state.sfx_played += 1;
        commands.spawn((
            AudioPlayer(handle),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.14 * volume)),
        ));
    }
    // A ambiência continua no menu principal, mas para na pausa.
    if volume <= 0.0 || ui.screen == Screen::Paused {
        return;
    }
    state.note_timer -= time.delta_secs();
    if state.note_timer > 0.0 {
        return;
    }
    // Minutos de jogo desde 00:00 do dia corrente (06:00 = 360; pode passar de 1440).
    let m = sim.game.minutes;
    let night = !(360.0..=1140.0).contains(&m);
    // Melodia e ganho (fração do volume) pela tela e pelo tipo de iluminação da cena ativa.
    let (melody, gain) = match (ui.screen, active.lighting) {
        (Screen::MainMenu, _) => (DAY, 0.035),
        (_, Some(LightingKind::Mine)) => (MINE, 0.030),
        (_, Some(LightingKind::Interior)) => (INDOOR, 0.026),
        _ if night => (NIGHT, 0.030),
        _ => (DAY, 0.035),
    };
    // `step` é compartilhado entre as melodias: ao trocar de área a nova melodia continua do
    // índice `step % len`, sem reiniciar.
    let (freq, wait, ms) = melody[state.step % melody.len()];
    state.step = state.step.wrapping_add(1);
    state.note_timer = wait;
    let handle = state.pitch(&mut pitches, freq, ms);
    commands.spawn((
        AudioPlayer(handle),
        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(gain * volume)),
    ));
}

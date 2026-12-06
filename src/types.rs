//! Tipos e tabelas do domínio: o vocabulário que o resto do núcleo de simulação usa.
//!
//! Aqui ficam os dados "puros" do jogo, sem lógica de mundo, compartilhados pela simulação
//! (`world::Game`), pelo save (`save.rs`), pelo renderizador 2D (`render`) e pelo app HD-2D
//! (`crates/cozy_hd2d`, que importa este módulo como `fazendinha_wasm::types`):
//!
//! * constantes de tela, de grid e de mochila (`SCREEN_W`, `TILE`, `INV_SIZE`…);
//! * enums `#[repr(u8)]` gravados no save como número: `Season`, `Weather`, `MapId`,
//!   `CropKind`, `AnimalKind`, `FishingMode`;
//! * o **espaço de ids de item** (`ITEM_*`: cada tipo de item é um `u16`) e as funções que
//!   respondem perguntas sobre um id (`item_name`, `item_sell_price`, `item_edible_energy`…);
//! * as tabelas constantes de culturas (`CROPS`) e de peixes (`FISHES`);
//! * os registros de estado guardados dentro do `Game`: `InvSlot`, `FishingState`, `Animal`,
//!   `Critter`, `FarmPlot` e `Particle`.
//!
//! Padrão usado no arquivo inteiro: tabelas `const` indexadas pelo discriminante de um enum
//! (`CROPS[kind as usize]`). Os dados ficam prontos em tempo de compilação, sem alocação, ao
//! preço de uma convenção que precisa ser respeitada: **a ordem das entradas da tabela é a
//! ordem das variantes do enum**.
//!
//! Ordem sugerida de leitura: constantes do topo, enums de calendário e mapa, culturas
//! (`CropKind` + `CROPS`), o espaço de ids de item e suas funções, peixes e pesca, e por fim os
//! registros de estado (`InvSlot`, `Animal`, `FarmPlot`, `Particle`).

/// Largura do framebuffer do jogo 2D (`Game::fb`), em pixels da simulação.
///
/// Junto com `SCREEN_H` define a câmera 2D: 480×270 é 16:9 e mostra 30 tiles de largura por
/// pouco menos de 17 de altura. A simulação também usa a área visível para sortear onde nascem
/// as partículas de clima. O app HD-2D tem a própria câmera 3D e não lê `fb`. Aumentar mostra
/// mais mundo e aumenta os pixels que o renderizador por software desenha a cada quadro.
pub const SCREEN_W: usize = 480;
/// Altura do framebuffer do jogo 2D, em pixels da simulação (ver `SCREEN_W`).
pub const SCREEN_H: usize = 270;
/// Lado de um tile, em pixels da simulação.
///
/// Converte pixel em tile com `x / 16` (ou `x >> 4` em inteiros) e tile em centro do tile com
/// `tx * 16 + 8`. No HD-2D, 1 tile = 1 unidade de mundo (`X = x / 16`, `Z = y / 16`). Boa parte
/// do código escreve `16.0` e `>> 4` direto em vez de usar esta constante.
pub const TILE: i32 = 16;
/// Número de espaços da mochila (`Game::inv`); o save grava todos eles.
pub const INV_SIZE: usize = 24;
/// Quantos dos primeiros espaços de `Game::inv` formam a barra de atalhos do HUD; os demais só
/// aparecem na tela da mochila.
pub const HOTBAR_SIZE: usize = 10;

/// Estação do ano. O calendário tem 4 estações de 14 dias (`Game::season`, `Game::day`).
///
/// `#[repr(u8)]` fixa o discriminante num byte: o save grava `season as u8` e lê de volta com
/// `Season::from_u8`. A estação mexe no preço de venda das culturas (`CropDef::best_season`),
/// nas partículas ambientes (pétalas na primavera, folhas no outono) e em algumas falas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Season {
    /// Primavera: começo do ano (`Game::year` aumenta quando o calendário volta a ela).
    Primavera = 0,
    /// Verão.
    Verao = 1,
    /// Outono.
    Outono = 2,
    /// Inverno: depois dele o ciclo volta à primavera.
    Inverno = 3,
}

impl Season {
    /// Converte um número (do save, ou `season + 1` na virada de estação) em `Season`.
    ///
    /// `v & 3` guarda só os 2 bits baixos, então qualquer byte vira uma estação válida e `4`
    /// volta a ser `Primavera`: é isso que faz o ano "dar a volta" sem um `if`.
    pub fn from_u8(v: u8) -> Self {
        match v & 3 {
            0 => Season::Primavera,
            1 => Season::Verao,
            2 => Season::Outono,
            _ => Season::Inverno,
        }
    }

    /// Nome em pt-BR exibido no HUD e no resumo da manhã.
    pub fn name(self) -> &'static str {
        match self {
            Season::Primavera => "Primavera",
            Season::Verao => "Verão",
            Season::Outono => "Outono",
            Season::Inverno => "Inverno",
        }
    }
}

/// Clima do dia, sorteado na virada do dia (`Game::advance_day`): 58% `Sunny`, 22% `Breezy`
/// e 20% `Rainy`.
///
/// Gravado no save como `u8`. Para as regras do núcleo só importa se é `Rainy`: a chuva rega
/// todo solo arado de manhã, recolhe animais e moradores para dentro e favorece a Enguia da
/// Chuva na pesca. `Breezy` muda apenas o nome e o ícone mostrados.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Weather {
    /// Ensolarado.
    Sunny = 0,
    /// Brisa florida (dia seco, só muda a apresentação).
    Breezy = 1,
    /// Chuvoso.
    Rainy = 2,
}

impl Weather {
    /// Converte o byte do save em `Weather`; `v % 3` faz qualquer valor cair numa variante
    /// válida em vez de falhar.
    pub fn from_u8(v: u8) -> Self {
        match v % 3 {
            0 => Weather::Sunny,
            1 => Weather::Breezy,
            _ => Weather::Rainy,
        }
    }

    /// Nome em pt-BR exibido no HUD e no resumo da manhã.
    pub fn name(self) -> &'static str {
        match self {
            Weather::Sunny => "Ensolarado",
            Weather::Breezy => "Brisa Florida",
            Weather::Rainy => "Chuvoso",
        }
    }
}

/// Identificador de cada mapa do mundo; `Game::map` diz em qual deles o jogador está.
///
/// O número (`as u8`) é gravado no save (mapa do jogador e de cada decoração). Os 7 interiores
/// (`Farmhouse` a `Coop`, ids 2 a 8) guardam seus tiles em `Game::indoor_tiles[id - 2]`;
/// fazenda, vila, montanha e mina têm grids próprios. `Game::get_tile` e `Game::map_dims` fazem
/// esse despacho.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum MapId {
    /// A fazenda do jogador (44×32 tiles): lavoura, pasto, celeiro e galinheiro por fora.
    Farm = 0,
    /// A Vila Mineral (48×34 tiles): lojas, praça, rio com ponte e moradores.
    Town = 1,
    /// Casa da fazenda (interior 16×12): cama (encerra o dia) e fogão (cozinha).
    Farmhouse = 2,
    /// Armazém Geral do Jeff: sementes, buquê e pena azul.
    GeneralStore = 3,
    /// Rancho Yodel do Barley: animais, ração e ferramentas de cuidado.
    RanchShop = 4,
    /// Ferraria do Saibara: melhoria de ferramentas.
    Blacksmith = 5,
    /// Pousada & Taverna do Doug: refeições; à noite e com chuva, vários moradores vão para lá.
    Tavern = 6,
    /// Celeiro: abrigo de vacas e ovelhas à noite e com chuva.
    Barn = 7,
    /// Galinheiro: abrigo das galinhas e ninhos de ovos (`Game::coop_eggs`).
    Coop = 8,
    /// A mina procedural de 100 andares (36×26 tiles, ver `mine.rs`); o andar atual fica em
    /// `Game::mine_floor`.
    Mine = 9,
    /// A trilha da montanha (32×26 tiles), entre a vila e a entrada da mina.
    Mountain = 10,
}

impl MapId {
    /// Converte o byte do save em `MapId`.
    ///
    /// Valores fora de 0..=10 caem no braço `_` e viram `Coop`: um byte corrompido vira um mapa
    /// válido em vez de falhar. Quem precisa rejeitar dados ruins deve validar antes.
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => MapId::Farm,
            1 => MapId::Town,
            2 => MapId::Farmhouse,
            3 => MapId::GeneralStore,
            4 => MapId::RanchShop,
            5 => MapId::Blacksmith,
            6 => MapId::Tavern,
            7 => MapId::Barn,
            8 => MapId::Coop,
            9 => MapId::Mine,
            10 => MapId::Mountain,
            _ => MapId::Coop,
        }
    }

    /// Nome do lugar em pt-BR, mostrado ao trocar de mapa e no HUD.
    pub fn name(self) -> &'static str {
        match self {
            MapId::Farm => "Fazenda Vale Verde",
            MapId::Town => "Vila Mineral",
            MapId::Farmhouse => "Casa da Fazenda",
            MapId::GeneralStore => "Armazém do Jeff",
            MapId::RanchShop => "Rancho Yodel",
            MapId::Blacksmith => "Ferraria Saibara",
            MapId::Tavern => "Pousada & Taverna",
            MapId::Barn => "Celeiro (Vacas & Ovelhas)",
            MapId::Coop => "Galinheiro (Galinhas)",
            MapId::Mine => "Mina do Vale",
            MapId::Mountain => "Montanha da Mina",
        }
    }

    /// Se o mapa é "coberto": tudo que não é fazenda, vila ou montanha (a mina conta como
    /// coberta).
    ///
    /// Mapas cobertos não recebem partículas de clima nem fumaça de chaminé, e o renderizador 2D
    /// não aplica neles a tonalidade de entardecer e noite.
    pub fn is_indoor(self) -> bool {
        !matches!(self, MapId::Farm | MapId::Town | MapId::Mountain)
    }
}

/// As 12 culturas plantáveis.
///
/// O discriminante é usado como índice em três lugares, por isso a ordem das variantes é um
/// contrato (o save também grava o número, em `FarmPlot::crop`):
///
/// * `CROPS[kind as usize]`: a definição da cultura (ver `CropKind::def`);
/// * id da semente = `ITEM_SEED_BASE + kind` (10..=21);
/// * id da colheita = `ITEM_CROP_BASE + kind` (30..=41).
///
/// Nos comentários das variantes, "rebrota" quer dizer `regrow_days > 0`: a planta continua no
/// canteiro depois de colhida e produz de novo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum CropKind {
    Turnip = 0,       // Nabo
    Potato = 1,       // Batata
    Strawberry = 2,   // Morango (rebrota)
    Carrot = 3,       // Cenoura
    Tomato = 4,       // Tomate (rebrota)
    Corn = 5,         // Milho (rebrota)
    Blueberry = 6,    // Mirtilo (rebrota, multi)
    Melon = 7,        // Melão
    Eggplant = 8,     // Beringela (rebrota)
    Pumpkin = 9,      // Abóbora
    Sunflower = 10,   // Girassol
    Cauliflower = 11, // Couve-Flor
}

/// Número de culturas: tamanho de `CROPS` e largura das faixas de ids de semente e de colheita.
///
/// Cabem até 20 culturas antes de as faixas colidirem (as sementes precisam terminar antes de
/// 30, as colheitas antes de 50).
pub const CROP_COUNT: usize = 12;

/// Definição estática de uma cultura: tempos, rendimento e preços.
///
/// Só existe dentro da tabela `CROPS`; o estado de cada planta no campo fica em `FarmPlot`.
pub struct CropDef {
    /// A própria variante (redundante com a posição na tabela; ajuda a ler e conferir `CROPS`).
    pub kind: CropKind,
    /// Nome da colheita; `item_name` o usa para os ids 30..=41.
    pub name: &'static str,
    /// Nome da semente; `item_name` o usa para os ids 10..=21.
    pub seed_name: &'static str,
    /// Dias **regados** até amadurecer: `Game::advance_day` só soma 1 a `FarmPlot::days_grown`
    /// nos canteiros que amanheceram regados.
    pub days_to_grow: u8,
    /// `0` = colheita única (o canteiro esvazia ao colher); `> 0` = dias regados até produzir de
    /// novo. Ao colher, `days_grown` volta para `days_to_grow - regrow_days`.
    pub regrow_days: u8,
    /// Menor número de unidades por colheita (a faixa `harvest_min..=harvest_max` é sorteada de
    /// modo uniforme; espantalho, Mãos de Colheita e o bônus do bolo somam depois).
    pub harvest_min: u8,
    /// Maior número de unidades por colheita (inclusivo).
    pub harvest_max: u8,
    /// Preço da semente no Armazém, em ouro (`item_buy_price`); vender a semente rende metade.
    pub seed_price: u32,
    /// Preço base de venda da colheita, em ouro; +30% na `best_season` (`item_sell_price`).
    pub sell_price: u32,
    /// Estação em que a venda rende +30%. Não restringe o plantio: tudo cresce o ano todo.
    pub best_season: Season,
    /// Energia recuperada ao comer a colheita (`item_edible_energy`).
    pub energy_restore: i32,
    /// Texto da semente na loja e na mochila (`item_desc` dos ids 10..=21).
    pub desc: &'static str,
}

/// Todas as culturas, na ordem das variantes de `CropKind` (o índice é o discriminante).
///
/// Por ser `const`, a tabela é calculada em tempo de compilação e embutida no binário: ler
/// `CROPS[i]` não aloca nem inicializa nada em tempo de execução.
pub const CROPS: [CropDef; CROP_COUNT] = [
    CropDef {
        kind: CropKind::Turnip,
        name: "Nabo",
        seed_name: "Semente de Nabo",
        days_to_grow: 3,
        regrow_days: 0,
        harvest_min: 1,
        harvest_max: 1,
        seed_price: 20,
        sell_price: 60,
        best_season: Season::Primavera,
        energy_restore: 15,
        desc: "Clássico da Primavera! Cresce em apenas 3 dias.",
    },
    CropDef {
        kind: CropKind::Potato,
        name: "Batata",
        seed_name: "Semente de Batata",
        days_to_grow: 4,
        regrow_days: 0,
        harvest_min: 1,
        harvest_max: 2,
        seed_price: 35,
        sell_price: 85,
        best_season: Season::Primavera,
        energy_restore: 20,
        desc: "Cresce em 4 dias com chance de colher batata extra!",
    },
    CropDef {
        kind: CropKind::Strawberry,
        name: "Morango",
        seed_name: "Semente de Morango",
        days_to_grow: 5,
        regrow_days: 2,
        harvest_min: 1,
        harvest_max: 2,
        seed_price: 80,
        sell_price: 115,
        best_season: Season::Primavera,
        energy_restore: 28,
        desc: "Doce e perfumado! Rebrota a cada 2 dias após maduro.",
    },
    CropDef {
        kind: CropKind::Carrot,
        name: "Cenoura",
        seed_name: "Semente de Cenoura",
        days_to_grow: 3,
        regrow_days: 0,
        harvest_min: 1,
        harvest_max: 1,
        seed_price: 30,
        sell_price: 80,
        best_season: Season::Outono,
        energy_restore: 24,
        desc: "Crocante e nutritiva. Cresce rápido (3 dias).",
    },
    CropDef {
        kind: CropKind::Tomato,
        name: "Tomate",
        seed_name: "Semente de Tomate",
        days_to_grow: 5,
        regrow_days: 2,
        harvest_min: 1,
        harvest_max: 2,
        seed_price: 60,
        sell_price: 90,
        best_season: Season::Verao,
        energy_restore: 20,
        desc: "Tomateiro produtivo que rebrota a cada 2 dias!",
    },
    CropDef {
        kind: CropKind::Corn,
        name: "Milho",
        seed_name: "Semente de Milho",
        days_to_grow: 6,
        regrow_days: 3,
        harvest_min: 1,
        harvest_max: 2,
        seed_price: 90,
        sell_price: 125,
        best_season: Season::Verao,
        energy_restore: 26,
        desc: "Espigas douradas! Continua produzindo a cada 3 dias.",
    },
    CropDef {
        kind: CropKind::Blueberry,
        name: "Mirtilo",
        seed_name: "Semente de Mirtilo",
        days_to_grow: 6,
        regrow_days: 2,
        harvest_min: 2,
        harvest_max: 3,
        seed_price: 85,
        sell_price: 65,
        best_season: Season::Verao,
        energy_restore: 18,
        desc: "Arbusto generoso: colhe 2 a 3 mirtilos a cada 2 dias!",
    },
    CropDef {
        kind: CropKind::Melon,
        name: "Melão",
        seed_name: "Semente de Melão",
        days_to_grow: 7,
        regrow_days: 0,
        harvest_min: 1,
        harvest_max: 1,
        seed_price: 95,
        sell_price: 265,
        best_season: Season::Verao,
        energy_restore: 45,
        desc: "Fruta nobre rosada de alto valor no mercado (7 dias).",
    },
    CropDef {
        kind: CropKind::Eggplant,
        name: "Beringela",
        seed_name: "Semente de Beringela",
        days_to_grow: 5,
        regrow_days: 2,
        harvest_min: 1,
        harvest_max: 1,
        seed_price: 65,
        sell_price: 95,
        best_season: Season::Outono,
        energy_restore: 22,
        desc: "Favorita do Outono! Rebrota continuamente a cada 2 dias.",
    },
    CropDef {
        kind: CropKind::Pumpkin,
        name: "Abóbora",
        seed_name: "Semente de Abóbora",
        days_to_grow: 7,
        regrow_days: 0,
        harvest_min: 1,
        harvest_max: 1,
        seed_price: 110,
        sell_price: 320,
        best_season: Season::Outono,
        energy_restore: 40,
        desc: "Rainha da colheita! Leva 7 dias e rende muito ouro.",
    },
    CropDef {
        kind: CropKind::Sunflower,
        name: "Girassol",
        seed_name: "Semente de Girassol",
        days_to_grow: 4,
        regrow_days: 0,
        harvest_min: 1,
        harvest_max: 1,
        seed_price: 45,
        sell_price: 120,
        best_season: Season::Verao,
        energy_restore: 15,
        desc: "Flor radiante (4 dias). Excelente presente romântico!",
    },
    CropDef {
        kind: CropKind::Cauliflower,
        name: "Couve-Flor",
        seed_name: "Semente de Couve-Flor",
        days_to_grow: 6,
        regrow_days: 0,
        harvest_min: 1,
        harvest_max: 1,
        seed_price: 75,
        sell_price: 220,
        best_season: Season::Primavera,
        energy_restore: 35,
        desc: "Hortaliça exuberante de alto retorno (6 dias).",
    },
];

impl CropKind {
    /// Converte o número guardado em `FarmPlot::crop` (ou no save) de volta em `CropKind`.
    ///
    /// Devolve `None` fora de 0..=11. Diferente de `Season::from_u8`, aqui não existe um valor
    /// padrão razoável, então o chamador decide o que fazer com um número inválido.
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(CropKind::Turnip),
            1 => Some(CropKind::Potato),
            2 => Some(CropKind::Strawberry),
            3 => Some(CropKind::Carrot),
            4 => Some(CropKind::Tomato),
            5 => Some(CropKind::Corn),
            6 => Some(CropKind::Blueberry),
            7 => Some(CropKind::Melon),
            8 => Some(CropKind::Eggplant),
            9 => Some(CropKind::Pumpkin),
            10 => Some(CropKind::Sunflower),
            11 => Some(CropKind::Cauliflower),
            _ => None,
        }
    }

    /// A definição desta cultura em `CROPS`.
    ///
    /// Indexa pelo discriminante (`self as usize`): acesso O(1) que nunca sai dos limites,
    /// porque toda variante tem a sua entrada na tabela.
    pub fn def(self) -> &'static CropDef {
        &CROPS[self as usize]
    }
}

// ---- Espaço de ids de item ----
//
// Todo item do jogo é um `u16` (`InvSlot::item`). Faixas e ids fixos:
//
//   0          nada (espaço vazio da mochila)
//   1..=5      ferramentas de lavoura: 1 Enxada, 2 Regador, 3 Machado, 4 Picareta, 5 Foice
//              (o nível de cada uma fica em `Game::tool_levels[id - 1]`)
//   6..=7      ferramentas dos animais: 6 Ordenhadeira, 7 Tosquiadeira
//   8          Vara de Pesca (1..=8 é a faixa de `item_is_tool`)
//   10..=21    sementes   (`ITEM_SEED_BASE + CropKind`)
//   30..=41    colheitas  (`ITEM_CROP_BASE + CropKind`)
//   50..=55    produtos animais: ovo, ovo dourado, leite, leite especial, lã, lã real
//   60..=64    recursos: madeira, pedra, minério, feno/ração, flor silvestre
//   70..=75    pratos: pão, omelete, bolo, suco, sopa, ensopado do garimpeiro
//   80..=81    itens de romance: buquê (namoro), pena azul (casamento)
//   90..=97    peixes     (`ITEM_FISH_BASE + índice em FISHES`)
//   110..=112  estruturas fabricadas: espantalho, irrigador, irrigador avançado
//   113..=116  achados da mina: ferro, gema, cristal, cogumelo luminoso
//   120..=125  decorações: caminho de pedra, cerca, tapete, mesa, vaso de flores, luminária
//
// A mochila vai para o save como ids, então um id nunca muda de significado. As faixas
// contíguas permitem aritmética: `ITEM_SCARECROW + kind` e `ITEM_STONE_PATH + kind` convertem
// entre item e `PlacedStructure::kind` / `PlacedDecoration::kind`.

/// Espaço vazio: `InvSlot::item == ITEM_NONE` marca um espaço livre na mochila.
pub const ITEM_NONE: u16 = 0;
/// Enxada: ara a grama da fazenda (fora do pasto cercado).
pub const ITEM_HOE: u16 = 1;
/// Regador: rega solo arado; recarrega em água, poço ou fonte (`Game::water_charges`).
pub const ITEM_WATERING_CAN: u16 = 2;
/// Machado: remove galhos (rendem madeira) e ervas daninhas.
pub const ITEM_AXE: u16 = 3;
/// Picareta: quebra pedras e rochas de minério, desfaz solo arado vazio, recolhe estruturas e
/// decorações e minera na mina.
pub const ITEM_PICKAXE: u16 = 4;
/// Foice: corta capim alto (rende ração) e ervas daninhas; gasta só 1 de energia por golpe.
pub const ITEM_SCYTHE: u16 = 5;
/// Ordenhadeira: ordenha vacas com leite pronto (`Animal::product_ready`).
pub const ITEM_MILKER: u16 = 6;
/// Tosquiadeira: tosquia ovelhas com a lã crescida (`Animal::wool_days == 0`).
pub const ITEM_SHEARS: u16 = 7;
/// Vara de pesca: arremessa na água e inicia a máquina de estados de `FishingState`.
pub const ITEM_FISHING_ROD: u16 = 8;

/// Primeiro id de semente: a semente de `kind` é `ITEM_SEED_BASE + kind as u16`.
pub const ITEM_SEED_BASE: u16 = 10;
/// Primeiro id de colheita: a colheita de `kind` é `ITEM_CROP_BASE + kind as u16`.
pub const ITEM_CROP_BASE: u16 = 30;

/// Ovo: posto de manhã por galinhas alimentadas (no ninho do galinheiro ou, com os ninhos
/// cheios, direto na mochila).
pub const ITEM_EGG: u16 = 50;
/// Ovo dourado: sai no lugar do ovo comum quando a galinha tem afeição >= 350.
pub const ITEM_GOLDEN_EGG: u16 = 51;
/// Leite fresco, ordenhado das vacas.
pub const ITEM_MILK: u16 = 52;
/// Leite especial: ordenha de uma vaca com afeição >= 350.
pub const ITEM_GOLDEN_MILK: u16 = 53;
/// Lã, tosquiada das ovelhas.
pub const ITEM_WOOL: u16 = 54;
/// Lã real: tosquia de uma ovelha com afeição >= 350.
pub const ITEM_FINE_WOOL: u16 = 55;

/// Madeira: galhos cortados com o machado; material de fabricação.
pub const ITEM_WOOD: u16 = 60;
/// Pedra: pedras da fazenda e rochas da mina; material de fabricação.
pub const ITEM_STONE: u16 = 61;
/// Minério ("Minério Brilhante"): rochas de minério da fazenda, veios dos andares rasos da mina
/// e baús da pesca; o ferreiro o cobra para melhorar ferramentas.
pub const ITEM_ORE: u16 = 62;
/// Feno/ração: capim alto cortado com a foice; alimenta os animais (no cocho ou na mão).
pub const ITEM_FODDER: u16 = 63;
/// Flor silvestre: colhida à mão onde há o obstáculo `tiles::obstacle::WILDFLOWER`; presente.
pub const ITEM_WILDFLOWER: u16 = 64;

/// Pão caseiro: receita de Cliff (bônus de velocidade); também vendido na Pousada.
pub const ITEM_BREAD: u16 = 70;
/// Omelete: receita de Ann (bônus de vigor); também vendido na Pousada e é o presente matinal
/// do cônjuge.
pub const ITEM_OMELET: u16 = 71;
/// Bolo de morango: receita de Ann (+1 unidade por colheita); também vendido na Pousada.
pub const ITEM_CAKE: u16 = 72;
/// Suco da vinha: receita de Popuri (barra de pesca maior); também vendido na Pousada.
pub const ITEM_JUICE: u16 = 73;
/// Sopa da horta: receita de Karen, sem bônus.
pub const ITEM_SOUP: u16 = 74;
/// Ensopado do garimpeiro: receita de Gray (+1 minério por veio).
pub const ITEM_MINER_STEW: u16 = 75;

/// Buquê: entregue a um pretendente com 6+ corações, começa o namoro.
pub const ITEM_BOUQUET: u16 = 80;
/// Pena azul: entregue a um pretendente com 8+ corações, sela o casamento.
pub const ITEM_BLUE_FEATHER: u16 = 81;
/// Espantalho fabricado (`PlacedStructure::kind` 0): +1 unidade nas colheitas a até 3 tiles.
pub const ITEM_SCARECROW: u16 = 110;
/// Irrigador (`PlacedStructure::kind` 1): rega os 8 tiles vizinhos toda manhã.
pub const ITEM_SPRINKLER: u16 = 111;
/// Irrigador avançado (`PlacedStructure::kind` 2): rega a área 5×5 toda manhã.
pub const ITEM_SPRINKLER_PLUS: u16 = 112;
/// Ferro: o que os veios de minério rendem do andar 26 da mina em diante.
pub const ITEM_IRON: u16 = 113;
/// Gema: veios de gema (andar 12+) e baús de marco abaixo do andar 50.
pub const ITEM_GEM: u16 = 114;
/// Cristal: veios de cristal (andar 45+) e baús de marco do andar 50 em diante.
pub const ITEM_CRYSTAL: u16 = 115;
/// Cogumelo luminoso: coletado na mina; comestível e ingrediente do ensopado.
pub const ITEM_CAVE_MUSHROOM: u16 = 116;
/// Caminho de pedra (`PlacedDecoration::kind` 0): vai na grama da fazenda; vendido em 5 peças.
pub const ITEM_STONE_PATH: u16 = 120;
/// Cerca de jardim (kind 1): vai na grama da fazenda; vendida em 3 peças.
pub const ITEM_GARDEN_FENCE: u16 = 121;
/// Tapete floral (kind 2): vai no chão da casa da fazenda.
pub const ITEM_RUG: u16 = 122;
/// Mesa rústica (kind 3): vai no chão da casa da fazenda.
pub const ITEM_TABLE: u16 = 123;
/// Vaso de flores (kind 4): vai no chão da casa da fazenda.
pub const ITEM_POTTED_FLOWER: u16 = 124;
/// Luminária (kind 5): vai no chão da casa da fazenda.
pub const ITEM_LAMP: u16 = 125;

/// Número de espécies de peixe: tamanho de `FISHES` e de `Game::fish_caught`.
pub const FISH_COUNT: usize = 8;
/// Primeiro id de peixe: o peixe `i` de `FISHES` é o item `ITEM_FISH_BASE + i` (90..=97).
pub const ITEM_FISH_BASE: u16 = 90;

/// Definição estática de uma espécie de peixe (tabela `FISHES`).
///
/// Onde cada peixe aparece **não** é decidido aqui: o sorteio fica em
/// `Game::try_cast_fishing_rod` (`world/fishing.rs`), que olha mapa, tipo de água, chuva e
/// hora. `habitat` é só o texto mostrado ao jogador.
pub struct FishDef {
    /// Nome de exibição (também o `item_name` do id do peixe).
    pub name: &'static str,
    /// Preço de venda, em ouro.
    pub sell_price: u32,
    /// Energia recuperada ao comer o peixe.
    pub energy: i32,
    /// Dificuldade no minijogo: 0,26 (Lambari) a 0,82 (Rei Dourado) nesta tabela; a faixa
    /// prevista é 0,25 (fácil) a 0,85 (lendário).
    ///
    /// Em `Game::tick_fishing`, com `d` = dificuldade: velocidade máxima do peixe
    /// `0.30 + 0.62·d` alturas de coluna por segundo, força com que persegue o alvo
    /// `2.2 + 2·d`, intervalo entre trocas de alvo `1.25 - 0.65·d` segundos (mínimo 0,38, mais
    /// um sorteio de até 0,39) e XP da captura `20 + 30·d`.
    pub difficulty: f32,
    /// Onde o peixe costuma aparecer, como texto para o jogador (`item_desc` do peixe).
    pub habitat: &'static str,
    /// Cor do corpo no ícone 2D, em `0xRRGGBB` (convertida por `render::hex`).
    pub body_col: u32,
    /// Cor das nadadeiras no ícone 2D, em `0xRRGGBB`.
    pub fin_col: u32,
}

/// As 8 espécies, na ordem dos ids 90..=97. O sorteio em `world/fishing.rs` refere-se a elas
/// pelo índice (por exemplo, 7 = Rei Dourado, 6 = Enguia da Chuva).
pub const FISHES: [FishDef; FISH_COUNT] = [
    FishDef {
        name: "Lambari Prateado",
        sell_price: 55,
        energy: 25,
        difficulty: 0.26,
        habitat: "Lago da Fazenda & Rio (Qualquer horário)",
        body_col: 0xB8C7D9,
        fin_col: 0x7A90A8,
    },
    FishDef {
        name: "Tilápia do Vale",
        sell_price: 85,
        energy: 35,
        difficulty: 0.35,
        habitat: "Lago da Fazenda",
        body_col: 0x5B9E7D,
        fin_col: 0x386E54,
    },
    FishDef {
        name: "Truta Arco-Íris",
        sell_price: 130,
        energy: 45,
        difficulty: 0.46,
        habitat: "Rio da Vila Mineral",
        body_col: 0x6EB5D9,
        fin_col: 0xF06E8C,
    },
    FishDef {
        name: "Carpa Rosada",
        sell_price: 105,
        energy: 34,
        difficulty: 0.32,
        habitat: "Fonte da Praça & Lago",
        body_col: 0xF27999,
        fin_col: 0xFFB8C9,
    },
    FishDef {
        name: "Tucunaré Dourado",
        sell_price: 185,
        energy: 55,
        difficulty: 0.56,
        // O sorteio não olha o clima (ver `try_cast_fishing_rod`): o texto antigo dizia "em
        // dias Ensolarados" (AUD-14).
        habitat: "Lago & Rio",
        body_col: 0xE6AE38,
        fin_col: 0x4E943B,
    },
    FishDef {
        name: "Salmão Rubi",
        sell_price: 225,
        energy: 65,
        difficulty: 0.64,
        habitat: "Rio da Vila Mineral",
        body_col: 0xE04F5F,
        fin_col: 0x8F2D3C,
    },
    FishDef {
        name: "Enguia da Chuva",
        sell_price: 310,
        energy: 75,
        difficulty: 0.72,
        habitat: "Chuva ou Noite (18h+)",
        body_col: 0x4C528C,
        fin_col: 0x62E3FF,
    },
    FishDef {
        name: "Rei Dourado",
        sell_price: 580,
        energy: 100,
        difficulty: 0.82,
        habitat: "Raro • Qualquer água, qualquer clima",
        body_col: 0xFFD238,
        fin_col: 0xFF6B3B,
    },
];

/// Nome de exibição (pt-BR) de um id de item.
///
/// Primeiro resolve as três faixas calculadas consultando as tabelas (sementes e colheitas em
/// `CROPS`, peixes em `FISHES`); depois os ids fixos num `match`. Ids desconhecidos (inclusive
/// 0) viram `"Vazio"`. Usada pela mochila, lojas, toasts e diálogos dos dois frontends.
///
/// Os braços do `match` são constantes (`ITEM_HOE => …`): num padrão, um caminho para uma
/// `const` compara por igualdade. Um nome solto que não fosse uma constante criaria uma
/// variável nova que casa com tudo.
pub fn item_name(id: u16) -> &'static str {
    if id >= ITEM_SEED_BASE && id < ITEM_SEED_BASE + CROP_COUNT as u16 {
        return CROPS[(id - ITEM_SEED_BASE) as usize].seed_name;
    }
    if id >= ITEM_CROP_BASE && id < ITEM_CROP_BASE + CROP_COUNT as u16 {
        return CROPS[(id - ITEM_CROP_BASE) as usize].name;
    }
    if id >= ITEM_FISH_BASE && id < ITEM_FISH_BASE + FISH_COUNT as u16 {
        return FISHES[(id - ITEM_FISH_BASE) as usize].name;
    }
    match id {
        ITEM_HOE => "Enxada",
        ITEM_WATERING_CAN => "Regador",
        ITEM_AXE => "Machado",
        ITEM_PICKAXE => "Picareta",
        ITEM_SCYTHE => "Foice",
        ITEM_MILKER => "Ordenhadeira",
        ITEM_SHEARS => "Tosquiadeira",
        ITEM_FISHING_ROD => "Vara de Pesca",
        ITEM_EGG => "Ovo Fresco",
        ITEM_GOLDEN_EGG => "Ovo Dourado",
        ITEM_MILK => "Leite Fresco",
        ITEM_GOLDEN_MILK => "Leite Especial",
        ITEM_WOOL => "Lã Macia",
        ITEM_FINE_WOOL => "Lã Real",
        ITEM_WOOD => "Madeira",
        ITEM_STONE => "Pedra",
        ITEM_ORE => "Minério Brilhante",
        ITEM_FODDER => "Feno / Ração",
        ITEM_WILDFLOWER => "Flor Silvestre",
        ITEM_BREAD => "Pão Caseiro",
        ITEM_OMELET => "Omelete Dourado",
        ITEM_CAKE => "Bolo de Morango",
        ITEM_JUICE => "Suco da Vinha",
        ITEM_SOUP => "Sopa da Horta",
        ITEM_MINER_STEW => "Ensopado do Garimpeiro",
        ITEM_BOUQUET => "Buquê de Flores",
        ITEM_BLUE_FEATHER => "Pena Azul",
        ITEM_SCARECROW => "Espantalho",
        ITEM_SPRINKLER => "Irrigador",
        ITEM_SPRINKLER_PLUS => "Irrigador Avançado",
        ITEM_IRON => "Ferro da Mina",
        ITEM_GEM => "Gema Prismática",
        ITEM_CRYSTAL => "Cristal do Abismo",
        ITEM_CAVE_MUSHROOM => "Cogumelo Luminoso",
        ITEM_STONE_PATH => "Caminho de Pedra",
        ITEM_GARDEN_FENCE => "Cerca de Jardim",
        ITEM_RUG => "Tapete Floral",
        ITEM_TABLE => "Mesa Rústica",
        ITEM_POTTED_FLOWER => "Vaso de Flores",
        ITEM_LAMP => "Luminária Aconchegante",
        _ => "Vazio",
    }
}

/// Descrição curta de um item, para as dicas da mochila e da loja.
///
/// Sementes usam `CropDef::desc`, peixes usam `FishDef::habitat` e colheitas têm um texto
/// genérico; os demais estão na tabela abaixo. Ids desconhecidos devolvem `""`.
pub fn item_desc(id: u16) -> &'static str {
    if id >= ITEM_SEED_BASE && id < ITEM_SEED_BASE + CROP_COUNT as u16 {
        return CROPS[(id - ITEM_SEED_BASE) as usize].desc;
    }
    if id >= ITEM_CROP_BASE && id < ITEM_CROP_BASE + CROP_COUNT as u16 {
        return "Colheita fresca! Venda, dê de presente ou coma para recuperar energia.";
    }
    if id >= ITEM_FISH_BASE && id < ITEM_FISH_BASE + FISH_COUNT as u16 {
        return FISHES[(id - ITEM_FISH_BASE) as usize].habitat;
    }
    match id {
        ITEM_HOE => "Ara a terra da fazenda para plantar sementes.",
        ITEM_WATERING_CAN => "Rega plantações! Recarregue no lago, poço ou fonte.",
        ITEM_AXE => "Corta galhos, tocos e árvores para coletar Madeira.",
        ITEM_PICKAXE => "Quebra pedras e minérios, ou limpa terra arada vazia.",
        ITEM_SCYTHE => "Corta mato e grama alta, gerando Feno para os animais!",
        ITEM_MILKER => "Ordenha vacas adultas felizes para obter Leite Fresco.",
        ITEM_SHEARS => "Tosquia ovelhas lanudas para obter Lã Macia.",
        ITEM_FISHING_ROD => "Arremesse no Lago, Rio ou Fonte! Segure Espaço/Clique no minigame!",
        ITEM_EGG => "Ovo fresquinho das galinhas. Ótimo para vender ou presentear!",
        ITEM_GOLDEN_EGG => "Ovo raro posto por galinhas muito felizes!",
        ITEM_MILK => "Leite cremoso ordenhado na fazenda.",
        ITEM_GOLDEN_MILK => "Leite riquíssimo de uma vaca muito amada!",
        ITEM_WOOL => "Lã quentinha tosquiada das suas ovelhas.",
        ITEM_FINE_WOOL => "Lã sedosa de altíssima qualidade!",
        ITEM_WOOD => "Recurso de madeira usado em melhorias ou venda.",
        ITEM_STONE => "Pedra firme coletada com a picareta.",
        ITEM_ORE => "Minério usado pelo ferreiro Saibara para melhorar ferramentas!",
        ITEM_FODDER => "Coloque nos cochos ou alimente vacas, galinhas e ovelhas.",
        ITEM_WILDFLOWER => "Flor perfumada colhida nos campos. Ótimo presente!",
        ITEM_BREAD => "Pão quentinho da pousada (+35 Energia).",
        ITEM_OMELET => "Omelete nutritivo feito com ovos frescos (+65 Energia).",
        ITEM_CAKE => "Sobremesa favorita de vários moradores (+90 Energia).",
        ITEM_JUICE => "Suco artesanal refrescante da vinha (+55 Energia).",
        ITEM_SOUP => "Sopa de legumes da fazenda (+50 Energia).",
        ITEM_MINER_STEW => "Ensopado com cogumelo da mina (+80 Energia; mais minério por rocha).",
        ITEM_BOUQUET => "Entregue a um pretendente com 6+ corações para namorar!",
        ITEM_BLUE_FEATHER => "Tradição da Vila Mineral: peça em casamento com 8+ corações!",
        ITEM_SCARECROW => {
            "Coloque na grama da fazenda. Colheitas a até 3 espaços rendem +1 unidade."
        }
        ITEM_SPRINKLER => "Coloque na grama. Rega os 8 espaços ao redor a cada manhã.",
        ITEM_SPRINKLER_PLUS => "Coloque na grama. Rega uma área de 5×5 a cada manhã.",
        ITEM_IRON => "Minério valioso encontrado nos andares profundos da mina.",
        ITEM_GEM => "Pedra rara que brilha nas paredes da mina.",
        ITEM_CRYSTAL => "Cristal precioso das galerias mais profundas.",
        ITEM_CAVE_MUSHROOM => "Cogumelo da mina. Recupera 35 de energia.",
        ITEM_STONE_PATH => "Coloque na grama para criar caminhos. A compra entrega 5 peças.",
        ITEM_GARDEN_FENCE => "Delimite jardins e quintais. A compra entrega 3 peças.",
        ITEM_RUG => "Decore o chão da casa da fazenda.",
        ITEM_TABLE => "Uma mesa de madeira para a casa da fazenda.",
        ITEM_POTTED_FLOWER => "Flores para alegrar a casa da fazenda.",
        ITEM_LAMP => "Ilumina a casa com um brilho quente.",
        _ => "",
    }
}

/// Se `id` é um item que existe no jogo (qualquer id com nome; `ITEM_NONE` não conta).
///
/// Usa `item_name` como fonte única: todo item tem um nome, e ids desconhecidos caem no
/// `"Vazio"` do braço `_`. Assim, acrescentar um item novo (um braço em `item_name`, ou uma
/// cultura/peixe nas tabelas) já o torna válido aqui, sem uma segunda lista para manter em
/// sincronia. Usada pela leitura do save para recusar mochilas com ids inventados. O(1).
pub fn item_exists(id: u16) -> bool {
    id != ITEM_NONE && item_name(id) != "Vazio"
}

/// Se o id é uma ferramenta (1..=8, da enxada à vara de pesca).
///
/// Ferramentas não empilham (`Game::add_item` sempre ocupa um espaço novo), não podem ser
/// vendidas, enviadas nem dadas de presente, e a loja recusa vender uma segunda cópia.
pub fn item_is_tool(id: u16) -> bool {
    (1..=8).contains(&id)
}

/// Se o id é uma semente, devolve a cultura que ela planta; senão `None`.
///
/// O `Option` responde às duas perguntas ("é semente?" e "de quê?") numa chamada só.
pub fn item_is_seed(id: u16) -> Option<CropKind> {
    if id >= ITEM_SEED_BASE && id < ITEM_SEED_BASE + CROP_COUNT as u16 {
        CropKind::from_u8((id - ITEM_SEED_BASE) as u8)
    } else {
        None
    }
}

/// Preço de venda de um item, em ouro, na estação `season` (caixa de envio e lojas).
///
/// * colheitas: `sell_price`, ou `sell_price × 130 / 100` na `best_season` (+30%; a divisão
///   inteira arredonda para baixo);
/// * sementes: metade do preço de compra;
/// * peixes: `FishDef::sell_price`;
/// * demais: tabela fixa no `match`.
///
/// `0` quer dizer "não vendável" (ferramentas, estruturas, decorações, itens de romance): os
/// chamadores recusam a venda nesse caso.
pub fn item_sell_price(id: u16, season: Season) -> u32 {
    if id >= ITEM_CROP_BASE && id < ITEM_CROP_BASE + CROP_COUNT as u16 {
        let def = &CROPS[(id - ITEM_CROP_BASE) as usize];
        if def.best_season == season {
            return (def.sell_price * 130) / 100; // +30% bônus na estação ideal!
        }
        return def.sell_price;
    }
    if id >= ITEM_SEED_BASE && id < ITEM_SEED_BASE + CROP_COUNT as u16 {
        return CROPS[(id - ITEM_SEED_BASE) as usize].seed_price / 2;
    }
    if id >= ITEM_FISH_BASE && id < ITEM_FISH_BASE + FISH_COUNT as u16 {
        return FISHES[(id - ITEM_FISH_BASE) as usize].sell_price;
    }
    match id {
        ITEM_EGG => 55,
        ITEM_GOLDEN_EGG => 160,
        ITEM_MILK => 115,
        ITEM_GOLDEN_MILK => 290,
        ITEM_WOOL => 190,
        ITEM_FINE_WOOL => 400,
        ITEM_WOOD => 10,
        ITEM_STONE => 10,
        ITEM_ORE => 50,
        ITEM_IRON => 105,
        ITEM_GEM => 280,
        ITEM_CRYSTAL => 650,
        ITEM_CAVE_MUSHROOM => 75,
        ITEM_FODDER => 10,
        ITEM_WILDFLOWER => 35,
        ITEM_BREAD => 40,
        ITEM_OMELET => 85,
        ITEM_CAKE => 130,
        ITEM_JUICE => 75,
        ITEM_SOUP => 65,
        ITEM_MINER_STEW => 145,
        _ => 0,
    }
}

/// Energia que o item recupera ao ser comido; `0` = não comestível.
///
/// Colheitas e peixes vêm das tabelas; produtos animais, pratos e o cogumelo da mina estão no
/// `match`. A decisão de comer (só com energia abaixo do máximo, a não ser que o prato dê um
/// bônus) fica em `Game::use_active_item`.
pub fn item_edible_energy(id: u16) -> i32 {
    if id >= ITEM_CROP_BASE && id < ITEM_CROP_BASE + CROP_COUNT as u16 {
        return CROPS[(id - ITEM_CROP_BASE) as usize].energy_restore;
    }
    if id >= ITEM_FISH_BASE && id < ITEM_FISH_BASE + FISH_COUNT as u16 {
        return FISHES[(id - ITEM_FISH_BASE) as usize].energy;
    }
    match id {
        ITEM_EGG => 22,
        ITEM_GOLDEN_EGG => 55,
        ITEM_MILK => 32,
        ITEM_GOLDEN_MILK => 75,
        ITEM_BREAD => 35,
        ITEM_OMELET => 65,
        ITEM_CAKE => 90,
        ITEM_JUICE => 55,
        ITEM_SOUP => 50,
        ITEM_MINER_STEW => 80,
        ITEM_CAVE_MUSHROOM => 35,
        _ => 0,
    }
}

/// Etapa da pesca: a máquina de estados `Idle → WaitingBite → BiteAlert → Reeling → Idle`.
///
/// Os valores numéricos (`as u8`) são o contrato com o JavaScript do jogo 2D
/// (`fishing_mode()` em `wasm_api.rs`): 0 parado, 1 esperando, 2 mordida, 3 minijogo.
///
/// Transições (`world/fishing.rs`, `world/actions.rs` e `world/tick.rs`):
///
/// ```text
/// Idle        --arremesso da vara------------------------> WaitingBite
/// WaitingBite --timer zera (peixe morde)------------------> BiteAlert
/// WaitingBite --ação cedo demais, ou o jogador anda-------> Idle
/// BiteAlert   --ação do jogador dentro da janela----------> Reeling
/// BiteAlert   --janela de 1,65 s expira (peixe foge)------> Idle
/// Reeling     --progress chega a 1 (pegou) ou a 0 (fugiu)--> Idle
/// ```
///
/// O jogador desmaiar às 02:00 ou fechar os modais também volta a `Idle`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum FishingMode {
    /// Sem linha na água.
    #[default]
    Idle = 0,
    /// Boia na água esperando a mordida.
    WaitingBite = 1,
    /// O peixe mordeu ("!" sobre a boia): é a janela para fisgar.
    BiteAlert = 2,
    /// Fisgado: o minijogo da barra de captura está em curso.
    Reeling = 3,
}

/// Estado da pesca em andamento (`Game::fishing`): boia, temporizadores e o minijogo.
///
/// Os campos do minijogo usam a **altura da coluna de captura** como unidade: `0.0` é o fundo e
/// `1.0` o topo, seja qual for o tamanho em pixels que cada frontend dá à coluna. Velocidades
/// estão em alturas de coluna por segundo.
///
/// Escrito por `Game::try_cast_fishing_rod`, `Game::start_fishing_minigame` e
/// `Game::tick_fishing` (`world/fishing.rs`); lido pelos dois renderizadores e pelas exportações
/// `fishing_*` de `wasm_api.rs`. Só `reel_hold` vem de fora (é a entrada do jogador). Não vai
/// para o save. `#[derive(Default)]` dá um estado `Idle` com tudo zerado.
#[derive(Clone, Copy, Default)]
pub struct FishingState {
    /// Etapa atual da máquina de estados.
    pub mode: FishingMode,
    /// Centro do tile de água onde a boia caiu, em pixels da simulação (eixo x).
    pub bobber_x: f32,
    /// Centro do tile de água onde a boia caiu, em pixels da simulação (eixo y).
    pub bobber_y: f32,
    /// Segundos restantes da etapa atual: em `WaitingBite`, até a mordida (sorteado entre 1,1
    /// e 2,4 s); em `BiteAlert`, da janela de reação (1,65 s).
    pub timer: f32,
    /// Índice em `FISHES` da espécie sorteada no arremesso.
    pub fish_idx: u8,
    /// Base da barra verde controlada pelo jogador: de `0.0` (fundo) até `1.0 - bar_size`.
    pub bar_pos: f32,
    /// Velocidade da barra: segurar acelera para cima a 2,65/s², soltar puxa para baixo a
    /// 2,25/s², e um amortecimento de 3/s impede que ela dispare. Ao bater no fundo com força,
    /// quica com 28% da velocidade.
    pub bar_vel: f32,
    /// Altura da barra como fração da coluna: 0,30 normal, 0,39 com o nó Mão Firme, mais 0,10
    /// com o bônus de pesca do suco.
    pub bar_size: f32,
    /// Posição do peixe na coluna (mantida entre 0,04 e 0,95).
    pub fish_pos: f32,
    /// Velocidade do peixe; a cada quadro se aproxima da velocidade desejada em direção ao alvo.
    pub fish_vel: f32,
    /// Alvo para onde o peixe nada (0,08 a 0,89), sorteado a cada troca de rumo.
    pub fish_target: f32,
    /// Segundos até o peixe sortear um novo alvo; peixes difíceis trocam de rumo mais cedo.
    pub fish_ai_timer: f32,
    /// Progresso da captura de 0 a 1: começa em 0,36, sobe 0,32/s com o peixe dentro da barra
    /// (com folga de 0,03 em cada ponta) e cai 0,15/s fora dela. Em `1.0` o peixe é pego; em
    /// `0.0` ele escapa.
    pub progress: f32,
    /// Se este lance tem um baú no minijogo (35% de chance, 60% com Caçador de Tesouros).
    pub has_treasure: bool,
    /// Posição fixa do baú na coluna (0,20 a 0,79).
    pub treasure_pos: f32,
    /// Progresso do baú de 0 a 1: +0,60/s dentro da barra, −0,20/s fora dela.
    pub treasure_prog: f32,
    /// O baú foi conquistado; ao pegar o peixe ele rende +95 de ouro e 2 minérios.
    pub treasure_claimed: bool,
    /// Entrada do jogador: botão de puxar pressionado. Escrito pelo frontend (no 2D, pela
    /// exportação `set_reel_hold`) e lido enquanto o modo é `Reeling`.
    pub reel_hold: bool,
}

/// Um espaço da mochila: qual item e quantos.
///
/// `Game::inv` é um array de `INV_SIZE` destes. Invariante mantida por `Game::consume_slot`:
/// quando `count` chega a 0, `item` volta a `ITEM_NONE`, então "espaço vazio" é sempre
/// `item == ITEM_NONE`.
///
/// Por ser `Copy`, o array inteiro `[InvSlot; INV_SIZE]` também é: `let antes = self.inv;`
/// tira uma cópia barata da mochila, usada como *snapshot* para desfazer uma operação que falhe
/// no meio (ver `Game::cook_recipe` e `Game::craft_recipe`).
#[derive(Clone, Copy, Default)]
pub struct InvSlot {
    /// Id do item (ver o espaço de ids acima); `ITEM_NONE` = espaço vazio.
    pub item: u16,
    /// Quantidade empilhada; `Game::add_item` soma com saturação, sem estourar o `u16`.
    pub count: u16,
}

/// Espécie de animal da fazenda; gravada no save como `u8` (0 galinha, 1 vaca, 2 ovelha).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum AnimalKind {
    /// Galinha: põe ovos (não usa `Animal::product_ready`); dorme no galinheiro.
    Chicken = 0,
    /// Vaca: dá leite todo dia em que for alimentada; dorme no celeiro.
    Cow = 1,
    /// Ovelha: a lã leva 3 noites alimentada para crescer de novo depois da tosquia; dorme no
    /// celeiro.
    Sheep = 2,
}

impl AnimalKind {
    /// Nome da espécie em pt-BR, para dicas e toasts.
    pub fn name(self) -> &'static str {
        match self {
            AnimalKind::Chicken => "Galinha",
            AnimalKind::Cow => "Vaca",
            AnimalKind::Sheep => "Ovelha",
        }
    }

    /// Preço de compra no Rancho Yodel, em ouro.
    pub fn buy_price(self) -> u32 {
        match self {
            AnimalKind::Chicken => 450,
            AnimalKind::Cow => 950,
            AnimalKind::Sheep => 800,
        }
    }
}

/// Um animal da fazenda (`Game::animals`, no máximo `commands::ANIMAL_CAPACITY` = 14).
///
/// Posição: `(x, y)` é o **canto superior esquerdo** de um quadrado de 16×16 px; o centro usado
/// em colisão, clique e distância é `(x + 8, y + 8)`. O save guarda só espécie, afeição e os
/// estados diários (`fed_today`, `product_ready`, `wool_days`); nome, posição, velocidade e
/// animação são reconstruídos ao carregar. A IA de passeio fica em `world/livestock.rs`.
#[derive(Clone)]
pub struct Animal {
    /// Espécie.
    pub kind: AnimalKind,
    /// Nome próprio ("Mimosa", "Cocó"…), escolhido por `commands::animal_name` numa rotação por
    /// espécie. Não é salvo: ao carregar, a mesma rotação devolve o mesmo nome.
    pub name: &'static str,
    /// Onde o animal está: `Farm` (pasto) de dia; `Barn`/`Coop` com chuva ou a partir das
    /// 18:30 (`Game::sync_animal_locations`).
    pub map: MapId,
    /// Canto superior esquerdo, em pixels da simulação (eixo x).
    pub x: f32,
    /// Canto superior esquerdo, em pixels da simulação (eixo y, cresce para o sul).
    pub y: f32,
    /// Velocidade atual em pixels por segundo (passeio: 22 para galinhas, 14 para os grandes).
    pub vx: f32,
    /// Velocidade vertical em pixels por segundo.
    pub vy: f32,
    /// Direção do sprite: 0 baixo, 1 cima, 2 esquerda, 3 direita (mesma convenção do jogador).
    /// O passeio só atualiza esquerda/direita, conforme o sinal de `vx`.
    pub dir: u8,
    /// Segundos até a próxima decisão de passeio (`Game::wander_choice`).
    pub move_timer: f32,
    /// Fase do ciclo de caminhada: avança 7 por segundo enquanto o animal anda. O 2D alterna o
    /// quadro pela paridade da parte inteira; o HD-2D escolhe entre 4 quadros.
    pub anim_phase: f32,
    /// Comeu hoje (na mão ou pelo cocho). Na virada do dia, quem comeu (ou acha ração no cocho)
    /// produz e ganha +10 de afeição; o dia seguinte já começa "alimentado" se ainda sobra
    /// ração no cocho.
    pub fed_today: bool,
    /// Já recebeu carinho hoje: o primeiro carinho do dia dá +35 de afeição. Zera na virada.
    pub petted_today: bool,
    /// Produto pronto para coletar: leite (vaca) ou lã (ovelha). Galinhas não usam o campo
    /// (os ovos vão direto para os ninhos).
    pub product_ready: bool,
    /// Ovelhas: `0` = lã crescida; `> 0` = noites (alimentada) até a lã voltar. Tosquiar põe 3.
    pub wool_days: u8,
    /// Afeição de 0 a 500 (100 por coração, até 5 corações). A partir de 350 os produtos saem
    /// na versão dourada/especial.
    pub affection: u16,
    /// Segundos restantes do balão de emoção sobre o animal.
    pub emote_timer: f32,
    /// Tipo do balão: 1 = coração, o único valor que o código atribui hoje. Os valores 2
    /// (música/brilho) e 3 (fome) foram previstos, mas nada os usa.
    pub emote_kind: u8,
}

/// Bichinho decorativo do cenário: borboleta ou pardal (`Game::critters`, 14 fixos).
///
/// Não interage com nada e não é salvo; existe para dar vida à fazenda e à vila. É atualizado em
/// `Game::tick` e desenhado pelos dois frontends.
#[derive(Clone, Copy)]
pub struct Critter {
    /// 0 = borboleta (voa num laço em forma de 8), 1 = pardal (fica no chão e foge quando o
    /// jogador chega a menos de 36 px).
    pub kind: u8,
    /// Mapa onde aparece (fazenda ou vila).
    pub map: MapId,
    /// Posição no chão, em pixels da simulação (eixo x).
    pub x: f32,
    /// Posição no chão, em pixels da simulação (eixo y).
    pub y: f32,
    /// Altura acima do chão, em pixels: a borboleta oscila em torno de 6; o pardal sobe ao fugir
    /// e, passando de 65, reaparece pousado em outro lugar.
    pub z: f32,
    /// Velocidade horizontal, em pixels por segundo.
    pub vx: f32,
    /// Velocidade vertical (no plano do chão), em pixels por segundo.
    pub vy: f32,
    /// Fase em radianos; avança 3 por segundo e alimenta os senos e cossenos do voo.
    pub phase: f32,
    /// Cor em `0xAARRGGBB`; os renderizadores usam só o RGB (`& 0xFFFFFF`).
    pub color: u32,
    /// Pardal em fuga: voa para longe e para cima até sumir.
    pub scared: bool,
}

impl Default for Critter {
    /// Valor neutro para preencher o array `Game::critters` antes de `Game::init_critters`
    /// sortear espécie, posição e cor de cada um.
    ///
    /// Escrito à mão porque `#[derive(Default)]` exigiria `MapId: Default`, que não existe.
    fn default() -> Self {
        Self {
            kind: 0,
            map: MapId::Farm,
            x: 100.0,
            y: 100.0,
            z: 0.0,
            vx: 0.0,
            vy: 0.0,
            phase: 0.0,
            color: 0xFFFF85B3,
            scared: false,
        }
    }
}

/// Estado de um tile da fazenda como lavoura: solo, planta e obstáculo.
///
/// `Game::farm_plots` é um array paralelo a `Game::farm_tiles` (mesmo índice
/// `y * FARM_W + x`): o tile diz o que o chão *é* (grama, cerca, água…), o `FarmPlot` diz o que
/// foi feito nele. Só os canteiros com algo (arado, planta ou obstáculo) vão para o save.
#[derive(Clone, Copy, Default)]
pub struct FarmPlot {
    /// Arado pela enxada. Só solo arado pode ser regado e plantado.
    pub tilled: bool,
    /// Regado hoje. Redefinido toda manhã: fica `true` se choveu ou se um irrigador alcança o
    /// canteiro.
    pub watered: bool,
    /// Há uma planta no canteiro.
    pub has_crop: bool,
    /// `CropKind as u8` da planta; só tem significado quando `has_crop` é verdadeiro.
    pub crop: u8,
    /// Dias regados acumulados; a planta amadurece ao atingir `CropDef::days_to_grow`.
    pub days_grown: u8,
    /// Pronta para colher (para de contar dias até ser colhida).
    pub harvest_ready: bool,
    /// Obstáculo natural sobre o tile, um dos ids de `tiles::obstacle`: 0 nenhum, 1 erva
    /// daninha, 2 pedra, 3 galho, 4 rocha de minério, 5 flor silvestre, 6 capim alto, 7 ovo no
    /// chão. Pedra, galho e rocha de minério bloqueiam a passagem.
    pub obstacle: u8,
}

/// Uma partícula do efeito visual 2D (terra, gotas, corações, brilhos, fumaça, pétalas).
///
/// `Game::particles` é um *pool* fixo de 160: em vez de alocar, `Game::spawn_particles` procura
/// entradas com `active == false` e as reaproveita; se todas estiverem ocupadas, a partícula
/// simplesmente não nasce. São atualizadas em `Game::tick` (movimento, gravidade, vida) e
/// desenhadas só pelo renderizador 2D: o HD-2D tem partículas próprias.
#[derive(Clone, Copy)]
pub struct Particle {
    /// Em uso; `false` = entrada livre no pool.
    pub active: bool,
    /// Posição no mundo (não na tela), em pixels da simulação (eixo x).
    pub x: f32,
    /// Posição no mundo, em pixels da simulação (eixo y).
    pub y: f32,
    /// Velocidade horizontal, em pixels por segundo.
    pub vx: f32,
    /// Velocidade vertical, em pixels por segundo; as de `kind == 0` ainda sofrem gravidade de
    /// 65 px/s².
    pub vy: f32,
    /// Segundos de vida restantes; ao chegar a 0 a partícula é desativada.
    pub life: f32,
    /// Vida inicial em segundos. É preenchida ao nascer, mas nenhum renderizador a lê hoje.
    pub max_life: f32,
    /// Cor já no formato do framebuffer (`render::rgba` / `render::hex`: R no byte baixo, A no
    /// alto).
    pub color: u32,
    /// Lado do quadrado desenhado, em pixels (2 nas partículas de ação, 3 na fumaça).
    pub size: u8,
    /// 0 terra/pixel (com gravidade), 1 coração, 2 água/chuva, 3 folha/pétala/vaga-lume,
    /// 4 brilho, 5 fumaça.
    pub kind: u8,
}

impl Default for Particle {
    /// Partícula inativa: o estado inicial de cada entrada do pool.
    fn default() -> Self {
        Self {
            active: false,
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            life: 0.0,
            max_life: 1.0,
            color: 0,
            size: 2,
            kind: 0,
        }
    }
}

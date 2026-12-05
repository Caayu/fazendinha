pub const SCREEN_W: usize = 480;
pub const SCREEN_H: usize = 270;
pub const TILE: i32 = 16;
pub const INV_SIZE: usize = 24;
pub const HOTBAR_SIZE: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Season {
    Primavera = 0,
    Verao = 1,
    Outono = 2,
    Inverno = 3,
}

impl Season {
    pub fn from_u8(v: u8) -> Self {
        match v & 3 {
            0 => Season::Primavera,
            1 => Season::Verao,
            2 => Season::Outono,
            _ => Season::Inverno,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Season::Primavera => "Primavera",
            Season::Verao => "Verão",
            Season::Outono => "Outono",
            Season::Inverno => "Inverno",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Weather {
    Sunny = 0,
    Breezy = 1,
    Rainy = 2,
}

impl Weather {
    pub fn from_u8(v: u8) -> Self {
        match v % 3 {
            0 => Weather::Sunny,
            1 => Weather::Breezy,
            _ => Weather::Rainy,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Weather::Sunny => "Ensolarado",
            Weather::Breezy => "Brisa Florida",
            Weather::Rainy => "Chuvoso",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum MapId {
    Farm = 0,
    Town = 1,
    Farmhouse = 2,
    GeneralStore = 3,
    RanchShop = 4,
    Blacksmith = 5,
    Tavern = 6,
    Barn = 7,
    Coop = 8,
    Mine = 9,
    Mountain = 10,
}

impl MapId {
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

    pub fn is_indoor(self) -> bool {
        !matches!(self, MapId::Farm | MapId::Town | MapId::Mountain)
    }
}

// 12 Plantable Crops!
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum CropKind {
    Turnip = 0,      // Nabo
    Potato = 1,      // Batata
    Strawberry = 2,  // Morango (rebrota)
    Carrot = 3,      // Cenoura
    Tomato = 4,      // Tomate (rebrota)
    Corn = 5,        // Milho (rebrota)
    Blueberry = 6,   // Mirtilo (rebrota, multi)
    Melon = 7,       // Melão
    Eggplant = 8,    // Beringela (rebrota)
    Pumpkin = 9,     // Abóbora
    Sunflower = 10,  // Girassol
    Cauliflower = 11,// Couve-Flor
}

pub const CROP_COUNT: usize = 12;

pub struct CropDef {
    pub kind: CropKind,
    pub name: &'static str,
    pub seed_name: &'static str,
    pub days_to_grow: u8,
    pub regrow_days: u8, // 0 = colheita única, >0 = dias para rebrotar
    pub harvest_min: u8,
    pub harvest_max: u8,
    pub seed_price: u32,
    pub sell_price: u32,
    pub best_season: Season,
    pub energy_restore: i32,
    pub desc: &'static str,
}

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

    pub fn def(self) -> &'static CropDef {
        &CROPS[self as usize]
    }
}

// Item ID space:
// 0 = Empty
// 1..=5 = Core 5 Farm Tools:
//   1: Enxada (Hoe)
//   2: Regador (Watering Can)
//   3: Machado (Axe)
//   4: Picareta (Pickaxe)
//   5: Foice (Scythe)
// 6..=7 = Animal Tools:
//   6: Ordenhadeira (Milker)
//   7: Tosquiadeira (Shears)
// 10..=21 = Seeds (10 + CropKind)
// 30..=41 = Harvested Crops (30 + CropKind)
// 50 = Ovo (Egg)
// 51 = Ovo Dourado (Golden Egg)
// 52 = Leite (Milk)
// 53 = Leite Especial (Golden Milk)
// 54 = Lã (Wool)
// 55 = Lã Real (Fine Wool)
// 60 = Madeira (Wood)
// 61 = Pedra (Stone)
// 62 = Minério de Cobre (Copper Ore)
// 63 = Feno / Ração (Fodder)
// 64 = Flor Silvestre (Wild Flower)
// 70 = Pão Caseiro (Bread)
// 71 = Omelete da Fazenda (Omelet)
// 72 = Bolo de Morango (Strawberry Cake)
// 73 = Suco da Vinha (Grape Juice)
// 80 = Buquê Romântico (Bouquet)
// 81 = Pena Azul (Blue Feather)

pub const ITEM_NONE: u16 = 0;
pub const ITEM_HOE: u16 = 1;
pub const ITEM_WATERING_CAN: u16 = 2;
pub const ITEM_AXE: u16 = 3;
pub const ITEM_PICKAXE: u16 = 4;
pub const ITEM_SCYTHE: u16 = 5;
pub const ITEM_MILKER: u16 = 6;
pub const ITEM_SHEARS: u16 = 7;
pub const ITEM_FISHING_ROD: u16 = 8;

pub const ITEM_SEED_BASE: u16 = 10;
pub const ITEM_CROP_BASE: u16 = 30;

pub const ITEM_EGG: u16 = 50;
pub const ITEM_GOLDEN_EGG: u16 = 51;
pub const ITEM_MILK: u16 = 52;
pub const ITEM_GOLDEN_MILK: u16 = 53;
pub const ITEM_WOOL: u16 = 54;
pub const ITEM_FINE_WOOL: u16 = 55;

pub const ITEM_WOOD: u16 = 60;
pub const ITEM_STONE: u16 = 61;
pub const ITEM_ORE: u16 = 62;
pub const ITEM_FODDER: u16 = 63;
pub const ITEM_WILDFLOWER: u16 = 64;

pub const ITEM_BREAD: u16 = 70;
pub const ITEM_OMELET: u16 = 71;
pub const ITEM_CAKE: u16 = 72;
pub const ITEM_JUICE: u16 = 73;
pub const ITEM_SOUP: u16 = 74;
pub const ITEM_MINER_STEW: u16 = 75;

pub const ITEM_BOUQUET: u16 = 80;
pub const ITEM_BLUE_FEATHER: u16 = 81;
pub const ITEM_SCARECROW: u16 = 110;
pub const ITEM_SPRINKLER: u16 = 111;
pub const ITEM_SPRINKLER_PLUS: u16 = 112;
pub const ITEM_IRON: u16 = 113;
pub const ITEM_GEM: u16 = 114;
pub const ITEM_CRYSTAL: u16 = 115;
pub const ITEM_CAVE_MUSHROOM: u16 = 116;
pub const ITEM_STONE_PATH: u16 = 120;
pub const ITEM_GARDEN_FENCE: u16 = 121;
pub const ITEM_RUG: u16 = 122;
pub const ITEM_TABLE: u16 = 123;
pub const ITEM_POTTED_FLOWER: u16 = 124;
pub const ITEM_LAMP: u16 = 125;

pub const FISH_COUNT: usize = 8;
pub const ITEM_FISH_BASE: u16 = 90;

pub struct FishDef {
    pub name: &'static str,
    pub sell_price: u32,
    pub energy: i32,
    pub difficulty: f32, // 0.25 (fácil) .. 0.85 (lendário)
    pub habitat: &'static str,
    pub body_col: u32,
    pub fin_col: u32,
}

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
        habitat: "Lago & Rio em dias Ensolarados",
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
        habitat: "Raro • Águas profundas do Vale & Fonte",
        body_col: 0xFFD238,
        fin_col: 0xFF6B3B,
    },
];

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
        ITEM_SCARECROW => "Coloque na grama da fazenda. Colheitas a até 3 espaços rendem +1 unidade.",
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

pub fn item_is_tool(id: u16) -> bool {
    (1..=8).contains(&id)
}

pub fn item_is_seed(id: u16) -> Option<CropKind> {
    if id >= ITEM_SEED_BASE && id < ITEM_SEED_BASE + CROP_COUNT as u16 {
        CropKind::from_u8((id - ITEM_SEED_BASE) as u8)
    } else {
        None
    }
}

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

#[derive(Clone, Copy, Default)]
pub struct FishingState {
    pub mode: FishingMode,
    pub bobber_x: f32,
    pub bobber_y: f32,
    pub timer: f32,
    pub fish_idx: u8,
    pub bar_pos: f32,  // 0.0 (bottom) .. 1.0 (top)
    pub bar_vel: f32,
    pub bar_size: f32, // fraction of column height (e.g. 0.28)
    pub fish_pos: f32, // 0.0 .. 1.0
    pub fish_vel: f32,
    pub fish_target: f32,
    pub fish_ai_timer: f32,
    pub progress: f32, // 0.0 .. 1.0
    pub has_treasure: bool,
    pub treasure_pos: f32,
    pub treasure_prog: f32,
    pub treasure_claimed: bool,
    pub reel_hold: bool,
}

#[derive(Clone, Copy, Default)]
pub struct InvSlot {
    pub item: u16,
    pub count: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum AnimalKind {
    Chicken = 0,
    Cow = 1,
    Sheep = 2,
}

impl AnimalKind {
    pub fn name(self) -> &'static str {
        match self {
            AnimalKind::Chicken => "Galinha",
            AnimalKind::Cow => "Vaca",
            AnimalKind::Sheep => "Ovelha",
        }
    }

    pub fn buy_price(self) -> u32 {
        match self {
            AnimalKind::Chicken => 450,
            AnimalKind::Cow => 950,
            AnimalKind::Sheep => 800,
        }
    }
}

#[derive(Clone)]
pub struct Animal {
    pub kind: AnimalKind,
    pub name: &'static str,
    pub map: MapId,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub dir: u8, // 0 down, 1 up, 2 left, 3 right
    pub move_timer: f32,
    pub anim_phase: f32,
    pub fed_today: bool,
    pub petted_today: bool,
    pub product_ready: bool,
    pub wool_days: u8, // 0 = has fluffy wool, >0 = days remaining to regrow
    pub affection: u16, // 0..=500 (100 per heart)
    pub emote_timer: f32,
    pub emote_kind: u8, // 1 = heart, 2 = music/sparkle, 3 = hungry
}

#[derive(Clone, Copy)]
pub struct Critter {
    pub kind: u8, // 0 = butterfly, 1 = sparrow bird
    pub map: MapId,
    pub x: f32,
    pub y: f32,
    pub z: f32, // height above ground
    pub vx: f32,
    pub vy: f32,
    pub phase: f32,
    pub color: u32,
    pub scared: bool,
}

impl Default for Critter {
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

#[derive(Clone, Copy, Default)]
pub struct FarmPlot {
    pub tilled: bool,
    pub watered: bool,
    pub has_crop: bool,
    pub crop: u8,
    pub days_grown: u8,
    pub harvest_ready: bool,
    pub obstacle: u8, // 0=none, 1=weed, 2=stone, 3=branch, 4=ore_rock, 5=wildflower, 6=tall_grass, 7=egg_on_ground
}

#[derive(Clone, Copy)]
pub struct Particle {
    pub active: bool,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub max_life: f32,
    pub color: u32,
    pub size: u8,
    pub kind: u8, // 0=pixel, 1=heart, 2=water, 3=leaf/petal, 4=sparkle, 5=smoke
}

impl Default for Particle {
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

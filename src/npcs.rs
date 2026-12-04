use crate::types::*;

pub const NPC_COUNT: usize = 9;
pub const ROMANCE_COUNT: usize = 5;

pub const NPC_KAREN: usize = 0;
pub const NPC_ANN: usize = 1;
pub const NPC_POPURI: usize = 2;
pub const NPC_CLIFF: usize = 3;
pub const NPC_GRAY: usize = 4;
pub const NPC_JEFF: usize = 5;
pub const NPC_BARLEY: usize = 6;
pub const NPC_SAIBARA: usize = 7;
pub const NPC_DOUG: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RelationStatus {
    Single = 0,
    Dating = 1,
    Married = 2,
}

#[derive(Clone)]
pub struct NpcState {
    pub id: usize,
    pub map: MapId,
    pub x: f32,
    pub y: f32,
    pub home_x: f32,
    pub home_y: f32,
    pub target_x: f32,
    pub target_y: f32,
    pub route_step: u8,
    pub wait_timer: f32,
    pub walk_anim: f32,
    pub dir: u8,
    pub anim_phase: f32,
    pub points: u16, // 0..=1000 (100 pts = 1 heart, max 10 hearts!)
    pub talked_today: bool,
    pub gifted_today: bool,
    pub status: RelationStatus,
    pub heart_events_seen: u8, // bitmask for 2, 4, 6, 8 heart events
}

pub struct NpcDef {
    pub id: usize,
    pub name: &'static str,
    pub role: &'static str,
    pub romanceable: bool,
    pub vendor_kind: u8, // 0=none, 1=seeds/general, 2=ranch, 3=blacksmith, 4=tavern
    pub hair_color: u32,
    pub outfit_color: u32,
    pub accent_color: u32,
    pub skin_color: u32,
    pub bio: &'static str,
    pub loves_hint: &'static str,
}

pub const NPCS: [NpcDef; NPC_COUNT] = [
    NpcDef {
        id: NPC_KAREN,
        name: "Karen",
        role: "Jovem do Armazém (Romance)",
        romanceable: true,
        vendor_kind: 0,
        hair_color: 0xFFE6C34A,   // Blonde bangs like HM:BTN Karen!
        outfit_color: 0xFF7B4B94, // Purple vest/top
        accent_color: 0xFF393457,
        skin_color: 0xFFFFDBBE,
        bio: "Sincera, confiante e apaixonada pelas noites estreladas da Vila Mineral.",
        loves_hint: "Morango, Girassol, Melão, Suco da Vinha",
    },
    NpcDef {
        id: NPC_ANN,
        name: "Ann",
        role: "Chef da Pousada (Romance)",
        romanceable: true,
        vendor_kind: 0,
        hair_color: 0xFFE07438,   // Warm orange ponytail!
        outfit_color: 0xFFD99B26, // Overalls / apron
        accent_color: 0xFF3E6CB5,
        skin_color: 0xFFFFDCC0,
        bio: "Alegre e espontânea! Cozinha os melhores pratos da Pousada com seu pai Doug.",
        loves_hint: "Bolo de Morango, Omelete, Tomate, Ovos",
    },
    NpcDef {
        id: NPC_POPURI,
        name: "Popuri",
        role: "Florista do Rancho (Romance)",
        romanceable: true,
        vendor_kind: 0,
        hair_color: 0xFFF27CA4,   // Iconic pink hair from HM:BTN!
        outfit_color: 0xFFE84A7F, // Pink/white dress
        accent_color: 0xFFFFF3F6,
        skin_color: 0xFFFFE0C8,
        bio: "Doce e sonhadora, cuida das flores e adora todas as galinhas da vila.",
        loves_hint: "Girassol, Flor Silvestre, Morango, Mirtilo",
    },
    NpcDef {
        id: NPC_CLIFF,
        name: "Cliff",
        role: "Viajante da Praça (Romance)",
        romanceable: true,
        vendor_kind: 0,
        hair_color: 0xFF7A4E32,   // Chestnut ponytail
        outfit_color: 0xFF3F6E52, // Traveler tunic
        accent_color: 0xFFC79D63,
        skin_color: 0xFFFAD3B4,
        bio: "Viajante gentil que se encantou pela paz e pelas colheitas do vale.",
        loves_hint: "Milho, Omelete, Pão Caseiro, Beringela",
    },
    NpcDef {
        id: NPC_GRAY,
        name: "Gray",
        role: "Aprendiz de Ferreiro (Romance)",
        romanceable: true,
        vendor_kind: 0,
        hair_color: 0xFFD66A3A,   // Cap + auburn hair
        outfit_color: 0xFF3D5278, // Blue work jacket + cap
        accent_color: 0xFFCC3E3E,
        skin_color: 0xFFF9D5B8,
        bio: "Dedicado aprendiz do avô Saibara. Reservado no início, mas muito carinhoso.",
        loves_hint: "Minério Brilhante, Abóbora, Batata, Milho",
    },
    NpcDef {
        id: NPC_JEFF,
        name: "Jeff",
        role: "Vendedor • Armazém de Sementes",
        romanceable: true == false,
        vendor_kind: 1,
        hair_color: 0xFF6B4C38,
        outfit_color: 0xFF2E7D5B,
        accent_color: 0xFFF4E8D1,
        skin_color: 0xFFFAD6B8,
        bio: "Dono gentil do Armazém Geral. Vende todas as 12 sementes, Buquê e Pena Azul!",
        loves_hint: "Suco da Vinha, Couve-Flor",
    },
    NpcDef {
        id: NPC_BARLEY,
        name: "Barley",
        role: "Vendedor • Rancho Yodel",
        romanceable: false,
        vendor_kind: 2,
        hair_color: 0xFFD9DCE0,
        outfit_color: 0xFF8C5832,
        accent_color: 0xFFE6C15A,
        skin_color: 0xFFF5CCA8,
        bio: "Criador experiente de Vacas, Galinhas e Ovelhas no Rancho Yodel.",
        loves_hint: "Leite Fresco, Lã Macia",
    },
    NpcDef {
        id: NPC_SAIBARA,
        name: "Saibara",
        role: "Vendedor • Mestre Ferreiro",
        romanceable: false,
        vendor_kind: 3,
        hair_color: 0xFFC8CCD4,
        outfit_color: 0xFF4A4252,
        accent_color: 0xFFB85233,
        skin_color: 0xFFF0C4A0,
        bio: "Artesão lendário capaz de aprimorar suas 5 ferramentas com minério e ouro.",
        loves_hint: "Minério Brilhante, Nabo",
    },
    NpcDef {
        id: NPC_DOUG,
        name: "Doug",
        role: "Vendedor • Pousada & Taverna",
        romanceable: false,
        vendor_kind: 4,
        hair_color: 0xFF8F4B2B,
        outfit_color: 0xFFA8383B,
        accent_color: 0xFFF5EFE6,
        skin_color: 0xFFF7CCA8,
        bio: "Anfitrião caloroso da Pousada! Serve refeições deliciosas que restauram energia.",
        loves_hint: "Tomate, Milho, Leite",
    },
];

// Gift reaction: returns (points_delta, reaction_tier: 0=neutral, 1=liked, 2=loved)
pub fn evaluate_gift(npc_id: usize, item: u16) -> (u16, u8) {
    // Legendary King Fish is loved by everyone! Other fine fish are loved/liked!
    if item == ITEM_FISH_BASE + 7 {
        return (100, 2);
    }
    if item == ITEM_FISH_BASE + 5 && matches!(npc_id, NPC_KAREN | NPC_ANN | NPC_CLIFF) {
        return (85, 2); // Salmão Rubi!
    }
    if item >= ITEM_FISH_BASE && item < ITEM_FISH_BASE + FISH_COUNT as u16 {
        return (55, 1);
    }
    match npc_id {
        NPC_KAREN => match item {
            x if x == ITEM_CROP_BASE + CropKind::Strawberry as u16
                || x == ITEM_CROP_BASE + CropKind::Sunflower as u16
                || x == ITEM_CROP_BASE + CropKind::Melon as u16
                || x == ITEM_JUICE
                || x == ITEM_CAKE => (85, 2),
            x if x == ITEM_WILDFLOWER
                || x == ITEM_CROP_BASE + CropKind::Blueberry as u16
                || x == ITEM_GOLDEN_EGG
                || x == ITEM_GOLDEN_MILK
                || x == ITEM_OMELET => (50, 1),
            _ => (25, 0),
        },
        NPC_ANN => match item {
            x if x == ITEM_CAKE
                || x == ITEM_OMELET
                || x == ITEM_GOLDEN_EGG
                || x == ITEM_CROP_BASE + CropKind::Tomato as u16
                || x == ITEM_CROP_BASE + CropKind::Strawberry as u16 => (85, 2),
            x if x == ITEM_EGG
                || x == ITEM_MILK
                || x == ITEM_CROP_BASE + CropKind::Potato as u16
                || x == ITEM_CROP_BASE + CropKind::Corn as u16
                || x == ITEM_BREAD => (50, 1),
            _ => (25, 0),
        },
        NPC_POPURI => match item {
            x if x == ITEM_CROP_BASE + CropKind::Sunflower as u16
                || x == ITEM_WILDFLOWER
                || x == ITEM_CROP_BASE + CropKind::Strawberry as u16
                || x == ITEM_GOLDEN_EGG
                || x == ITEM_CROP_BASE + CropKind::Blueberry as u16 => (85, 2),
            x if x == ITEM_EGG
                || x == ITEM_CAKE
                || x == ITEM_CROP_BASE + CropKind::Melon as u16
                || x == ITEM_CROP_BASE + CropKind::Carrot as u16
                || x == ITEM_WOOL => (50, 1),
            _ => (25, 0),
        },
        NPC_CLIFF => match item {
            x if x == ITEM_OMELET
                || x == ITEM_BREAD
                || x == ITEM_CROP_BASE + CropKind::Corn as u16
                || x == ITEM_CROP_BASE + CropKind::Eggplant as u16
                || x == ITEM_CROP_BASE + CropKind::Carrot as u16 => (85, 2),
            x if x == ITEM_CROP_BASE + CropKind::Tomato as u16
                || x == ITEM_CROP_BASE + CropKind::Potato as u16
                || x == ITEM_MILK
                || x == ITEM_CROP_BASE + CropKind::Pumpkin as u16
                || x == ITEM_JUICE => (50, 1),
            _ => (25, 0),
        },
        NPC_GRAY => match item {
            x if x == ITEM_ORE
                || x == ITEM_CROP_BASE + CropKind::Pumpkin as u16
                || x == ITEM_CROP_BASE + CropKind::Potato as u16
                || x == ITEM_CROP_BASE + CropKind::Corn as u16
                || x == ITEM_CAKE => (85, 2),
            x if x == ITEM_STONE
                || x == ITEM_BREAD
                || x == ITEM_EGG
                || x == ITEM_CROP_BASE + CropKind::Cauliflower as u16
                || x == ITEM_JUICE => (50, 1),
            _ => (25, 0),
        },
        _ => (35, 1),
    }
}

pub fn heart_color_name(hearts: u16) -> &'static str {
    match hearts {
        0..=1 => "Preto",
        2..=3 => "Roxo",
        4..=5 => "Azul",
        6..=7 => "Verde",
        8..=9 => "Laranja",
        _ => "Vermelho",
    }
}

pub fn get_dialogue(npc: &NpcState, season: Season, weather: Weather, hour: u8) -> (&'static str, Option<&'static str>) {
    let hearts = npc.points / 100;

    // Check Heart Events for romanceable NPCs (2, 4, 6, 8 hearts)
    if NPCS[npc.id].romanceable {
        if hearts >= 2 && (npc.heart_events_seen & 1) == 0 {
            let ev = match npc.id {
                NPC_KAREN => "✨ [Evento de 2 Corações] Karen sorri perto da fonte: 'Sabe... desde que você assumiu a Fazenda Vale Verde, a Vila Mineral ganhou outra vida. Venha conversar comigo sempre que tiver um tempinho!'",
                NPC_ANN => "✨ [Evento de 2 Corações] Ann traz um prato quentinho: 'Preparei uma receita nova hoje pensando em quanto você trabalha duro no campo! Não esqueça de cuidar da sua energia, tá?'",
                NPC_POPURI => "✨ [Evento de 2 Corações] Popuri segura uma pétala brilhante: 'As flores do rancho desabrocharam mais cedo! Acho que elas sentem quando alguém cuida da terra com carinho como você.'",
                NPC_CLIFF => "✨ [Evento de 2 Corações] Cliff olha para o horizonte: 'Eu costumava viajar sem rumo... mas ver sua dedicação na fazenda me faz querer criar raízes aqui na Vila Mineral.'",
                _ => "✨ [Evento de 2 Corações] Gray ajeita o boné, tímido: 'O avô Saibara elogiou o jeito que você usa suas ferramentas. Eu também estou me esforçando na forja... para te ajudar sempre.'",
            };
            return (ev, Some("Novo Evento de Coração desbloqueado! (+20 Afeição)"));
        }
        if hearts >= 4 && (npc.heart_events_seen & 2) == 0 {
            let ev = match npc.id {
                NPC_KAREN => "💜 [Evento de 4 Corações] Karen divide um Suco da Vinha com você: 'Eu só conto meus segredos para quem confio de verdade. Quando olho para a sua fazenda ao entardecer, meu coração fica leve.'",
                NPC_ANN => "💜 [Evento de 4 Corações] Ann ri com as bochechas coradas: 'Meu pai perguntou por que eu fico cantarolando na cozinha... É que eu sempre fico esperando você aparecer na porta!'",
                NPC_POPURI => "💜 [Evento de 4 Corações] Popuri mostra uma coroa de girassóis: 'Fiz uma para mim e outra pensando em você! Promete que vai me mostrar seus bichinhos na fazenda um dia?'",
                NPC_CLIFF => "💜 [Evento de 4 Corações] Cliff sorri com ternura: 'Guardei uma folha dourada da praça para te entregar. Estar ao seu lado virou minha parte favorita do dia.'",
                _ => "💜 [Evento de 4 Corações] Gray te mostra um pequeno pingente polido: 'Forjei isso nas horas vagas... Ainda não está perfeito, mas fiz pensando em você.'",
            };
            return (ev, Some("Evento de 4 Corações! O laço entre vocês cresceu!"));
        }
        if hearts >= 6 && (npc.heart_events_seen & 4) == 0 {
            let ev = match npc.id {
                NPC_KAREN => "💙 [Evento de 6 Corações] Karen segura sua mão por um instante: 'Não preciso de cidade grande nenhuma... Tudo o que me faz feliz está bem aqui. (Dica: o Armazém vende Buquê de Flores!)'",
                NPC_ANN => "💙 [Evento de 6 Corações] Ann olha nos seus olhos: 'Cozinhar para todo mundo é ótimo, mas cozinhar para você... é especial demais! (Dica: entregue um Buquê para namorar!)'",
                NPC_POPURI => "💙 [Evento de 6 Corações] Popuri cora intensamente: 'Sonhei que morávamos cercados de flores, galinhas e morangos... Será que um dia vira verdade?'",
                NPC_CLIFF => "💙 [Evento de 6 Corações] Cliff respira fundo: 'Eu não sou mais um viajante de passagem. Meu lar agora é onde você estiver.'",
                _ => "💙 [Evento de 6 Corações] Gray tira o boné e sorri aberto pela primeira vez: 'Com você eu não preciso esconder o que sinto. Você mudou os meus dias.'",
            };
            return (ev, Some("6 Corações! Já é possível namorar entregando o Buquê de Flores!"));
        }
        if hearts >= 8 && (npc.heart_events_seen & 8) == 0 {
            let ev = match npc.id {
                NPC_KAREN => "❤️ [Evento de 8 Corações] Karen sob a luz dourada: 'Diz a lenda da Vila Mineral que quando dois corações batem juntos, a Pena Azul sela uma promessa eterna...'",
                NPC_ANN => "❤️ [Evento de 8 Corações] Ann segura suas mãos: 'Quero dividir cada manhã, cada colheita e cada jantar com você pelo resto da vida!'",
                NPC_POPURI => "❤️ [Evento de 8 Corações] Popuri com olhos brilhando: 'Você é a pessoa mais especial do mundo para mim! Conhece a tradição da Pena Azul?'",
                NPC_CLIFF => "❤️ [Evento de 8 Corações] Cliff sussurra emocionado: 'Se você quiser construir uma vida juntos na fazenda... meu coração já é todo seu.'",
                _ => "❤️ [Evento de 8 Corações] Gray fala com voz firme e doce: 'Eu prometo proteger nossa felicidade todos os dias. Se um dia me trouxer uma Pena Azul... já sabe minha resposta.'",
            };
            return (ev, Some("8 Corações! A Pena Azul no Armazém permite pedir em casamento!"));
        }
    }

    if npc.status == RelationStatus::Married {
        let line = match npc.id {
            NPC_KAREN => "Amor, nossa fazenda está linda hoje! Separei todo o meu carinho para te dar sorte na colheita. ❤️",
            NPC_ANN => "Bom dia, meu bem! Nada me deixa mais feliz do que acordar na nossa Casa da Fazenda ao seu lado! ❤️",
            NPC_POPURI => "Querido(a)! As flores e os animaizinhos parecem tão felizes quanto eu hoje! Te amo! ❤️",
            NPC_CLIFF => "A paz da nossa fazenda ao seu lado é o maior tesouro que eu poderia encontrar. Cuide-se hoje, amor! ❤️",
            _ => "Eu sempre estarei ao seu lado na fazenda e na vila. Tenha um ótimo dia, meu amor! ❤️",
        };
        return (line, None);
    }

    if npc.status == RelationStatus::Dating {
        let line = match npc.id {
            NPC_KAREN => "Oi, meu bem! Meu dia melhora no segundo em que vejo você chegando na vila. 💕",
            NPC_ANN => "Estava pensando em você agora mesmo! Quando terminar na fazenda, passa na Pousada pra me ver! 💕",
            NPC_POPURI => "Você veio me ver! Meu coração dispara toda vez que conversamos assim! 💕",
            NPC_CLIFF => "Caminhar pela Vila Mineral de mãos dadas com você faz qualquer estação parecer Primavera. 💕",
            _ => "Fico bobo sorrindo sozinho na forja lembrando de nós dois... Que bom te ver! 💕",
        };
        return (line, None);
    }

    match npc.id {
        NPC_KAREN => {
            if weather == Weather::Rainy {
                ("Adoro o cheiro da chuva na terra! E você nem precisou regar a plantação hoje, né?", None)
            } else if hearts >= 4 {
                ("Gosto muito do seu jeito dedicado. Sabia que Morangos e Girassóis deixam meu dia radiante?", None)
            } else if hour >= 18 {
                ("A Pousada fica tão aconchegante à noite! Nada como um Suco da Vinha depois de trabalhar.", None)
            } else {
                ("Olá! Meu pai Jeff tem 12 tipos de sementes no Armazém Geral logo ali. Já conferiu?", None)
            }
        }
        NPC_ANN => {
            if hearts >= 4 {
                ("Você está sempre cuidando tão bem dos animais e das plantas! Trouxe algum Ovo fresco ou Tomate?", None)
            } else if season == Season::Outono {
                ("No Outono o cheiro de Abóbora e Bolo quentinho toma conta da Pousada inteira!", None)
            } else {
                ("Bem-vindo(a)! Se sua energia baixar trabalhando na roça, passe no balcão do meu pai na Pousada!", None)
            }
        }
        NPC_POPURI => {
            if hearts >= 4 {
                ("Suas galinhas e ovelhas devem amar morar com você! Eu fico encantada com Girassóis e Morangos!", None)
            } else {
                ("Oiê! Adoro cuidar das galinhas perto do Rancho Yodel. Dê carinho nelas todo dia para ganharem corações!", None)
            }
        }
        NPC_CLIFF => {
            if hearts >= 4 {
                ("Tenho admirado seu trabalho no campo. Um bom prato de Milho ou Omelete sempre renova a alma.", None)
            } else if weather == Weather::Rainy {
                ("Dias de chuva trazem silêncio para pensar... e descanso para o seu regador!", None)
            } else {
                ("A brisa da Praça da Rosa é tão tranquila. A Vila Mineral acolhe muito bem quem trabalha com amor.", None)
            }
        }
        NPC_GRAY => {
            if hearts >= 4 {
                ("Ei... fico feliz quando você aparece. Se achar Minério Brilhante nas pedras, o avô faz milagres nas ferramentas!", None)
            } else {
                ("Hã? Ah, oi. Trabalho duro na Ferraria do Saibara. Melhorar a Enxada e o Regador ajuda demais na fazenda.", None)
            }
        }
        NPC_JEFF => (
            "Bem-vindo ao Armazém Geral! Temos 12 variedades de sementes, além do Buquê e da lendária Pena Azul!",
            None,
        ),
        NPC_BARLEY => (
            "Olá, jovem fazendeiro! No Rancho Yodel você compra Vacas, Galinhas, Ovelhas, Feno e equipamentos!",
            None,
        ),
        NPC_SAIBARA => (
            "Hmph! Boas ferramentas fazem o mestre! Traga Ouro e Minério para melhorar suas 5 ferramentas!",
            None,
        ),
        _ => (
            "Bem-vindo à Pousada da Vila Mineral! Sirva-se de pratos caseiros para recuperar Energia ou presentear alguém!",
            None,
        ),
    }
}

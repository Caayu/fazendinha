//! Moradores da Vila Mineral: tabela de personagens, presentes, cores de coração e falas.
//!
//! Este módulo guarda os **dados** e as funções puras; o comportamento no mundo (agenda por
//! horário, rotas pela vila, conversar, presentear) fica em `world/villagers.rs`.
//!
//! * `NPCS`: definição fixa dos 9 personagens (nome, papel, loja, cores do sprite, textos);
//! * `NpcState`: o estado de cada um durante o jogo (`Game::npcs`): posição, rota, amizade;
//! * `evaluate_gift`: quanto cada presente agrada a cada pessoa;
//! * `get_dialogue`: a fala escolhida por amizade, relacionamento, clima, estação e hora.
//!
//! Amizade: `NpcState::points` vai de 0 a 1000 e **100 pontos = 1 coração** (até 10). Os
//! índices `0..ROMANCE_COUNT` são os pretendentes e o resto do código conta com isso: só eles
//! seguem rotas pela vila, e o save só aceita casamento com um desses índices.
//!
//! Nomes e cores homenageiam *Harvest Moon: Back to Nature* (os comentários das cores citam
//! "HM:BTN").

use crate::types::*;

/// Total de moradores: tamanho de `NPCS` e de `Game::npcs`.
pub const NPC_COUNT: usize = 9;
/// Quantos dos primeiros índices são pretendentes (Karen a Gray).
pub const ROMANCE_COUNT: usize = 5;

/// Karen (pretendente), filha do Jeff; ensina a sopa da horta.
pub const NPC_KAREN: usize = 0;
/// Ann (pretendente), cozinheira da Pousada e filha do Doug; ensina omelete e bolo.
pub const NPC_ANN: usize = 1;
/// Popuri (pretendente), florista do rancho; ensina o suco.
pub const NPC_POPURI: usize = 2;
/// Cliff (pretendente), viajante que vive na praça; ensina o pão.
pub const NPC_CLIFF: usize = 3;
/// Gray (pretendente), aprendiz de ferreiro e neto do Saibara; ensina o ensopado.
pub const NPC_GRAY: usize = 4;
/// Jeff, vendedor do Armazém Geral (`vendor_kind` 1).
pub const NPC_JEFF: usize = 5;
/// Barley, vendedor do Rancho Yodel (`vendor_kind` 2).
pub const NPC_BARLEY: usize = 6;
/// Saibara, mestre ferreiro (`vendor_kind` 3).
pub const NPC_SAIBARA: usize = 7;
/// Doug, dono da Pousada & Taverna (`vendor_kind` 4).
pub const NPC_DOUG: usize = 8;

/// Relacionamento do jogador com um pretendente; gravado no save como número (`as u8`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RelationStatus {
    /// Sem compromisso (estado inicial).
    Single = 0,
    /// Namorando: depois de aceitar o Buquê (6+ corações).
    Dating = 1,
    /// Casados: depois da Pena Azul (8+ corações). Só um casamento por jogo
    /// (`Game::married_to`).
    Married = 2,
}

/// Estado de um morador durante o jogo (`Game::npcs[id]`).
///
/// A posição `(x, y)` fica nos **pés** do personagem, em pixels da simulação: é o centro que a
/// colisão usa e o ponto acima do qual fica a área clicável (`commands::NPC_CLICK_LIFT`). Só a
/// amizade e as marcas do dia vão para o save (`points`, `status`, `heart_events_seen`,
/// `talked_today`, `gifted_today`); o resto é refeito pela agenda
/// (`Game::update_npc_schedules`).
#[derive(Clone)]
pub struct NpcState {
    /// Índice deste morador em `NPCS` e em `Game::npcs` (sempre igual à posição no array).
    pub id: usize,
    /// Mapa onde está agora (loja, vila, taverna, ou a casa da fazenda para o cônjuge).
    pub map: MapId,
    /// Pés do personagem, em pixels da simulação (eixo x).
    pub x: f32,
    /// Pés do personagem, em pixels da simulação (eixo y).
    pub y: f32,
    /// Ponto onde a agenda o colocou ao entrar no mapa atual, em pixels. Hoje só é escrito
    /// (`Game::place_npc`); nada o lê.
    pub home_x: f32,
    /// Par de `home_x` no eixo y; também só escrito.
    pub home_y: f32,
    /// Próximo ponto da rota pela vila, em pixels (eixo x).
    pub target_x: f32,
    /// Próximo ponto da rota pela vila, em pixels (eixo y).
    pub target_y: f32,
    /// Índice do ponto atual em `Game::npc_town_route(id)`; a rota é circular.
    pub route_step: u8,
    /// Segundos de pausa restantes num ponto da rota (2,6 s + 0,6 s × índice; zero dentro de
    /// uma zona de passagem livre).
    pub wait_timer: f32,
    /// Fase do ciclo de caminhada: +6,5 por segundo andando, 0 parado. Os renderizadores
    /// escolhem o quadro da animação a partir dela.
    pub walk_anim: f32,
    /// Direção do sprite: 0 baixo, 1 cima, 2 esquerda, 3 direita.
    pub dir: u8,
    /// Fase que avança 2 por segundo o tempo todo; nenhum renderizador a lê hoje.
    pub anim_phase: f32,
    /// Amizade de 0 a 1000; 100 pontos = 1 coração (máximo 10). Conversar dá +25 uma vez por
    /// dia; presentes dão de +25 a +100.
    pub points: u16,
    /// Já conversou hoje (o bônus de +25 é diário). Zera na virada do dia.
    pub talked_today: bool,
    /// Já recebeu presente hoje: um por dia (Buquê e Pena Azul não contam). Zera na virada.
    pub gifted_today: bool,
    /// Relacionamento com o jogador.
    pub status: RelationStatus,
    /// Bitmask dos eventos de coração já vistos: bit 0 = 2 corações, bit 1 = 4, bit 2 = 6,
    /// bit 3 = 8.
    pub heart_events_seen: u8,
}

/// Definição fixa de um morador (tabela `NPCS`): identidade, loja, cores e textos.
pub struct NpcDef {
    /// O mesmo valor que o índice na tabela (`NPC_*`).
    pub id: usize,
    /// Nome de exibição.
    pub name: &'static str,
    /// Subtítulo exibido: profissão ou "(Romance)".
    pub role: &'static str,
    /// Pode namorar e casar; só os `ROMANCE_COUNT` primeiros.
    pub romanceable: bool,
    /// Loja que o morador abre quando o jogador interage: 0 nenhuma (conversa), 1 armazém,
    /// 2 rancho, 3 ferraria, 4 taverna. O mesmo número vai para `Game::active_shop`.
    pub vendor_kind: u8,
    /// Cor do cabelo em `0xAARRGGBB`; os renderizadores usam só o RGB (`& 0xFFFFFF`).
    pub hair_color: u32,
    /// Cor da roupa principal (`0xAARRGGBB`, só o RGB é usado).
    pub outfit_color: u32,
    /// Cor de detalhe (no HD-2D, por exemplo, a faixa do chapéu); `0xAARRGGBB`, só o RGB é
    /// usado.
    pub accent_color: u32,
    /// Cor da pele (`0xAARRGGBB`, só o RGB é usado).
    pub skin_color: u32,
    /// Biografia curta para a tela de relacionamentos.
    pub bio: &'static str,
    /// Dica de presentes favoritos mostrada ao jogador. É só texto: a regra real está em
    /// `evaluate_gift`.
    pub loves_hint: &'static str,
}

/// Os 9 moradores, na ordem dos índices `NPC_*`.
pub const NPCS: [NpcDef; NPC_COUNT] = [
    NpcDef {
        id: NPC_KAREN,
        name: "Karen",
        role: "Jovem do Armazém (Romance)",
        romanceable: true,
        vendor_kind: 0,
        hair_color: 0xFFE6C34A,   // Franja loira, como a Karen de HM:BTN!
        outfit_color: 0xFF7B4B94, // Colete / blusa roxa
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
        hair_color: 0xFFE07438,   // Rabo de cavalo laranja quente
        outfit_color: 0xFFD99B26, // Macacão / avental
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
        hair_color: 0xFFF27CA4,   // O icônico cabelo rosa de HM:BTN!
        outfit_color: 0xFFE84A7F, // Vestido rosa e branco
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
        hair_color: 0xFF7A4E32,   // Rabo de cavalo castanho
        outfit_color: 0xFF3F6E52, // Túnica de viajante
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
        hair_color: 0xFFD66A3A,   // Boné + cabelo castanho-avermelhado
        outfit_color: 0xFF3D5278, // Jaqueta de trabalho azul + boné
        accent_color: 0xFFCC3E3E,
        skin_color: 0xFFF9D5B8,
        bio: "Dedicado aprendiz do avô Saibara. Reservado no início, mas muito carinhoso.",
        loves_hint: "Minério Brilhante, Abóbora, Batata, Milho",
    },
    NpcDef {
        id: NPC_JEFF,
        name: "Jeff",
        role: "Vendedor • Armazém de Sementes",
        romanceable: true == false, // vale `false`: Jeff não é pretendente (escrita incomum)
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

/// Reação de um morador a um presente: `(pontos de amizade, nível da reação)`.
///
/// Nível: 0 = neutro, 1 = gostou, 2 = amou (escolhe a fala em `Game::gift_to_npc`). Ordem de
/// decisão:
///
/// 1. Rei Dourado (peixe 7): todos amam, +100;
/// 2. Salmão Rubi (peixe 5): Karen, Ann e Cliff amam, +85;
/// 3. qualquer outro peixe (inclusive o Salmão para os demais): gostam, +55;
/// 4. por pretendente: favoritos +85 (amou), apreciados +50 (gostou), o resto +25 (neutro);
/// 5. demais moradores (os vendedores): +35 e "gostou" para tudo. Os fluxos normais nem chegam
///    aqui, porque interagir com um vendedor abre a loja e `use_active_item` só presenteia
///    pretendentes.
///
/// Os braços usam guardas (`x if x == …`) porque `ITEM_CROP_BASE + CropKind::Tomato as u16` é
/// uma expressão aritmética, e um padrão de `match` só aceita literais, constantes e afins.
/// Função pura: quem soma os pontos e marca o presente do dia é `Game::gift_to_npc`.
pub fn evaluate_gift(npc_id: usize, item: u16) -> (u16, u8) {
    // Peixes primeiro: o lendário Rei Dourado agrada a todos; outros peixes finos são amados ou
    // apreciados.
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
                || x == ITEM_CAKE =>
            {
                (85, 2)
            }
            x if x == ITEM_WILDFLOWER
                || x == ITEM_CROP_BASE + CropKind::Blueberry as u16
                || x == ITEM_GOLDEN_EGG
                || x == ITEM_GOLDEN_MILK
                || x == ITEM_OMELET =>
            {
                (50, 1)
            }
            _ => (25, 0),
        },
        NPC_ANN => match item {
            x if x == ITEM_CAKE
                || x == ITEM_OMELET
                || x == ITEM_GOLDEN_EGG
                || x == ITEM_CROP_BASE + CropKind::Tomato as u16
                || x == ITEM_CROP_BASE + CropKind::Strawberry as u16 =>
            {
                (85, 2)
            }
            x if x == ITEM_EGG
                || x == ITEM_MILK
                || x == ITEM_CROP_BASE + CropKind::Potato as u16
                || x == ITEM_CROP_BASE + CropKind::Corn as u16
                || x == ITEM_BREAD =>
            {
                (50, 1)
            }
            _ => (25, 0),
        },
        NPC_POPURI => match item {
            x if x == ITEM_CROP_BASE + CropKind::Sunflower as u16
                || x == ITEM_WILDFLOWER
                || x == ITEM_CROP_BASE + CropKind::Strawberry as u16
                || x == ITEM_GOLDEN_EGG
                || x == ITEM_CROP_BASE + CropKind::Blueberry as u16 =>
            {
                (85, 2)
            }
            x if x == ITEM_EGG
                || x == ITEM_CAKE
                || x == ITEM_CROP_BASE + CropKind::Melon as u16
                || x == ITEM_CROP_BASE + CropKind::Carrot as u16
                || x == ITEM_WOOL =>
            {
                (50, 1)
            }
            _ => (25, 0),
        },
        NPC_CLIFF => match item {
            x if x == ITEM_OMELET
                || x == ITEM_BREAD
                || x == ITEM_CROP_BASE + CropKind::Corn as u16
                || x == ITEM_CROP_BASE + CropKind::Eggplant as u16
                || x == ITEM_CROP_BASE + CropKind::Carrot as u16 =>
            {
                (85, 2)
            }
            x if x == ITEM_CROP_BASE + CropKind::Tomato as u16
                || x == ITEM_CROP_BASE + CropKind::Potato as u16
                || x == ITEM_MILK
                || x == ITEM_CROP_BASE + CropKind::Pumpkin as u16
                || x == ITEM_JUICE =>
            {
                (50, 1)
            }
            _ => (25, 0),
        },
        NPC_GRAY => match item {
            x if x == ITEM_ORE
                || x == ITEM_CROP_BASE + CropKind::Pumpkin as u16
                || x == ITEM_CROP_BASE + CropKind::Potato as u16
                || x == ITEM_CROP_BASE + CropKind::Corn as u16
                || x == ITEM_CAKE =>
            {
                (85, 2)
            }
            x if x == ITEM_STONE
                || x == ITEM_BREAD
                || x == ITEM_EGG
                || x == ITEM_CROP_BASE + CropKind::Cauliflower as u16
                || x == ITEM_JUICE =>
            {
                (50, 1)
            }
            _ => (25, 0),
        },
        _ => (35, 1),
    }
}

/// Nome da cor do coração para `hearts` corações (0..=10).
///
/// A amizade aparece como uma cor que "esquenta" a cada 2 corações: preto, roxo, azul, verde,
/// laranja e, com 10, vermelho. Usada pela tela de relacionamentos dos dois frontends.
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

/// Escolhe o que o morador diz agora: `(fala, subtítulo opcional)`.
///
/// `hour` é a hora do relógio do jogo (`minutos / 60`, de 6 a 25). Prioridade:
///
/// 1. **evento de coração** (só pretendentes): o primeiro de 2, 4, 6 ou 8 corações já alcançado
///    e ainda não visto (bit apagado em `heart_events_seen`). Vem com subtítulo (`Some`), que
///    avisa o chamador de que houve evento;
/// 2. fala de **casados**;
/// 3. fala de **namorados**;
/// 4. fala do dia a dia, que varia por personagem conforme clima, corações (4+), hora (18h+) e
///    estação.
///
/// Função pura: **não** marca o evento como visto. Quem faz isso (e dá os pontos do evento) é
/// `Game::talk_to_npc`, ao receber o subtítulo. Assim a mesma função serve ao jogo e às vitrines
/// do HD-2D (`showcase.rs`) sem efeitos colaterais. O `_` final de cada `match` cobre o último
/// pretendente (Gray) ou, na fala do dia a dia, o último vendedor (Doug).
pub fn get_dialogue(
    npc: &NpcState,
    season: Season,
    weather: Weather,
    hour: u8,
) -> (&'static str, Option<&'static str>) {
    // Corações inteiros (0..=10).
    let hearts = npc.points / 100;

    // Eventos de coração dos pretendentes (2, 4, 6 e 8 corações), um por conversa, em ordem.
    if NPCS[npc.id].romanceable {
        if hearts >= 2 && (npc.heart_events_seen & 1) == 0 {
            let ev = match npc.id {
                NPC_KAREN => "✨ [Evento de 2 Corações] Karen sorri perto da fonte: 'Sabe... desde que você assumiu a Fazenda Vale Verde, a Vila Mineral ganhou outra vida. Venha conversar comigo sempre que tiver um tempinho!'",
                NPC_ANN => "✨ [Evento de 2 Corações] Ann traz um prato quentinho: 'Preparei uma receita nova hoje pensando em quanto você trabalha duro no campo! Não esqueça de cuidar da sua energia, tá?'",
                NPC_POPURI => "✨ [Evento de 2 Corações] Popuri segura uma pétala brilhante: 'As flores do rancho desabrocharam mais cedo! Acho que elas sentem quando alguém cuida da terra com carinho como você.'",
                NPC_CLIFF => "✨ [Evento de 2 Corações] Cliff olha para o horizonte: 'Eu costumava viajar sem rumo... mas ver sua dedicação na fazenda me faz querer criar raízes aqui na Vila Mineral.'",
                _ => "✨ [Evento de 2 Corações] Gray ajeita o boné, tímido: 'O avô Saibara elogiou o jeito que você usa suas ferramentas. Eu também estou me esforçando na forja... para te ajudar sempre.'",
            };
            return (
                ev,
                Some("Novo Evento de Coração desbloqueado! (+20 Afeição)"),
            );
        }
        if hearts >= 4 && (npc.heart_events_seen & 2) == 0 {
            let ev = match npc.id {
                NPC_KAREN => "💜 [Evento de 4 Corações] Karen divide um Suco da Vinha com você: 'Eu só conto meus segredos para quem confio de verdade. Quando olho para a sua fazenda ao entardecer, meu coração fica leve.'",
                NPC_ANN => "💜 [Evento de 4 Corações] Ann ri com as bochechas coradas: 'Meu pai perguntou por que eu fico cantarolando na cozinha... É que eu sempre fico esperando você aparecer na porta!'",
                NPC_POPURI => "💜 [Evento de 4 Corações] Popuri mostra uma coroa de girassóis: 'Fiz uma para mim e outra pensando em você! Promete que vai me mostrar seus bichinhos na fazenda um dia?'",
                NPC_CLIFF => "💜 [Evento de 4 Corações] Cliff sorri com ternura: 'Guardei uma folha dourada da praça para te entregar. Estar ao seu lado virou minha parte favorita do dia.'",
                _ => "💜 [Evento de 4 Corações] Gray te mostra um pequeno pingente polido: 'Forjei isso nas horas vagas... Ainda não está perfeito, mas fiz pensando em você.'",
            };
            return (
                ev,
                Some("Evento de 4 Corações! O laço entre vocês cresceu!"),
            );
        }
        if hearts >= 6 && (npc.heart_events_seen & 4) == 0 {
            let ev = match npc.id {
                NPC_KAREN => "💙 [Evento de 6 Corações] Karen segura sua mão por um instante: 'Não preciso de cidade grande nenhuma... Tudo o que me faz feliz está bem aqui. (Dica: o Armazém vende Buquê de Flores!)'",
                NPC_ANN => "💙 [Evento de 6 Corações] Ann olha nos seus olhos: 'Cozinhar para todo mundo é ótimo, mas cozinhar para você... é especial demais! (Dica: entregue um Buquê para namorar!)'",
                NPC_POPURI => "💙 [Evento de 6 Corações] Popuri cora intensamente: 'Sonhei que morávamos cercados de flores, galinhas e morangos... Será que um dia vira verdade?'",
                NPC_CLIFF => "💙 [Evento de 6 Corações] Cliff respira fundo: 'Eu não sou mais um viajante de passagem. Meu lar agora é onde você estiver.'",
                _ => "💙 [Evento de 6 Corações] Gray tira o boné e sorri aberto pela primeira vez: 'Com você eu não preciso esconder o que sinto. Você mudou os meus dias.'",
            };
            return (
                ev,
                Some("6 Corações! Já é possível namorar entregando o Buquê de Flores!"),
            );
        }
        if hearts >= 8 && (npc.heart_events_seen & 8) == 0 {
            let ev = match npc.id {
                NPC_KAREN => "❤️ [Evento de 8 Corações] Karen sob a luz dourada: 'Diz a lenda da Vila Mineral que quando dois corações batem juntos, a Pena Azul sela uma promessa eterna...'",
                NPC_ANN => "❤️ [Evento de 8 Corações] Ann segura suas mãos: 'Quero dividir cada manhã, cada colheita e cada jantar com você pelo resto da vida!'",
                NPC_POPURI => "❤️ [Evento de 8 Corações] Popuri com olhos brilhando: 'Você é a pessoa mais especial do mundo para mim! Conhece a tradição da Pena Azul?'",
                NPC_CLIFF => "❤️ [Evento de 8 Corações] Cliff sussurra emocionado: 'Se você quiser construir uma vida juntos na fazenda... meu coração já é todo seu.'",
                _ => "❤️ [Evento de 8 Corações] Gray fala com voz firme e doce: 'Eu prometo proteger nossa felicidade todos os dias. Se um dia me trouxer uma Pena Azul... já sabe minha resposta.'",
            };
            return (
                ev,
                Some("8 Corações! A Pena Azul no Armazém permite pedir em casamento!"),
            );
        }
    }

    // Sem evento pendente: o relacionamento decide antes das falas comuns.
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

    // Falas do dia a dia: cada personagem testa suas condições em ordem e a primeira vence.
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

//! Catálogo dos tipos de tile: o que cada número guardado nos grids de mapa significa.
//!
//! Cada mapa é um array plano de `u8` de tamanho fixo, guardado dentro do `Game` (por exemplo
//! `farm_tiles: [u8; FARM_W * FARM_H]` e `indoor_tiles: [[u8; INDOOR_W * INDOOR_H]; 7]`, além de
//! `town_tiles`, `mountain_tiles` e `mine_tiles`), indexado por `y * largura + x`. O valor de
//! cada célula é um dos ids abaixo. Um byte por tile mantém os mapas pequenos e baratos de copiar
//! e salvar, e o mesmo número serve às três camadas que leem o grid:
//!
//! * a **simulação** decide colisão (`Game::is_solid`), interações e regras;
//! * o **renderizador 2D** (`render::draw_tile`) desenha o pixel art do tile;
//! * o **HD-2D** (`crates/cozy_hd2d/src/scene`) monta a geometria 3D equivalente.
//!
//! Os valores são um contrato: o save grava os tiles da mina como números (`save.rs`) e as três
//! camadas acima dependem deles. Renumerar um tile exigiria migrar saves; por isso os números
//! nunca mudam — só ganham nome aqui.
//!
//! Faixas com significado (usadas como faixa no código, por exemplo `SCARECROW + kind`):
//!
//! * `31..=33` estruturas de fazenda: `SCARECROW + PlacedStructure::kind`;
//! * `34..=39` decorações do jogador: `DECOR_PATH + PlacedDecoration::kind`;
//! * `41..=51` mina: chão, parede, rochas mineráveis (`43..=46`) e objetos do andar.

// ---- Terreno e construções da superfície (fazenda, vila, montanha) ----

/// Grama: o chão padrão, caminhável.
pub const GRASS: u8 = 0;
/// Caminho de terra batida.
pub const DIRT_PATH: u8 = 1;
/// Calçamento de pedra da vila.
pub const COBBLESTONE: u8 = 2;
/// Água (rio, lagos): bloqueia a passagem e é onde se pesca.
pub const WATER: u8 = 3;
/// Cerca de madeira.
pub const FENCE: u8 = 4;
/// Assoalho de madeira (interiores e a ponte da vila).
pub const WOOD_FLOOR: u8 = 5;
/// Parede sólida (interiores e fachadas).
pub const WALL: u8 = 6;
/// Capacho de porta / tile de transição entre mapas.
pub const DOOR_MAT: u8 = 7;
/// Balcão de loja.
pub const COUNTER: u8 = 8;
/// Canteiro de flores ao ar livre, caminhável.
///
/// Nos interiores o mesmo id faz as vezes de vaso de planta: a casa da fazenda e as lojas o usam
/// assim, e o HD-2D o monta como vaso (`push_potted_plant`) dentro de casa.
pub const FLOWERBED: u8 = 9;
/// Caixa de envio: onde o jogador vende a produção.
pub const SHIPPING_BIN: u8 = 10;
/// Poço: reabastece o regador.
pub const WELL: u8 = 11;
/// Cocho de ração dos animais.
pub const TROUGH: u8 = 12;
/// Cama (dormir encerra o dia).
pub const BED: u8 = 13;
/// Poste de luz da vila.
pub const STREETLAMP: u8 = 14;
/// Tronco de árvore / árvore do pomar. Também é o valor devolvido fora dos limites do mapa
/// (`Game::get_tile`), o que faz a borda se comportar como uma fileira de árvores sólidas.
pub const TREE: u8 = 15;
/// Centro da fonte da praça.
pub const FOUNTAIN: u8 = 16;
/// Piso de palha do celeiro e do galinheiro.
pub const STRAW_FLOOR: u8 = 17;
/// Ninho do galinheiro.
pub const NESTING_BOX: u8 = 18;
/// Arbusto de frutas silvestres.
pub const BERRY_BUSH: u8 = 19;
/// Barril.
pub const BARREL: u8 = 20;
/// Fardo de feno.
pub const HAY_BALE: u8 = 21;
/// Caixote.
pub const CRATE: u8 = 22;
/// Mesa (mobília fixa dos interiores).
pub const TABLE: u8 = 23;
/// Estante de livros.
pub const BOOKSHELF: u8 = 24;
/// Vaso de planta (mobília fixa).
pub const POTTED_PLANT: u8 = 25;
/// Tapete (mobília fixa), caminhável.
pub const RUG: u8 = 26;
/// Banco de jardim.
pub const BENCH: u8 = 27;
/// Pilha de toras.
pub const LOG_PILE: u8 = 28;
/// Mosaico de rosas no calçamento da praça, caminhável.
pub const ROSE_INLAY: u8 = 29;
/// Canteiro elevado.
pub const RAISED_PLANTER: u8 = 30;

// ---- Estruturas que o jogador fabrica e coloca na fazenda (`SCARECROW + kind`) ----

/// Espantalho (`PlacedStructure::kind` 0).
pub const SCARECROW: u8 = 31;
/// Irrigador simples (`PlacedStructure::kind` 1).
pub const SPRINKLER: u8 = 32;
/// Irrigador avançado (`PlacedStructure::kind` 2).
pub const SPRINKLER_PLUS: u8 = 33;

// ---- Decorações compradas e colocadas pelo jogador (`DECOR_PATH + kind`) ----

/// Caminho de pedra decorativo (`PlacedDecoration::kind` 0), caminhável.
pub const DECOR_PATH: u8 = 34;
/// Cerca de jardim (`PlacedDecoration::kind` 1).
pub const DECOR_FENCE: u8 = 35;
/// Tapete decorativo (`PlacedDecoration::kind` 2), caminhável.
pub const DECOR_RUG: u8 = 36;
/// Mesa decorativa (`PlacedDecoration::kind` 3).
pub const DECOR_TABLE: u8 = 37;
/// Vaso de flores decorativo (`PlacedDecoration::kind` 4).
pub const DECOR_FLOWERPOT: u8 = 38;
/// Luminária decorativa (`PlacedDecoration::kind` 5).
pub const DECOR_LAMP: u8 = 39;

// ---- Montanha e mina ----

/// Entrada da caverna na montanha: caminhar por ela leva à mina.
pub const CAVE_ENTRANCE: u8 = 40;
/// Chão da mina, caminhável.
pub const CAVE_FLOOR: u8 = 41;
/// Parede da mina.
pub const CAVE_WALL: u8 = 42;
/// Rocha comum (rende pedra). Início da faixa mineável `ROCK..=CRYSTAL_VEIN`.
pub const ROCK: u8 = 43;
/// Veio de minério (minério ou ferro, conforme a profundidade).
pub const ORE_VEIN: u8 = 44;
/// Veio de gema.
pub const GEM_VEIN: u8 = 45;
/// Veio de cristal. Fim da faixa mineável.
pub const CRYSTAL_VEIN: u8 = 46;
/// Elevador de volta à superfície.
pub const LIFT: u8 = 47;
/// Escada aberta para o próximo andar.
pub const STAIRS_OPEN: u8 = 48;
/// Baú do andar.
pub const CHEST: u8 = 49;
/// Escada ainda lacrada: abre depois de quebrar rochas suficientes.
pub const STAIRS_SEALED: u8 = 50;
/// Cogumelo coletável.
pub const MUSHROOM: u8 = 51;

// ---- Detalhes de cenário ----

/// Paredão de rocha em volta da boca da mina.
pub const CLIFF: u8 = 52;
/// Placa de trilha: na vila, logo depois da ponte, onde começa a trilha da montanha; e outra na
/// própria montanha. Sólida.
pub const SIGN: u8 = 53;
/// Fogão da casa (ocupa dois tiles): abre a cozinha.
pub const STOVE: u8 = 54;

/// Obstáculos naturais sobre um canteiro da fazenda (`FarmPlot::obstacle`).
///
/// Ficam num grid paralelo ao de tiles (um `FarmPlot` por tile da fazenda), não no grid de
/// tiles: a grama embaixo continua sendo grama quando o obstáculo é removido.
pub mod obstacle {
    /// Nenhum obstáculo.
    pub const NONE: u8 = 0;
    /// Erva daninha (sai com o machado ou a foice).
    pub const WEED: u8 = 1;
    /// Pedra (sai com a picareta); bloqueia a passagem.
    pub const STONE: u8 = 2;
    /// Galho (sai com o machado); bloqueia a passagem.
    pub const BRANCH: u8 = 3;
    /// Rocha com minério (sai com a picareta); bloqueia a passagem.
    pub const ORE_ROCK: u8 = 4;
    /// Flor silvestre, colhida com a mão.
    pub const WILDFLOWER: u8 = 5;
    /// Capim alto do pasto (a foice transforma em ração).
    pub const TALL_GRASS: u8 = 6;
    /// Ovo no chão do pasto, recolhido com a mão (o estado inicial deixa um perto da galinha).
    pub const EGG: u8 = 7;
}

//! Regras de espaço compartilhado ("trânsito") entre o jogador, os animais da fazenda e os
//! moradores.
//!
//! * **Zonas de passagem livre**: o chão em frente às portas, a porteira do pasto, as saídas de
//!   mapa e a ponte da vila. Animais nunca escolhem passear para dentro de uma e, se estiverem
//!   dentro, caminham para fora; moradores atravessam sem parar (não esperam num ponto da rota
//!   nem param para cumprimentar o jogador ali).
//! * **Dar passagem**: quando o jogador anda contra um animal ou um morador, quem está no
//!   caminho se afasta: *caminha* de lado por um instante (nunca salta) e depois retoma o que
//!   fazia. Ninguém é empurrado através de parede, cerca ou outro personagem.
//! * **Determinismo**: cada animal tira as decisões de passeio de um contador próprio (não do
//!   contador de quadros), então as mesmas entradas e os mesmos passos de tempo sempre geram os
//!   mesmos caminhos.
//!
//! A colisão em si não muda (`Game::actor_blocker`, em `world/movement.rs`). Este módulo só
//! decide para onde os personagens *querem* ir; é a semente dos futuros sistemas de Vida Animal
//! e Vila Viva.
//!
//! Quem usa: `world/livestock.rs` (`tick_animal`, `wander_choice`, `zone_exit_direction`),
//! `world/villagers.rs` (`tick_villager`) e `world/movement.rs` (`try_move_player` registra o
//! esbarrão; `pick_sidestep` usa `sidesteps`). Os cenários de ponta a ponta são testados em
//! `world/traffic_tests.rs`.
//!
//! Um esbarrão, quadro a quadro:
//!
//! ```text
//! 1. try_move_player: o passo do jogador é barrado por Npc(i) ou Animal(i)
//!    -> traffic.player_bump = (quem, empurrão acumulado)
//! 2. Game::tick: bump = player_bump.take()   (consumido uma vez por quadro)
//! 3. tick_animal / tick_villager: o bump é comigo? -> pick_sidestep -> Yield { timer, vx, vy }
//! 4. enquanto Yield.timer > 0: caminha de lado; ao zerar, volta à rotina
//! 5. animal encurralado por outro animal -> animal_push[outro] = pedido para abrir espaço
//! ```

use crate::types::MapId;

/// Por quanto tempo (segundos) um personagem continua se afastando depois do esbarrão.
///
/// Enquanto o jogador segue empurrando, o tempo é renovado. Maior = o personagem anda mais para
/// o lado a cada esbarrão.
pub const YIELD_SECS: f32 = 0.6;
/// Velocidade de quem dá passagem ou sai de uma zona livre, em pixels da simulação por segundo:
/// animais pequenos (galinhas).
///
/// Para comparar: no passeio normal a galinha anda a 22 px/s e a vaca/ovelha a 14 px/s; o
/// jogador anda a 96 px/s.
pub const YIELD_SPEED_SMALL: f32 = 34.0;
/// O mesmo para animais grandes (vacas e ovelhas), em px/s.
pub const YIELD_SPEED_LARGE: f32 = 24.0;
/// O mesmo para moradores (que andam a 28 px/s na rota), em px/s.
pub const YIELD_SPEED_VILLAGER: f32 = 30.0;

/// Uma zona de passagem livre: um retângulo em **tiles** (com frações) num mapa, mais a direção
/// para um animal sair dele.
///
/// Os limites são inclusivos: `x0 <= tx <= x1` e `y0 <= ty <= y1`, com `tx = x / 16`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// Mapa da zona.
    pub map: MapId,
    /// Borda oeste, em tiles.
    pub x0: f32,
    /// Borda norte, em tiles.
    pub y0: f32,
    /// Borda leste, em tiles.
    pub x1: f32,
    /// Borda sul, em tiles.
    pub y1: f32,
    /// Direção unitária (eixos da simulação: +y é sul) para o chão livre, usada por animais.
    /// `(0, 0)` (`NONE`) quer dizer "sem direção preferida": o animal sai afastando-se do
    /// centro da zona (`Game::zone_exit_direction`).
    pub leave: (f32, f32),
}

impl Zone {
    /// Construtor `const fn`: pode ser chamado dentro da inicialização da constante `ZONES`,
    /// que é avaliada em tempo de compilação (uma função comum não poderia).
    const fn new(map: MapId, x0: f32, y0: f32, x1: f32, y1: f32, leave: (f32, f32)) -> Self {
        Self {
            map,
            x0,
            y0,
            x1,
            y1,
            leave,
        }
    }

    /// Se um ponto em pixels da simulação está dentro da zona (bordas incluídas).
    ///
    /// Converte o ponto para tiles (`/ 16`) em vez de converter os limites, o que deixa a
    /// tabela `ZONES` legível em tiles.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (tx, ty) = (x / 16.0, y / 16.0);
        tx >= self.x0 && tx <= self.x1 && ty >= self.y0 && ty <= self.y1
    }
}

/// Saída para o sul (+y, para baixo na tela).
const SOUTH: (f32, f32) = (0.0, 1.0);
/// Saída para o norte (−y).
const NORTH: (f32, f32) = (0.0, -1.0);
/// Sem direção preferida (ver `Zone::leave`).
const NONE: (f32, f32) = (0.0, 0.0);

/// Todas as zonas de passagem livre do mundo.
pub const ZONES: [Zone; 13] = [
    // Fazenda: a faixa em frente às portas do celeiro e do galinheiro e a porteira sul do pasto.
    Zone::new(MapId::Farm, 29.0, 5.6, 32.0, 8.4, SOUTH),
    Zone::new(MapId::Farm, 35.0, 5.6, 38.0, 8.4, SOUTH),
    Zone::new(MapId::Farm, 26.6, 11.6, 30.4, 14.0, NORTH),
    // Celeiro e galinheiro: o chão logo dentro da saída (o jogador chega em 8.0, 9.2).
    Zone::new(MapId::Barn, 5.8, 8.4, 10.2, 10.8, NORTH),
    Zone::new(MapId::Coop, 5.8, 8.4, 10.2, 10.8, NORTH),
    // Vila: as quatro portas de loja (o jogador sai de uma loja em x.5, y+1.6), as duas saídas
    // pela estrada (oeste e leste) e a ponte.
    Zone::new(MapId::Town, 9.0, 8.6, 12.0, 10.8, NONE),
    Zone::new(MapId::Town, 30.0, 8.6, 33.0, 10.8, NONE),
    Zone::new(MapId::Town, 9.0, 25.6, 12.0, 27.8, NONE),
    Zone::new(MapId::Town, 29.0, 25.6, 32.0, 27.8, NONE),
    Zone::new(MapId::Town, -0.5, 13.6, 2.6, 18.4, NONE),
    Zone::new(MapId::Town, 45.4, 13.6, 48.5, 18.4, NONE),
    Zone::new(MapId::Town, 38.6, 13.6, 42.4, 18.4, NONE),
    // Fazenda: a saída leste, para a vila.
    Zone::new(MapId::Farm, 41.4, 13.6, 44.5, 18.4, NONE),
];

/// A zona de passagem livre que contém o ponto `(x, y)` (pixels da simulação) no mapa `map`,
/// se houver.
///
/// Busca linear nas 13 zonas: barata o bastante para ser chamada várias vezes por animal a cada
/// quadro. Devolve uma referência `'static` porque `ZONES` é uma constante sem mutabilidade
/// interior, que o compilador promove a memória estática.
pub fn keep_clear_at(map: MapId, x: f32, y: f32) -> Option<&'static Zone> {
    ZONES.iter().find(|z| z.map == map && z.contains(x, y))
}

/// O que barrou um passo (resultado de `Game::actor_blocker`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// Tile sólido (parede, cerca, água…). Para um animal passeando, a entrada de uma zona livre
    /// também é tratada como parede.
    Solid,
    /// O jogador.
    Player,
    /// O morador com este índice em `Game::npcs`.
    Npc(usize),
    /// O animal com este índice em `Game::animals`.
    Animal(usize),
}

/// Uma caminhada curta de lado (dar passagem).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Yield {
    /// Segundos restantes; `<= 0` = nenhuma caminhada de lado em curso.
    pub timer: f32,
    /// Velocidade da caminhada, em pixels da simulação por segundo (eixo x).
    pub vx: f32,
    /// Velocidade da caminhada, em pixels da simulação por segundo (eixo y).
    pub vy: f32,
}

/// Estado do trânsito em tempo de execução (`Game::traffic`). Não é salvo: só dura alguns
/// segundos de cada vez.
///
/// Os `Vec` são tabelas paralelas indexadas como `Game::animals` e `Game::npcs`; `fit` as
/// mantém do mesmo tamanho a cada quadro.
#[derive(Clone, Debug, Default)]
pub struct Traffic {
    /// Contador de decisões de passeio de cada animal (a entrada do hash de `next_decision`).
    pub animal_decisions: Vec<u32>,
    /// Caminhada de lado em curso de cada animal.
    pub animal_yield: Vec<Yield>,
    /// Caminhada de lado em curso de cada morador.
    pub npc_yield: Vec<Yield>,
    /// Quem barrou o passo do jogador neste quadro e o empurrão acumulado `(dx, dy)`, em
    /// pixels. Escrito por `Game::try_move_player` (que soma passos seguidos contra o mesmo
    /// personagem) e consumido com `take()` antes da IA em `Game::tick`.
    pub player_bump: Option<(Blocker, f32, f32)>,
    /// Dar passagem em cadeia: um animal que precisava se afastar mas ficou encurralado por
    /// este pede que ele abra espaço. Guarda `(empurrão x, empurrão y, centro x, centro y)` do
    /// animal que pediu, em pixels; consumido com `take()` no `tick_animal` do animal pedido.
    pub animal_push: Vec<Option<(f32, f32, f32, f32)>>,
}

impl Traffic {
    /// Mantém as tabelas por personagem do mesmo tamanho das listas de personagens.
    ///
    /// Chamada em todo `Game::tick` antes da IA: comprar um animal acrescenta entradas zeradas,
    /// e `resize` não faz nada quando o tamanho já bate.
    pub fn fit(&mut self, animals: usize, npcs: usize) {
        self.animal_decisions.resize(animals, 0);
        self.animal_yield.resize(animals, Yield::default());
        self.animal_push.resize(animals, None);
        self.npc_yield.resize(npcs, Yield::default());
    }

    /// Próxima decisão de passeio do animal `i`: um valor de 32 bits bem misturado.
    ///
    /// É um gerador **sem estado compartilhado**: a saída depende só de `(i, n)`, onde `n` é o
    /// contador do próprio animal, que avança 1 por chamada.
    ///
    /// ```text
    /// decisão = mix(i ^ 0x9E37_79B9, n);   depois  n = n + 1
    /// ```
    ///
    /// Com o RNG único do `Game` (`rand_u32`), qualquer consumo a mais (outro animal decidindo,
    /// uma partícula nascendo) mudaria a sequência de todos os animais. Aqui o animal 1 recebe
    /// a mesma sequência, faça o que fizerem os outros; é o que o teste
    /// `decisions_do_not_depend_on_anything_but_the_animal_and_its_counter` fixa.
    ///
    /// `0x9E37_79B9` é ⌊2³² / φ⌋ (φ = razão áurea), a constante clássica do hashing de
    /// Fibonacci e do splitmix; aqui ela só afasta de zero os índices pequenos (0, 1, 2…) antes
    /// da mistura. Como `n ↦ mix(a, n)` é uma bijeção em `u32` para `a` fixo, a sequência de um
    /// animal não repete valor antes de 2³² decisões. Quem consome é `Game::wander_choice`
    /// (bits baixos: parar ou andar e por quanto tempo; bits 8 em diante: direção inicial).
    pub fn next_decision(&mut self, i: usize) -> u32 {
        let n = self.animal_decisions[i];
        self.animal_decisions[i] = n.wrapping_add(1);
        mix(i as u32 ^ 0x9E37_79B9, n)
    }
}

/// Hash inteiro de 32 bits de dois valores (finalizador no estilo splitmix).
///
/// Algoritmo:
///
/// ```text
/// h  = (a · 0x85EB_CA6B) XOR (b · 0xC2B2_AE35)   combina: cada entrada multiplicada por uma
///                                               constante ímpar diferente (módulo 2³²)
/// h ^= h >> 16;  h = h · 0x7FEB_352D             rodadas de "xorshift e multiplica"
/// h ^= h >> 15;  h = h · 0x846C_A68B
/// h ^= h >> 16
/// ```
///
/// Por que funciona: multiplicar por um número ímpar (módulo 2³²) é inversível e espalha cada
/// bit **para cima** (bits baixos passam a influenciar os altos); o `xor` com o próprio valor
/// deslocado à direita traz os bits altos **para baixo**. Alternando os dois, cada bit de
/// entrada acaba afetando cerca de metade dos bits de saída (efeito avalanche), então entradas
/// vizinhas (`n` e `n + 1`) dão saídas sem relação visível. As constantes da combinação são as
/// do `fmix32` do MurmurHash3; as três rodadas finais são o `lowbias32` de Chris Wellons, o
/// mesmo de `mine.rs`. Cada rodada é uma bijeção em `u32`; colisões só podem surgir na
/// combinação inicial (64 bits de entrada para 32 de saída).
///
/// `wrapping_mul` deixa explícito que o estouro é intencional (em build de debug, `*` comum
/// entraria em pânico ao estourar). Não é criptográfico: só precisa parecer aleatório, ser
/// rápido e dar o mesmo resultado em qualquer plataforma (é só aritmética inteira).
pub fn mix(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x85EB_CA6B) ^ b.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

/// As duas direções laterais a um empurrão `push = (px, py)`; primeiro a que se afasta de quem
/// empurrou.
///
/// `rel` é a posição de quem vai dar passagem relativa a quem empurrou. Devolve dois vetores
/// unitários nos eixos da simulação (+y para o sul).
///
/// Matemática:
///
/// ```text
/// p        = push / |push|                 direção do empurrão, unitária
/// left     = (-p.y,  p.x)                  p girado 90° (anti-horário com y para cima; na
/// right    = ( p.y, -p.x)                  tela, com y para baixo, os nomes se invertem)
/// side     = rel · left                    o sinal diz de que lado da linha do empurrão estou
/// blend(d) = normaliza(0.88·d + 0.35·p)    lateral com um pouco de avanço (≈ 22° à frente)
/// ```
///
/// O lado preferido é aquele em que o personagem já está (`side >= 0` → `left`): ele sai da
/// frente em vez de cruzar a trajetória de quem vem. O componente para a frente (`0.35·p`) faz o
/// personagem liberar o caminho em vez de ficar arrastando o pé no lugar. `max(1e-6)` evita
/// divisão por zero; `blend` nunca normaliza um vetor nulo, porque `d` é perpendicular a `p` e
/// ambos são unitários (o comprimento fica em ≈ 0,947). Chamada por `Game::pick_sidestep`, que
/// ainda testa colisão e zonas livres para escolher entre as duas.
pub fn sidesteps(push: (f32, f32), rel: (f32, f32)) -> [(f32, f32); 2] {
    let len = (push.0 * push.0 + push.1 * push.1).sqrt().max(1e-6);
    let (px, py) = (push.0 / len, push.1 / len);
    let left = (-py, px);
    let right = (py, -px);
    // De que lado da linha do empurrão o personagem está (produto escalar com a perpendicular).
    let side = rel.0 * left.0 + rel.1 * left.1;
    // Um pouco de movimento para a frente também, para o personagem liberar o caminho em vez de
    // ficar se arrastando no lugar.
    let blend = |d: (f32, f32)| {
        let v = (d.0 * 0.88 + px * 0.35, d.1 * 0.88 + py * 0.35);
        let l = (v.0 * v.0 + v.1 * v.1).sqrt();
        (v.0 / l, v.1 / l)
    };
    if side >= 0.0 {
        [blend(left), blend(right)]
    } else {
        [blend(right), blend(left)]
    }
}

/// Testes unitários das peças puras do trânsito (tabela de zonas, `sidesteps`,
/// `next_decision`). Os cenários completos, com o `Game` rodando, ficam em
/// `world/traffic_tests.rs`.
#[cfg(test)]
mod tests {
    use super::*;

    /// Fixa que toda zona tem área positiva e direção de saída unitária ou nula, que a porta do
    /// galinheiro é zona livre e que o meio do pasto não é.
    #[test]
    fn zones_are_well_formed() {
        for z in ZONES {
            assert!(z.x0 < z.x1 && z.y0 < z.y1, "{z:?}");
            let l = (z.leave.0 * z.leave.0 + z.leave.1 * z.leave.1).sqrt();
            assert!(l == 0.0 || (l - 1.0).abs() < 1e-5, "{z:?}");
        }
        assert!(
            keep_clear_at(MapId::Farm, 36.5 * 16.0, 6.5 * 16.0).is_some(),
            "coop door"
        );
        assert!(
            keep_clear_at(MapId::Farm, 33.0 * 16.0, 10.0 * 16.0).is_none(),
            "middle of the pasture"
        );
    }

    /// Fixa que o passo de lado escolhe primeiro o lado em que o personagem já está, com um pouco
    /// de avanço.
    #[test]
    fn sidestep_prefers_the_side_the_character_is_already_on() {
        // O jogador empurra para o leste; o animal está um pouco ao norte da linha: ele vai para
        // o norte (-y).
        let [first, second] = sidesteps((1.0, 0.0), (10.0, -2.0));
        assert!(first.1 < 0.0 && second.1 > 0.0);
        assert!(first.0 > 0.0, "and a bit forward, away from the player");
    }

    /// Fixa o determinismo: a sequência do animal 1 não muda se outro animal decidir antes, e
    /// decisões seguidas diferem entre si.
    #[test]
    fn decisions_do_not_depend_on_anything_but_the_animal_and_its_counter() {
        let mut a = Traffic::default();
        let mut b = Traffic::default();
        a.fit(3, 0);
        b.fit(3, 0);
        let seq_a: Vec<u32> = (0..8).map(|_| a.next_decision(1)).collect();
        let _ = b.next_decision(0);
        let seq_b: Vec<u32> = (0..8).map(|_| b.next_decision(1)).collect();
        assert_eq!(seq_a, seq_b);
        assert_ne!(seq_a[0], seq_a[1]);
    }
}

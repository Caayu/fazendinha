# 16 · Padrões arquiteturais do Fazendinha

> Pré-requisitos: [02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md), [03-ECS-ARCHITECTURE](03-ECS-ARCHITECTURE.md),
> [04-SIMULATION](04-SIMULATION.md). Tempo de leitura: ~30 min.

## O que você vai aprender

* Os padrões que **realmente** existem no código, com o nome que a literatura dá a eles e o trecho
  onde aparecem.
* Por que o projeto evita certos padrões "de livro" (traits para tudo, injeção de dependência,
  eventos com callbacks).
* As concessões conscientes (um `Game` grande com campos públicos) e como elas são contidas.
* Como refatorar com segurança aqui: testes de caracterização e prova mecânica por tokens.

## Onde isso está no código

| Padrão | Onde |
|---|---|
| Fonte única da verdade | `src/world/mod.rs` (`Game`), ADR 0001 |
| Núcleo funcional, casca imperativa | `src/` (regras) × `web/app.js`, `crates/cozy_hd2d` (efeitos) |
| Separação consulta/comando | `src/commands.rs` (`npc_at_click` × `click_world`) |
| `impl` dividido por domínio | `src/world/*.rs`, `src/mine.rs`, `src/progression.rs`, `src/cooking.rs`, `src/save.rs` |
| Dados como tabelas (data-driven) | `CROPS` (`src/types.rs`), `NODES`/`RECIPES` (`src/progression.rs`), `ZONES` (`src/traffic.rs`), `src/tiles.rs` |
| Máquina de estados com enum | `FishingMode` (`src/types.rs`), `Screen` (`crates/cozy_hd2d/src/sim.rs`), `Clip` (`crates/cozy_hd2d/src/pixelart/anim.rs`) |
| Fila de eventos por *polling* | `push_sfx`/`pop_sfx` (`src/world/mod.rs`) |
| Atualização incremental por assinatura | `DynamicSync` e `sync_*` (`crates/cozy_hd2d/src/actors.rs`) |
| Cache por chave + invalidação por época | `SceneCache`/`SceneKey` (`crates/cozy_hd2d/src/scene/mod.rs`), `SimResource::epoch` |
| Enum em vez de trait object | `Backend` (`crates/cozy_hd2d/src/persistence.rs`) |
| Fachada fina | `src/wasm_api.rs` (API C sobre `Game`) |
| Determinismo por semente | `Game::rand_u32`, `traffic::mix`, `Traffic::next_decision` |

## 1. Fonte única da verdade

Tudo que é regra mora no `Game`; os frontends enviam intenções e leem estado (ADR 0001). O teste
prático do padrão: **quantas vezes a mesma regra está escrita?** Esta reorganização encontrou uma
duplicação — o teste de acerto do clique em personagens — e a eliminou:

```rust
fn character_under(game: &Game, wx: f32, wy: f32) -> bool {
    game.npc_at_click(wx, wy).is_some() || game.animal_at_click(wx, wy).is_some()
}
```

(`crates/cozy_hd2d/src/sim.rs`). Antes, essa função repetia as mesmas fórmulas de distância com os
mesmos números (`14.0`, `18.0`, `48.0`, `44.0`); agora elas existem uma vez, como constantes
nomeadas em `src/commands.rs` (`NPC_CLICK_HALF_W`, `ANIMAL_CLICK_REACH`, …).

## 2. Núcleo funcional, casca imperativa (*functional core, imperative shell*)

A simulação não faz entrada/saída: não lê teclado, não toca som, não desenha, não grava arquivo.
Ela só muda o próprio estado e **anota** o que os frontends devem fazer:

```rust
    pub fn push_sfx(&mut self, sfx: u8) {
        let next = (self.sfx_tail + 1) % self.sfx_queue.len();
        if next != self.sfx_head {
            self.sfx_queue[self.sfx_tail] = sfx;
            self.sfx_tail = next;
        }
    }
```

É um *ring buffer* de 16 posições (`sfx_queue: [u8; 16]`): `push_sfx` descarta o som se a fila
estiver cheia (em vez de alocar), e cada frontend esvazia a fila com `pop_sfx` e toca o som do seu
jeito — osciladores do Web Audio no 2D, tons do Bevy no HD-2D (`audio.rs`). O mesmo vale para
toasts e partículas. Resultado: a simulação é testável com `cargo test`, sem navegador e sem GPU.

## 3. Separação entre consulta e comando (CQS)

Métodos `&self` respondem perguntas sem efeitos (`get_tile`, `is_solid`, `click_target`,
`npc_at_click`, `modal_open`); métodos `&mut self` mudam o mundo (`click_world`, `tick`,
`unlock_node`). Além de deixar o código mais claro, isso é o que torna o borrow checker fácil de
satisfazer ([02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md), seção 3) e permite que o HD-2D use as
consultas para desenhar a retícula sem risco de alterar o jogo.

## 4. Um tipo, vários arquivos: `impl` dividido por domínio

Rust permite vários blocos `impl Game` em módulos diferentes da mesma crate. O antigo
`src/world.rs` (3 638 linhas) virou `src/world/` com um arquivo por domínio (`actions.rs`,
`farming.rs`, `fishing.rs`, `livestock.rs`, `villagers.rs`, `movement.rs`, `terrain.rs`, `tick.rs`,
`calendar.rs`, `warps.rs`, `maps.rs`). Cada um começa com:

```rust
use super::*;
```

e expõe ajudantes internos como `pub(super)`. É o equivalente a *partial classes* do C#, sem
herança e sem custo em tempo de execução. A desvantagem: o struct `Game` continua um só (próxima
seção).

## 5. A concessão consciente: um `Game` grande com campos públicos

`Game` tem dezenas de campos `pub`. Pelo critério clássico seria um *god object*. Por que aceitar?

* Os dois frontends precisam **ler** quase tudo para desenhar; getters para cada campo seriam ruído.
* A escrita é disciplinada por convenção: frontends mudam o jogo por métodos (`click_world`,
  `press_interact`, `shop_buy_item`, …); a exceção explícita é `input_mask`.
* A divisão em arquivos por domínio (seção 4) mantém cada regra perto dos campos que ela usa.

Como reconhecer que chegou a hora de quebrar o `Game`: quando um domínio novo (Living Economy,
Animal Life) tiver estado próprio grande e regras que não tocam o resto. Aí ele vira um struct de
domínio **dentro** do `Game` — como já acontece com `Traffic` (`src/traffic.rs`) e
`FishingState` — com seus próprios métodos e testes.

## 6. Dados como tabelas (*data-driven design*)

Regras que variam por "tipo de coisa" são tabelas `const`, não `match` espalhados:

```rust
pub const NODES: [SkillNode; 11] = [
    SkillNode { skill: SKILL_FARMING, level: 2, prerequisite: None, name: "Guardião da Horta", description: "Libera o espantalho: colheitas próximas rendem +1 unidade." },
```

(`src/progression.rs`). Outras tabelas: `CROPS` (`src/types.rs`), `RECIPES`, `ZONES`
(`src/traffic.rs`) e o catálogo de tiles (`src/tiles.rs`, ADR 0004). Adicionar uma cultura ou um nó
de habilidade é acrescentar uma linha — o ponto de extensão natural para Living Agriculture e
Mastery & Automation. Os índices nessas tabelas têm nomes (`NODE_MOUNTAIN_ECHO`, `SKILL_MINING`)
para que `has_node(9)` não volte a aparecer.

## 7. Máquinas de estado com enum

Um enum + `match` exaustivo é a máquina de estados idiomática em Rust. A pesca
(`Idle → WaitingBite → BiteAlert → Reeling → Idle`) é o exemplo do núcleo (`FishingMode`); no HD-2D,
`Screen` decide qual tela está ativa e `Clip` qual animação o jogador toca. Trocar o antigo
`mode: u8` por `FishingMode` não mudou o comportamento (os discriminantes são os mesmos, e o
contrato com o JavaScript continua sendo `mode as u8`), mas transformou "esqueci um estado" em erro
de compilação.

## 8. Atualização incremental por assinatura (*dirty checking*)

O `Game` não avisa o que mudou. O HD-2D então calcula uma **assinatura** (hash) do dado de origem
a cada quadro e só reconstrói entidades quando ela muda (`crates/cozy_hd2d/src/actors.rs`):

```rust
pub struct DynamicSync {
    plots: Vec<FarmPlot>,
    plot_entities: Vec<Option<Entity>>,
    plots_ready: bool,
    plots_season: Option<Season>,
    splat_sig: u64,
    placed_sig: u64,
```

`plots` guarda a última cópia dos canteiros (comparação campo a campo, `FarmPlot` é `Copy`);
`*_sig` guardam hashes de coleções maiores. A UI faz o mesmo para decidir se reconstrói um painel
(D-05). Custo: um hash por quadro sobre dados pequenos; benefício: nenhuma entidade recriada à toa.
O ganho em tempo de quadro **não foi medido** isoladamente.

## 9. Cache por chave e invalidação por época

Construir a cena 3D de um mapa é caro; o resultado fica em `SceneCache`
(`crates/cozy_hd2d/src/scene/mod.rs`):

```rust
pub struct SceneCache {
    pub scenes: HashMap<SceneKey, SceneBuild>,
    pub builds: u32,
```

A chave (`SceneKey::of(&game)`: mapa, estação, andar e semente da mina, variante da casa) contém
**tudo** que muda a geometria — esquecer um campo na chave seria um bug de cena velha. Quando o jogo
inteiro é trocado (novo jogo, carregar save), `SimResource::epoch` aumenta e o cache é descartado:
invalidar por época é mais simples e seguro do que tentar descobrir quais cenas ainda valem.

## 10. Enum em vez de trait object

O armazenamento de saves do HD-2D tem três implementações. Em vez de `Box<dyn Storage>`, é um enum
com `#[cfg]` por plataforma (`crates/cozy_hd2d/src/persistence.rs`):

```rust
enum Backend {
    Memory(std::collections::HashMap<String, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Files(std::path::PathBuf),
    #[cfg(target_arch = "wasm32")]
    Browser,
}
```

Com um conjunto **fechado** de variantes conhecido em tempo de compilação, o enum é mais simples
(um `match`, sem alocação, sem `dyn`), e o `#[cfg]` remove do binário web o código de arquivos e
vice-versa. Um trait passaria a valer a pena se terceiros precisassem acrescentar backends.

## 11. Determinismo por semente

Toda aleatoriedade da simulação vem de geradores com estado explícito:

```rust
    pub fn rand_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
```

(xorshift de 32 bits em `src/world/mod.rs`). Os animais usam um contador por animal
(`Traffic::next_decision`) misturado por `traffic::mix`, para que o caminho de um animal não dependa
de quantos números aleatórios outro sistema consumiu no mesmo quadro. Determinismo é o que torna
reproduzíveis os testes, as jornadas automatizadas e os bugs relatados.

## 12. Fachada fina sobre o núcleo

`src/wasm_api.rs` é uma fachada: cada exportação converte tipos C (`u32`, `f32`, ponteiros) e
chama **um** método de `Game`:

```rust
#[no_mangle]
pub extern "C" fn unlock_skill(node: u32) -> u8 {
    game().unlock_node(node as usize) as u8
}
```

Nenhuma regra mora na fachada. Isso foi o que permitiu mover as exportações de `lib.rs` para um
arquivo próprio sem tocar em comportamento (a lista de exportações do `.wasm` foi comparada antes e
depois).

## 13. Refatorar com prova: testes de caracterização e equivalência por tokens

Duas ferramentas sustentam as mudanças desta reorganização:

* **Testes de caracterização** fixam o comportamento atual antes de mexer (por exemplo
  `click_hit_tests_cover_exactly_the_documented_areas` em `src/commands.rs` fixa as bordas das
  áreas clicáveis).
* **Prova por tokens** (`tools/verify-comment-only.mjs`): compara a sequência de tokens de código de
  cada arquivo com a de uma revisão base, ignorando comentários. Com `--consts arquivo.rs`, expande
  as constantes **novas** para o seu valor antes de comparar — se o resultado é idêntico, cada nome
  ocupa exatamente o lugar do número que substituiu.

```text
node tools/verify-comment-only.mjs --consts src/tiles.rs src/world/terrain.rs
OK       src/world/terrain.rs
```

Mudanças só de comentário e trocas "número → constante" são provadas assim; mudanças estruturais
(como trocar `u8` por `FishingMode`) são guiadas pelo compilador e confirmadas pelos testes.
`--fmt` faz o mesmo para um commit de `cargo fmt`: tolera as vírgulas, chaves e `use` que o
formatador reorganiza e acusa qualquer outra diferença.

* **Testes dourados** (*golden tests*) para dividir funções grandes sem mudar o resultado. Antes de
  dividir `draw_tile`, `Game::render`, `build_maps` e `scene::farm::build`, o resultado de cada uma
  foi resumido num hash de 64 bits e gravado no teste:

```text
src/render/golden_tests.rs   draw_tile (49 152 tiles desenhados), 22 quadros de Game::render,
                             todos os tiles dos mapas fixos
crates/cozy_hd2d/src/scene/mod.rs   farm_scene_output_is_unchanged (Rig::digest: vértices,
                             índices, luzes, oclusores e texturas da cena em 6 casos)
```

  O hash usa os bits exatos dos números (`f32::to_bits`), então qualquer diferença aparece. Depois
  da divisão os testes continuaram passando — prova de que só a forma do código mudou. O custo: o
  teste não diz **onde** mudou, e uma mudança de arte intencional exige atualizar a constante
  (conferindo no jogo antes). O teste do HD-2D ainda confere que cada caso dá um hash diferente,
  para provar que o resumo enxerga a geometria.

Como as funções foram divididas: pelas **etapas que já existiam** e estavam numeradas nos
comentários (as camadas piso/objeto de `draw_tile`, as 5 etapas do quadro, um mapa por função, as
seções da cena da fazenda), sem limite arbitrário de linhas. O estado compartilhado entre as etapas
virou um struct pequeno passado por referência (`TileArt`, `FrameView`, `FarmMeshes`), e cada
função desestrutura só os campos que usa — o corpo movido fica igual ao original.

## Armadilhas e decisões

* **Não crie traits "para o futuro".** O projeto não tem nenhum trait próprio de domínio, e isso é
  deliberado: os pontos de extensão são as tabelas (seção 6), os domínios dentro do `Game`
  (seção 5) e os frontends (ADR 0001). Um trait entra quando houver duas implementações reais.
* **Esquecer um campo na chave de cache** (seção 9) ou na assinatura (seção 8) produz bugs visuais
  silenciosos. Ao acrescentar estado que muda a aparência, procure onde ele precisa entrar no hash.
* **Ordem importa**: o HD-2D depende da cadeia serial do `Update` (ADR 0003). Um sistema novo deve
  entrar no grupo certo (UI, mundo, cena, sincronização, apresentação).

## Exercícios (opcionais)

1. Procure `>> 4` em `crates/cozy_hd2d/src/sim.rs` e `crates/cozy_hd2d/src/scene/mine.rs`. Cada
   ocorrência é uma regra de jogo duplicada ou só uma conversão pixels → tile (compare com
   `world_to_tile` em `crates/cozy_hd2d/src/coords.rs`)? Justifique antes de mudar qualquer coisa.
2. Em `manage_scene` (`crates/cozy_hd2d/src/scene/mod.rs`), logo depois de `cache.builds += 1;`,
   acrescente temporariamente `info!("cenas construídas: {}", cache.builds);` e ande entre a
   fazenda e a vila: quantas construções acontecem na segunda visita? Depois inclua um campo que
   muda a cada quadro na chave (por exemplo os minutos do relógio) e compare. Desfaça as duas
   mudanças.
3. Rode `node tools/verify-comment-only.mjs --consts src/progression.rs src/mine.rs` depois de trocar
   `NODE_LAPIDARY` por `NODE_MOUNTAIN_ECHO` em `src/mine.rs`. O `DIFF` mostra exatamente onde o
   valor mudou. Desfaça com `git checkout src/mine.rs`.
4. Esboce no papel (sem implementar) onde ficaria o estado de Living Economy: um campo novo no
   `Game`, um struct de domínio dentro dele, ou um recurso do Bevy? Use a seção 5 e o ADR 0002 para
   justificar.

## Próxima leitura

Volte a [00-START-HERE](00-START-HERE.md) para escolher outra trilha, ou leia os ADRs em
[`docs/adr/`](../adr/README.md).

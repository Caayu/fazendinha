# 02 · Ownership, borrowing e tipos de Rust no Fazendinha

> Pré-requisitos: [00-START-HERE](00-START-HERE.md). Tempo de leitura: ~25 min.

## O que você vai aprender

* Quem é **dono** de cada dado do jogo e por que quase tudo mora dentro de um único `Game`.
* Como `&self`, `&mut self` e cópias (`Copy`) evitam conflitos de empréstimo no código real.
* Por que o projeto prefere índices (`usize`) a referências guardadas.
* `Option`, `Result`, `let … else`, `?` e enums como ferramentas para deixar estados explícitos.
* Visibilidade mínima (`pub`, `pub(crate)`, `pub(super)`) e o único `unsafe` da simulação.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [src/world/mod.rs](../../src/world/mod.rs) | `pub struct Game` — o dono de todo o estado da simulação |
| [src/types.rs](../../src/types.rs) | structs `Copy` pequenas (`FarmPlot`, `InvSlot`, `FishingState`) e enums (`MapId`, `Season`, `FishingMode`) |
| [src/world/actions.rs](../../src/world/actions.rs) | empréstimo mutável de um canteiro que termina antes de outra chamada em `self` |
| [src/progression.rs](../../src/progression.rs) | cópia de um `FarmPlot` para liberar `self`; `let … else` |
| [src/commands.rs](../../src/commands.rs) | `npc_at_click`/`animal_at_click` (`&self` → `Option`) usados por `click_world` (`&mut self`) |
| [src/save.rs](../../src/save.rs) | `Result<Game, SaveError>` e o operador `?` |
| [src/wasm_api.rs](../../src/wasm_api.rs) | o `static` com `UnsafeCell` (ADR 0007) |
| [crates/cozy_hd2d/src/sim.rs](../../crates/cozy_hd2d/src/sim.rs) | `Res`/`ResMut` — empréstimos verificados pelo Bevy |

## 1. Um dono para o mundo inteiro

Todo o estado do jogo pertence a um struct. Os mapas nem ficam no heap: são arrays de tamanho fixo
**dentro** do `Game` (`src/world/mod.rs`):

```rust
    pub inv: [InvSlot; INV_SIZE],
    pub farm_tiles: [u8; FARM_W * FARM_H],
    pub farm_plots: [FarmPlot; FARM_W * FARM_H],
    pub animals: Vec<Animal>,
    pub npcs: [NpcState; NPC_COUNT],
```

* `farm_tiles` é um bloco contíguo de `44 × 32 = 1 408` bytes. Não há ponteiro para seguir: ler o
  tile `(x, y)` é calcular `y * FARM_W + x` e acessar a memória ao lado (bom para o cache — ver
  [12-MEMORY-AND-PERFORMANCE](12-MEMORY-AND-PERFORMANCE.md)).
* `animals` é um `Vec` porque o número de animais muda (compras); o `Vec` em si (ponteiro, tamanho,
  capacidade) mora no `Game`, os elementos no heap.
* `npcs` tem tamanho fixo (`NPC_COUNT`): os moradores são sempre os mesmos.

Quem é dono do `Game`? Depende do frontend:

* no jogo 2D, um `static` global (`src/wasm_api.rs`, ADR 0007);
* no HD-2D, o recurso `SimResource` do Bevy (`crates/cozy_hd2d/src/sim.rs`, ADR 0002).

Como o `Game` é o único dono, nenhum outro objeto guarda referências para dentro dele. Isso elimina
de saída a classe de problemas "referência para um animal que já foi removido".

## 2. Índices em vez de referências guardadas

Em linguagens com coletor de lixo é comum um aldeão guardar um ponteiro para o animal que está
seguindo. Em Rust, guardar `&Animal` dentro de outro struct do mesmo `Game` exigiria lifetimes que
"travam" o `Game` inteiro. O projeto usa **índices**:

```rust
pub enum Blocker {
    Solid,
    Player,
    Npc(usize),
    Animal(usize),
}
```

(`src/traffic.rs`). Um `Blocker::Animal(3)` é só um número: pode ser guardado, copiado e comparado
sem emprestar nada. O preço é que um índice pode ficar inválido se o `Vec` encolher — por isso
`Traffic::fit` redimensiona as tabelas paralelas sempre que a lista de animais muda.

## 3. `&self` para perguntar, `&mut self` para mudar

Os testes de acerto de clique só **leem** o mundo e devolvem um índice (`src/commands.rs`):

```rust
    pub fn npc_at_click(&self, wx: f32, wy: f32) -> Option<usize> {
        (0..NPC_COUNT).find(|&i| {
            let n = &self.npcs[i];
            if n.map != self.map {
                return false;
            }
```

`click_world(&mut self, …)` chama essa função e só depois age:

```rust
        if let Some(i) = self.npc_at_click(wx, wy) {
            let held = self.inv[self.selected_slot].item;
            if NPCS[i].vendor_kind > 0 {
                self.active_shop = NPCS[i].vendor_kind;
                self.push_sfx(SFX_DOOR);
```

O empréstimo compartilhado (`&self`) de `npc_at_click` termina quando a função retorna; o que sobra
é um `usize`, que não empresta nada. Por isso `click_world` pode em seguida chamar métodos que
pedem `&mut self`. Separar **consulta** de **comando** assim é o padrão que mais evita brigas com o
borrow checker — e permitiu que o HD-2D reutilizasse a mesma consulta (`character_under` em
`crates/cozy_hd2d/src/sim.rs`) em vez de copiar a fórmula.

## 4. Empréstimos curtos (NLL)

Em `src/world/actions.rs`, plantar uma semente pega uma referência mutável a um canteiro e, logo
depois, chama métodos que também pedem `&mut self`:

```rust
                let plot = &mut self.farm_plots[idx];
                if plot.tilled && !plot.has_crop && plot.obstacle == obstacle::NONE {
                    plot.has_crop = true;
                    plot.crop = crop_kind as u8;
                    plot.days_grown = 0;
                    plot.harvest_ready = false;
                    self.consume_slot(self.selected_slot, 1);
```

Isso compila porque o empréstimo de `plot` termina no **último uso** (`plot.harvest_ready = …`), não
no fim do bloco — são os *non-lexical lifetimes*. Se você mover `plot.harvest_ready = false;` para
depois de `self.consume_slot(...)`, o compilador recusa: haveria um `&mut self.farm_plots[idx]` vivo
enquanto `consume_slot` pede `&mut self` inteiro.

## 5. `Copy` para dados pequenos

`FarmPlot` é pequeno e só tem campos simples, então deriva `Copy` (`src/types.rs`):

```rust
#[derive(Clone, Copy, Default)]
pub struct FarmPlot {
    pub tilled: bool,
    pub watered: bool,
    pub has_crop: bool,
    pub crop: u8,
    pub days_grown: u8,
    pub harvest_ready: bool,
```

Em `place_structure` (`src/progression.rs`) o canteiro é **copiado** para uma variável local, o que
libera `self` para as chamadas seguintes:

```rust
        let plot = self.farm_plots[idx];
        if self.farm_tiles[idx] != tiles::GRASS || plot.tilled || plot.has_crop || plot.obstacle != obstacle::NONE {
            self.push_sfx(SFX_ERROR);
```

Copiar 7 bytes custa menos que pensar em lifetimes. A regra prática: tipos pequenos sem recursos
(sem `Vec`, `String`, arquivos) podem ser `Copy`; tipos com heap não.

## 6. Estados explícitos com enums

A pesca tinha um `u8` com significado só em comentário (`0=none, 1=waiting_bite, 2=bite_alert,
3=minigame`). Hoje é um enum (`src/types.rs`):

```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum FishingMode {
    #[default]
    Idle = 0,
    WaitingBite = 1,
    BiteAlert = 2,
    Reeling = 3,
}
```

* `match` sobre um enum é **exaustivo**: esquecer um estado vira erro de compilação, e o código do
  animador do HD-2D passou a listar `FishingMode::Idle | FishingMode::WaitingBite` explicitamente.
* `#[repr(u8)]` fixa o valor numérico, que continua sendo o contrato com o JavaScript:
  `fishing_mode()` em `src/wasm_api.rs` devolve `game().fishing.mode as u8`.

## 7. `Option`, `Result`, `?` e `let … else`

Falhas esperadas são valores, não exceções. Carregar um save (`src/save.rs`):

```rust
    pub fn from_save(data: &str) -> Result<Game, SaveError> {
        validate_save(data)?;
        let mut game = Game::new();
        game.apply_save(data.trim_start_matches('\u{feff}'))?;
        Ok(game)
    }
```

* `data: &str` é um **empréstimo** do texto: a função não precisa ser dona dele.
* `?` devolve o erro de `validate_save` imediatamente; nenhum estado foi tocado ainda.
* O segundo `?` devolve o primeiro erro que `apply_save` encontrar (uma seção corrompida). Nesse
  caso o `game` local é simplesmente descartado ao sair da função — ele nunca foi o jogo em
  andamento.
* Quem chama recebe um `Game` novo e completo, ou um `SaveError` — nunca um jogo meio carregado.
  Por isso `import_save_buf` (2D) só faz `*game() = loaded` no `Ok`.

Desbloquear um nó da árvore de habilidades (`src/progression.rs`) usa `let … else` para sair cedo
quando o índice não existe:

```rust
        let Some(def) = NODES.get(node) else { return false; };
```

`NODES.get(node)` devolve `Option<&SkillNode>` em vez de entrar em pânico como `NODES[node]`. É
assim que um número vindo do JavaScript (`unlock_skill(node: u32)`) não derruba o jogo.

## 8. Visibilidade mínima

Os métodos de `Game` estão divididos em arquivos por domínio (`src/world/actions.rs`,
`farming.rs`, `fishing.rs`, …). Ajudantes internos usam `pub(super)`:

```rust
    pub(super) fn compute_tool_area(&self, tx: i32, ty: i32, item: u16, tier: u8) -> Vec<(i32, i32)> {
```

`pub(super)` torna o método visível para o módulo pai (`world`) e seus filhos, mas não para o resto
da crate nem para os frontends. `pub(crate)` (como `care_for_animal` em `livestock.rs`) abre para a
crate inteira, mas não para o HD-2D. Só a API que os frontends realmente usam é `pub`.

## 9. Empréstimos verificados pelo Bevy

No HD-2D, sistemas pedem acesso a recursos por parâmetro (`crates/cozy_hd2d/src/sim.rs`):

```rust
pub fn step_simulation(time: Res<Time>, ui: Res<UiState>, mut sim: ResMut<SimResource>) {
    if ui.screen != Screen::Playing {
        return;
    }
    let dt = time.delta_secs().min(0.1);
```

`Res<T>` é um empréstimo compartilhado e `ResMut<T>` um empréstimo exclusivo, verificados pelo
agendador do Bevy em vez do compilador: dois sistemas com `ResMut<SimResource>` nunca rodam ao
mesmo tempo. Ver [03-ECS-ARCHITECTURE](03-ECS-ARCHITECTURE.md) e o ADR 0003.

## 10. O único `unsafe` da simulação

`src/wasm_api.rs` guarda o jogo do 2D num `static` mutável:

```rust
struct WasmCell<T>(UnsafeCell<T>);
unsafe impl<T> Sync for WasmCell<T> {}

static GAME: WasmCell<Option<Game>> = WasmCell(UnsafeCell::new(None));
```

`UnsafeCell` é a forma oficial de ter mutabilidade interior; `unsafe impl Sync` é uma **promessa**
ao compilador de que não haverá acesso concorrente. A promessa vale porque o WebAssembly do jogo 2D
roda numa única thread e cada exportação é uma chamada isolada vinda do JavaScript. O raciocínio
completo, as alternativas (`thread_local!` + `RefCell`, `wasm-bindgen`) e quando rever estão no
[ADR 0007](../adr/0007-estado-global-na-api-wasm.md).

## Armadilhas e decisões

* **Guardar referências dentro do `Game`** quase sempre termina em lifetimes impossíveis. Guarde
  índices e valide-os (`get` em vez de `[]` quando o índice vem de fora).
* **Iterar e modificar a mesma coleção**: `for a in self.animals.iter_mut() { self.push_sfx(..) }`
  não compila (dois empréstimos de `self`). Padrões usados no projeto: coletar índices primeiro,
  iterar por `0..len` e acessar por índice, ou separar consulta e comando (seção 3).
* **`Copy` demais**: não derive `Copy` para tipos que podem crescer (um `FarmPlot` com `Vec` de
  pragas no futuro deixaria de poder ser `Copy`, e todo `let plot = self.farm_plots[idx]` quebraria
  — o que é bom: o compilador mostra cada lugar a revisar).

## Exercícios (opcionais)

1. Em `src/world/actions.rs`, no bloco de plantio, mova `plot.harvest_ready = false;` para depois de
   `self.consume_slot(self.selected_slot, 1);` e rode `cargo check`. Leia o erro E0499/E0502 e
   explique com as palavras da seção 4. Desfaça com `git checkout src/world/actions.rs`.
2. Em `src/progression.rs::place_structure`, troque `let plot = self.farm_plots[idx];` por
   `let plot = &self.farm_plots[idx];`. Compila? Por quê? (Dica: onde está o último uso de `plot`?)
3. Remova o braço `FishingMode::Idle | FishingMode::WaitingBite => Clip::FishWait` de
   `override_clip` em `crates/cozy_hd2d/src/animator.rs` e rode `cargo check` dentro de
   `crates/cozy_hd2d`. O erro de match não exaustivo é a vantagem do enum sobre o `u8`. Desfaça.
4. Escreva um teste em `src/commands.rs` que chame `Game::npc_at_click` com um índice de mapa
   diferente do jogador e confirme `None`. Por que o teste não precisa de `&mut`?

## Próxima leitura

[03-ECS-ARCHITECTURE](03-ECS-ARCHITECTURE.md) para ver como esse `Game` convive com o ECS do Bevy,
ou [04-SIMULATION](04-SIMULATION.md) para seguir dentro do núcleo.

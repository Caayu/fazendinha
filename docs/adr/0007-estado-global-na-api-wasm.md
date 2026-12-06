# ADR 0007 · A API C do WASM opera sobre um `Game` global em `UnsafeCell`

**Status:** aceito.

## Contexto

O jogo 2D não usa `wasm-bindgen`: `web/app.js` instancia o módulo com
`WebAssembly.instantiate(buf, {})` e chama funções `extern "C"` com `#[no_mangle]` de
`src/wasm_api.rs` (`init_game`, `tick_game`, `render_frame`, `click_world`, …). Pela fronteira C só
passam números (inteiros, floats e ponteiros para a memória linear). O JavaScript não consegue
segurar uma referência Rust para um `Game`.

```rust
struct WasmCell<T>(UnsafeCell<T>);
unsafe impl<T> Sync for WasmCell<T> {}

static GAME: WasmCell<Option<Game>> = WasmCell(UnsafeCell::new(None));

fn game() -> &'static mut Game { /* corpo omitido: cria o Game na primeira chamada */ }
```

## Problema

Onde guardar a instância do jogo que todas as exportações usam, sem dependências e sem custo por
chamada?

## Alternativas consideradas

1. **`wasm-bindgen` com um struct exportado** (o JS guarda um handle): idiomático, mas adiciona
   dependência e cola JS gerada ao jogo 2D.
2. **`thread_local!` + `RefCell<Game>`**: sem `unsafe`, com verificação de empréstimo em execução
   (pânico se houver reentrância). Custo pequeno por chamada e mais verbosidade em cada exportação.
3. **Ponteiro opaco devolvido ao JS** (`Box::into_raw`) e passado de volta em cada chamada: sem
   global, mas cada exportação recebe e confia num ponteiro vindo do JS.
4. **`static` com `UnsafeCell` e `unsafe impl Sync`** (escolhida).

## Decisão

Manter o global. A invariante de segurança, documentada em `src/wasm_api.rs`, é:

* `wasm32-unknown-unknown` sem threads: só existe uma thread, então não há acesso concorrente;
* cada exportação é uma chamada "folha" vinda do JS: nenhuma exportação chama outra enquanto
  segura o `&mut Game`, então não há dois `&mut` vivos ao mesmo tempo.

O app HD-2D não usa este módulo: ele tem o seu próprio `Game` dentro de `SimResource` (ADR 0002).

## Justificativa

Zero dependências, zero custo por chamada, API simples para o JS (números e ponteiros).

## Consequências positivas

* O `.wasm` do jogo 2D continua pequeno e sem cola gerada.
* Todo o `unsafe` da crate raiz está concentrado em poucas linhas de um arquivo.

## Consequências negativas

* `unsafe impl Sync` é uma promessa que o compilador não verifica; violá-la (threads, reentrância)
  é comportamento indefinido.
* Testar as exportações exige cuidado com o estado global compartilhado entre testes.

## Quando reconsiderar

* Se o jogo 2D passar a usar threads WebAssembly (atomics/SharedArrayBuffer) ou callbacks do JS
  que chamem exportações de dentro de outra exportação: trocar por `thread_local!` + `RefCell` ou
  por `wasm-bindgen`.
* Se o jogo 2D for aposentado, este arquivo inteiro sai junto.

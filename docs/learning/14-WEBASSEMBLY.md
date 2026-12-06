# 14 · WebAssembly: o mesmo Rust no navegador

> Pré-requisitos: [02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md), [12-MEMORY-AND-PERFORMANCE](12-MEMORY-AND-PERFORMANCE.md), [13-SAVE-SYSTEM](13-SAVE-SYSTEM.md). Tempo de leitura: ~35 min.

## O que você vai aprender

* Como uma crate vira o `.wasm` do 2D e uma biblioteca Rust para o HD-2D.
* Pilha, heap e memória linear num `.wasm`, com endereços medidos no binário do projeto.
* Como `src/wasm_api.rs` fala com `web/app.js` só com números (ponteiros, tamanhos, `f32`, `u8`).
* Como o HD-2D chega ao navegador (Bevy, WebGPU, `wasm-bindgen`) e o que muda no perfil gráfico.

## Onde isso está no código

| Arquivo | O que procurar |
|---|---|
| [Cargo.toml](../../Cargo.toml) | `crate-type`, `[profile.release]` |
| [src/wasm_api.rs](../../src/wasm_api.rs) | `WasmCell`, `static GAME`, `game()`, as funções `#[no_mangle] pub extern "C"` |
| [web/app.js](../../web/app.js) | `boot`, `frame`, `readStateFromWasm`, `saveToBrowser`, `loadFromBrowser` |
| [crates/cozy_hd2d/Cargo.toml](../../crates/cozy_hd2d/Cargo.toml) | dependências por alvo (`cfg(target_arch = "wasm32")`), `[profile.release]` |
| [crates/cozy_hd2d/build-web.ps1](../../crates/cozy_hd2d/build-web.ps1), [serve-web.mjs](../../crates/cozy_hd2d/serve-web.mjs) | build e servidor local do HD-2D web |
| [crates/cozy_hd2d/web/index.html](../../crates/cozy_hd2d/web/index.html) | `boot`, `waitForWarmUp`, `flushSave` |
| [crates/cozy_hd2d/src/main.rs](../../crates/cozy_hd2d/src/main.rs) | `LaunchArgs`, a janela com `#bevy-canvas`, `mod wasm_bridge` |
| [crates/cozy_hd2d/src/materials.rs](../../crates/cozy_hd2d/src/materials.rs) | `GraphicsProfile` |

## 1. Um núcleo, dois alvos

```text
                 src/ (crate fazendinha_wasm: Game, regras, render 2D, save)
                  │
     ┌────────────┴─────────────┐
     │ cdylib                   │ rlib
     ▼                          ▼
 web/fazendinha.wasm      crates/cozy_hd2d (Bevy)  ──►  executável desktop (Vulkan/DX12)
 + web/app.js (2D)                                 ──►  cozy_hd2d_bg.wasm + cola JS (WebGPU)
```

A regra de jogo é escrita uma vez ([ADR 0001](../adr/0001-simulacao-unica-compartilhada.md)). O
2D usa a crate como **módulo WebAssembly cru**, sem ferramenta de cola; o HD-2D a usa como
**biblioteca Rust** e é o HD-2D inteiro (Bevy incluído) que vira `.wasm` com `wasm-bindgen`.

## 2. `cdylib`, `rlib` e o perfil de release

No [Cargo.toml](../../Cargo.toml) da raiz:

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
```

* `cdylib` gera uma biblioteca com interface C; para `--target wasm32-unknown-unknown`, isso é o
  `.wasm` (o script `build` do [package.json](../../package.json) o copia para `web/fazendinha.wasm`).
* `rlib` é o formato de biblioteca Rust: é o que `fazendinha_wasm = { path = "../.." }` no HD-2D e o
  `cargo test` da raiz ligam.
* `opt-level = "s"` otimiza por tamanho; `lto = true` com `codegen-units = 1` deixa o otimizador ver
  a crate inteira de uma vez e descartar o que nenhuma exportação usa; `panic = "abort"` tira o
  código de desenrolar a pilha (seção 6).

A crate raiz não tem nenhuma `[dependencies]`. O binário versionado tem **452 072 bytes**, 0
importações e 44 exportações (a memória e 43 funções). Esse perfil só vale quando a raiz é o
workspace sendo compilado: o Cargo ignora `[profile]` de dependências, então dentro do HD-2D o
núcleo é compilado com o perfil de `crates/cozy_hd2d` (`opt-level = 3`, `lto = "thin"`).

## 3. Pilha, heap e memória linear, na prática

Um módulo WebAssembly enxerga **um único vetor de bytes**, a *memória linear*, que começa no
endereço 0 e cresce em páginas de 64 KiB. Um ponteiro Rust em `wasm32` é só um índice de 32 bits
nesse vetor, e o JavaScript vê o mesmo vetor como `wasm.memory.buffer` (um `ArrayBuffer`). Medindo
o `web/fazendinha.wasm` versionado (seção de memória, global 0 e segmentos de dados; ponteiros
obtidos chamando as exportações em Node):

```text
endereço (bytes)
0           ┌─ pilha "de sombra" (shadow stack): cresce para BAIXO, a partir de 1 MiB
1 048 576   ├─ global 0 = ponteiro da pilha começa aqui; logo acima, os dados estáticos:
            │  constantes, tabelas, textos e o `static GAME` (2 segmentos, 69 700 bytes)
            │    icon_buf     em 1 107 544   (campo de Game, dentro do static)
            │    portrait_buf em 1 108 568   (= icon_buf + 256 · 4 bytes)
1 118 276   ├─ fim dos dados; daqui para cima, o heap (Vec, String, Box)
            │    fb (Vec<u32>) em 1 180 520 · ui_json em 1 723 520 · save_json em 1 739 912
1 769 472   └─ tamanho depois de init_game: 27 páginas × 65 536 B (no início: 18 páginas)
```

O que isso diz, em termos de Rust:

* **Pilha.** Variáveis locais simples vivem na pilha da própria máquina WebAssembly, que não é
  endereçável. Só o que precisa de endereço (um array local passado por referência, um struct
  grande) vai para a pilha de sombra na memória linear. Com a pilha embaixo, um estouro cai fora da
  memória e vira *trap*, em vez de sobrescrever os dados estáticos.
* **Estático.** `static GAME` é reservado no binário; os campos de tamanho fixo do `Game`
  (`icon_buf: [u32; 16 * 16]`, `portrait_buf: [u32; 48 * 48]`) moram **dentro** dele. O endereço
  que `render_item_icon` devolve é fixo para sempre.
* **Heap.** O conteúdo de `Vec` e `String` vem do alocador. `Game::new()` cria
  `fb: vec![0; SCREEN_W * SCREEN_H]` (480 × 270 `u32`) e os grids dos mapas, e por isso a memória
  passa de 18 para 27 páginas no primeiro `init_game`:

```text
framebuffer = 480 · 270 pixels · 4 bytes = 518 400 bytes  ≈ 7,9 páginas de 65 536 B
```

* **Crescer invalida as visões.** O alocador pede mais páginas com a instrução `memory.grow`.
  Nesse momento o `ArrayBuffer` antigo é *desanexado* (fica com 0 bytes) e `wasm.memory.buffer`
  passa a devolver outro. Toda visão (`Uint8Array`, `Uint8ClampedArray`) criada antes de uma chamada
  ao WASM pode ter morrido depois dela. A regra do `web/app.js` é simples: **criar a visão depois da
  chamada, usá-la e descartá-la**.

Memória do processo e do HD-2D: [12-MEMORY-AND-PERFORMANCE](12-MEMORY-AND-PERFORMANCE.md).

## 4. A API C de `src/wasm_api.rs`

O JavaScript não segura referências Rust; pela fronteira passam só números. Por isso o jogo 2D
inteiro mora num global ([ADR 0007](../adr/0007-estado-global-na-api-wasm.md)):

```rust
struct WasmCell<T>(UnsafeCell<T>);
unsafe impl<T> Sync for WasmCell<T> {}

static GAME: WasmCell<Option<Game>> = WasmCell(UnsafeCell::new(None));
static IMPORT_BUF: WasmCell<Vec<u8>> = WasmCell(UnsafeCell::new(Vec::new()));

#[inline]
fn game() -> &'static mut Game {
    unsafe {
        let slot = &mut *GAME.0.get();
        if slot.is_none() {
            *slot = Some(Game::new());
        }
        slot.as_mut().unwrap()
    }
}
```

* Um `static` precisa ser `Sync`; `UnsafeCell` não é. `unsafe impl Sync` é uma **promessa**: no
  `wasm32-unknown-unknown` sem threads só há uma thread, e cada exportação é uma chamada "folha"
  vinda do JS, então nunca existem dois `&mut Game` vivos.
* `game()` cria o jogo na primeira chamada; `init_game()` substitui o jogo por um novo.

As exportações em si são finas: `tick_game(dt: f32)` só chama `game().tick(dt)`, e
`render_frame() -> *const u32` chama `g.render()` e devolve `g.fb.as_ptr()`, isto é, **onde** está
o framebuffer, não uma cópia. `#[no_mangle]` mantém o nome `tick_game` no binário (sem ele, o
compilador gera um nome decorado) e `extern "C"` fixa a convenção de chamada: `f32` continua `f32`;
`u8`/`u32`/`usize` e ponteiros viram `i32` do WebAssembly e chegam ao JS como `Number`.

**Textos saem como (ponteiro, tamanho).** `build_ui_json` monta uma `String` e a guarda em
`g.ui_json` antes de devolver `g.ui_json.as_ptr()`; `ui_json_len` dá o tamanho em bytes UTF-8.
`export_save`/`export_save_len` fazem o mesmo com `g.save_json`. Guardar no `Game` é o que mantém o
ponteiro válido: uma `String` local seria liberada no fim da função, e o JS leria memória já
devolvida ao alocador ([02-RUST-OWNERSHIP](02-RUST-OWNERSHIP.md)).

**Textos entram por um buffer emprestado.** O JS não sabe alocar no heap do Rust; então pede um:

```rust
#[no_mangle]
pub extern "C" fn alloc_import_buf(len: usize) -> *mut u8 {
    unsafe {
        let buf = &mut *IMPORT_BUF.0.get();
        buf.clear();
        buf.resize(len, 0);
        buf.as_mut_ptr()
    }
}

#[no_mangle]
pub extern "C" fn import_save_buf(len: usize) -> u8 {
    let data = unsafe {
        let buf = &*IMPORT_BUF.0.get();
        if len > buf.len() {
            return 0;
        }
        match core::str::from_utf8(&buf[..len]) {
            Ok(s) => s,
            Err(_) => return 0,
        }
    };
    match Game::from_save(data) {
        Ok(loaded) => {
            *game() = loaded;
            1
        }
        Err(_) => 0,
    }
}
```

O tamanho é conferido e o UTF-8 é validado antes de virar `&str`; o resultado é um `u8` (1 = ok)
porque `bool` e `Result` não atravessam a fronteira C. O save é lido num `Game` à parte e só
substitui o jogo global se a leitura inteira der certo: um save corrompido devolve 0 e deixa o
jogo atual intacto (antes, a leitura escrevia direto no global e podia parar no meio).

## 5. O lado JavaScript em `web/app.js`

`boot` baixa e instancia o módulo sem objeto de importações (`{}`), porque o `.wasm` não importa
nada:

```js
  async function boot() {
    const resp = await fetch(WASM_URL);
    let result;
    try {
      result = await WebAssembly.instantiateStreaming(resp, {});
    } catch (_) {
      const buf = await (await fetch(WASM_URL)).arrayBuffer();
      result = await WebAssembly.instantiate(buf, {});
    }
    wasm = result.instance.exports;
    wasm.init_game();
```

`instantiateStreaming` compila enquanto baixa, mas exige o tipo `application/wasm` na resposta (o
[server.js](../../server.js) o envia); o `catch` baixa de novo como `ArrayBuffer` se o servidor não
colaborar. A cada quadro, `frame` chama `tick_game(dt)` (com `dt` limitado a 0,05 s), esvazia
`pop_sfx` e copia a imagem:

```js
      const fbPtr = wasm.render_frame();
      const pixels = new Uint8ClampedArray(wasm.memory.buffer, fbPtr, 480 * 270 * 4);
      const imgData = new ImageData(pixels, 480, 270);
      ctx.putImageData(imgData, 0, 0);

      syncFishingWidget();
```

A visão `pixels` não copia nada: aponta para o `Vec<u32>` do Rust. Isso só funciona porque cada
pixel foi montado por `rgba` em [src/render/mod.rs](../../src/render/mod.rs):

```text
rgba(r, g, b, a) = r | g << 8 | b << 16 | a << 24          (um u32 por pixel)
na memória (little-endian, o byte menos significativo primeiro):  [r, g, b, a]
```

que é exatamente a ordem RGBA que `ImageData` espera. Texto faz o caminho com
`TextDecoder`/`TextEncoder` (UTF-8 ↔ strings JS), e a regra da visão nova aparece na ordem das
linhas de `loadFromBrowser`:

```js
      const bytes = encoder.encode(saved);
      const ptr = wasm.alloc_import_buf(bytes.length);
      new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
      return wasm.import_save_buf(bytes.length) === 1;
```

`alloc_import_buf` pode fazer `resize` crescer a memória; por isso a visão só é criada depois dele.
Ícones e retratos (`render_item_icon`, `render_portrait`) são copiados com
`new Uint8ClampedArray(bytes)` antes de virar `ImageData`, porque a próxima chamada reescreve o
mesmo buffer. O HUD lê o JSON de `build_ui_json` a cada 0,12 s, não a cada quadro.

## 6. Quando o Rust entra em pânico

Com `panic = "abort"` em `wasm32-unknown-unknown`, um pânico (um `unwrap` em `None`, um índice fora
do vetor) vira a instrução `unreachable`, que o JS recebe como `WebAssembly.RuntimeError`. A
mensagem do pânico se perde: com 0 importações, o módulo não tem como escrever no console. Em
`frame`, `requestAnimationFrame(frame)` é a última linha; uma exceção em `tick_game` sai da função
antes dela, e o laço do jogo para. O estado do `Game` pode ter ficado pela metade: o caminho seguro
é recarregar a página. Para investigar, reproduza no teste Rust (`cargo test`), onde o pânico
mostra a mensagem e a pilha.

## 7. HD-2D no navegador: Bevy, WebGPU e `wasm-bindgen`

O HD-2D tem o próprio `[workspace]` e escolhe dependências por alvo em
[crates/cozy_hd2d/Cargo.toml](../../crates/cozy_hd2d/Cargo.toml):

```toml
[target.'cfg(target_arch = "wasm32")'.dependencies]
bevy = { version = "0.20", features = ["webgpu"] }
wasm-bindgen = "0.2"
js-sys = "0.3"
web-sys = { version = "0.3", features = ["Window", "Location", "Document", "Element", "HtmlCanvasElement", "HtmlAnchorElement", "Performance", "Storage", "Blob", "BlobPropertyBag", "Url", "HtmlElement", "HtmlInputElement", "Node", "File", "FileList", "FileReader"] }
getrandom = { version = "0.3", features = ["wasm_js"] }
getrandom_04 = { package = "getrandom", version = "0.4", features = ["wasm_js"] }
```

* `webgpu` faz o Bevy (0.20.1 no `Cargo.lock`, com wgpu 30.0.2) desenhar pela API WebGPU do
  navegador. `web-sys` só expõe as APIs listadas em `features`: `Storage` para o `localStorage`,
  `Blob`/`Url`/`HtmlAnchorElement` para baixar saves, `FileReader` para importá-los
  ([13-SAVE-SYSTEM](13-SAVE-SYSTEM.md)).
* `getrandom` aparece em duas versões porque dependências diferentes pedem 0.3 e 0.4; no
  `wasm32-unknown-unknown` não há gerador do sistema, e as duas precisam do backend JS
  (`wasm_js`). A 0.3 também exige a flag `--cfg getrandom_backend="wasm_js"`, posta em
  [crates/cozy_hd2d/.cargo/config.toml](../../crates/cozy_hd2d/.cargo/config.toml). O
  `RUST_MIN_STACK` do mesmo arquivo é a pilha do **compilador** ao compilar o Bevy, não a do jogo.

**Build e servidor.** [build-web.ps1](../../crates/cozy_hd2d/build-web.ps1) roda duas etapas:

1. `cargo build --release --target wasm32-unknown-unknown`: gera um `.wasm` cujas exportações ainda
   são as de baixo nível do `#[wasm_bindgen]`.
2. `wasm-bindgen --target web --out-name cozy_hd2d --out-dir $pkgOut --no-typescript $wasmIn`: gera
   em `crates/cozy_hd2d/web/pkg/` (fora do git) o `cozy_hd2d_bg.wasm` e a **cola** `cozy_hd2d.js`,
   um módulo ES. A versão da ferramenta `wasm-bindgen` precisa ser a do `Cargo.lock` (0.2.130).

A cola faz por você o que o 2D faz à mão: converte `String` de Rust para string JS (lendo
ponteiro e tamanho da memória linear e devolvendo a memória ao alocador) e guarda visões em cache,
recriando-as quando `byteLength === 0`, a mesma regra da seção 3. O
[serve-web.mjs](../../crates/cozy_hd2d/serve-web.mjs) serve `web/` em `127.0.0.1:8090` com
`application/wasm` para `.wasm`, `Cache-Control: no-cache` e recusa caminhos que saiam da pasta
(`!filePath.startsWith(root)` → 403).

**A página.** [web/index.html](../../crates/cozy_hd2d/web/index.html) confere `navigator.gpu`,
pede um adaptador com `requestAdapter({ powerPreference: "high-performance" })` e só então carrega
a cola:

```js
          const mod = await import("./pkg/cozy_hd2d.js");
          window.__hd2dModule = mod;
          requestAnimationFrame(trackFrame);
          waitForWarmUp(mod);
          await mod.default();
```

`mod.default()` baixa e instancia o `.wasm` e roda o `main` do Rust. O `main` cria a janela do Bevy
apontando para o canvas existente (`window.canvas = Some("#bevy-canvas".to_string())`, só em
`#[cfg(target_arch = "wasm32")]`) com `fit_canvas_to_parent` e `prevent_default_event_handling`.
No navegador, o laço de eventos é entregue ao navegador por uma exceção proposital, e a página
ignora o erro "Using exceptions for control flow". `waitForWarmUp` começa antes de
`mod.default()` e consulta a cada 100 ms (até 60 s) as funções de `mod wasm_bridge` em `main.rs`:

| Exportação (`#[wasm_bindgen]`) | Devolve | Quem usa |
|---|---|---|
| `hd2d_ready()` | `bool` lido de um `AtomicBool` (`warmup::READY`) | cartão de carregamento |
| `hd2d_loading_progress()` | `String` `"feitos/total"` | cartão de carregamento |
| `hd2d_flush_exit_save()` | `bool`: gravou o save preparado? | `pagehide`/`visibilitychange` |
| `hd2d_version()`, `hd2d_warmup_json()`, `hd2d_bench_json()` | `String` | depuração e benchmark |

Aqui o estado global é diferente do 2D: em vez de `UnsafeCell` + `unsafe impl Sync`, o HD-2D usa
atômicos, `Mutex` e `thread_local!` + `RefCell` (a alternativa 2 do ADR 0007). O save preparado
para a saída ([persistence.rs](../../crates/cozy_hd2d/src/persistence.rs)) é escrito assim:

```rust
#[cfg(any(test, target_arch = "wasm32"))]
fn write_staged(backend: &mut Backend) -> bool {
    let writes = STAGED_EXIT_SAVE.with(|s| std::mem::take(&mut *s.borrow_mut()));
    !writes.is_empty() && writes.iter().all(|(key, value)| backend.set(key, value, true).is_ok())
}
```

`std::mem::take` esvazia a fila e devolve o conteúdo: chamar duas vezes não grava duas vezes. A
fila de arquivos escolhidos (`PICKED_SAVES`) usa `Mutex` porque o Bevy roda sistemas em outras
threads no desktop e nos testes (D-19 em [DECISIONS.md](../hd2d-full-world/DECISIONS.md)).

**Tamanho.** O `.wasm` do HD-2D carrega Bevy, wgpu e o núcleo: 62,3 MB transferidos no benchmark
de [PERFORMANCE.md](../hd2d-full-world/PERFORMANCE.md), seção "Navegador", contra 452 072 bytes do
2D. Reduzi-lo é o item 5 de [NEXT_TASKS.md](../hd2d-full-world/NEXT_TASKS.md).

## 8. Perfil gráfico: Desktop × Web

O perfil padrão vem do alvo de compilação: `GraphicsProfile::default_for_platform` em
[materials.rs](../../crates/cozy_hd2d/src/materials.rs) devolve `Self::Web` se
`cfg!(target_arch = "wasm32")` e `Self::Desktop` caso contrário. `cfg!` é uma expressão `bool`
avaliada na compilação (as duas ramificações são compiladas; só uma pode acontecer), diferente de
`#[cfg]`, que remove o código. `LaunchArgs` troca o perfil com
`--profile web|desktop` no desktop e `?profile=desktop` no navegador; `main` o insere como
`Resource` (`.insert_resource(launch.profile)`) e os sistemas o leem:

| Parâmetro | Desktop | Web | Onde |
|---|---|---|---|
| tamanho do mapa de sombra | 2048 | 1024 | `shadow_map_size` → `lighting::spawn_lighting` |
| cascatas de sombra | 3 | 2 | `shadow_cascades` → `lighting::build_cascade_config` |
| tufos de grama por tile | 4 | 2 | `meadow_tufts_per_tile` → `actors::sync_meadow` |
| gotas de chuva | 420 | 220 | `actors::sync_weather` |
| partículas de ambiente | 110 | 70 | `ambience::setup_ambience` |

O overlay de desempenho (`--show-perf`/`?perf=1`) mostra `profile.label()`. Números do navegador
em [PERFORMANCE.md](../hd2d-full-world/PERFORMANCE.md), seção "Navegador" (Chromium 156, RX 7700 XT,
perfil Web, 1920×1080): as 12 cenas ficaram no teto de 120 FPS do `requestAnimationFrame`; o pior
quadro foi de 2 114,9 ms na primeira janela, criando pipelines e compilando shaders; a recarga leva
3,6 s até o título. A memória do navegador é "não medida" no mesmo documento.

## Armadilhas e decisões

* **Visão velha, memória nova.** Guardar `new Uint8Array(wasm.memory.buffer)` numa variável global
  "para economizar" funciona até o primeiro `memory.grow`; depois a visão tem 0 bytes e lê nada.
* **Ponteiro bom, dono errado.** O ponteiro devolvido ao JS só vale enquanto o dono Rust estiver
  vivo e sem realocar: `fb` não muda de tamanho, mas `ui_json` é trocado a cada `build_ui_json`.
* **`unsafe impl Sync` é uma promessa sem verificação.** Threads WebAssembly ou uma exportação
  chamando outra com o `&mut Game` vivo quebram a promessa (ADR 0007).
* **Dois `.wasm`, dois perfis.** O perfil "s" + `panic = "abort"` da raiz não vale dentro do HD-2D,
  e `web/pkg/` (gerado, fora do git) precisa ser refeito com o `wasm-bindgen` CLI da mesma versão.
  Comandos e flags: [ARCHITECTURE.md](../hd2d-full-world/ARCHITECTURE.md), seção "Plataformas".

## Exercícios (opcionais)

1. **Ver a memória crescer.** Na pasta temporária do seu sistema (fora do repositório), crie
   `mem.mjs` que leia `web/fazendinha.wasm` com `fs.readFileSync`, instancie com
   `WebAssembly.instantiate(bytes, {})`, guarde `const v = new Uint8Array(w.memory.buffer)`, chame
   `w.init_game()` e imprima `v.byteLength` e `w.memory.buffer.byteLength`. Espere 1 179 648 antes,
   0 na visão antiga e 1 769 472 no buffer novo (no binário atual). Acrescente
   `w.import_save_buf(99)` (sem `alloc_import_buf`): devolve 0, sem pânico. Desfaça apagando o
   arquivo.
2. **Uma exportação nova.** Em `src/wasm_api.rs`, acrescente uma função `#[no_mangle] pub extern
   "C" fn gold() -> u32 { game().gold }`, rode `npm run build` e confira em Node que
   `Object.keys(instance.exports)` tem 45 entradas. Desfaça apagando a função e rodando
   `npm run build` de novo.
3. **Tamanho errado na visão.** Em `frame` (`web/app.js`), troque `480 * 270 * 4` por
   `480 * 270 * 2` e abra o jogo com `npm start`: o construtor de `ImageData` lança exceção (os
   bytes não batem com 480×270), o console mostra o erro e o jogo congela. Desfaça voltando o `4`.
4. **Perfil Web no desktop.** Em `crates/cozy_hd2d`, rode
   `cargo run --release -- --profile web --show-perf` e compare as sombras com o perfil padrão:
   o overlay mostra "Web". Nada a desfazer.

## Próxima leitura

[15-GAMEPLAY-SYSTEMS](15-GAMEPLAY-SYSTEMS.md): agora que você sabe como o `Game` chega às duas
telas, veja onde mora cada regra de jogo e como os frontends a leem.
